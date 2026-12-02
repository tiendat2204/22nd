//! `Backend` over the `22nd-daemon` socket: sessions outlive the app.
//!
//! A reader thread applies `Screen` updates to local mirrors and `Info` to an info map, then
//! calls the wakeup. `spawn` and `sessions` are request/response (matched by `req`, 5 s
//! timeout); everything else is fire-and-forget. When the daemon goes away the reader
//! reconnects (every 200 ms for 10 s), re-attaches what was attached and drops mirrors of
//! sessions that no longer exist.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io;
use std::net::Shutdown;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{
    apply, ClientMsg, DaemonMsg, SessionId, SessionInfo, SpawnSpec, PROTOCOL_VERSION,
};
use twenty2nd_term::{Screen, Size};

use crate::backend::{Backend, ConnectionState, Wakeup};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const LAUNCH_RETRY: Duration = Duration::from_millis(50);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(3);
const RECONNECT_RETRY: Duration = Duration::from_millis(200);
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(10);

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Welcome {
    build: String,
    pid: u32,
}

/// Connect and say `Hello`; returns the stream (no read timeout) and the daemon's `Welcome`.
fn handshake(paths: &Paths) -> anyhow::Result<(UnixStream, Welcome)> {
    let socket = paths.socket();
    let mut stream =
        UnixStream::connect(&socket).with_context(|| format!("connect to {}", socket.display()))?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    write_frame(
        &mut stream,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: env!("CARGO_PKG_VERSION").to_owned(),
        },
    )?;
    match read_frame::<DaemonMsg>(&mut stream, MAX_FRAME)? {
        DaemonMsg::Welcome { build, pid, .. } => {
            stream.set_read_timeout(None)?;
            Ok((stream, Welcome { build, pid }))
        }
        DaemonMsg::Error { message, .. } => bail!("daemon refused connection: {message}"),
        _ => bail!("daemon sent an unexpected first frame"),
    }
}

