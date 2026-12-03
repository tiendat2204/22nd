//! The app's handle on `22nd-daemon`: a `DaemonClient` that is rebuilt when it gives up
//! (`Lost`), plus the daemon epoch, read with a short side handshake on a background thread.
//!
//! TODO(after B2): `DaemonClient` will report its epoch itself; `epoch()` then becomes a
//! plain accessor call and the side handshake goes away.

use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Context};
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::{Backend, ConnectionState, Wakeup};
use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{ClientMsg, DaemonMsg, SessionId, SessionInfo, SpawnSpec, PROTOCOL_VERSION};
use twenty2nd_term::{Screen, Size};

/// First wait before reaching the daemon again after the client gave up; doubles per failed
/// attempt up to `RETRY_MAX`.
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// Wait before retry number `attempt` (0-based): 2, 4, 8, 16, then 30 s.
pub fn retry_delay(attempt: u32) -> Duration {
    RETRY_FIRST
        .saturating_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX))
        .min(RETRY_MAX)
}

/// Sessions the app attached, and the epoch they belong to. Ids are only meaningful within
/// one epoch, so a new epoch forgets them, and a rebuilt client re-attaches them only once a
/// probe confirms it reached the same epoch.
#[derive(Debug, Default)]
struct Attachments {
    ids: BTreeSet<SessionId>,
    epoch: Option<u64>,
    /// A rebuilt client has not re-attached `ids` yet (its epoch was not known).
    pending: bool,
}

impl Attachments {
    /// A probe learned epoch `e` for the current daemon.
    fn confirm_epoch(&mut self, e: u64) {
        if self.epoch.is_some_and(|old| old != e) {
            self.ids.clear();
        }
        self.epoch = Some(e);
    }

    /// The client was rebuilt and its daemon probed (`None`: not known yet). Returns the ids
    /// to attach on the new client.
    fn after_rebuild(&mut self, probed: Option<u64>) -> Vec<SessionId> {
        match probed {
            None => {
                self.pending = true;
                Vec::new()
            }
            Some(e) => {
                self.pending = false;
                if self.epoch == Some(e) {
                    self.ids.iter().copied().collect()
                } else {
                    self.ids.clear();
                    self.epoch = Some(e);
                    Vec::new()
                }
            }
        }
    }

    /// A probe learned epoch `e`: ids to attach now (only after an unconfirmed rebuild).
    fn on_probe(&mut self, e: u64) -> Vec<SessionId> {
        if self.pending {
            self.after_rebuild(Some(e))
        } else {
            self.confirm_epoch(e);
            Vec::new()
        }
    }
}
/// Bound on each step of the epoch handshake.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
/// Least time between two epoch probes of the same daemon.
const PROBE_INTERVAL: Duration = Duration::from_millis(500);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hello → Welcome → Epoch on a fresh connection. Fails unless the daemon that answers is
/// process `pid` (the one the client is connected to).
pub fn probe_epoch(socket: &Path, pid: u32) -> anyhow::Result<u64> {
    let mut s = UnixStream::connect(socket).context("connect")?;
    s.set_read_timeout(Some(PROBE_TIMEOUT))?;
    s.set_write_timeout(Some(PROBE_TIMEOUT))?;
    write_frame(
        &mut s,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: env!("CARGO_PKG_VERSION").to_owned(),
        },
    )?;
    match read_frame::<DaemonMsg>(&mut s, MAX_FRAME)? {
        DaemonMsg::Welcome { pid: p, .. } if p == pid => {}
        DaemonMsg::Welcome { .. } => bail!("another daemon answered"),
        _ => bail!("daemon refused the epoch probe"),
    }
    match read_frame::<DaemonMsg>(&mut s, MAX_FRAME)? {
        DaemonMsg::Epoch { epoch } => Ok(epoch),
        _ => bail!("daemon sent no epoch"),
    }
}

#[derive(Default)]
struct EpochCache {
    pid: u32,
    epoch: Option<u64>,
    probing: bool,
    last_try: Option<Instant>,
}

struct Inner {
    paths: Paths,
    exe: PathBuf,
    client: RwLock<Arc<DaemonClient>>,
    wakeup: Mutex<Option<Wakeup>>,
    attached: Mutex<Attachments>,
    retrying: AtomicBool,
    last_error: Mutex<Option<String>>,
    epochs: Mutex<EpochCache>,
}

