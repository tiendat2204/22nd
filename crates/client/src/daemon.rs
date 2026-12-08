//! `Backend` over the `22nd-daemon` socket: sessions outlive the app.
//!
//! A reader thread applies `Screen` updates to local mirrors, `Info` to an info map and
//! `Report` / `Notice` to a [`ReportCache`], then calls the wakeup. `spawn`, `sessions`,
//! `park`, `unpark` and `kill` are request/response (matched by `req`, 5 s timeout, 8 s for
//! `kill`); everything else is fire-and-forget. When the daemon goes away the reader
//! reconnects (every 200 ms for 10 s), re-attaches what was attached and drops mirrors of
//! sessions that no longer exist.
//!
//! `connect_upgrading` also replaces a daemon of another build in place: the new daemon takes
//! over every session (`22nd-daemon --takeover`) and this client reconnects into the same
//! epoch, keeping its mirrors.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io;
use std::net::Shutdown;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use twenty2nd_proto::build_id::build_id;
use twenty2nd_proto::diff::clamp_size;
use twenty2nd_proto::frame::{
    decode_payload, read_frame, read_payload, write_frame, FrameError, MAX_FRAME,
};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{
    apply, ClientMsg, DaemonMsg, SessionDetail, SessionId, SessionInfo, SessionReport, SpawnSpec,
    TermNotice, PROTOCOL_VERSION,
};
use twenty2nd_term::{Screen, SearchOpts, Size};

pub use crate::backend::NoSuchSession;
use crate::backend::{Backend, ConnectionState, SearchPoll, SearchResult, TaggedError, Wakeup};
use crate::reports::ReportCache;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a spawn refused by a draining daemon keeps being retried: a takeover is bounded
/// by its step timeouts (a kill in progress first, then one step plus adoption).
const DRAIN_RETRY_TIMEOUT: Duration = Duration::from_secs(15);
const DRAIN_RETRY: Duration = Duration::from_millis(100);
/// A kill is answered once the process tree is gone: up to the daemon's 1 s SIGHUP grace plus
/// 2 s to confirm a SIGKILL, with margin.
const KILL_TIMEOUT: Duration = Duration::from_secs(8);
/// A session's `Detail` answer is reused this long: one request per pane per second at most.
const DETAIL_TTL: Duration = Duration::from_secs(1);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const LAUNCH_RETRY: Duration = Duration::from_millis(50);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(3);
const RECONNECT_RETRY: Duration = Duration::from_millis(200);
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A write the daemon does not accept within this long fails, so the UI thread never blocks
/// for long on a stuck daemon; the connection is then re-established.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// Launch attempts per connect or reconnect episode (a launch can lose the lock race to a
/// daemon that is just exiting, and then exits itself).
const MAX_LAUNCHES: u32 = 5;
/// Least time between two launches.
const RELAUNCH_INTERVAL: Duration = Duration::from_millis(250);
/// How long an in-place upgrade may take until a daemon of the new build answers.
const UPGRADE_TIMEOUT: Duration = Duration::from_secs(10);
const UPGRADE_POLL: Duration = Duration::from_millis(50);
/// After the takeover daemon gave up while the old daemon is still connected: how long to
/// wait for a concurrent upgrade to land before keeping the old daemon.
const UPGRADE_SETTLE: Duration = Duration::from_millis(500);

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Welcome {
    build: String,
    pid: u32,
    /// `DaemonMsg::Epoch`; 0 before the first connection.
    epoch: u64,
}

/// Connect and say `Hello`; returns the stream (no read timeout) and the daemon's `Welcome`.
fn handshake(paths: &Paths) -> anyhow::Result<(UnixStream, Welcome)> {
    let socket = paths.socket();
    let mut stream =
        UnixStream::connect(&socket).with_context(|| format!("connect to {}", socket.display()))?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    write_frame(
        &mut stream,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: env!("CARGO_PKG_VERSION").to_owned(),
        },
    )?;
    match read_frame::<DaemonMsg>(&mut stream, MAX_FRAME)? {
        DaemonMsg::Welcome { build, pid, .. } => {
            let epoch = match read_frame::<DaemonMsg>(&mut stream, MAX_FRAME)? {
                DaemonMsg::Epoch { epoch } => epoch,
                _ => bail!("daemon sent no epoch after Welcome"),
            };
            stream.set_read_timeout(None)?;
            Ok((stream, Welcome { build, pid, epoch }))
        }
        DaemonMsg::Error { message, .. } => bail!("daemon refused connection: {message}"),
        _ => bail!("daemon sent an unexpected first frame"),
    }
}

/// No daemon is listening: the socket file is missing or nobody accepts on it.
fn daemon_absent(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|c| c.downcast_ref::<io::Error>())
        .any(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            )
        })
}

/// Launches the daemon on demand. It launches again when the previous daemon exited without
/// ever answering (it found the lock still held by a daemon that was shutting down), at most
/// `MAX_LAUNCHES` times.
struct Launcher<'a> {
    paths: &'a Paths,
    exe: &'a Path,
    /// When the last daemon was launched, and a flag set once it has exited.
    last: Option<(Instant, Arc<AtomicBool>)>,
    count: u32,
}

impl<'a> Launcher<'a> {
    fn new(paths: &'a Paths, exe: &'a Path) -> Self {
        Launcher {
            paths,
            exe,
            last: None,
            count: 0,
        }
    }

    /// Launch unless a launched daemon is still starting. `Ok(true)` when it launched.
    fn ensure_started(&mut self) -> anyhow::Result<bool> {
        let wait = self.last.as_ref().is_some_and(|(at, exited)| {
            !exited.load(Ordering::SeqCst) || at.elapsed() < RELAUNCH_INTERVAL
        });
        if wait || self.count >= MAX_LAUNCHES {
            return Ok(false);
        }
        self.count += 1;
        self.last = Some((Instant::now(), launch(self.paths, self.exe, &[])?));
        Ok(true)
    }
}

/// Start `daemon_exe args…` detached (own session, no terminal), stderr appended to
/// `daemon.log`. The returned flag turns true when the daemon process exits.
fn launch(paths: &Paths, daemon_exe: &Path, args: &[&str]) -> anyhow::Result<Arc<AtomicBool>> {
    paths
        .ensure()
        .with_context(|| format!("create {}", paths.root.display()))?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(paths.daemon_log())
        .with_context(|| format!("open {}", paths.daemon_log().display()))?;
    let mut cmd = Command::new(daemon_exe);
    cmd.args(args)
        .env("TWENTY2ND_HOME", &paths.root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    // setsid also makes the daemon a process-group leader, so `process_group(0)` is not used:
    // it would run first and make setsid fail with EPERM.
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("launch {}", daemon_exe.display()))?;
    // Reap it whenever it exits so it never lingers as a zombie of the app.
    let exited = Arc::new(AtomicBool::new(false));
    std::thread::Builder::new()
        .name("22nd-daemon-reaper".into())
        .spawn({
            let exited = Arc::clone(&exited);
            move || {
                let _ = child.wait();
                exited.store(true, Ordering::SeqCst);
            }
        })
        .context("spawn reaper thread")?;
    Ok(exited)
}

/// What [`Shared::send_session`] does besides sending.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionCommand {
    Other,
    Attach,
    Kill,
    /// Like `Kill`, answered by the daemon, so a session missing from the local cache (it was
    /// forgotten when parked) is still asked about.
    Unpark,
}

/// Write `msg` on the current connection; on failure drop it so the reader reconnects.
fn write_locked(writer: &mut Option<UnixStream>, msg: &ClientMsg) -> anyhow::Result<()> {
    let Some(stream) = writer.as_mut() else {
        return Err(ConnectionError("not connected to the daemon".into()).into());
    };
    if let Err(e) = write_frame(stream, msg) {
        // Let the reader notice and reconnect.
        let _ = stream.shutdown(Shutdown::Both);
        *writer = None;
        return Err(ConnectionError(format!("daemon connection failed: {e}")).into());
    }
    Ok(())
}

/// How long `tagged_sessions` waits for the reconnect after its request was dropped, before
/// it asks once more.
const LIST_TAGGED_RECONNECT: Duration = Duration::from_secs(3);

/// What one `ListTagged` request came to.
enum Asked {
    Answered(Result<Vec<SessionId>, TaggedError>),
    /// Sent, then the connection dropped before the answer.
    Lost(anyhow::Error),
}

/// A request failed because the connection was down or dropped before the answer (not
/// because the daemon refused it).
#[derive(Debug)]
struct ConnectionError(String);

impl std::fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConnectionError {}

/// (epoch asked in, when, answer)
type CachedDetail = (u64, Instant, Option<SessionDetail>);

/// The newest search of one session: its request id and, once the daemon answered, the result.
struct SearchSlot {
    req: u32,
    result: Option<SearchResult>,
    /// When the request went out; no answer by `SEARCH_TIMEOUT` ends the wait.
    sent: Instant,
}

/// How long a search waits for the daemon's answer before it is `Lost` (the daemon may never
/// answer: a takeover rolled back, or another client's request replaced it).
const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);

/// One attached session's mirror.
#[derive(Default)]
struct Mirror {
    /// `None` until the first full update.
    screen: Option<Screen>,
    /// `ScreenUpdate::scrolled` of the last update applied.
    scrolled: u32,
}

