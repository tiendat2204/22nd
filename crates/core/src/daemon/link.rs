//! The app's handle on `22nd-daemon`: a `DaemonClient` (upgraded in place when its build
//! differs from ours) that is rebuilt when it gives up (`Lost`), its epoch, and epoch-scoped
//! views ([`DaemonLink::scoped`]) through which every command naming a session id goes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;

use anyhow::{anyhow, bail};
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::{Backend, ConnectionState, SearchPoll, TaggedError, Wakeup};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{
    SessionDetail, SessionId, SessionInfo, SessionReport, SpawnSpec, TermNotice,
};
use twenty2nd_term::{Screen, SearchOpts, Size};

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

/// One line for the status line when the daemon could not be upgraded to our build and the
/// running (older) one is kept; `None` when there is nothing to say.
pub fn upgrade_banner(warning: Option<&str>) -> Option<String> {
    warning.map(|_| UPGRADE_KEPT.to_owned())
}

/// Shown (in the waiting colour) when the daemon of another build was kept instead of upgraded.
pub const UPGRADE_KEPT: &str =
    "daemon not upgraded: still running the previous build (see daemon.log)";

/// Sessions the app attached, and the epoch they belong to. Ids are only meaningful within
/// one epoch, so a new epoch forgets them, and a rebuilt client re-attaches them only when it
/// reached the same epoch.
#[derive(Debug, Default)]
struct Attachments {
    ids: BTreeSet<SessionId>,
    epoch: Option<u64>,
}

impl Attachments {
    /// The client is connected to epoch `e`.
    fn confirm_epoch(&mut self, e: u64) {
        if self.epoch.is_some_and(|old| old != e) {
            self.ids.clear();
        }
        self.epoch = Some(e);
    }