impl Inner {
    fn client(&self) -> Arc<DaemonClient> {
        Arc::clone(&self.client.read().unwrap_or_else(|e| e.into_inner()))
    }

    fn wake(&self) {
        let f = lock(&self.wakeup).clone();
        if let Some(f) = f {
            f();
        }
    }
}

/// `Backend` over the daemon that never stays `Lost`: a client that gave up is replaced by a
/// new `connect_or_launch` (on a background thread, backing off from 2 s to 30 s) until one
/// succeeds.
#[derive(Clone)]
pub struct DaemonLink {
    inner: Arc<Inner>,
}

impl DaemonLink {
    /// Connect (launching `exe` if no daemon runs) and learn the epoch. Blocks for at most
    /// the client's bounded connect and launch timeouts plus one probe.
    pub fn connect(paths: &Paths, exe: &Path) -> anyhow::Result<DaemonLink> {
        let client = DaemonClient::connect_or_launch(paths, exe)?;
        let pid = client.daemon_pid();
        let epoch = probe_epoch(&paths.socket(), pid).ok();
        Ok(DaemonLink {
            inner: Arc::new(Inner {
                paths: paths.clone(),
                exe: exe.to_owned(),
                client: RwLock::new(Arc::new(client)),
                wakeup: Mutex::new(None),
                attached: Mutex::new(Attachments {
                    epoch,
                    ..Attachments::default()
                }),
                retrying: AtomicBool::new(false),
                last_error: Mutex::new(None),
                epochs: Mutex::new(EpochCache {
                    pid,
                    epoch,
                    probing: false,
                    last_try: Some(Instant::now()),
                }),
            }),
        })
    }

    /// Epoch of the daemon the client is connected to; `None` while not known yet (a probe
    /// runs in the background and wakes the UI when done).
    pub fn epoch(&self) -> Option<u64> {
        let inner = &self.inner;
        let pid = inner.client().daemon_pid();
        let mut cache = lock(&inner.epochs);
        if cache.pid != pid {
            *cache = EpochCache {
                pid,
                ..EpochCache::default()
            };
        }
        if cache.epoch.is_some() {
            return cache.epoch;
        }
        let due = cache.last_try.is_none_or(|t| t.elapsed() >= PROBE_INTERVAL);
        if !cache.probing && due {
            cache.probing = true;
            let inner = Arc::clone(inner);
            let spawned = std::thread::Builder::new()
                .name("22nd-epoch-probe".into())
                .spawn(move || {
                    let result = probe_epoch(&inner.paths.socket(), pid).ok();
                    let current = {
                        let mut cache = lock(&inner.epochs);
                        let current = cache.pid == pid;
                        if current {
                            cache.epoch = result;
                            cache.probing = false;
                            cache.last_try = Some(Instant::now());
                        }
                        current
                    };
                    if let (true, Some(e)) = (current, result) {
                        let ids = lock(&inner.attached).on_probe(e);
                        let client = inner.client();
                        for id in ids {
                            let _ = client.attach(id);
                        }
                    }
                    inner.wake();
                });
            if spawned.is_err() {
                cache.probing = false;
                cache.last_try = Some(Instant::now());
            }
        }
        None
    }

    /// Start the background reconnect loop unless it already runs.
    fn start_retry(&self) {
        if self.inner.retrying.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("22nd-daemon-retry".into())
            .spawn(move || {
                let mut attempt = 0;
                loop {
                    std::thread::sleep(retry_delay(attempt));
                    attempt = attempt.saturating_add(1);
                    match DaemonClient::connect_or_launch(&inner.paths, &inner.exe) {
                        Ok(client) => {
                            if let Some(f) = lock(&inner.wakeup).clone() {
                                client.set_wakeup(f);
                            }
                            let pid = client.daemon_pid();
                            let probed = probe_epoch(&inner.paths.socket(), pid).ok();
                            *lock(&inner.epochs) = EpochCache {
                                pid,
                                epoch: probed,
                                probing: false,
                                last_try: Some(Instant::now()),
                            };
                            // Re-attach only into the same lineage; ids of another epoch name
                            // other sessions.
                            for id in lock(&inner.attached).after_rebuild(probed) {
                                let _ = client.attach(id);
                            }
                            *inner.client.write().unwrap_or_else(|e| e.into_inner()) =
                                Arc::new(client);
                            *lock(&inner.last_error) = None;
                            inner.retrying.store(false, Ordering::SeqCst);
                            inner.wake();
                            return;
                        }
                        Err(e) => {
                            *lock(&inner.last_error) = Some(format!("{e:#}"));
                            inner.wake();
                        }
                    }
                }
            });
        if spawned.is_err() {
            self.inner.retrying.store(false, Ordering::SeqCst);
        }
    }
}