struct Shared {
    /// Frames from the daemon this build could not decode and skipped (a variant appended
    /// after it was built), over every connection.
    skipped_frames: AtomicU64,
    paths: Paths,
    /// Set by `connect_or_launch`: a reconnect that finds no daemon launches one.
    daemon_exe: Option<PathBuf>,
    /// Write half of the current connection; `None` while disconnected.
    writer: Mutex<Option<UnixStream>>,
    state: Mutex<ConnectionState>,
    /// Attached sessions and their mirrored screens.
    mirrors: Mutex<HashMap<SessionId, Mirror>>,
    infos: Mutex<HashMap<SessionId, SessionInfo>>,
    pending: Mutex<HashMap<u32, mpsc::Sender<DaemonMsg>>>,
    next_req: AtomicU32,
    wakeup: Mutex<Option<Wakeup>>,
    welcome: Mutex<Welcome>,
    closed: AtomicBool,
    /// Set by `connect_upgrading` when it kept a daemon of another build.
    upgrade_warning: Mutex<Option<String>>,
    /// Newest search per session; an answer to an older request id is dropped.
    searches: Mutex<HashMap<SessionId, SearchSlot>>,
    /// Last `Detail` answer per session: (epoch asked in, when, answer).
    detail_cache: Mutex<HashMap<SessionId, CachedDetail>>,
    /// Latest program report per session and notices not yet taken.
    reports: Mutex<ReportCache>,
    /// Pid and epoch of a daemon that dropped the connection on `ListTagged` twice (built
    /// before it): not asked again, so every worktree delete does not cost it a reconnect.
    no_list_tagged: Mutex<Option<(u32, u64)>>,
    /// Test hook: number of `Detail` requests written.
    #[cfg(test)]
    detail_sent: AtomicU32,
    /// Test hook: runs in `send_session` after a kill request was written (under the writer
    /// lock).
    #[cfg(test)]
    after_kill_write: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Shared {
    fn wake(&self) {
        let f = lock(&self.wakeup).clone();
        if let Some(f) = f {
            f();
        }
    }

    fn set_state(&self, state: ConnectionState) {
        *lock(&self.state) = state;
        self.wake();
    }

    fn send(&self, msg: &ClientMsg) -> anyhow::Result<()> {
        let mut writer = lock(&self.writer);
        write_locked(&mut writer, msg)
    }

    /// [`send`](Self::send), refused unless the connected daemon is of `epoch` (checked under
    /// the writer lock, as in [`send_session`](Self::send_session)).
    fn send_in_epoch(&self, epoch: Option<u64>, msg: &ClientMsg) -> anyhow::Result<()> {
        let mut writer = lock(&self.writer);
        let current = lock(&self.welcome).epoch;
        if let Some(epoch) = epoch.filter(|&e| e != current) {
            bail!("the daemon changed (epoch {epoch:#x} is gone, now {current:#x})");
        }
        write_locked(&mut writer, msg)
    }

    /// Send a command for session `id`, checked under the writer lock, so the check and the
    /// send concern the same connection: `id` must be a session the connected daemon told us
    /// about (except for a kill or an unpark, which the daemon answers), and with `epoch` set, that daemon
    /// must be of this epoch (ids name other
    /// sessions in another one). [`SessionCommand::Attach`] also starts mirroring `id` (`Ok` without
    /// sending when it already is). A kill forgets nothing here: the reader forgets the session
    /// when the daemon acknowledges it (`Killed`), on the connection the kill went out on, so
    /// a reconnect into another epoch cannot lose a session with the same id.
    fn send_session(
        &self,
        id: SessionId,
        epoch: Option<u64>,
        command: SessionCommand,
        msg: &ClientMsg,
    ) -> anyhow::Result<()> {
        let attach = command == SessionCommand::Attach;
        let mut writer = lock(&self.writer);
        if writer.is_none() {
            // An unscoped attach while reconnecting is remembered: the reconnect re-attaches
            // every mirror of a session the new list still has.
            if attach && epoch.is_none() && lock(&self.infos).contains_key(&id) {
                lock(&self.mirrors).entry(id).or_default();
            }
            bail!("not connected to the daemon");
        }
        // A reconnect sets the welcome (and drops what another epoch told us) before it
        // sets the writer: under the writer lock they describe the same daemon.
        let current = lock(&self.welcome).epoch;
        if let Some(epoch) = epoch.filter(|&e| e != current) {
            bail!("session {id} belongs to daemon epoch {epoch:#x}, not the current {current:#x}");
        }
        // A kill (or unpark) carries a request id, so the daemon answers for a session it does
        // not have;
        // the local cache (possibly stale or incomplete) must not decide that one.
        let answered = matches!(command, SessionCommand::Kill | SessionCommand::Unpark);
        if !answered && !lock(&self.infos).contains_key(&id) {
            bail!("no such session: {id}");
        }
        if attach {
            let mut mirrors = lock(&self.mirrors);
            if mirrors.contains_key(&id) {
                return Ok(());
            }
            mirrors.insert(id, Mirror::default());
        }
        write_locked(&mut writer, msg)?;
        #[cfg(test)]
        if command == SessionCommand::Kill {
            if let Some(hook) = lock(&self.after_kill_write).as_ref() {
                hook();
            }
        }
        Ok(())
    }

    /// (pid, epoch) of the daemon the client is connected to (or was, while reconnecting).
    fn daemon_at(&self) -> (u32, u64) {
        let w = lock(&self.welcome);
        (w.pid, w.epoch)
    }

    /// Wait (`within` at most) until a connection is up again; `false` if it is not.
    fn wait_connected(&self, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        loop {
            if lock(&self.writer).is_some() {
                return true;
            }
            if Instant::now() >= deadline || self.closed.load(Ordering::SeqCst) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Register a reply slot for a new request id.
    fn new_request(&self) -> (u32, mpsc::Receiver<DaemonMsg>) {
        let req = self.next_req.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.pending).insert(req, tx);
        (req, rx)
    }

    fn request(&self, make: impl FnOnce(u32) -> ClientMsg) -> anyhow::Result<DaemonMsg> {
        let (req, rx) = self.new_request();
        if let Err(e) = self.send(&make(req)) {
            lock(&self.pending).remove(&req);
            return Err(e);
        }
        self.reply(req, &rx, REQUEST_TIMEOUT, None)
    }

    /// Wait (`timeout` at most) for the answer to `req`; a daemon `Error` becomes `Err`.
    /// For the answer to a kill of session `kill`, the daemon's "no such session" becomes
    /// [`NoSuchSession`].
    fn reply(
        &self,
        req: u32,
        rx: &mpsc::Receiver<DaemonMsg>,
        timeout: Duration,
        kill: Option<SessionId>,
    ) -> anyhow::Result<DaemonMsg> {
        match rx.recv_timeout(timeout) {
            Ok(DaemonMsg::Error { message, .. }) => match kill {
                Some(id) if message == twenty2nd_proto::no_such_session(id) => {
                    Err(NoSuchSession(id).into())
                }
                _ => Err(anyhow!(message)),
            },
            Ok(msg) => Ok(msg),
            Err(RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&req);
                bail!("daemon did not answer within {} s", timeout.as_secs())
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err(ConnectionError("daemon connection lost".into()).into())
            }
        }
    }

    fn replace_infos(&self, sessions: &[SessionInfo]) {
        *lock(&self.infos) = sessions.iter().map(|s| (s.id, s.clone())).collect();
    }

    /// Handle one frame from the daemon.
    fn dispatch(&self, msg: DaemonMsg) {
        match msg {
            DaemonMsg::Welcome { .. } | DaemonMsg::Epoch { .. } => {}
            DaemonMsg::Killed { req, session } => {
                // Forgotten here, on the connection the kill went out on (see `send_session`).
                lock(&self.reports).forget(session);
                lock(&self.searches).remove(&session);
                lock(&self.infos).remove(&session);
                lock(&self.mirrors).remove(&session);
                if let Some(tx) = lock(&self.pending).remove(&req) {
                    let _ = tx.send(msg);
                }
                self.wake();
            }
            DaemonMsg::Parked { req, session } => {
                // The daemon detached it from every client and hides it from the list:
                // forgotten here, on the connection the park went out on, as for a kill.
                lock(&self.reports).forget(session);
                lock(&self.searches).remove(&session);
                lock(&self.infos).remove(&session);
                lock(&self.mirrors).remove(&session);
                if let Some(tx) = lock(&self.pending).remove(&req) {
                    let _ = tx.send(msg);
                }
                self.wake();
            }
            DaemonMsg::Spawned { req, .. }
            | DaemonMsg::Sessions { req, .. }
            | DaemonMsg::Detail { req, .. }
            | DaemonMsg::Unparked { req, .. }
            | DaemonMsg::TaggedList { req, .. } => {
                if let Some(tx) = lock(&self.pending).remove(&req) {
                    let _ = tx.send(msg);
                }
            }
            DaemonMsg::Matches {
                req,
                session,
                matches,
                history,
            } => {
                if let Some(slot) = lock(&self.searches)
                    .get_mut(&session)
                    .filter(|s| s.req == req)
                {
                    slot.result = Some(SearchResult { matches, history });
                    self.wake();
                }
            }
            DaemonMsg::Error { req: Some(req), .. } => {
                // A refused search ends with no matches rather than waiting forever.
                if let Some(slot) = lock(&self.searches)
                    .values_mut()
                    .find(|s| s.req == req && s.result.is_none())
                {
                    slot.result = Some(SearchResult::default());
                    self.wake();
                }
                if let Some(tx) = lock(&self.pending).remove(&req) {
                    let _ = tx.send(msg);
                }
            }
            DaemonMsg::Error { req: None, .. } => {}
            DaemonMsg::Screen { session, update } => {
                let resync = {
                    let mut mirrors = lock(&self.mirrors);
                    match mirrors.get_mut(&session) {
                        Some(slot) => {
                            let scrolled = update.scrolled;
                            let ok = apply(&mut slot.screen, update).is_ok();
                            if ok {
                                slot.scrolled = scrolled;
                            } else {
                                *slot = Mirror::default();
                            }
                            !ok
                        }
                        None => false,
                    }
                };
                if resync {
                    // Attaching again makes the daemon send a full screen.
                    let _ = self.send(&ClientMsg::Attach { session });
                }
                self.wake();
            }
            DaemonMsg::Info { info } => {
                lock(&self.infos).insert(info.id, info);
                self.wake();
            }
            // Only for sessions this client knows: a frame that was in flight when the session
            // was killed or parked must not bring its report back.
            DaemonMsg::Report { session, report } => {
                if lock(&self.infos).contains_key(&session) {
                    lock(&self.reports).update(session, report);
                    self.wake();
                }
            }
            DaemonMsg::Resume { session, resume } => {
                if lock(&self.infos).contains_key(&session) {
                    lock(&self.reports).set_resume(session, resume);
                    self.wake();
                }
            }
            DaemonMsg::Notice { session, notice } => {
                if lock(&self.infos).contains_key(&session) {
                    lock(&self.reports).push_notice(session, notice);
                    self.wake();
                }
            }
            DaemonMsg::Ports { session, ports } => {
                if lock(&self.infos).contains_key(&session) {
                    lock(&self.reports).set_ports(session, ports);
                    self.wake();
                }
            }
            DaemonMsg::Removed { session } => {
                lock(&self.reports).forget(session);
                lock(&self.searches).remove(&session);
                lock(&self.infos).remove(&session);
                lock(&self.mirrors).remove(&session);
                self.wake();
            }
        }
    }

    /// The next message from the daemon. A frame read whole that does not decode (a variant
    /// appended to the protocol after this build) is skipped, counted and logged by its
    /// variant index and length only (never its bytes): the stream stays framed, so the
    /// connection goes on. A broken stream (I/O error, bad length, closed) is an error.
    fn next_msg(&self, reader: &mut UnixStream) -> Result<DaemonMsg, FrameError> {
        loop {
            let payload = read_payload(reader, MAX_FRAME)?;
            match decode_payload::<DaemonMsg>(&payload) {
                Ok(msg) => return Ok(msg),
                Err(_) => {
                    let n = self.skipped_frames.fetch_add(1, Ordering::Relaxed) + 1;
                    // The first and then every power of two: a stale build does not flood
                    // the log.
                    if n.is_power_of_two() {
                        eprintln!(
                            "22nd: skipped a daemon message this build cannot read (variant {}, {} bytes; {n} so far)",
                            payload.first().copied().unwrap_or_default(),
                            payload.len()
                        );
                    }
                }
            }
        }
    }

    /// After a handshake: learn the session list, drop mirrors of sessions that are gone and
    /// re-attach the rest. Frames that arrive meanwhile are dispatched normally. Returns the
    /// read half.
    fn resync(&self, stream: UnixStream, welcome: Welcome) -> anyhow::Result<UnixStream> {
        let mut reader = stream.try_clone()?;
        reader.set_read_timeout(Some(REQUEST_TIMEOUT))?;
        let previous = std::mem::replace(&mut *lock(&self.welcome), welcome).epoch;
        if previous != 0 && previous != lock(&self.welcome).epoch {
            // A different daemon lineage: its session ids name other sessions. Forget all.
            lock(&self.mirrors).clear();
            lock(&self.infos).clear();
            lock(&self.reports).clear();
        }
        *lock(&self.writer) = Some(stream);
        let req = self.next_req.fetch_add(1, Ordering::Relaxed);
        self.send(&ClientMsg::List { req })?;
        let sessions = loop {
            match self.next_msg(&mut reader)? {
                DaemonMsg::Sessions { req: r, sessions } if r == req => break sessions,
                other => self.dispatch(other),
            }
        };
        reader.set_read_timeout(None)?;
        self.replace_infos(&sessions);
        // Same epoch: keep the reports of sessions that still exist (the daemon sends fresh
        // ones on attach); drop the rest.
        lock(&self.reports).retain(|id| sessions.iter().any(|s| s.id == id));
        let attached: Vec<SessionId> = {
            let mut mirrors = lock(&self.mirrors);
            mirrors.retain(|id, _| sessions.iter().any(|s| s.id == *id));
            mirrors.keys().copied().collect()
        };
        for session in attached {
            self.send(&ClientMsg::Attach { session })?;
        }
        Ok(reader)
    }

    /// Called by the reader when the connection dropped: retry for 10 s. `None` when the
    /// client was dropped or gave up (state `Lost`).
    fn reconnect(&self) -> Option<UnixStream> {
        if let Some(stream) = lock(&self.writer).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // Fail in-flight requests at once.
        lock(&self.pending).clear();
        lock(&self.searches).clear();
        if self.closed.load(Ordering::SeqCst) {
            return None;
        }
        self.set_state(ConnectionState::Reconnecting);
        let mut launcher = self
            .daemon_exe
            .as_deref()
            .map(|exe| Launcher::new(&self.paths, exe));
        let mut deadline = Instant::now() + RECONNECT_TIMEOUT;
        loop {
            std::thread::sleep(RECONNECT_RETRY);
            if self.closed.load(Ordering::SeqCst) {
                return None;
            }
            let attempt =
                handshake(&self.paths).and_then(|(stream, welcome)| self.resync(stream, welcome));
            match attempt {
                Ok(reader) => {
                    self.set_state(ConnectionState::Connected);
                    return Some(reader);
                }
                Err(e) => {
                    {
                        let mut writer = lock(&self.writer);
                        if let Some(stream) = writer.take() {
                            let _ = stream.shutdown(Shutdown::Both);
                        }
                        // A request written on this attempt's connection (`resync` publishes
                        // it before it lists) is lost with it: fail it now, not at its
                        // timeout. Under the writer lock, so no request of a later
                        // connection is failed.
                        lock(&self.pending).clear();
                    }
                    // E.g. the daemon exited for idleness just as we were connecting.
                    if let Some(l) = launcher.as_mut().filter(|_| daemon_absent(&e)) {
                        if matches!(l.ensure_started(), Ok(true)) {
                            deadline = deadline.max(Instant::now() + LAUNCH_TIMEOUT);
                        }
                    }
                    if Instant::now() >= deadline {
                        self.set_state(ConnectionState::Lost(format!(
                            "could not reconnect to the daemon for 10 s: {e:#}"
                        )));
                        return None;
                    }
                }
            }
        }
    }
}

fn read_loop(shared: Arc<Shared>, mut reader: UnixStream) {
    loop {
        match shared.next_msg(&mut reader) {
            Ok(msg) => shared.dispatch(msg),
            Err(_) => {
                if shared.closed.load(Ordering::SeqCst) {
                    return;
                }
                match shared.reconnect() {
                    Some(r) => reader = r,
                    None => return,
                }
            }
        }
    }
}

/// Session backend served by `22nd-daemon`.
pub struct DaemonClient {
    shared: Arc<Shared>,
}

impl DaemonClient {
    /// Connect to a running daemon.
    pub fn connect(paths: &Paths) -> anyhow::Result<DaemonClient> {
        DaemonClient::connect_with(paths, None)
    }