    /// The client was rebuilt and reached epoch `e` (`None`: unknown). Returns the ids to
    /// attach on the new client.
    fn after_rebuild(&mut self, e: Option<u64>) -> Vec<SessionId> {
        match e {
            Some(e) if self.epoch == Some(e) => self.ids.iter().copied().collect(),
            _ => {
                self.ids.clear();
                self.epoch = e;
                Vec::new()
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Inner {
    paths: Paths,
    exe: PathBuf,
    client: RwLock<Arc<DaemonClient>>,
    wakeup: Mutex<Option<Wakeup>>,
    attached: Mutex<Attachments>,
    retrying: AtomicBool,
    last_error: Mutex<Option<String>>,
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
/// new `connect_upgrading` (on a background thread, backing off from 2 s to 30 s) until one
/// succeeds.
#[derive(Clone)]
pub struct DaemonLink {
    inner: Arc<Inner>,
}

impl DaemonLink {
    /// Connect (launching `exe` if no daemon runs, upgrading one of another build in place).
    /// Blocks for at most the client's bounded connect, launch and upgrade timeouts. A daemon
    /// that could not be upgraded but still works is kept: see [`Self::upgrade_warning`].
    pub fn connect(paths: &Paths, exe: &Path) -> anyhow::Result<DaemonLink> {
        let client = DaemonClient::connect_upgrading(paths, exe)?;
        let epoch = client.epoch();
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
            }),
        })
    }

    /// Why the running daemon was kept instead of upgraded to our build; `None` when it was
    /// not (or no upgrade was needed).
    pub fn upgrade_warning(&self) -> Option<String> {
        self.inner.client().upgrade_warning()
    }

    /// Epoch of the daemon the client is connected to (`None` before its first welcome).
    pub fn epoch(&self) -> Option<u64> {
        let e = self.inner.client().epoch()?;
        lock(&self.inner.attached).confirm_epoch(e);
        Some(e)
    }

    /// This link seen from epoch `epoch`: session commands go through
    /// `DaemonClient::scoped(epoch)` (refused, atomically with the send, once the client is
    /// connected to another epoch), and listing, screens and infos answer only while the
    /// client is on that epoch.
    pub fn scoped(&self, epoch: u64) -> Arc<dyn Backend> {
        Arc::new(ScopedLink {
            link: self.clone(),
            epoch,
        })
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
                    match DaemonClient::connect_upgrading(&inner.paths, &inner.exe) {
                        Ok(client) => {
                            if let Some(f) = lock(&inner.wakeup).clone() {
                                client.set_wakeup(f);
                            }
                            let epoch = client.epoch();
                            // Re-attach only into the same lineage; ids of another epoch name
                            // other sessions.
                            let ids = lock(&inner.attached).after_rebuild(epoch);
                            if let Some(e) = epoch {
                                for id in ids {
                                    let _ = client.scoped(e).attach(id);
                                }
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

/// [`DaemonLink`] bound to one epoch; see [`DaemonLink::scoped`].
struct ScopedLink {
    link: DaemonLink,
    epoch: u64,
}

impl ScopedLink {
    fn on_epoch(&self, client: &DaemonClient) -> bool {
        client.epoch() == Some(self.epoch)
    }
}

impl Backend for ScopedLink {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.link.spawn(spec, size)
    }

    /// The list, only if the client was on this epoch before and after asking.
    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        let client = self.link.inner.client();
        let on = |c: &DaemonClient| self.on_epoch(c);
        if !on(&client) {
            bail!("the daemon changed (epoch {:#x} is gone)", self.epoch);
        }
        let list = client.sessions()?;
        if !on(&client) || !Arc::ptr_eq(&client, &self.link.inner.client()) {
            bail!("the daemon changed while listing sessions");
        }
        Ok(list)
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.link.inner.client().scoped(self.epoch).attach(id)?;
        let mut attached = lock(&self.link.inner.attached);
        if attached.epoch == Some(self.epoch) {
            attached.ids.insert(id);
        }
        Ok(())
    }

    fn detach(&self, id: SessionId) {
        let client = self.link.inner.client();
        let mut attached = lock(&self.link.inner.attached);
        if attached.epoch == Some(self.epoch) {
            attached.ids.remove(&id);
        }
        drop(attached);
        if self.on_epoch(&client) {
            client.detach(id);
        }
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.link.inner.client().scoped(self.epoch).write(id, bytes)
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.link.inner.client().scoped(self.epoch).resize(id, size)
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.link
            .inner
            .client()
            .scoped(self.epoch)
            .scroll(id, lines)
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        {
            let mut attached = lock(&self.link.inner.attached);
            if attached.epoch == Some(self.epoch) {
                attached.ids.remove(&id);
            }
        }
        self.link.inner.client().scoped(self.epoch).kill(id)
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        let client = self.link.inner.client();
        self.on_epoch(&client).then(|| client.screen(id)).flatten()
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        let client = self.link.inner.client();
        self.on_epoch(&client).then(|| client.info(id)).flatten()
    }

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        self.link.inner.client().scoped(self.epoch).detail(id)
    }

    fn search_start(&self, id: SessionId, query: &str, opts: SearchOpts) -> Option<u64> {
        self.link
            .inner
            .client()
            .scoped(self.epoch)
            .search_start(id, query, opts)
    }

    fn search_poll(&self, id: SessionId, ticket: u64) -> SearchPoll {
        self.link
            .inner
            .client()
            .scoped(self.epoch)
            .search_poll(id, ticket)
    }

    fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> bool {
        self.link
            .inner
            .client()
            .scoped(self.epoch)
            .scroll_to(id, line, history)
    }

    fn scrolled_rows(&self, id: SessionId) -> Option<u32> {
        let client = self.link.inner.client();
        self.on_epoch(&client)
            .then(|| client.scrolled_rows(id))
            .flatten()
    }

    fn report(&self, id: SessionId) -> Option<SessionReport> {
        let client = self.link.inner.client();
        self.on_epoch(&client).then(|| client.report(id)).flatten()
    }

    fn ports(&self, id: SessionId) -> Vec<u16> {
        let client = self.link.inner.client();
        if self.on_epoch(&client) {
            client.ports(id)
        } else {
            Vec::new()
        }
    }

    fn resume(&self, id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        let client = self.link.inner.client();
        self.on_epoch(&client).then(|| client.resume(id)).flatten()
    }

    /// Notices of this epoch only: another lineage's ids name other sessions, so they are
    /// left for nobody (the client drops them on an epoch change).
    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        let client = self.link.inner.client();
        if self.on_epoch(&client) {
            client.take_notices()
        } else {
            Vec::new()
        }
    }

    /// Once parked, the session is no longer attached: a rebuilt client must not re-attach it.
    fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        self.link.inner.client().scoped(self.epoch).park(id, ttl)?;
        let mut attached = lock(&self.link.inner.attached);
        if attached.epoch == Some(self.epoch) {
            attached.ids.remove(&id);
        }
        Ok(())
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        self.link.inner.client().scoped(self.epoch).unpark(id)
    }

    /// Only ids of this epoch: asked of a client on it, and refused (`Other`) once it moved
    /// meanwhile, also when that daemon said it cannot answer.
    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        let client = self.link.inner.client();
        let ids = client.scoped(self.epoch).tagged_sessions(tag);
        if !self.on_epoch(&client) || !Arc::ptr_eq(&client, &self.link.inner.client()) {
            return Err(anyhow!("the daemon changed while listing sessions by tag").into());
        }
        ids
    }

    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.link
            .inner
            .client()
            .scoped(self.epoch)
            .jump_prompt(id, dir)
    }

    fn connection(&self) -> ConnectionState {
        self.link.connection()
    }

    fn set_wakeup(&self, f: Wakeup) {
        self.link.set_wakeup(f);
    }
}