impl Backend for DaemonLink {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.inner.client().spawn(spec, size)
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        self.inner.client().sessions()
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.inner.client().attach(id)?;
        lock(&self.inner.attached).ids.insert(id);
        Ok(())
    }

    fn detach(&self, id: SessionId) {
        lock(&self.inner.attached).ids.remove(&id);
        self.inner.client().detach(id);
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.inner.client().write(id, bytes)
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.inner.client().resize(id, size)
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.inner.client().scroll(id, lines)
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        lock(&self.inner.attached).ids.remove(&id);
        self.inner.client().kill(id)
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        self.inner.client().screen(id)
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.inner.client().info(id)
    }

    fn connection(&self) -> ConnectionState {
        match self.inner.client().connection() {
            ConnectionState::Lost(why) => {
                self.start_retry();
                let why = lock(&self.inner.last_error).clone().unwrap_or(why);
                ConnectionState::Lost(format!("{why}; retrying"))
            }
            state => state,
        }
    }

    fn set_wakeup(&self, f: Wakeup) {
        *lock(&self.inner.wakeup) = Some(Arc::clone(&f));
        self.inner.client().set_wakeup(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A one-shot fake daemon answering Hello with `Welcome { pid }` and `Epoch { epoch }`.
    fn fake_daemon(dir: &Path, pid: u32, epoch: u64) -> (PathBuf, std::thread::JoinHandle<()>) {
        let socket = dir.join("d.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let hello: ClientMsg = read_frame(&mut s, MAX_FRAME).unwrap();
            assert!(
                matches!(hello, ClientMsg::Hello { protocol, .. } if protocol == PROTOCOL_VERSION)
            );
            write_frame(
                &mut s,
                &DaemonMsg::Welcome {
                    protocol: PROTOCOL_VERSION,
                    build: "b".into(),
                    pid,
                },
            )
            .unwrap();
            write_frame(&mut s, &DaemonMsg::Epoch { epoch }).unwrap();
        });
        (socket, t)
    }

    #[test]
    fn retry_backs_off_to_thirty_seconds() {
        let d: Vec<u64> = (0..8).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(d, vec![2, 4, 8, 16, 30, 30, 30, 30]);
    }

    #[test]
    fn attachments_cleared_on_epoch_change() {
        let mut a = Attachments::default();
        a.confirm_epoch(5);
        a.ids.extend([1, 2]);
        a.confirm_epoch(5);
        assert_eq!(a.ids.len(), 2);
        a.confirm_epoch(6);
        assert!(a.ids.is_empty());
    }

    #[test]
    fn reattach_only_when_probe_confirms_same_epoch() {
        let mut a = Attachments::default();
        a.confirm_epoch(5);
        a.ids.extend([1, 2]);
        // Unknown epoch: re-attach nothing yet, keep the ids for a later confirmation.
        assert!(a.after_rebuild(None).is_empty());
        assert_eq!(a.ids.len(), 2);
        assert_eq!(a.after_rebuild(Some(5)), vec![1, 2]);
        // Another lineage: forget them.
        assert!(a.after_rebuild(Some(9)).is_empty());
        assert!(a.ids.is_empty());
    }

    #[test]
    fn probe_reads_the_epoch_of_the_expected_daemon() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let (socket, t) = fake_daemon(dir.path(), 4242, 77);
        assert_eq!(probe_epoch(&socket, 4242).unwrap(), 77);
        t.join().unwrap();
    }

    #[test]
    fn probe_rejects_another_daemon() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let (socket, t) = fake_daemon(dir.path(), 1, 77);
        assert!(probe_epoch(&socket, 2).is_err());
        t.join().unwrap();
    }

    #[test]
    fn probe_fails_without_a_daemon() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        assert!(probe_epoch(&dir.path().join("none.sock"), 1).is_err());
    }
}