    fn connect_with(paths: &Paths, daemon_exe: Option<&Path>) -> anyhow::Result<DaemonClient> {
        let (stream, welcome) = handshake(paths)?;
        let shared = Arc::new(Shared {
            paths: paths.clone(),
            daemon_exe: daemon_exe.map(Path::to_path_buf),
            writer: Mutex::new(None),
            state: Mutex::new(ConnectionState::Connected),
            mirrors: Mutex::new(HashMap::new()),
            infos: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            next_req: AtomicU32::new(1),
            wakeup: Mutex::new(None),
            welcome: Mutex::new(Welcome {
                build: String::new(),
                pid: 0,
                epoch: 0,
            }),
            closed: AtomicBool::new(false),
            upgrade_warning: Mutex::new(None),
            searches: Mutex::new(HashMap::new()),
            detail_cache: Mutex::new(HashMap::new()),
            reports: Mutex::new(ReportCache::default()),
            no_list_tagged: Mutex::new(None),
            skipped_frames: AtomicU64::new(0),
            #[cfg(test)]
            detail_sent: AtomicU32::new(0),
            #[cfg(test)]
            after_kill_write: Mutex::new(None),
        });
        let reader = shared.resync(stream, welcome)?;
        std::thread::Builder::new()
            .name("22nd-daemon-reader".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || read_loop(shared, reader)
            })
            .context("spawn daemon reader thread")?;
        Ok(DaemonClient { shared })
    }