/// Unscoped: used for spawning and the connection state. Session commands go through
/// [`DaemonLink::scoped`].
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

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        self.inner.client().detail(id)
    }

    fn search_start(&self, id: SessionId, query: &str, opts: SearchOpts) -> Option<u64> {
        self.inner.client().search_start(id, query, opts)
    }

    fn search_poll(&self, id: SessionId, ticket: u64) -> SearchPoll {
        self.inner.client().search_poll(id, ticket)
    }

    fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> bool {
        self.inner.client().scroll_to(id, line, history)
    }

    fn scrolled_rows(&self, id: SessionId) -> Option<u32> {
        self.inner.client().scrolled_rows(id)
    }

    fn report(&self, id: SessionId) -> Option<SessionReport> {
        self.inner.client().report(id)
    }

    fn ports(&self, id: SessionId) -> Vec<u16> {
        self.inner.client().ports(id)
    }

    fn resume(&self, id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        self.inner.client().resume(id)
    }

    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        self.inner.client().take_notices()
    }

    fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        self.inner.client().park(id, ttl)?;
        lock(&self.inner.attached).ids.remove(&id);
        Ok(())
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        self.inner.client().unpark(id)
    }

    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        self.inner.client().tagged_sessions(tag)
    }

    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.inner.client().jump_prompt(id, dir)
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
    use twenty2nd_proto::ClientMsg;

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
    fn reattach_only_into_the_same_epoch() {
        let mut a = Attachments::default();
        a.confirm_epoch(5);
        a.ids.extend([1, 2]);
        assert_eq!(a.after_rebuild(Some(5)), vec![1, 2]);
        // Another lineage: forget them.
        assert!(a.after_rebuild(Some(9)).is_empty());
        assert!(a.ids.is_empty());
        a.ids.extend([3]);
        // Unknown: nothing is safe to re-attach.
        assert!(a.after_rebuild(None).is_empty());
        assert!(a.ids.is_empty());
    }

    /// What the fake daemon reports for session 7 once it is attached.
    fn report_7() -> SessionReport {
        use twenty2nd_proto::{ProgramState, ProgramView};
        SessionReport {
            program: Some(ProgramView {
                state: ProgramState::Working,
                kind: None,
                progress: Some(40),
                app: Some("claude".into()),
                title: None,
                msg: None,
            }),
            cwd: Some("/w/src".into()),
        }
    }

    fn notice_7() -> TermNotice {
        TermNotice {
            title: Some("build".into()),
            body: "done".into(),
        }
    }

    /// Wait (up to 5 s) until `backend` has session 7's report.
    fn wait_report(backend: &dyn Backend) -> Option<SessionReport> {
        let start = std::time::Instant::now();
        loop {
            match backend.report(7) {
                Some(r) => return Some(r),
                None if start.elapsed() > Duration::from_secs(5) => return None,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    /// A fake daemon on a temp socket: the handshake, a list with session 7, then it answers
    /// `Attach` of 7 with a `Notice` and a `Report` for it (in that order, so once the report
    /// is seen the notice is in too), `Park` / `Unpark`, and records what arrives until the
    /// unpark.
    fn fake_daemon(paths: &Paths, epoch: u64) -> std::thread::JoinHandle<Vec<ClientMsg>> {
        use std::os::unix::net::UnixListener;
        use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
        use twenty2nd_proto::{AgentStatus, DaemonMsg, PROTOCOL_VERSION};
        std::fs::create_dir_all(&paths.root).unwrap();
        let listener = UnixListener::bind(paths.socket()).unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let hello: ClientMsg = read_frame(&mut s, MAX_FRAME).unwrap();
            assert!(matches!(hello, ClientMsg::Hello { .. }), "{hello:?}");
            let welcome = DaemonMsg::Welcome {
                protocol: PROTOCOL_VERSION,
                build: "test".into(),
                pid: 1,
            };
            write_frame(&mut s, &welcome).unwrap();
            write_frame(&mut s, &DaemonMsg::Epoch { epoch }).unwrap();
            let info = SessionInfo {
                id: 7,
                tag: "/w".into(),
                title: None,
                size: Size { cols: 80, rows: 24 },
                exit: None,
                status: AgentStatus::default(),
            };
            while let Ok(msg) = read_frame::<ClientMsg>(&mut s, MAX_FRAME) {
                let replies = match &msg {
                    ClientMsg::List { req } => vec![DaemonMsg::Sessions {
                        req: *req,
                        sessions: vec![info.clone()],
                    }],
                    ClientMsg::Attach { session: 7 } => vec![
                        DaemonMsg::Notice {
                            session: 7,
                            notice: notice_7(),
                        },
                        DaemonMsg::Report {
                            session: 7,
                            report: report_7(),
                        },
                    ],
                    ClientMsg::Park { req, session, .. } => vec![DaemonMsg::Parked {
                        req: *req,
                        session: *session,
                    }],
                    ClientMsg::Unpark { req, session } => vec![DaemonMsg::Unparked {
                        req: *req,
                        session: *session,
                    }],
                    _ => Vec::new(),
                };
                let done = matches!(msg, ClientMsg::Unpark { .. });
                seen.push(msg);
                for reply in replies {
                    write_frame(&mut s, &reply).unwrap();
                }
                if done {
                    break;
                }
            }
            seen
        })
    }

    /// The scoped link hands the protocol-7 calls to the daemon client (not the trait's
    /// "unsupported" defaults): park, unpark and prompt jump reach the daemon; a park clears
    /// the attachment; off its epoch it reports and sends nothing.
    #[test]
    fn scoped_link_forwards_park_unpark_and_prompt_jump() {
        let dir = crate::test_env::tempdir();
        let paths = Paths {
            root: dir.path().join("d"),
        };
        let daemon = fake_daemon(&paths, 9);
        let link = link_to(&paths, 9);
        let scoped = link.scoped(9);
        scoped.attach(7).unwrap();
        assert!(lock(&link.inner.attached).ids.contains(&7));
        // The daemon's report and notice for 7 reach the link on its epoch.
        assert_eq!(wait_report(&*scoped), Some(report_7()));
        // Off its epoch the link reports nothing, takes no notices (leaving them for the
        // right epoch) and sends nothing.
        let other = link.scoped(10);
        assert_eq!(other.report(7), None);
        assert!(other.take_notices().is_empty());
        assert!(!other.jump_prompt(7, 1), "refused for another epoch");
        assert_eq!(scoped.take_notices(), vec![(7, notice_7())]);
        assert!(scoped.take_notices().is_empty(), "taken once");
        // Prompt jump first: a parked session is forgotten by the client until the daemon
        // sends its `Info` again (before `Unparked`).
        assert!(scoped.jump_prompt(7, -1));
        scoped.park(7, Duration::from_secs(30)).unwrap();
        assert!(
            !lock(&link.inner.attached).ids.contains(&7),
            "a parked session is not re-attached by a rebuilt client"
        );
        scoped.unpark(7).unwrap();
        let seen = daemon.join().unwrap();
        assert!(seen.iter().any(|m| matches!(
            m,
            ClientMsg::Park {
                session: 7,
                ttl_secs: 30,
                ..
            }
        )));
        assert!(seen
            .iter()
            .any(|m| matches!(m, ClientMsg::Unpark { session: 7, .. })));
        assert!(seen.iter().any(|m| matches!(
            m,
            ClientMsg::JumpPrompt {
                session: 7,
                dir: -1
            }
        )));
        assert!(
            !seen
                .iter()
                .any(|m| matches!(m, ClientMsg::JumpPrompt { dir: 1, .. })),
            "nothing sent for another epoch"
        );
    }

    /// The unscoped link forwards the same calls to the client: report and notices, prompt
    /// jump, park (clearing the attachment) and unpark.
    #[test]
    fn daemon_link_forwards_reports_notices_park_unpark_and_prompt_jump() {
        let dir = crate::test_env::tempdir();
        let paths = Paths {
            root: dir.path().join("d"),
        };
        let daemon = fake_daemon(&paths, 9);
        let link = link_to(&paths, 9);
        link.attach(7).unwrap();
        assert!(lock(&link.inner.attached).ids.contains(&7));
        assert_eq!(wait_report(&link), Some(report_7()));
        assert_eq!(link.take_notices(), vec![(7, notice_7())]);
        assert!(link.take_notices().is_empty(), "taken once");
        assert!(link.jump_prompt(7, 1));
        link.park(7, Duration::from_secs(20)).unwrap();
        assert!(!lock(&link.inner.attached).ids.contains(&7));
        link.unpark(7).unwrap();
        let seen = daemon.join().unwrap();
        assert!(seen.iter().any(|m| matches!(
            m,
            ClientMsg::Park {
                session: 7,
                ttl_secs: 20,
                ..
            }
        )));
        assert!(seen
            .iter()
            .any(|m| matches!(m, ClientMsg::Unpark { session: 7, .. })));
        assert!(seen
            .iter()
            .any(|m| matches!(m, ClientMsg::JumpPrompt { session: 7, dir: 1 })));
    }

    /// A link over a client connected to the daemon at `paths` (no launch, no upgrade).
    fn link_to(paths: &Paths, epoch: u64) -> DaemonLink {
        let client = DaemonClient::connect(paths).unwrap();
        DaemonLink {
            inner: Arc::new(Inner {
                paths: paths.clone(),
                exe: PathBuf::from("/nonexistent"),
                client: RwLock::new(Arc::new(client)),
                wakeup: Mutex::new(None),
                attached: Mutex::new(Attachments {
                    epoch: Some(epoch),
                    ..Attachments::default()
                }),
                retrying: AtomicBool::new(false),
                last_error: Mutex::new(None),
            }),
        }
    }

    #[test]
    fn kept_old_daemon_shows_a_banner() {
        assert_eq!(upgrade_banner(None), None);
        assert_eq!(
            upgrade_banner(Some("daemon upgrade failed: x")).as_deref(),
            Some(UPGRADE_KEPT)
        );
    }
}