/// Start `daemon_exe` detached (own session, no terminal), stderr appended to `daemon.log`.
fn launch(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<()> {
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
    cmd.env("TWENTY2ND_HOME", &paths.root)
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
    std::thread::Builder::new()
        .name("22nd-daemon-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .context("spawn reaper thread")?;
    Ok(())
}

struct Shared {
    paths: Paths,
    /// Write half of the current connection; `None` while disconnected.
    writer: Mutex<Option<UnixStream>>,
    state: Mutex<ConnectionState>,
    /// Attached sessions and their mirrored screens (`None` until the first full update).
    mirrors: Mutex<HashMap<SessionId, Option<Screen>>>,
    infos: Mutex<HashMap<SessionId, SessionInfo>>,
    pending: Mutex<HashMap<u32, mpsc::Sender<DaemonMsg>>>,
    next_req: AtomicU32,
    wakeup: Mutex<Option<Wakeup>>,
    welcome: Mutex<Welcome>,
    closed: AtomicBool,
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
        let Some(stream) = writer.as_mut() else {
            bail!("not connected to the daemon");
        };
        if let Err(e) = write_frame(stream, msg) {
            // Let the reader notice and reconnect.
            let _ = stream.shutdown(Shutdown::Both);
            *writer = None;
            bail!("daemon connection failed: {e}");
        }
        Ok(())
    }

    fn request(&self, make: impl FnOnce(u32) -> ClientMsg) -> anyhow::Result<DaemonMsg> {
        let req = self.next_req.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.pending).insert(req, tx);
        if let Err(e) = self.send(&make(req)) {
            lock(&self.pending).remove(&req);
            return Err(e);
        }
        match rx.recv_timeout(REQUEST_TIMEOUT) {
            Ok(DaemonMsg::Error { message, .. }) => Err(anyhow!(message)),
            Ok(msg) => Ok(msg),
            Err(RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&req);
                bail!("daemon did not answer within 5 s")
            }
            Err(RecvTimeoutError::Disconnected) => bail!("daemon connection lost"),
        }
    }

    fn replace_infos(&self, sessions: &[SessionInfo]) {
        *lock(&self.infos) = sessions.iter().map(|s| (s.id, s.clone())).collect();
    }

    /// Handle one frame from the daemon.
    fn dispatch(&self, msg: DaemonMsg) {
        match msg {
            DaemonMsg::Welcome { .. } => {}
            DaemonMsg::Spawned { req, .. } | DaemonMsg::Sessions { req, .. } => {
                if let Some(tx) = lock(&self.pending).remove(&req) {
                    let _ = tx.send(msg);
                }
            }
            DaemonMsg::Error { req: Some(req), .. } => {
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
                            let ok = apply(slot, update).is_ok();
                            if !ok {
                                *slot = None;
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
            DaemonMsg::Removed { session } => {
                lock(&self.infos).remove(&session);
                lock(&self.mirrors).remove(&session);
                self.wake();
            }
        }
    }

    /// After a handshake: learn the session list, drop mirrors of sessions that are gone and
    /// re-attach the rest. Frames that arrive meanwhile are dispatched normally. Returns the
    /// read half.
    fn resync(&self, stream: UnixStream, welcome: Welcome) -> anyhow::Result<UnixStream> {
        let mut reader = stream.try_clone()?;
        reader.set_read_timeout(Some(REQUEST_TIMEOUT))?;
        *lock(&self.welcome) = welcome;
        *lock(&self.writer) = Some(stream);
        let req = self.next_req.fetch_add(1, Ordering::Relaxed);
        self.send(&ClientMsg::List { req })?;
        let sessions = loop {
            match read_frame::<DaemonMsg>(&mut reader, MAX_FRAME)? {
                DaemonMsg::Sessions { req: r, sessions } if r == req => break sessions,
                other => self.dispatch(other),
            }
        };
        reader.set_read_timeout(None)?;
        self.replace_infos(&sessions);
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
        if self.closed.load(Ordering::SeqCst) {
            return None;
        }
        self.set_state(ConnectionState::Reconnecting);
        let deadline = Instant::now() + RECONNECT_TIMEOUT;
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
                    if let Some(stream) = lock(&self.writer).take() {
                        let _ = stream.shutdown(Shutdown::Both);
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
        match read_frame::<DaemonMsg>(&mut reader, MAX_FRAME) {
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
        let (stream, welcome) = handshake(paths)?;
        let shared = Arc::new(Shared {
            paths: paths.clone(),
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
            }),
            closed: AtomicBool::new(false),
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

    /// Connect, launching `daemon_exe` first when no daemon answers.
    pub fn connect_or_launch(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<DaemonClient> {
        if let Ok(client) = DaemonClient::connect(paths) {
            return Ok(client);
        }
        launch(paths, daemon_exe)?;
        let deadline = Instant::now() + LAUNCH_TIMEOUT;
        loop {
            std::thread::sleep(LAUNCH_RETRY);
            match DaemonClient::connect(paths) {
                Ok(client) => return Ok(client),
                Err(e) if Instant::now() >= deadline => {
                    return Err(e.context(format!(
                        "daemon did not start within 3 s (see {})",
                        paths.daemon_log().display()
                    )));
                }
                Err(_) => {}
            }
        }
    }

    /// Build id of the daemon we are connected to (changes after a reconnect).
    pub fn daemon_build(&self) -> String {
        lock(&self.shared.welcome).build.clone()
    }

    /// Process id of the daemon we are connected to.
    pub fn daemon_pid(&self) -> u32 {
        lock(&self.shared.welcome).pid
    }

    fn known(&self, id: SessionId) -> anyhow::Result<()> {
        // Attach/Kill carry no request id, so the daemon cannot answer an unknown id; check
        // against what the daemon has told us.
        if lock(&self.shared.infos).contains_key(&id) {
            Ok(())
        } else {
            bail!("no such session: {id}")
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
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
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
        self.known(id)?;
        {
            let mut mirrors = lock(&self.shared.mirrors);
            if mirrors.contains_key(&id) {
                return Ok(());
            }
            mirrors.insert(id, None);
        }
        // If this fails we are reconnecting, and the reconnect re-attaches every mirror.
        self.shared.send(&ClientMsg::Attach { session: id })
    }

    fn detach(&self, id: SessionId) {
        if lock(&self.shared.mirrors).remove(&id).is_some() {
            let _ = self.shared.send(&ClientMsg::Detach { session: id });
        }
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.shared.send(&ClientMsg::Input {
            session: id,
            bytes: bytes.to_vec(),
        })
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.shared.send(&ClientMsg::Resize { session: id, size })?;
        if let Some(info) = lock(&self.shared.infos).get_mut(&id) {
            info.size = size;
        }
        Ok(())
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.shared.send(&ClientMsg::Scroll { session: id, lines })
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        self.known(id)?;
        self.shared.send(&ClientMsg::Kill { session: id })?;
        lock(&self.shared.infos).remove(&id);
        lock(&self.shared.mirrors).remove(&id);
        self.shared.wake();
        Ok(())
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        lock(&self.shared.mirrors).get(&id).cloned().flatten()
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        lock(&self.shared.infos).get(&id).cloned()
    }

    fn connection(&self) -> ConnectionState {
        lock(&self.shared.state).clone()
    }

    fn set_wakeup(&self, f: Wakeup) {
        *lock(&self.shared.wakeup) = Some(f);
    }
}