    /// Connect, launching `daemon_exe` when no daemon answers. The client remembers
    /// `daemon_exe` and also launches it when a reconnect finds no daemon.
    pub fn connect_or_launch(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<DaemonClient> {
        let first = match DaemonClient::connect_with(paths, Some(daemon_exe)) {
            Ok(client) => return Ok(client),
            Err(e) => e,
        };
        if !daemon_absent(&first) {
            // A daemon answered but refused us (e.g. protocol mismatch): launching won't help.
            return Err(first);
        }
        let mut launcher = Launcher::new(paths, daemon_exe);
        launcher.ensure_started()?;
        let mut deadline = Instant::now() + LAUNCH_TIMEOUT;
        loop {
            std::thread::sleep(LAUNCH_RETRY);
            match DaemonClient::connect_with(paths, Some(daemon_exe)) {
                Ok(client) => return Ok(client),
                Err(e) => {
                    // The launched daemon may have exited at once: the lock was still held by
                    // a daemon that was exiting for idleness. Launch again.
                    if daemon_absent(&e) && launcher.ensure_started()? {
                        deadline = Instant::now() + LAUNCH_TIMEOUT;
                    }
                    if Instant::now() >= deadline {
                        return Err(e.context(format!(
                            "daemon did not start within 3 s (see {})",
                            paths.daemon_log().display()
                        )));
                    }
                }
            }
        }
    }

    /// Like [`connect_or_launch`](Self::connect_or_launch), and if the daemon that answers is
    /// another build than `daemon_exe` (or refuses us, e.g. an older protocol), upgrade it in
    /// place: launch `daemon_exe --takeover`, which takes over every session without
    /// signalling it, and wait (up to 10 s) until a daemon of the new build answers. Other
    /// clients of the old daemon reconnect on their own and keep their mirrors.
    ///
    /// When the upgrade does not happen (the takeover daemon cannot be launched, another
    /// upgrade holds the daemon busy, or it cannot be taken over) but the old daemon is still
    /// connected, that client is returned, with [`upgrade_warning`](Self::upgrade_warning)
    /// set, rather than an error: at once when the launch fails, 500 ms after the takeover
    /// daemon exited (time for a concurrent upgrade to land), or after the 10 s.
    pub fn connect_upgrading(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<DaemonClient> {
        let want = build_id(daemon_exe)
            .with_context(|| format!("build id of {}", daemon_exe.display()))?;
        let current = match DaemonClient::connect_or_launch(paths, daemon_exe) {
            Ok(client) if client.daemon_build() == want => return Ok(client),
            Ok(client) => Some(client),
            // `connect_or_launch` already launched and gave up.
            Err(e) if daemon_absent(&e) => return Err(e),
            // A daemon answered but refused us: it still accepts a takeover.
            Err(_) => None,
        };
        let exited = match launch(paths, daemon_exe, &["--takeover"]) {
            Ok(exited) => exited,
            // Could not even start the takeover daemon (log not openable, exe not runnable):
            // the running daemon is untouched, keep using it.
            Err(e) => {
                return match current {
                    Some(client) if client.connection() == ConnectionState::Connected => {
                        Ok(client.keep_old_daemon(paths, &format!("{e:#}")))
                    }
                    _ => Err(e.context("daemon upgrade failed")),
                };
            }
        };
        let deadline = Instant::now() + UPGRADE_TIMEOUT;
        let mut gave_up_at: Option<Instant> = None;
        let failed = |why: &str| {
            anyhow!(
                "daemon upgrade failed: {why} (see {})",
                paths.daemon_log().display()
            )
        };
        loop {
            match &current {
                // Its reader reconnects when the old daemon exits.
                Some(client) => {
                    if client.daemon_build() == want
                        && client.connection() == ConnectionState::Connected
                    {
                        return current.ok_or_else(|| failed("no client"));
                    }
                    if let ConnectionState::Lost(why) = client.connection() {
                        return Err(failed(&why));
                    }
                }
                None => {
                    if let Ok(client) = DaemonClient::connect_with(paths, Some(daemon_exe)) {
                        if client.daemon_build() == want {
                            return Ok(client);
                        }
                    }
                }
            }
            if let Some(client) = &current {
                // A usable daemon is connected. Our takeover may have been refused because
                // another one is in progress (this client then moves to the new build when it
                // completes), or the daemon cannot be taken over at all: keep looking until
                // the deadline, then keep the old daemon rather than fail. Once our takeover
                // daemon has exited, a short settle is enough.
                if exited.load(Ordering::SeqCst) {
                    gave_up_at.get_or_insert_with(Instant::now);
                }
                let settled = gave_up_at.is_some_and(|t| t.elapsed() >= UPGRADE_SETTLE);
                let connected = client.connection() == ConnectionState::Connected;
                // A client still reconnecting (a concurrent upgrade may just have landed) is
                // given until the deadline.
                if (settled && connected) || Instant::now() >= deadline {
                    if !connected {
                        return Err(failed("no daemon of the new build answered within 10 s"));
                    }
                    let why = if exited.load(Ordering::SeqCst) {
                        "the new daemon exited"
                    } else {
                        "no daemon of the new build answered within 10 s"
                    };
                    return current
                        .map(|c| c.keep_old_daemon(paths, why))
                        .ok_or_else(|| failed("no client"));
                }
                std::thread::sleep(UPGRADE_POLL);
                continue;
            }
            if exited.load(Ordering::SeqCst) {
                // The takeover daemon gave up (or found nothing to take over and exited).
                // One last look in case it handed over and a later one answers.
                std::thread::sleep(UPGRADE_POLL);
                if let Ok(client) = DaemonClient::connect_with(paths, Some(daemon_exe)) {
                    if client.daemon_build() == want {
                        return Ok(client);
                    }
                }
                return Err(failed("the new daemon exited"));
            }
            if Instant::now() >= deadline {
                return Err(failed("no daemon of the new build answered within 10 s"));
            }
            std::thread::sleep(UPGRADE_POLL);
        }
    }

    /// The upgrade did not happen: keep this client of the running daemon, with
    /// [`upgrade_warning`](Self::upgrade_warning) saying `why`.
    fn keep_old_daemon(self, paths: &Paths, why: &str) -> DaemonClient {
        let warning = format!(
            "daemon upgrade failed: {why} (see {}); still using the running daemon (build {})",
            paths.daemon_log().display(),
            self.daemon_build()
        );
        eprintln!("22nd: {warning}");
        *lock(&self.shared.upgrade_warning) = Some(warning);
        self
    }

    /// Why [`connect_upgrading`](Self::connect_upgrading) kept a daemon of another build
    /// instead of upgrading it; `None` when it did not.
    pub fn upgrade_warning(&self) -> Option<String> {
        lock(&self.shared.upgrade_warning).clone()
    }

    /// Build id of the daemon we are connected to (changes after a reconnect).
    pub fn daemon_build(&self) -> String {
        lock(&self.shared.welcome).build.clone()
    }

    /// Process id of the daemon we are connected to.
    pub fn daemon_pid(&self) -> u32 {
        lock(&self.shared.welcome).pid
    }

    /// The daemon lineage this client is connected to (`DaemonMsg::Epoch`); `None` before the
    /// first connection. Session ids are only meaningful within one epoch: it changes when a
    /// different daemon (not an upgrade takeover) answers after a reconnect.
    pub fn epoch(&self) -> Option<u64> {
        Some(lock(&self.shared.welcome).epoch).filter(|&e| e != 0)
    }

    /// Session commands for ids learned under `epoch`: refused once the client is connected
    /// to a daemon of another epoch, where the same id names another session. Callers that
    /// keep ids across reconnects use this, with the [`epoch`](Self::epoch) the ids came from.
    pub fn scoped(&self, epoch: u64) -> EpochScoped<'_> {
        EpochScoped {
            shared: &self.shared,
            epoch: Some(epoch),
        }
    }

    /// One spawn request.
    fn spawn_once(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        // The size the session will really run at (the daemon clamps the same way).
        let size = clamp_size(size);
        let tag = spec.tag.clone();
        match self
            .shared
            .request(|req| ClientMsg::Spawn { req, spec, size })?
        {
            DaemonMsg::Spawned { session, .. } => {
                // The daemon's `Info` may still be in flight; know the session right away.
                lock(&self.shared.infos)
                    .entry(session)
                    .or_insert_with(|| SessionInfo {
                        id: session,
                        tag,
                        title: None,
                        size,
                        exit: None,
                        status: Default::default(),
                    });
                Ok(session)
            }
            _ => bail!("daemon sent an unexpected reply to Spawn"),
        }
    }

    fn unscoped(&self) -> EpochScoped<'_> {
        EpochScoped {
            shared: &self.shared,
            epoch: None,
        }
    }
}

/// Session commands bound to one daemon epoch; see [`DaemonClient::scoped`]. Every command but
/// `kill` also requires a session the connected daemon told us about: those messages carry no
/// request id, so the daemon could not answer an unknown one. `kill` is always asked of the
/// daemon, and only the daemon's answer reports a session absent ([`NoSuchSession`]).
pub struct EpochScoped<'a> {
    shared: &'a Shared,
    epoch: Option<u64>,
}

impl EpochScoped<'_> {
    /// Start mirroring the session's screen; idempotent.
    pub fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Attach,
            &ClientMsg::Attach { session: id },
        )
    }

    pub fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        let msg = ClientMsg::Input {
            session: id,
            bytes: bytes.to_vec(),
        };
        self.shared
            .send_session(id, self.epoch, SessionCommand::Other, &msg)
    }

    pub fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        let size = clamp_size(size);
        self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Other,
            &ClientMsg::Resize { session: id, size },
        )?;
        if let Some(info) = lock(&self.shared.infos).get_mut(&id) {
            info.size = size;
        }
        Ok(())
    }

    pub fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Other,
            &ClientMsg::Scroll { session: id, lines },
        )
    }

    /// Ask the daemon to search the session; the answer is read with
    /// [`search_poll`](Self::search_poll). Replaces this session's earlier search. `None` when
    /// the request could not be sent (not connected, unknown session, other epoch).
    pub fn search_start(&self, id: SessionId, query: &str, opts: SearchOpts) -> Option<u64> {
        let req = self.shared.next_req.fetch_add(1, Ordering::Relaxed);
        lock(&self.shared.searches).insert(
            id,
            SearchSlot {
                req,
                result: None,
                sent: Instant::now(),
            },
        );
        let sent = self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Other,
            &ClientMsg::Search {
                req,
                session: id,
                query: query.to_owned(),
                case_sensitive: opts.case_sensitive,
            },
        );
        if sent.is_err() {
            lock(&self.shared.searches).remove(&id);
            return None;
        }
        Some(u64::from(req))
    }

    pub fn search_poll(&self, id: SessionId, ticket: u64) -> SearchPoll {
        let mut searches = lock(&self.shared.searches);
        match searches.get(&id) {
            Some(s) if u64::from(s.req) == ticket => match &s.result {
                Some(_) => {
                    let slot = searches.remove(&id).and_then(|s| s.result);
                    slot.map_or(SearchPoll::Lost, SearchPoll::Ready)
                }
                None if s.sent.elapsed() < SEARCH_TIMEOUT => SearchPoll::Pending,
                None => {
                    searches.remove(&id);
                    SearchPoll::Lost
                }
            },
            _ => SearchPoll::Lost,
        }
    }

    pub fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> bool {
        self.shared
            .send_session(
                id,
                self.epoch,
                SessionCommand::Other,
                &ClientMsg::ScrollTo {
                    session: id,
                    line,
                    history,
                },
            )
            .is_ok()
    }

    /// Rows ever scrolled into the session's history (mod 2^32) as of the mirrored screen;
    /// `None` until its first update.
    pub fn scrolled_rows(&self, id: SessionId) -> Option<u32> {
        let mirrors = lock(&self.shared.mirrors);
        let m = mirrors.get(&id)?;
        m.screen.as_ref().map(|_| m.scrolled)
    }

    /// The session's foreground program (basename), pid and start time. Blocks for the
    /// daemon's answer (up to 5 s), so call it off the UI thread. Cached for one second per
    /// session. `None` for an unknown or exited session, another epoch, or no answer.
    pub fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        let current = lock(&self.shared.welcome).epoch;
        let epoch = self.epoch.unwrap_or(current);
        if let Some((e, at, d)) = lock(&self.shared.detail_cache).get(&id) {
            if *e == epoch && at.elapsed() < DETAIL_TTL {
                return d.clone();
            }
        }
        let (req, rx) = self.shared.new_request();
        let sent = self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Other,
            &ClientMsg::Detail { req, session: id },
        );
        if sent.is_err() {
            lock(&self.shared.pending).remove(&req);
            return None;
        }
        #[cfg(test)]
        self.shared.detail_sent.fetch_add(1, Ordering::SeqCst);
        let detail = match self.shared.reply(req, &rx, REQUEST_TIMEOUT, None) {
            Ok(DaemonMsg::Detail { detail, .. }) => detail,
            _ => None,
        };
        // An answer is only filed under the epoch it was asked in.
        if lock(&self.shared.welcome).epoch == epoch {
            lock(&self.shared.detail_cache).insert(id, (epoch, Instant::now(), detail.clone()));
        }
        detail
    }

    /// Park the session for `ttl` (Undo Close): the daemon keeps it running, hidden and
    /// detached, and kills it at the deadline. `Ok` once the daemon answered `Parked` (the
    /// session is then forgotten here, as it is gone from the daemon's list); `Err` when it
    /// refused, did not answer within 5 s or the connection dropped. Blocks: never call it on
    /// the UI thread.
    pub fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        let ttl_secs = u32::try_from(ttl.as_secs()).unwrap_or(u32::MAX);
        let (req, rx) = self.shared.new_request();
        let sent = self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Other,
            &ClientMsg::Park {
                req,
                session: id,
                ttl_secs,
            },
        );
        if let Err(e) = sent {
            lock(&self.shared.pending).remove(&req);
            return Err(e);
        }
        match self.shared.reply(req, &rx, REQUEST_TIMEOUT, Some(id)) {
            Ok(DaemonMsg::Parked { session, .. }) if session == id => Ok(()),
            Ok(_) => bail!("daemon sent an unexpected reply to Park"),
            Err(e) if e.is::<NoSuchSession>() => Err(e),
            Err(e) => Err(e.context(format!("park session {id}"))),
        }
    }

    /// Bring a parked session back; the daemon then sends its `Info` again. Asked of the
    /// daemon even though the session is no longer known here. `Err` ([`NoSuchSession`] once
    /// it expired) when refused, unanswered within 5 s or the connection dropped. Blocks:
    /// never call it on the UI thread.
    pub fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        let (req, rx) = self.shared.new_request();
        let sent = self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Unpark,
            &ClientMsg::Unpark { req, session: id },
        );
        if let Err(e) = sent {
            lock(&self.shared.pending).remove(&req);
            return Err(e);
        }
        match self.shared.reply(req, &rx, REQUEST_TIMEOUT, Some(id)) {
            Ok(DaemonMsg::Unparked { session, .. }) if session == id => Ok(()),
            Ok(_) => bail!("daemon sent an unexpected reply to Unpark"),
            Err(e) if e.is::<NoSuchSession>() => Err(e),
            Err(e) => Err(e.context(format!("unpark session {id}"))),
        }
    }

    /// Ask the daemon to scroll to the previous (`dir < 0`) or next prompt. `true` when sent;
    /// the new screen follows as usual.
    pub fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.shared
            .send_session(
                id,
                self.epoch,
                SessionCommand::Other,
                &ClientMsg::JumpPrompt { session: id, dir },
            )
            .is_ok()
    }

    /// Every session tagged `tag`, in one answer read under the daemon's registry lock: live,
    /// parked for Undo Close by any client (also an app run that has quit since: `List`
    /// leaves those out) and being killed. Blocks: never call it on the UI thread.
    ///
    /// [`TaggedError::Unsupported`] only for a daemon confirmed not to know `ListTagged`:
    /// one that answers `UNKNOWN_REQUEST`, or one built before it (and before it skipped
    /// unknown requests), which closes the connection on it. A drop can also just happen, so
    /// it is told apart by asking once more once reconnected (at most
    /// [`LIST_TAGGED_RECONNECT`]) in the same epoch: only when the same daemon (pid and epoch)
    /// drops that second request too is it unsupported, and not asked again. Anything else
    /// (another `Error`, no answer within 5 s, a drop not confirmed that way, another epoch)
    /// is [`TaggedError::Other`].
    pub fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        let at = self.shared.daemon_at();
        if *lock(&self.shared.no_list_tagged) == Some(at) {
            return Err(TaggedError::Unsupported);
        }
        let first = match self.ask_tagged(tag) {
            Asked::Lost(e) => e,
            Asked::Answered(r) => return r,
        };
        // Dropped on this request, or a drop that happened to come now? Ask again once back.
        if !self.shared.wait_connected(LIST_TAGGED_RECONNECT) {
            return Err(TaggedError::Other(first.context("list sessions by tag")));
        }
        let again = self.shared.daemon_at();
        match self.ask_tagged(tag) {
            Asked::Answered(r) => r,
            Asked::Lost(_) if again == at && self.shared.daemon_at() == at => {
                *lock(&self.shared.no_list_tagged) = Some(at);
                Err(TaggedError::Unsupported)
            }
            Asked::Lost(e) => Err(TaggedError::Other(
                e.context("list sessions by tag (asked twice)"),
            )),
        }
    }

    /// One `ListTagged` request: `Lost` when it went out and the connection dropped before an
    /// answer.
    fn ask_tagged(&self, tag: &str) -> Asked {
        let (req, rx) = self.shared.new_request();
        let msg = ClientMsg::ListTagged {
            req,
            tag: tag.to_owned(),
        };
        if let Err(e) = self.shared.send_in_epoch(self.epoch, &msg) {
            lock(&self.shared.pending).remove(&req);
            return Asked::Answered(Err(TaggedError::Other(e)));
        }
        match self.shared.reply(req, &rx, REQUEST_TIMEOUT, None) {
            Ok(DaemonMsg::TaggedList { ids, .. }) => Asked::Answered(Ok(ids)),
            Ok(_) => Asked::Answered(Err(TaggedError::Other(anyhow!(
                "daemon sent an unexpected reply to ListTagged"
            )))),
            Err(e) if e.is::<ConnectionError>() => Asked::Lost(e),
            Err(e) if e.to_string() == twenty2nd_proto::UNKNOWN_REQUEST => {
                Asked::Answered(Err(TaggedError::Unsupported))
            }
            Err(e) => Asked::Answered(Err(TaggedError::Other(e.context("list sessions by tag")))),
        }
    }

    /// Kill the session's process tree and forget the session. `Ok` only once the daemon
    /// acknowledged the kill, which it does when the whole process tree is gone; `Err` when it
    /// refused it (e.g. the session is being handed over to a new daemon), could not confirm
    /// the processes gone, did not answer within 8 s, or the connection dropped meanwhile (the
    /// session may then still be running).
    pub fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        let (req, rx) = self.shared.new_request();
        let sent = self.shared.send_session(
            id,
            self.epoch,
            SessionCommand::Kill,
            &ClientMsg::KillReq { req, session: id },
        );
        if let Err(e) = sent {
            lock(&self.shared.pending).remove(&req);
            return Err(e);
        }
        match self.shared.reply(req, &rx, KILL_TIMEOUT, Some(id)) {
            Ok(DaemonMsg::Killed { session, .. }) if session == id => Ok(()),
            Ok(_) => bail!("daemon sent an unexpected reply to Kill"),
            // Confirmed absent by the daemon: passed on as is (typed, no context).
            Err(e) if e.is::<NoSuchSession>() => Err(e),
            Err(e) => Err(e.context(format!("kill session {id}"))),
        }
    }
}

impl Drop for DaemonClient {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        if let Some(stream) = lock(&self.shared.writer).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Backend for DaemonClient {
    /// Retried while a takeover drains the daemon (it refuses spawns for that moment): until
    /// the takeover is over, at most [`DRAIN_RETRY_TIMEOUT`]. Retried only while that is
    /// certain: the daemon said it is draining, or the connection to that same daemon dropped
    /// (it exits once the new daemon took over, and refused this spawn until then). A
    /// reconnect into another epoch (another daemon, not an upgrade) ends the retry.
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        let deadline = Instant::now() + DRAIN_RETRY_TIMEOUT;
        // (pid, epoch) of the daemon that said it was draining.
        let mut draining: Option<(u32, Option<u64>)> = None;
        loop {
            let at = (self.daemon_pid(), self.epoch());
            let err = match self.spawn_once(spec.clone(), size) {
                Ok(id) => return Ok(id),
                Err(e) => e,
            };
            let retry = if err.to_string() == twenty2nd_proto::DAEMON_DRAINING {
                draining = Some(at);
                true
            } else {
                err.is::<ConnectionError>() && draining.is_some_and(|(pid, _)| pid == at.0)
            };
            if !retry || Instant::now() >= deadline {
                return Err(err);
            }
            std::thread::sleep(DRAIN_RETRY);
            while self.connection() == ConnectionState::Reconnecting && Instant::now() < deadline {
                std::thread::sleep(DRAIN_RETRY);
            }
            let same_lineage = draining.is_some_and(|(_, epoch)| epoch == self.epoch());
            if self.connection() != ConnectionState::Connected || !same_lineage {
                return Err(err);
            }
        }
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        match self.shared.request(|req| ClientMsg::List { req })? {
            DaemonMsg::Sessions { sessions, .. } => {
                self.shared.replace_infos(&sessions);
                Ok(sessions)
            }
            _ => bail!("daemon sent an unexpected reply to List"),
        }
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.unscoped().attach(id)
    }

    fn detach(&self, id: SessionId) {
        if lock(&self.shared.mirrors).remove(&id).is_some() {
            let _ = self.shared.send(&ClientMsg::Detach { session: id });
        }
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.unscoped().write(id, bytes)
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.unscoped().resize(id, size)
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.unscoped().scroll(id, lines)
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        self.unscoped().kill(id)
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        lock(&self.shared.mirrors)
            .get(&id)
            .and_then(|m| m.screen.clone())
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        lock(&self.shared.infos).get(&id).cloned()
    }

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        self.unscoped().detail(id)
    }

    fn search_start(&self, id: SessionId, query: &str, opts: SearchOpts) -> Option<u64> {
        self.unscoped().search_start(id, query, opts)
    }

    fn search_poll(&self, id: SessionId, ticket: u64) -> SearchPoll {
        self.unscoped().search_poll(id, ticket)
    }

    fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> bool {
        self.unscoped().scroll_to(id, line, history)
    }

    fn scrolled_rows(&self, id: SessionId) -> Option<u32> {
        self.unscoped().scrolled_rows(id)
    }

    fn report(&self, id: SessionId) -> Option<SessionReport> {
        lock(&self.shared.reports).get(id)
    }

    fn ports(&self, id: SessionId) -> Vec<u16> {
        lock(&self.shared.reports).ports(id)
    }

    fn resume(&self, id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        lock(&self.shared.reports).resume(id)
    }

    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        lock(&self.shared.reports).drain()
    }

    fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        self.unscoped().park(id, ttl)
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        self.unscoped().unpark(id)
    }

    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        self.unscoped().tagged_sessions(tag)
    }

    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.unscoped().jump_prompt(id, dir)
    }

    fn connection(&self) -> ConnectionState {
        lock(&self.shared.state).clone()
    }

    fn set_wakeup(&self, f: Wakeup) {
        *lock(&self.shared.wakeup) = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_term::Match;

    fn info(id: SessionId, tag: &str) -> SessionInfo {
        SessionInfo {
            id,
            tag: tag.into(),
            title: None,
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: Default::default(),
        }
    }

    /// A connected client state with `writer` as its connection, in `epoch`.
    fn shared(writer: UnixStream, epoch: u64) -> Arc<Shared> {
        Arc::new(Shared {
            paths: Paths {
                root: PathBuf::from("/nonexistent"),
            },
            daemon_exe: None,
            writer: Mutex::new(Some(writer)),
            state: Mutex::new(ConnectionState::Connected),
            mirrors: Mutex::new(HashMap::new()),
            infos: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            next_req: AtomicU32::new(1),
            wakeup: Mutex::new(None),
            welcome: Mutex::new(Welcome {
                build: String::new(),
                pid: 1,
                epoch,
            }),
            closed: AtomicBool::new(false),
            upgrade_warning: Mutex::new(None),
            searches: Mutex::new(HashMap::new()),
            detail_cache: Mutex::new(HashMap::new()),
            reports: Mutex::new(ReportCache::default()),
            no_list_tagged: Mutex::new(None),
            skipped_frames: AtomicU64::new(0),
            detail_sent: AtomicU32::new(0),
            after_kill_write: Mutex::new(None),
        })
    }

    /// Fix C4: a reconnect into another epoch that lands while a kill is in flight must not
    /// lose the new daemon's session that happens to have the same id.
    #[test]
    fn kill_racing_a_reconnect_keeps_the_new_epochs_session() {
        let (old_conn, _old_daemon) = UnixStream::pair().unwrap();
        let (new_conn, _new_daemon) = UnixStream::pair().unwrap();
        let shared = shared(old_conn, 1);
        lock(&shared.infos).insert(7, info(7, "old"));
        lock(&shared.mirrors).insert(7, Mirror::default());

        // The reconnect, as `reconnect` + `resync` publish it: take the connection, switch
        // the epoch and the session list, then publish the new connection.
        let new_conn = Mutex::new(Some(new_conn));
        let reconnected = Arc::new(AtomicBool::new(false));
        let handle: Arc<Mutex<Option<std::thread::JoinHandle<()>>>> = Arc::default();
        *lock(&shared.after_kill_write) = Some(Box::new({
            let shared = Arc::downgrade(&shared);
            let reconnected = Arc::clone(&reconnected);
            let handle = Arc::clone(&handle);
            move || {
                let shared = shared.upgrade().unwrap();
                let conn = lock(&new_conn).take().unwrap();
                let done = Arc::clone(&reconnected);
                *lock(&handle) = Some(std::thread::spawn(move || {
                    let mut writer = lock(&shared.writer);
                    writer.take();
                    // In-flight requests fail at once.
                    lock(&shared.pending).clear();
                    lock(&shared.welcome).epoch = 2;
                    lock(&shared.mirrors).clear();
                    *lock(&shared.infos) = [(7, info(7, "new"))].into_iter().collect();
                    *writer = Some(conn);
                    done.store(true, Ordering::SeqCst);
                }));
                // Give it every chance to land in the middle of the kill.
                let start = Instant::now();
                while !reconnected.load(Ordering::SeqCst)
                    && start.elapsed() < Duration::from_millis(300)
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }));

        // The old daemon never acknowledged the kill: it is not known to have happened.
        let killed = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        }
        .kill(7);
        assert!(killed.is_err(), "an unacknowledged kill reported success");
        let t = lock(&handle).take().unwrap();
        t.join().unwrap();
        assert_eq!(
            lock(&shared.infos).get(&7).map(|i| i.tag.clone()),
            Some("new".to_owned()),
            "the old epoch's kill removed the new epoch's session"
        );
    }

    /// As `reconnect` + `resync`: the connection drops (requests in flight fail at once), then
    /// a daemon with `pid` answers on a new one, in the same epoch. Returns its end.
    fn drop_and_reconnect(shared: &Shared, pid: u32) -> UnixStream {
        let (conn, daemon) = UnixStream::pair().unwrap();
        let mut writer = lock(&shared.writer);
        writer.take();
        lock(&shared.pending).clear();
        lock(&shared.welcome).pid = pid;
        *writer = Some(conn);
        daemon
    }

    /// The `ListTagged` request read on `daemon`'s end; panics on anything else.
    fn read_list_tagged(daemon: &mut UnixStream) -> u32 {
        match read_frame::<ClientMsg>(daemon, MAX_FRAME).expect("ListTagged") {
            ClientMsg::ListTagged { req, tag } => {
                assert_eq!(tag, "/r/x");
                req
            }
            other => panic!("expected ListTagged, got {other:?}"),
        }
    }

    fn nothing_written(daemon: &mut UnixStream) -> bool {
        daemon.set_nonblocking(true).unwrap();
        let mut byte = [0u8; 1];
        let none = matches!(
            io::Read::read(daemon, &mut byte),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock
        );
        daemon.set_nonblocking(false).unwrap();
        none
    }

    /// `ListTagged`: the daemon's answer is the list. `UNKNOWN_REQUEST` (a daemon that does
    /// not know it) is `Unsupported` at once, without a timeout wait, and the next call asks
    /// again; any other `Error` is `Other` (the answer is unknown, not a fallback). Another
    /// epoch is `Other` and is never asked.
    #[test]
    fn list_tagged_answers_or_falls_back_without_waiting() {
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        std::thread::scope(|s| {
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            let req = read_list_tagged(&mut daemon);
            shared.dispatch(DaemonMsg::TaggedList {
                req,
                ids: vec![3, 4],
            });
            assert_eq!(asked.join().unwrap().unwrap(), vec![3, 4]);

            for _ in 0..2 {
                let start = Instant::now();
                let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
                let req = read_list_tagged(&mut daemon);
                shared.dispatch(DaemonMsg::Error {
                    req: Some(req),
                    message: twenty2nd_proto::UNKNOWN_REQUEST.into(),
                });
                let err = asked.join().unwrap().unwrap_err();
                assert!(matches!(err, TaggedError::Unsupported), "{err}");
                assert!(start.elapsed() < Duration::from_secs(2), "no timeout wait");
            }
            // Any other refusal leaves the answer unknown: not a fallback.
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            let req = read_list_tagged(&mut daemon);
            shared.dispatch(DaemonMsg::Error {
                req: Some(req),
                message: "busy".into(),
            });
            let err = asked.join().unwrap().unwrap_err();
            assert!(matches!(err, TaggedError::Other(_)), "{err}");
        });
        let other = EpochScoped {
            shared: &shared,
            epoch: Some(9),
        };
        assert!(matches!(
            other.tagged_sessions("/r/x"),
            Err(TaggedError::Other(_))
        ));
        assert!(
            nothing_written(&mut daemon),
            "asked a daemon of another epoch"
        );
    }

    /// A dropped `ListTagged` is asked once more after the reconnect. A brief drop of a current
    /// daemon then gets its answer and changes nothing; only when the same daemon (pid and
    /// epoch) drops the retry too (it is older than `ListTagged`) is it `Unsupported`, and not
    /// asked again. A drop across a takeover (another pid) is `Other` and never switches the
    /// lookup off.
    #[test]
    fn list_tagged_is_switched_off_only_for_a_daemon_that_drops_it_twice() {
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        std::thread::scope(|s| {
            // A brief drop: answered after the reconnect.
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            read_list_tagged(&mut daemon);
            daemon = drop_and_reconnect(&shared, 1);
            let req = read_list_tagged(&mut daemon);
            shared.dispatch(DaemonMsg::TaggedList { req, ids: vec![5] });
            assert_eq!(asked.join().unwrap().unwrap(), vec![5]);
            assert_eq!(*lock(&shared.no_list_tagged), None);

            // A drop across a takeover, then the new daemon drops the retry too: not
            // the same daemon twice, so it stays on.
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            read_list_tagged(&mut daemon);
            daemon = drop_and_reconnect(&shared, 2);
            read_list_tagged(&mut daemon);
            daemon = drop_and_reconnect(&shared, 2);
            assert!(matches!(asked.join().unwrap(), Err(TaggedError::Other(_))));
            assert_eq!(*lock(&shared.no_list_tagged), None);

            // The same daemon drops it twice: an older daemon.
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            read_list_tagged(&mut daemon);
            daemon = drop_and_reconnect(&shared, 2);
            read_list_tagged(&mut daemon);
            daemon = drop_and_reconnect(&shared, 2);
            assert!(matches!(
                asked.join().unwrap(),
                Err(TaggedError::Unsupported)
            ));
            assert_eq!(*lock(&shared.no_list_tagged), Some((2, 1)));
        });
        // Not asked again: no third reconnect for every delete.
        let start = Instant::now();
        assert!(matches!(
            scoped.tagged_sessions("/r/x"),
            Err(TaggedError::Unsupported)
        ));
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(
            nothing_written(&mut daemon),
            "asked a daemon that cannot answer"
        );
        // The same pid in another epoch (a pid reused by an unrelated daemon) is asked.
        daemon = drop_and_reconnect(&shared, 2);
        lock(&shared.welcome).epoch = 5;
        let other = EpochScoped {
            shared: &shared,
            epoch: Some(5),
        };
        std::thread::scope(|s| {
            let asked = s.spawn(|| other.tagged_sessions("/r/x"));
            let req = read_list_tagged(&mut daemon);
            shared.dispatch(DaemonMsg::TaggedList { req, ids: vec![8] });
            assert_eq!(asked.join().unwrap().unwrap(), vec![8]);
        });
        lock(&shared.welcome).epoch = 1;
        // Another daemon (after an upgrade) is asked again.
        std::thread::scope(|s| {
            daemon = drop_and_reconnect(&shared, 3);
            let asked = s.spawn(|| scoped.tagged_sessions("/r/x"));
            let req = read_list_tagged(&mut daemon);
            shared.dispatch(DaemonMsg::TaggedList {
                req,
                ids: Vec::new(),
            });
            assert!(asked.join().unwrap().unwrap().is_empty());
        });
    }

    /// Search is asynchronous: pending until the daemon's answer; an answer to an older request
    /// id is dropped; a connection loss ends the wait.
    #[test]
    fn client_search_drops_stale_answers() {
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        let opts = SearchOpts::default();
        let first = scoped.search_start(7, "a", opts).unwrap();
        let second = scoped.search_start(7, "b", opts).unwrap();
        assert_ne!(first, second);
        let mut reqs = Vec::new();
        for _ in 0..2 {
            let ClientMsg::Search { req, session, .. } =
                read_frame::<ClientMsg>(&mut daemon, MAX_FRAME).expect("Search")
            else {
                panic!("expected Search");
            };
            assert_eq!(session, 7);
            reqs.push(req);
        }
        let hit = Match {
            line: -3,
            col_start: 0,
            col_end: 1,
            end_line: -3,
        };
        let answer = |req| DaemonMsg::Matches {
            req,
            session: 7,
            matches: vec![hit],
            history: 50,
        };
        assert_eq!(scoped.search_poll(7, second), SearchPoll::Pending);
        // The first search's late answer is ignored; its ticket is lost.
        shared.dispatch(answer(reqs[0]));
        assert_eq!(scoped.search_poll(7, second), SearchPoll::Pending);
        assert_eq!(scoped.search_poll(7, first), SearchPoll::Lost);
        shared.dispatch(answer(reqs[1]));
        assert_eq!(
            scoped.search_poll(7, second),
            SearchPoll::Ready(SearchResult {
                matches: vec![hit],
                history: 50
            })
        );
        assert_eq!(
            scoped.search_poll(7, second),
            SearchPoll::Lost,
            "taken once"
        );
        // Removing the session clears the wait; a search that cannot be sent is not started.
        let fourth = scoped.search_start(7, "d", opts).unwrap();
        let _ = read_frame::<ClientMsg>(&mut daemon, MAX_FRAME).unwrap();
        shared.dispatch(DaemonMsg::Removed { session: 7 });
        assert_eq!(scoped.search_poll(7, fourth), SearchPoll::Lost);
        assert!(lock(&shared.searches).is_empty());
        assert_eq!(
            scoped.search_start(7, "e", opts),
            None,
            "session unknown now"
        );
        // A lost connection clears the wait.
        lock(&shared.infos).insert(7, info(7, "w"));
        let third = scoped.search_start(7, "c", opts).unwrap();
        lock(&shared.searches).clear();
        assert_eq!(scoped.search_poll(7, third), SearchPoll::Lost);
    }

    /// Final review S7/S8: a search the daemon never answers (lost in a takeover rollback, or
    /// replaced by another client's request) ends as `Lost` after `SEARCH_TIMEOUT`.
    #[test]
    fn client_search_times_out() {
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        let ticket = scoped.search_start(7, "a", SearchOpts::default()).unwrap();
        let _ = read_frame::<ClientMsg>(&mut daemon, MAX_FRAME).unwrap();
        assert_eq!(scoped.search_poll(7, ticket), SearchPoll::Pending);
        lock(&shared.searches).get_mut(&7).unwrap().sent =
            Instant::now() - SEARCH_TIMEOUT - Duration::from_millis(1);
        assert_eq!(scoped.search_poll(7, ticket), SearchPoll::Lost);
        assert!(lock(&shared.searches).is_empty(), "the wait is over");
    }

    /// P1: two `detail` calls within a second send one `Detail` frame; the answer carries
    /// the daemon's data, and a wrong epoch asks nothing.
    #[test]
    fn client_detail_is_cached() {
        let (conn, daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let det = SessionDetail {
            fg_pid: 42,
            fg_name: "claude".into(),
            fg_started_unix: 1_000,
        };
        let fake = std::thread::spawn({
            let shared = Arc::clone(&shared);
            let det = det.clone();
            move || {
                let mut daemon = daemon;
                let ClientMsg::Detail { req, session } =
                    read_frame::<ClientMsg>(&mut daemon, MAX_FRAME).expect("Detail")
                else {
                    panic!("expected Detail");
                };
                assert_eq!(session, 7);
                shared.dispatch(DaemonMsg::Detail {
                    req,
                    detail: Some(det),
                });
            }
        });
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        assert_eq!(scoped.detail(7), Some(det.clone()));
        assert_eq!(scoped.detail(7), Some(det));
        fake.join().unwrap();
        assert_eq!(shared.detail_sent.load(Ordering::SeqCst), 1);
        let other = EpochScoped {
            shared: &shared,
            epoch: Some(9),
        };
        assert_eq!(other.detail(7), None);
        assert_eq!(shared.detail_sent.load(Ordering::SeqCst), 1);
    }

    /// Hardening H2: a kill succeeds only when the daemon acknowledges it; a refusal (here:
    /// the session is being handed over) is an error and the session stays known.
    #[test]
    fn kill_waits_for_the_daemons_answer() {
        let (conn, daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        lock(&shared.infos).insert(8, info(8, "w"));
        // Play the daemon: refuse the first kill, acknowledge the second.
        let fake = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || {
                let mut daemon = daemon;
                for refuse in [true, false] {
                    let (req, session) = match read_frame::<ClientMsg>(&mut daemon, MAX_FRAME) {
                        Ok(ClientMsg::KillReq { req, session }) => (req, session),
                        other => panic!("expected KillReq, got {other:?}"),
                    };
                    shared.dispatch(if refuse {
                        DaemonMsg::Error {
                            req: Some(req),
                            message: format!("session {session} is being handed over"),
                        }
                    } else {
                        DaemonMsg::Killed { req, session }
                    });
                }
            }
        });
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        let err = scoped.kill(7).expect_err("refused kill");
        assert!(format!("{err:#}").contains("handed over"), "{err:#}");
        assert!(lock(&shared.infos).contains_key(&7));
        scoped.kill(8).unwrap();
        assert!(!lock(&shared.infos).contains_key(&8));
        fake.join().unwrap();
    }

    /// Hardening R2: the local session cache never decides a kill. A session the client does
    /// not know (e.g. its list was briefly incomplete during a takeover) is still asked of
    /// the daemon; only the daemon's own "no such session" is reported as such, typed.
    #[test]
    fn kill_asks_the_daemon_even_for_an_uncached_session() {
        let (conn, daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        let fake = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || {
                let mut daemon = daemon;
                for _ in 0..2 {
                    let (req, session) = match read_frame::<ClientMsg>(&mut daemon, MAX_FRAME) {
                        Ok(ClientMsg::KillReq { req, session }) => (req, session),
                        other => panic!("expected KillReq, got {other:?}"),
                    };
                    shared.dispatch(if session == 10 {
                        DaemonMsg::Killed { req, session }
                    } else {
                        DaemonMsg::Error {
                            req: Some(req),
                            message: twenty2nd_proto::no_such_session(session),
                        }
                    });
                }
            }
        });
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        // Unknown locally, alive in the daemon: killed, not skipped.
        scoped.kill(10).expect("the daemon killed it");
        // Unknown to the daemon too: confirmed absent, typed.
        let err = scoped.kill(11).expect_err("absent");
        assert_eq!(
            err.downcast_ref::<NoSuchSession>(),
            Some(&NoSuchSession(11))
        );
        assert!(format!("{err:#}").contains("no such session"), "{err:#}");
        fake.join().unwrap();

        // A kill that never reached a daemon must not read as "no such session".
        lock(&shared.writer).take();
        let err = scoped.kill(12).expect_err("not connected");
        assert!(err.downcast_ref::<NoSuchSession>().is_none());
        assert!(!format!("{err:#}").contains("no such session"), "{err:#}");
    }

    /// A1: `Report` and `Notice` frames from the daemon land in the report cache, read
    /// through the `Backend` methods; a removed session's report is forgotten.
    #[test]
    fn daemon_client_decodes_report_and_notice() {
        use twenty2nd_proto::{ProgramState, ProgramView};
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn.try_clone().unwrap(), 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let reader = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || read_loop(shared, conn)
        });
        let report = SessionReport {
            program: Some(ProgramView {
                state: ProgramState::Blocked,
                kind: None,
                progress: Some(5),
                app: Some("claude".into()),
                title: None,
                msg: Some("Allow?".into()),
            }),
            cwd: Some("/w".into()),
        };
        let notice = TermNotice {
            title: Some("build".into()),
            body: "done".into(),
        };
        write_frame(
            &mut daemon,
            &DaemonMsg::Report {
                session: 7,
                report: report.clone(),
            },
        )
        .unwrap();
        // Late frames for a session this client does not know (killed or parked meanwhile)
        // are dropped.
        write_frame(
            &mut daemon,
            &DaemonMsg::Report {
                session: 9,
                report: report.clone(),
            },
        )
        .unwrap();
        write_frame(
            &mut daemon,
            &DaemonMsg::Notice {
                session: 9,
                notice: notice.clone(),
            },
        )
        .unwrap();
        write_frame(
            &mut daemon,
            &DaemonMsg::Notice {
                session: 7,
                notice: notice.clone(),
            },
        )
        .unwrap();
        let client = DaemonClient {
            shared: Arc::clone(&shared),
        };
        let start = Instant::now();
        let mut notices = Vec::new();
        while notices.is_empty() && start.elapsed() < Duration::from_secs(5) {
            notices = client.take_notices();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(notices, vec![(7, notice)]);
        assert_eq!(client.report(7), Some(report));
        assert_eq!(client.report(9), None);
        assert!(client.take_notices().is_empty(), "taken once");
        shared.dispatch(DaemonMsg::Removed { session: 7 });
        assert_eq!(client.report(7), None);
        drop(client); // closes: the reader stops instead of reconnecting
        drop(daemon);
        reader.join().unwrap();
    }

    /// F6 fix 1: a frame this build cannot decode (a variant appended later) between two known
    /// ones is skipped and counted; both known ones arrive and the connection stays up. A
    /// broken stream (bad length) still ends it.
    #[test]
    fn unknown_variant_is_skipped_and_the_connection_stays() {
        use std::io::Write as _;
        let (conn, mut daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn.try_clone().unwrap(), 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let reader = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || read_loop(shared, conn)
        });
        write_frame(
            &mut daemon,
            &DaemonMsg::Ports {
                session: 7,
                ports: vec![5173],
            },
        )
        .unwrap();
        // Variant 200 with a body: no build knows it.
        let unknown: &[u8] = &[0xc8, 0x01, 1, 2, 3];
        daemon
            .write_all(&(unknown.len() as u32).to_le_bytes())
            .unwrap();
        daemon.write_all(unknown).unwrap();
        let notice = TermNotice {
            title: None,
            body: "after".into(),
        };
        write_frame(
            &mut daemon,
            &DaemonMsg::Notice {
                session: 7,
                notice: notice.clone(),
            },
        )
        .unwrap();
        let client = DaemonClient {
            shared: Arc::clone(&shared),
        };
        let start = Instant::now();
        let mut notices = Vec::new();
        while notices.is_empty() && start.elapsed() < Duration::from_secs(5) {
            notices = client.take_notices();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(notices, vec![(7, notice)]);
        assert_eq!(client.ports(7), vec![5173]);
        assert_eq!(shared.skipped_frames.load(Ordering::SeqCst), 1);
        assert_eq!(*lock(&shared.state), ConnectionState::Connected);
        assert!(!reader.is_finished(), "still reading");
        // A length over the limit is a broken stream, not a skip: the reader gives up on it
        // (and, closed, does not reconnect).
        shared.closed.store(true, Ordering::SeqCst);
        daemon.write_all(&u32::MAX.to_le_bytes()).unwrap();
        reader.join().unwrap();
        assert_eq!(shared.skipped_frames.load(Ordering::SeqCst), 1);
        drop(client);
    }

    /// F6: `Ports` frames land in the cache for known sessions only, read through
    /// `Backend::ports`; an empty set clears it and a removed session's ports are forgotten.
    #[test]
    fn daemon_client_keeps_ports_of_known_sessions() {
        let (conn, _daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        let client = DaemonClient {
            shared: Arc::clone(&shared),
        };
        shared.dispatch(DaemonMsg::Ports {
            session: 7,
            ports: vec![3000, 5173],
        });
        shared.dispatch(DaemonMsg::Ports {
            session: 9,
            ports: vec![8080],
        });
        assert_eq!(client.ports(7), vec![3000, 5173]);
        assert!(client.ports(9).is_empty(), "unknown session dropped");
        shared.dispatch(DaemonMsg::Ports {
            session: 7,
            ports: Vec::new(),
        });
        assert!(client.ports(7).is_empty());
        shared.dispatch(DaemonMsg::Ports {
            session: 7,
            ports: vec![80],
        });
        shared.dispatch(DaemonMsg::Removed { session: 7 });
        assert!(client.ports(7).is_empty());
    }

    /// A1: `park` succeeds only on the daemon's `Parked` (then forgets the session), fails on
    /// its `Error`; `unpark` is asked of the daemon for a session no longer known here, and
    /// its "no such session" is typed.
    #[test]
    fn park_waits_for_parked_or_error() {
        let (conn, daemon) = UnixStream::pair().unwrap();
        let shared = shared(conn, 1);
        lock(&shared.infos).insert(7, info(7, "w"));
        lock(&shared.infos).insert(8, info(8, "w"));
        lock(&shared.mirrors).insert(8, Mirror::default());
        let fake = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || {
                let mut daemon = daemon;
                for _ in 0..4 {
                    let reply = match read_frame::<ClientMsg>(&mut daemon, MAX_FRAME) {
                        Ok(ClientMsg::Park {
                            req,
                            session,
                            ttl_secs,
                        }) => {
                            assert_eq!(ttl_secs, 30);
                            if session == 7 {
                                DaemonMsg::Error {
                                    req: Some(req),
                                    message: "parking is not supported yet".into(),
                                }
                            } else {
                                DaemonMsg::Parked { req, session }
                            }
                        }
                        Ok(ClientMsg::Unpark { req, session }) => {
                            if session == 8 {
                                DaemonMsg::Unparked { req, session }
                            } else {
                                DaemonMsg::Error {
                                    req: Some(req),
                                    message: twenty2nd_proto::no_such_session(session),
                                }
                            }
                        }
                        other => panic!("expected Park or Unpark, got {other:?}"),
                    };
                    shared.dispatch(reply);
                }
            }
        });
        let scoped = EpochScoped {
            shared: &shared,
            epoch: Some(1),
        };
        let ttl = Duration::from_secs(30);
        let err = scoped.park(7, ttl).expect_err("refused park");
        assert!(format!("{err:#}").contains("not supported"), "{err:#}");
        assert!(
            lock(&shared.infos).contains_key(&7),
            "a refused park forgets nothing"
        );
        scoped.park(8, ttl).expect("parked");
        assert!(!lock(&shared.infos).contains_key(&8));
        assert!(!lock(&shared.mirrors).contains_key(&8));
        scoped.unpark(8).expect("unparked though no longer cached");
        let err = scoped.unpark(9).expect_err("expired");
        assert_eq!(err.downcast_ref::<NoSuchSession>(), Some(&NoSuchSession(9)));
        fake.join().unwrap();
        // Another epoch asks nothing.
        let other = EpochScoped {
            shared: &shared,
            epoch: Some(2),
        };
        assert!(other.park(7, ttl).is_err());
        assert!(!other.jump_prompt(7, -1));
    }

    /// A1 fix: a reconnect into the same epoch keeps the reports of sessions that still exist
    /// and drops the others.
    #[test]
    fn same_epoch_resync_keeps_only_live_reports() {
        let (old, _old_daemon) = UnixStream::pair().unwrap();
        let shared = shared(old, 1);
        for id in [7, 8] {
            lock(&shared.infos).insert(id, info(id, "w"));
            lock(&shared.reports).update(id, SessionReport::default());
            lock(&shared.reports).push_notice(
                id,
                TermNotice {
                    title: None,
                    body: "x".into(),
                },
            );
        }
        let (conn, daemon) = UnixStream::pair().unwrap();
        let fake = std::thread::spawn(move || {
            let mut daemon = daemon;
            let Ok(ClientMsg::List { req }) = read_frame::<ClientMsg>(&mut daemon, MAX_FRAME)
            else {
                panic!("expected List");
            };
            write_frame(
                &mut daemon,
                &DaemonMsg::Sessions {
                    req,
                    sessions: vec![info(7, "w")],
                },
            )
            .unwrap();
            daemon
        });
        let welcome = Welcome {
            build: String::new(),
            pid: 2,
            epoch: 1,
        };
        let _reader = shared.resync(conn, welcome).expect("resync");
        let _daemon = fake.join().unwrap();
        let reports = lock(&shared.reports);
        assert!(reports.get(7).is_some());
        assert_eq!(reports.get(8), None);
        drop(reports);
        let left: Vec<SessionId> = lock(&shared.reports)
            .drain()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(left, vec![7]);
    }
}
