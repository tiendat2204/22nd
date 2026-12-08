//! End-to-end tests of the `22nd-daemon` binary over its Unix socket (raw frames).
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{
    apply, ClientMsg, DaemonMsg, ScreenUpdate, SessionId, SessionInfo, SpawnSpec, PROTOCOL_VERSION,
};
use twenty2nd_term::{CommandSpec, Exit, Screen, Size};

// Generous: only failures wait this long, and a loaded machine (parallel builds) is slow.
const TIMEOUT: Duration = Duration::from_secs(15);

fn temp_home() -> TempDir {
    tempfile::Builder::new()
        .prefix("22nd-d-")
        .tempdir_in("/tmp")
        .expect("temp dir")
}

fn daemon_cmd(home: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_22nd-daemon"));
    cmd.env("TWENTY2ND_HOME", home)
        .env_remove("TWENTY2ND_IDLE_EXIT_SECS")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn wait_exit(child: &mut Child, within: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return Some(status);
        }
        if start.elapsed() > within {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A running daemon on a private temp home; killed (with its sessions) on drop.
struct Daemon {
    child: Child,
    home: TempDir,
}

impl Daemon {
    fn start() -> Daemon {
        Self::start_in(temp_home(), &[])
    }

    fn start_in(home: TempDir, envs: &[(&str, &str)]) -> Daemon {
        let mut cmd = daemon_cmd(home.path());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let child = cmd.spawn().expect("spawn daemon");
        let d = Daemon { child, home };
        d.wait_socket();
        d
    }

    fn paths(&self) -> Paths {
        Paths {
            root: self.home.path().to_path_buf(),
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait_socket(&self) {
        let start = Instant::now();
        while UnixStream::connect(self.paths().socket()).is_err() {
            assert!(start.elapsed() < TIMEOUT, "daemon socket never came up");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn client(&self) -> Client {
        Client::connect(&self.paths())
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Ok(Some(_)) = self.child.try_wait() {
            return;
        }
        // Kill every session first so no child outlives the test, then the daemon.
        if let Ok(mut c) = Client::try_connect(&self.paths()) {
            if let Some(list) = c.try_list() {
                for s in &list {
                    c.send(ClientMsg::Kill { session: s.id });
                }
                if !list.is_empty() {
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn raw_hello(paths: &Paths, protocol: u32) -> UnixStream {
    let mut s = UnixStream::connect(paths.socket()).expect("connect");
    write_frame(
        &mut s,
        &ClientMsg::Hello {
            protocol,
            build: "test".into(),
        },
    )
    .expect("hello");
    s
}

/// A protocol client whose frames are read on a background thread.
struct Client {
    stream: UnixStream,
    rx: Receiver<DaemonMsg>,
    next_req: u32,
    /// Screens rebuilt from every `Screen` frame received so far.
    mirrors: HashMap<SessionId, Option<Screen>>,
    /// Every `Screen` update received, in order.
    updates: Vec<(SessionId, ScreenUpdate)>,
}

impl Client {
    fn try_connect(paths: &Paths) -> Result<Client, String> {
        let mut stream = UnixStream::connect(paths.socket()).map_err(|e| e.to_string())?;
        write_frame(
            &mut stream,
            &ClientMsg::Hello {
                protocol: PROTOCOL_VERSION,
                build: "test".into(),
            },
        )
        .map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel();
        let mut reader = stream.try_clone().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            while let Ok(msg) = read_frame::<DaemonMsg>(&mut reader, MAX_FRAME) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        let mut c = Client {
            stream,
            rx,
            next_req: 1,
            mirrors: HashMap::new(),
            updates: Vec::new(),
        };
        match c.recv(TIMEOUT) {
            Some(DaemonMsg::Welcome { .. }) => Ok(c),
            other => Err(format!("expected Welcome, got {other:?}")),
        }
    }

    fn connect(paths: &Paths) -> Client {
        Client::try_connect(paths).expect("client connect")
    }

    fn send(&mut self, msg: ClientMsg) {
        write_frame(&mut self.stream, &msg).expect("send");
    }

    fn recv(&mut self, timeout: Duration) -> Option<DaemonMsg> {
        let msg = self.rx.recv_timeout(timeout).ok()?;
        self.absorb(&msg);
        Some(msg)
    }

    fn absorb(&mut self, msg: &DaemonMsg) {
        if let DaemonMsg::Screen { session, update } = msg {
            self.updates.push((*session, update.clone()));
            let slot = self.mirrors.entry(*session).or_default();
            apply(slot, update.clone()).expect("apply screen update");
        }
    }

    /// Next message for which `f` returns `Some`; other messages go to `skip`.
    fn wait_for<T>(&mut self, what: &str, mut f: impl FnMut(&DaemonMsg) -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(msg) => {
                    self.absorb(&msg);
                    if let Some(t) = f(&msg) {
                        return t;
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!("timed out waiting for {what}"),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("connection closed waiting for {what}")
                }
            }
        }
    }

    fn try_list(&mut self) -> Option<Vec<twenty2nd_proto::SessionInfo>> {
        let req = self.next_req;
        self.next_req += 1;
        write_frame(&mut self.stream, &ClientMsg::List { req }).ok()?;
        let deadline = Instant::now() + TIMEOUT;
        while let Ok(msg) = self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            self.absorb(&msg);
            if let DaemonMsg::Sessions { req: r, sessions } = msg {
                if r == req {
                    return Some(sessions);
                }
            }
        }
        None
    }

    fn req(&mut self) -> u32 {
        let r = self.next_req;
        self.next_req += 1;
        r
    }

    fn spawn(&mut self, spec: SpawnSpec, size: Size) -> SessionId {
        let req = self.req();
        self.send(ClientMsg::Spawn { req, spec, size });
        self.wait_for("Spawned", |m| match m {
            DaemonMsg::Spawned { req: r, session } if *r == req => Some(*session),
            DaemonMsg::Error {
                req: Some(r),
                message,
            } if *r == req => panic!("spawn failed: {message}"),
            _ => None,
        })
    }

    fn list(&mut self) -> Vec<SessionInfo> {
        self.try_list().expect("list")
    }

    fn attach(&mut self, id: SessionId) {
        self.send(ClientMsg::Attach { session: id });
    }

    fn input(&mut self, id: SessionId, text: &str) {
        self.send(ClientMsg::Input {
            session: id,
            bytes: text.as_bytes().to_vec(),
        });
    }

    fn screen(&self, id: SessionId) -> Option<&Screen> {
        self.mirrors.get(&id).and_then(Option::as_ref)
    }

    /// Pump frames until the mirror of `id` satisfies `pred`.
    fn wait_screen(&mut self, id: SessionId, what: &str, pred: impl Fn(&Screen) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !self.screen(id).is_some_and(&pred) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let text = self.screen(id).map(screen_text).unwrap_or_default();
                panic!("timed out waiting for {what}; screen:\n{text}");
            }
            self.recv(left.min(Duration::from_millis(100)));
        }
    }

    /// Everything that arrives within `d`.
    fn drain(&mut self, d: Duration) -> Vec<DaemonMsg> {
        let deadline = Instant::now() + d;
        let mut out = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return out;
            }
            if let Some(m) = self.recv(left) {
                out.push(m);
            }
        }
    }
}

const SIZE: Size = Size { cols: 80, rows: 24 };

fn spec(program: &str, args: &[&str], tag: &str) -> SpawnSpec {
    SpawnSpec {
        command: CommandSpec {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: tag.into(),
    }
}

fn sh(script: &str) -> SpawnSpec {
    spec("/bin/sh", &["-c", script], "/w")
}

fn row_text(scr: &Screen, row: usize) -> String {
    let cols = scr.size.cols as usize;
    scr.cells[row * cols..(row + 1) * cols]
        .iter()
        .filter(|c| !c.wide_spacer)
        .map(|c| c.ch)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn screen_text(scr: &Screen) -> String {
    (0..scr.size.rows as usize)
        .map(|r| row_text(scr, r))
        .collect::<Vec<_>>()
        .join("\n")
}

fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

// ---------------------------------------------------------------------------------------
// A1: lifecycle

#[test]
fn welcome_reports_protocol_and_build() {
    let d = Daemon::start();
    let mut s = raw_hello(&d.paths(), PROTOCOL_VERSION);
    match read_frame::<DaemonMsg>(&mut s, MAX_FRAME).expect("welcome") {
        DaemonMsg::Welcome {
            protocol,
            build,
            pid,
        } => {
            assert_eq!(protocol, 7);
            assert!(!build.is_empty());
            assert_eq!(pid, d.pid());
        }
        other => panic!("expected Welcome, got {other:?}"),
    }
    let epoch = |s: &mut UnixStream| match read_frame::<DaemonMsg>(s, MAX_FRAME).expect("epoch") {
        DaemonMsg::Epoch { epoch } => epoch,
        other => panic!("expected Epoch after Welcome, got {other:?}"),
    };
    let first = epoch(&mut s);
    // Every connection to the same daemon sees the same epoch.
    let mut again = raw_hello(&d.paths(), PROTOCOL_VERSION);
    let _welcome = read_frame::<DaemonMsg>(&mut again, MAX_FRAME).expect("welcome");
    assert_eq!(epoch(&mut again), first);
}

#[test]
fn idle_exit_is_cancelled_by_a_late_client() {
    let home = temp_home();
    let paths = Paths {
        root: home.path().to_path_buf(),
    };
    let mut child = daemon_cmd(home.path())
        .env("TWENTY2ND_IDLE_EXIT_SECS", "1")
        .spawn()
        .expect("spawn");
    let start = Instant::now();
    while !paths.socket().exists() {
        assert!(start.elapsed() < TIMEOUT, "socket never came up");
        std::thread::sleep(Duration::from_millis(5));
    }
    // A second name for the same listening socket, so we can still reach the daemon after it
    // removed `daemon.sock` to start its idle exit.
    let alt = paths.root.join("alt.sock");
    std::fs::hard_link(paths.socket(), &alt).expect("link socket");
    while paths.socket().exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("daemon exited before removing its socket: {status}");
        }
        assert!(start.elapsed() < TIMEOUT, "idle exit never started");
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut s = UnixStream::connect(&alt).expect("connect during idle exit");
    write_frame(
        &mut s,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    assert!(matches!(
        read_frame::<DaemonMsg>(&mut s, MAX_FRAME),
        Ok(DaemonMsg::Welcome { .. })
    ));
    // The daemon noticed us, cancelled the exit and serves on daemon.sock again.
    let start = Instant::now();
    while UnixStream::connect(paths.socket()).is_err() {
        assert!(start.elapsed() < TIMEOUT, "socket never rebound");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(child.try_wait().unwrap().is_none(), "daemon exited");
    drop(s);
    // With the client gone it exits for idleness after all.
    let status = wait_exit(&mut child, Duration::from_secs(4));
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert_eq!(status.map(|s| s.code()), Some(Some(0)));
}

#[test]
fn protocol_mismatch_is_rejected() {
    let d = Daemon::start();
    let mut s = raw_hello(&d.paths(), 999);
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    match read_frame::<DaemonMsg>(&mut s, MAX_FRAME).expect("error frame") {
        DaemonMsg::Error { req, message } => {
            assert_eq!(req, None);
            assert!(message.contains("protocol mismatch"), "{message}");
            assert!(message.contains("daemon 7, client 999"), "{message}");
        }
        other => panic!("expected Error, got {other:?}"),
    }
    assert!(matches!(
        read_frame::<DaemonMsg>(&mut s, MAX_FRAME),
        Err(twenty2nd_proto::frame::FrameError::Closed)
    ));
}

#[test]
fn second_daemon_exits_when_lock_held() {
    let d = Daemon::start();
    let mut second = daemon_cmd(d.home.path()).spawn().expect("spawn second");
    let status = wait_exit(&mut second, Duration::from_secs(2));
    if status.is_none() {
        let _ = second.kill();
        let _ = second.wait();
    }
    assert_eq!(status.map(|s| s.code()), Some(Some(0)));
    let _ = d.client();
}

#[test]
fn stale_socket_is_replaced() {
    let home = temp_home();
    let paths = Paths {
        root: home.path().to_path_buf(),
    };
    // A socket file whose listener is gone. (Not asserting that connecting fails: on macOS a
    // process forked concurrently by another test can briefly inherit the listener fd.)
    drop(UnixListener::bind(paths.socket()).expect("bind stale"));
    assert!(paths.socket().exists());
    let d = Daemon::start_in(home, &[]);
    let _ = d.client();
}

#[test]
fn socket_is_private() {
    let d = Daemon::start();
    let paths = d.paths();
    let sock = std::fs::metadata(paths.socket())
        .unwrap()
        .permissions()
        .mode();
    let dir = std::fs::metadata(&paths.root).unwrap().permissions().mode();
    assert_eq!(sock & 0o777, 0o600);
    assert_eq!(dir & 0o777, 0o700);
}

#[test]
fn long_socket_path_is_reported() {
    let base = temp_home();
    let mut root = base.path().to_string_lossy().into_owned();
    root.push('/');
    while root.len() < 120 {
        root.push('x');
    }
    let mut child = daemon_cmd(std::path::Path::new(&root))
        .spawn()
        .expect("spawn");
    let status = wait_exit(&mut child, TIMEOUT);
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = status.expect("daemon exits");
    assert_ne!(status.code(), Some(0));
    let log = std::fs::read_to_string(PathBuf::from(&root).join("daemon.log")).unwrap();
    assert!(log.contains("too long"), "{log}");
}

#[test]
fn idle_daemon_exits() {
    let home = temp_home();
    let mut child = daemon_cmd(home.path())
        .env("TWENTY2ND_IDLE_EXIT_SECS", "1")
        .spawn()
        .expect("spawn");
    let status = wait_exit(&mut child, Duration::from_secs(4));
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert_eq!(status.map(|s| s.code()), Some(Some(0)));
}

// ---------------------------------------------------------------------------------------
// A2: registry and kill

#[test]
fn spawn_list_kill() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(spec("/bin/cat", &[], "/w/tiếng việt"), SIZE);
    let list = c.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, id);
    assert_eq!(list[0].tag, "/w/tiếng việt");
    assert_eq!(list[0].size, SIZE);
    c.send(ClientMsg::Kill { session: id });
    c.wait_for("Removed", |m| {
        matches!(m, DaemonMsg::Removed { session } if *session == id).then_some(())
    });
    assert!(c.list().is_empty());
}

// ---------------------------------------------------------------------------------------
// P4: prompt jumps

impl Client {
    /// Every message that arrives before the answer to a `List` sent now (the connection's
    /// replies are in order, so anything a frame sent earlier caused is among them).
    fn until_list(&mut self) -> Vec<DaemonMsg> {
        let req = self.req();
        self.send(ClientMsg::List { req });
        let mut seen = Vec::new();
        self.wait_for("Sessions", |m| match m {
            DaemonMsg::Sessions { req: r, .. } if *r == req => Some(()),
            other => {
                seen.push(other.clone());
                None
            }
        });
        seen
    }
}

/// `JumpPrompt` has no answer: an unknown, parked or mark-less session is ignored (no `Error`,
/// no screen), and the session is untouched.
#[test]
fn jump_prompt_unknown_session_is_ignored() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.attach(id);
    c.wait_screen(id, "first screen", |_| true);
    c.until_list();
    for (session, dir) in [(id + 1000, -1), (id + 1000, 1), (id, -1), (id, 1)] {
        c.send(ClientMsg::JumpPrompt { session, dir });
    }
    let seen = c.until_list();
    assert!(
        !seen.iter().any(|m| matches!(
            m,
            DaemonMsg::Error { .. } | DaemonMsg::Screen { .. } | DaemonMsg::Removed { .. }
        )),
        "a jump that went nowhere must stay silent: {seen:?}"
    );
    assert!(c
        .drain(Duration::from_millis(300))
        .iter()
        .all(|m| !matches!(m, DaemonMsg::Error { .. } | DaemonMsg::Screen { .. })));
    let list = c.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, id);
}

/// `JumpPrompt` scrolls the session to its OSC 133 prompt marks, and every attached client
/// gets the moved screen (the daemon broadcasts `Dirty`). Needs the term-side marks (P3).
#[test]
fn jump_prompt_moves_viewport_end_to_end() {
    let d = Daemon::start();
    let mut c = d.client();
    let mut other = d.client();
    let id = c.spawn(
        sh("printf '\\033]133;A\\007MARK-ONE\\n'; seq 1 100; \
            printf '\\033]133;A\\007MARK-TWO\\n'; seq 101 200; exec sleep 1000"),
        SIZE,
    );
    c.attach(id);
    other.attach(id);
    let live = |s: &Screen| s.display_offset == 0 && screen_text(s).contains("200");
    c.wait_screen(id, "all output", live);
    other.wait_screen(id, "all output", live);
    let top_is = |mark: &'static str| move |s: &Screen| row_text(s, 0) == mark;

    c.send(ClientMsg::JumpPrompt {
        session: id,
        dir: -1,
    });
    c.wait_screen(id, "MARK-TWO at the top", top_is("MARK-TWO"));
    other.wait_screen(id, "the other client follows", top_is("MARK-TWO"));
    assert!(c.screen(id).unwrap().display_offset > 0);

    c.send(ClientMsg::JumpPrompt {
        session: id,
        dir: -1,
    });
    c.wait_screen(id, "MARK-ONE at the top", top_is("MARK-ONE"));
    other.wait_screen(id, "the other client follows", top_is("MARK-ONE"));

    // Nothing above the first mark: no screen, no error.
    c.send(ClientMsg::JumpPrompt {
        session: id,
        dir: -1,
    });
    let seen = c.until_list();
    assert!(
        !seen.iter().any(|m| matches!(m, DaemonMsg::Error { .. })),
        "{seen:?}"
    );
    assert_eq!(row_text(c.screen(id).unwrap(), 0), "MARK-ONE");

    c.send(ClientMsg::JumpPrompt {
        session: id,
        dir: 1,
    });
    c.wait_screen(id, "back to MARK-TWO", top_is("MARK-TWO"));
    c.send(ClientMsg::Kill { session: id });
}

// ---------------------------------------------------------------------------------------
// R4: parking for Undo Close

impl Client {
    fn park(&mut self, id: SessionId, ttl_secs: u32) -> Result<(), String> {
        let req = self.req();
        self.send(ClientMsg::Park {
            req,
            session: id,
            ttl_secs,
        });
        self.wait_for("Park answer", |m| match m {
            DaemonMsg::Parked { req: r, session } if *r == req => {
                assert_eq!(*session, id);
                Some(Ok(()))
            }
            DaemonMsg::Error {
                req: Some(r),
                message,
            } if *r == req => Some(Err(message.clone())),
            _ => None,
        })
    }

    /// Unpark; `Ok` with the frames seen up to `Unparked` (inclusive).
    fn unpark(&mut self, id: SessionId) -> Result<Vec<DaemonMsg>, String> {
        let req = self.req();
        self.send(ClientMsg::Unpark { req, session: id });
        let mut seen = Vec::new();
        self.wait_for("Unpark answer", |m| {
            seen.push(m.clone());
            match m {
                DaemonMsg::Unparked { req: r, .. } if *r == req => Some(Ok(())),
                DaemonMsg::Error {
                    req: Some(r),
                    message,
                } if *r == req => Some(Err(message.clone())),
                _ => None,
            }
        })?;
        Ok(seen)
    }
}

#[test]
fn parked_session_killed_at_deadline() {
    let d = Daemon::start();
    let mut c = d.client();
    let file = d.home.path().join("parked.pid");
    let id = c.spawn(
        sh(&format!(
            "echo $$ > \"{}\"; exec sleep 1000",
            file.display()
        )),
        SIZE,
    );
    let pid = read_pid_file(&file);
    c.park(id, 1).expect("park");
    let parked = Instant::now();
    assert!(pid_alive(pid), "parked session keeps running");
    assert!(c.list().is_empty(), "parked session is not listed");
    while pid_alive(pid) {
        assert!(
            // ttl + two ticks + the kill grace.
            parked.elapsed() <= Duration::from_millis(2500),
            "parked session outlived its 1 s deadline"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let err = c.unpark(id).unwrap_err();
    assert_eq!(err, twenty2nd_proto::no_such_session(id));
}

#[test]
fn unpark_restores_info_and_screen() {
    let d = Daemon::start();
    let mut c = d.client();
    let mut other = d.client();
    let id = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.attach(id);
    other.attach(id);
    c.input(id, "before\r");
    c.wait_screen(id, "before", |s| screen_text(s).contains("before"));
    other.wait_screen(id, "before (other)", |s| screen_text(s).contains("before"));

    c.park(id, 30).expect("park");
    other.wait_for("Removed on the other connection", |m| match m {
        DaemonMsg::Removed { session } if *session == id => Some(()),
        _ => None,
    });
    assert!(other.list().is_empty(), "hidden from every client");
    // Detached: attach and input are refused while parked.
    other.attach(id);
    other.wait_for("attach refused", |m| match m {
        DaemonMsg::Error { req: None, message } => {
            assert_eq!(*message, twenty2nd_proto::no_such_session(id));
            Some(())
        }
        _ => None,
    });
    // Retried park answers the same.
    c.park(id, 30).expect("park again");

    let seen = c.unpark(id).expect("unpark");
    let info_at = seen
        .iter()
        .position(|m| matches!(m, DaemonMsg::Info { info } if info.id == id))
        .expect("Info before Unparked");
    assert!(info_at < seen.len() - 1);
    assert!(!seen[info_at..]
        .iter()
        .any(|m| matches!(m, DaemonMsg::Removed { session } if *session == id)));
    assert_eq!(c.list().iter().map(|s| s.id).collect::<Vec<_>>(), vec![id]);
    other.wait_for("Info on the other connection", |m| match m {
        DaemonMsg::Info { info } if info.id == id => Some(()),
        _ => None,
    });
    // A fresh client attaching sees what was on screen before the park, and input works.
    let mut fresh = d.client();
    fresh.attach(id);
    fresh.wait_screen(id, "screen kept", |s| screen_text(s).contains("before"));
    c.attach(id);
    c.input(id, "after\r");
    fresh.wait_screen(id, "after", |s| screen_text(s).contains("after"));
}

#[test]
fn kill_of_parked_session_is_answered() {
    let d = Daemon::start();
    let mut c = d.client();
    let file = d.home.path().join("k.pid");
    let id = c.spawn(
        sh(&format!(
            "echo $$ > \"{}\"; exec sleep 1000",
            file.display()
        )),
        SIZE,
    );
    let pid = read_pid_file(&file);
    c.park(id, 60).expect("park");
    let req = c.req();
    c.send(ClientMsg::KillReq { req, session: id });
    c.wait_for("Killed", |m| match m {
        DaemonMsg::Killed { req: r, session } if *r == req && *session == id => Some(()),
        DaemonMsg::Error {
            req: Some(r),
            message,
        } if *r == req => panic!("{message}"),
        _ => None,
    });
    assert!(!pid_alive(pid));
    assert_eq!(
        c.unpark(id).unwrap_err(),
        twenty2nd_proto::no_such_session(id)
    );
}

/// `ListTagged` on the wire: one client parks and goes away (an app that quit); a second
/// asks by tag, gets only that tag's parked ids (`List` shows none), kills them, and the
/// process is gone.
#[test]
fn parked_sessions_listed_by_tag_for_another_client() {
    let d = Daemon::start();
    let file = d.home.path().join("p.pid");
    let (x, other) = {
        let mut a = d.client();
        let x = a.spawn(
            spec(
                "/bin/sh",
                &[
                    "-c",
                    &format!("echo $$ > \"{}\"; exec sleep 1000", file.display()),
                ],
                "/r/app-x",
            ),
            SIZE,
        );
        let other = a.spawn(spec("/bin/sleep", &["1000"], "/r/app-y"), SIZE);
        a.park(x, 600).expect("park x");
        a.park(other, 600).expect("park other");
        (x, other)
    };
    let pid = read_pid_file(&file);
    let mut b = d.client();
    assert!(b.list().is_empty(), "parked sessions are not listed");
    let ask = |c: &mut Client, tag: &str| {
        let req = c.req();
        c.send(ClientMsg::ListTagged {
            req,
            tag: tag.into(),
        });
        c.wait_for("TaggedList", |m| match m {
            DaemonMsg::TaggedList { req: r, ids } if *r == req => Some(ids.clone()),
            DaemonMsg::Error {
                req: Some(r),
                message,
            } if *r == req => panic!("{message}"),
            _ => None,
        })
    };
    assert_eq!(ask(&mut b, "/r/app-x"), vec![x]);
    assert_eq!(ask(&mut b, "/r/app-y"), vec![other]);
    assert!(ask(&mut b, "/r/app").is_empty());
    let req = b.req();
    b.send(ClientMsg::KillReq { req, session: x });
    b.wait_for("Killed", |m| match m {
        DaemonMsg::Killed { req: r, .. } if *r == req => Some(()),
        DaemonMsg::Error {
            req: Some(r),
            message,
        } if *r == req => panic!("{message}"),
        _ => None,
    });
    assert!(!pid_alive(pid), "the parked process outlived its kill");
    assert!(ask(&mut b, "/r/app-x").is_empty());
    assert_eq!(ask(&mut b, "/r/app-y"), vec![other]);
    // A live session of the tag is in `TaggedList`. Index 18 (`ListParked` in some dev builds,
    // the full list in 406c8a0) is refused with an error that is not `UNKNOWN_REQUEST`, so
    // every client that sends it stops its delete rather than trust a partial answer.
    let live = b.spawn(spec("/bin/sleep", &["1000"], "/r/app-y"), SIZE);
    assert_eq!(ask(&mut b, "/r/app-y"), vec![other, live]);
    let req = b.req();
    b.send(ClientMsg::ListParked {
        req,
        tag: "/r/app-y".into(),
    });
    let refused = b.wait_for("Error for index 18", |m| match m {
        DaemonMsg::Error {
            req: Some(r),
            message,
        } if *r == req => Some(message.clone()),
        DaemonMsg::ParkedList { req: r, .. } | DaemonMsg::TaggedList { req: r, .. }
            if *r == req =>
        {
            panic!("index 18 must be refused, not answered with a list")
        }
        _ => None,
    });
    assert_ne!(refused, twenty2nd_proto::UNKNOWN_REQUEST);
    b.send(ClientMsg::Kill { session: other });
    b.send(ClientMsg::Kill { session: live });
}

/// A client frame the daemon cannot decode (a request appended after it was built) is skipped,
/// not fatal: an appended variant (index 20 and up, `req` first) is answered
/// `Error { req, UNKNOWN_REQUEST }`; a known variant with broken fields gets no answer. The
/// connection stays open either way.
#[test]
fn undecodable_client_frame_is_skipped_and_answered() {
    use std::io::Write;
    let d = Daemon::start();
    let mut c = d.client();
    let raw = |c: &mut Client, payload: &[u8]| {
        let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(payload);
        c.stream.write_all(&frame).unwrap();
    };
    // Variant 200 (a future request), req 4242 (varint 0x92 0x21), then unknown fields.
    raw(&mut c, &[0xc8, 0x01, 0x92, 0x21, 9, 9, 9]);
    let message = c.wait_for("Error for the unknown request", |m| match m {
        DaemonMsg::Error {
            req: Some(4242),
            message,
        } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(message, twenty2nd_proto::UNKNOWN_REQUEST);
    // `List` (variant 3) whose req is cut off: skipped without an answer.
    raw(&mut c, &[3]);
    // Still connected: a request after both is answered.
    assert!(c.list().is_empty());
    let id = c.spawn(sh("sleep 1000"), SIZE);
    assert_eq!(c.list().len(), 1);
    c.send(ClientMsg::Kill { session: id });
}

#[test]
fn exited_session_park_is_refused_on_the_wire() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(sh("exit 0"), SIZE);
    let start = Instant::now();
    while c.list().iter().all(|s| s.exit.is_none()) {
        assert!(start.elapsed() < TIMEOUT, "never exited");
        std::thread::sleep(Duration::from_millis(20));
    }
    let err = c.park(id, 30).unwrap_err();
    assert!(err.contains("exited"), "{err}");
    assert_eq!(c.list().len(), 1);
}

#[test]
fn input_reaches_child() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.input(id, "hi\r");
    c.attach(id);
    c.wait_screen(id, "hi echoed and printed", |s| {
        row_text(s, 0) == "hi" && row_text(s, 1) == "hi"
    });
}

#[test]
fn resize_reaches_child() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(spec("/bin/sh", &[], "/w"), SIZE);
    let big = Size {
        cols: 100,
        rows: 30,
    };
    c.send(ClientMsg::Resize {
        session: id,
        size: big,
    });
    c.input(id, "stty size\r");
    c.attach(id);
    c.wait_screen(id, "stty size output", |s| {
        s.size == big && screen_text(s).lines().any(|l| l.trim() == "30 100")
    });
    let info = c.list().into_iter().find(|i| i.id == id).unwrap();
    assert_eq!(info.size, big);
}

#[test]
fn exit_is_reported() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(sh("exit 7"), SIZE);
    c.wait_for("exit Info", |m| match m {
        DaemonMsg::Info { info } if info.id == id && info.exit.is_some() => {
            assert_eq!(info.exit, Some(Exit { code: Some(7) }));
            Some(())
        }
        _ => None,
    });
    // An exited session stays listed until it is killed.
    assert_eq!(c.list()[0].exit, Some(Exit { code: Some(7) }));
}

#[test]
fn kill_terminates_process_group() {
    let d = Daemon::start();
    let mut c = d.client();
    let file = d.home.path().join("bg.pid");
    let script = format!("sleep 300 & echo $! > '{}'; wait", file.display());
    let id = c.spawn(sh(&script), SIZE);
    let start = Instant::now();
    let pid: i32 = loop {
        if let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| s.trim().parse().ok())
        {
            break pid;
        }
        assert!(start.elapsed() < TIMEOUT, "background pid never written");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(pid_alive(pid));
    c.send(ClientMsg::Kill { session: id });
    let start = Instant::now();
    while pid_alive(pid) {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "background sleep survived Kill"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Poll a pid file written by a session's child; panics after `TIMEOUT`.
fn read_pid_file(file: &std::path::Path) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(pid) = std::fs::read_to_string(file)
            .ok()
            .and_then(|s| s.trim().parse().ok())
        {
            return pid;
        }
        assert!(start.elapsed() < TIMEOUT, "pid never written");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn assert_gone_within(pid: i32, within: Duration, what: &str) {
    let start = Instant::now();
    while pid_alive(pid) {
        if start.elapsed() > within {
            // Do not leave it behind: we started it.
            // SAFETY: plain syscall on a process this test spawned.
            unsafe { libc::kill(pid, libc::SIGKILL) };
            panic!("{what} survived Kill");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn kill_reaches_hup_ignoring_foreground_job() {
    // With job control the inner shell runs as the PTY's foreground job in its own process
    // group, ignores SIGHUP and execs `sleep`; the outer shell (the leader) dies from SIGHUP.
    let d = Daemon::start();
    let mut c = d.client();
    let file = d.home.path().join("fg.pid");
    let script = format!(
        "set -m; /bin/sh -c 'trap \"\" HUP; echo $$ > \"{}\"; exec sleep 300'",
        file.display()
    );
    let id = c.spawn(sh(&script), SIZE);
    let pid = read_pid_file(&file);
    // Let the inner shell's exec happen.
    std::thread::sleep(Duration::from_millis(200));
    c.send(ClientMsg::Kill { session: id });
    assert_gone_within(pid, Duration::from_secs(3), "HUP-ignoring foreground job");
}

#[test]
fn kill_after_leader_exit_reaches_leftover_group() {
    // The leader exits on its own while a HUP-ignoring background job lives on in its group.
    let d = Daemon::start();
    let mut c = d.client();
    let file = d.home.path().join("bg.pid");
    let script = format!(
        "trap '' HUP; sleep 300 & echo $! > '{}'; exit 0",
        file.display()
    );
    let id = c.spawn(sh(&script), SIZE);
    let pid = read_pid_file(&file);
    c.wait_for("leader exit", |m| match m {
        DaemonMsg::Info { info } if info.id == id && info.exit.is_some() => Some(()),
        _ => None,
    });
    assert!(pid_alive(pid));
    c.send(ClientMsg::Kill { session: id });
    assert_gone_within(pid, Duration::from_secs(3), "leftover background job");
}

#[test]
fn ids_are_never_reused() {
    let d = Daemon::start();
    let mut c = d.client();
    let first = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.send(ClientMsg::Kill { session: first });
    c.wait_for("Removed", |m| {
        matches!(m, DaemonMsg::Removed { session } if *session == first).then_some(())
    });
    let second = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    assert!(second > first, "{second} > {first}");
}

#[test]
fn grid_size_is_clamped_to_what_clients_accept() {
    let d = Daemon::start();
    let mut c = d.client();
    let huge = Size {
        cols: 5000,
        rows: 5000,
    };
    let id = c.spawn(spec("/bin/cat", &[], "/w"), huge);
    let max = Size {
        cols: 1000,
        rows: 500,
    };
    assert_eq!(c.list()[0].size, max);
    c.attach(id);
    c.wait_screen(id, "clamped full screen", |s| s.size == max);
    c.send(ClientMsg::Resize {
        session: id,
        size: Size { cols: 0, rows: 0 },
    });
    let min = Size { cols: 2, rows: 1 };
    c.wait_screen(id, "clamped minimum screen", |s| s.size == min);
    assert_eq!(c.list()[0].size, min);
}

// ---------------------------------------------------------------------------------------
// A3: attach and screen push

#[test]
fn attach_sends_full_screen_then_diffs() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.attach(id);
    c.wait_for("first screen", |m| {
        matches!(m, DaemonMsg::Screen { session, .. } if *session == id).then_some(())
    });
    assert!(c.updates[0].1.full, "first update must be full");
    assert_eq!(c.updates[0].1.rows.len(), SIZE.rows as usize);
    c.input(id, "hello\r");
    c.wait_screen(id, "hello echoed and printed", |s| {
        row_text(s, 0) == "hello" && row_text(s, 1) == "hello"
    });
    assert!(c.updates.len() >= 2);
    for (_, u) in &c.updates[1..] {
        assert!(!u.full, "later updates are diffs");
        assert!(u.rows.len() <= 2, "diff carried {} rows", u.rows.len());
    }
}

#[test]
fn two_clients_see_same_session() {
    let d = Daemon::start();
    let mut a = d.client();
    let mut b = d.client();
    let id = a.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    a.attach(id);
    b.attach(id);
    a.input(id, "abc\r");
    a.wait_screen(id, "abc in a", |s| row_text(s, 1) == "abc");
    b.wait_screen(id, "abc in b", |s| row_text(s, 1) == "abc");
    let start = Instant::now();
    while a.screen(id) != b.screen(id) {
        assert!(start.elapsed() < TIMEOUT, "mirrors never converged");
        a.recv(Duration::from_millis(20));
        b.recv(Duration::from_millis(20));
    }
}

#[test]
fn detach_stops_updates() {
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(
        sh("i=0; while :; do i=$((i+1)); echo tick $i; sleep 0.05; done"),
        SIZE,
    );
    c.attach(id);
    c.wait_screen(id, "ticks", |s| screen_text(s).contains("tick 3"));
    c.send(ClientMsg::Detach { session: id });
    // Frames written before the daemon handled Detach may still be in flight; the reply to a
    // later List is written after it, so nothing for this session may follow that reply.
    let _ = c.list();
    let late: Vec<DaemonMsg> = c
        .drain(Duration::from_millis(500))
        .into_iter()
        .filter(|m| matches!(m, DaemonMsg::Screen { .. }))
        .collect();
    assert!(late.is_empty(), "{} screen frames after Detach", late.len());
    // The session kept running.
    c.attach(id);
    let full = c.wait_for("screen after re-attach", |m| match m {
        DaemonMsg::Screen { update, .. } => Some(update.full),
        _ => None,
    });
    assert!(full, "re-attach starts with a full screen");
}

#[test]
fn stalled_client_does_not_block_session() {
    let d = Daemon::start();
    let mut y = d.client();
    let id = y.spawn(sh("read x; yes | head -200000; echo done"), SIZE);
    y.attach(id);
    // X attaches and never reads a byte.
    let mut x = raw_hello(&d.paths(), PROTOCOL_VERSION);
    write_frame(&mut x, &ClientMsg::Attach { session: id }).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let start = Instant::now();
    y.input(id, "\r");
    y.wait_for("child exit", |m| match m {
        DaemonMsg::Info { info } if info.id == id && info.exit.is_some() => Some(()),
        _ => None,
    });
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "child took {:?} to exit",
        start.elapsed()
    );
    y.wait_screen(id, "done after the flood", |s| {
        screen_text(s).lines().any(|l| l == "done")
    });
    drop(x);
}

// ---------------------------------------------------------------------------------------
// I1: agent status

/// A fake `claude` (the probe classifies by executable name): prints dots for 2 s, rings
/// the bell, then idles. `dir` must live under /tmp.
fn fake_claude(dir: &std::path::Path) -> SpawnSpec {
    let script = dir.join("claude");
    std::fs::write(
        &script,
        "#!/bin/sh\ni=0\nwhile [ $i -lt 20 ]; do printf .; sleep 0.1; i=$((i+1)); done\nprintf '\\a'\nsleep 30\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    spec(script.to_str().unwrap(), &[], "/w")
}

fn tmp_dir() -> TempDir {
    tempfile::Builder::new()
        .prefix("t22-i1-")
        .tempdir_in("/tmp")
        .unwrap()
}

#[test]
fn daemon_reports_agent_running_then_waiting() {
    use twenty2nd_proto::{AgentKind, AgentState};
    let dir = tmp_dir();
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(fake_claude(dir.path()), SIZE);
    // No attach: status changes must reach clients as Info events on their own.
    c.wait_for("Claude running", |m| match m {
        DaemonMsg::Info { info }
            if info.id == id
                && info.status.agent == Some(AgentKind::Claude)
                && info.status.state == AgentState::Running =>
        {
            Some(())
        }
        _ => None,
    });
    c.wait_for("Claude waiting with attention", |m| match m {
        DaemonMsg::Info { info }
            if info.id == id
                && info.status.state == AgentState::Waiting
                && info.status.attention =>
        {
            Some(())
        }
        _ => None,
    });
    let listed = c.list();
    assert_eq!(listed[0].status.agent, Some(AgentKind::Claude));
    assert_eq!(listed[0].status.state, AgentState::Waiting);
}

#[test]
fn status_change_sent_once() {
    use twenty2nd_proto::{AgentKind, AgentState};
    let dir = tmp_dir();
    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(fake_claude(dir.path()), SIZE);
    c.wait_for("Claude waiting with attention", |m| match m {
        DaemonMsg::Info { info }
            if info.id == id
                && info.status.agent == Some(AgentKind::Claude)
                && info.status.state == AgentState::Waiting
                && info.status.attention =>
        {
            Some(())
        }
        _ => None,
    });
    // Stable now (script sleeps): no further Info frames for it.
    let infos: Vec<_> = c
        .drain(Duration::from_secs(2))
        .into_iter()
        .filter(|m| matches!(m, DaemonMsg::Info { info } if info.id == id))
        .collect();
    assert!(infos.is_empty(), "duplicate Info frames: {infos:?}");
}

/// A connection whose first frame is `HookReport` (sent by the client helper the hook uses) is
/// accepted on `daemon.sock`, gets nothing back and is closed; it never becomes a client, and
/// the daemon goes on serving. A raw `HookReport` reads back as a clean close with no bytes.
#[test]
fn hello_less_hook_frame_is_accepted_only_as_first_frame() {
    use twenty2nd_proto::{HookReportBody, HookToken};
    let d = Daemon::start();
    let token = HookToken::from_bytes([1; 16]);
    twenty2nd_client::hook::send_report(
        &d.paths().socket(),
        &token,
        "state=working",
        Duration::from_secs(1),
    )
    .expect("hook report sent");

    let mut s = UnixStream::connect(d.paths().socket()).expect("connect");
    write_frame(
        &mut s,
        &ClientMsg::HookReport {
            token,
            report: HookReportBody::new("state=done").unwrap(),
        },
    )
    .expect("hook frame");
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    assert!(
        matches!(
            read_frame::<DaemonMsg>(&mut s, MAX_FRAME),
            Err(twenty2nd_proto::frame::FrameError::Closed)
        ),
        "no Welcome, no reply, then closed"
    );

    // Any other first frame is still refused.
    let mut s = UnixStream::connect(d.paths().socket()).expect("connect");
    write_frame(&mut s, &ClientMsg::List { req: 1 }).expect("list");
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    match read_frame::<DaemonMsg>(&mut s, MAX_FRAME).expect("error frame") {
        DaemonMsg::Error { req: None, message } => assert_eq!(message, "expected Hello"),
        other => panic!("expected Error, got {other:?}"),
    }

    // After `Hello`, a `HookReport` is refused and the client connection stays usable.
    let mut c = d.client();
    c.send(ClientMsg::HookReport {
        token,
        report: HookReportBody::new("state=done").unwrap(),
    });
    c.wait_for("hook refusal", |m| match m {
        DaemonMsg::Error { req: None, message } if message.contains("first frame") => Some(()),
        _ => None,
    });
    assert!(c.list().is_empty());
}

/// Run `22nd-daemon hook <args>` with `stdin` and exactly the given hook env (the inherited
/// `TWENTY2ND_HOOK_*` are removed). Returns (status, stdout, stderr, wall time).
fn run_hook(
    args: &[&str],
    stdin: &[u8],
    env: &[(&str, &std::ffi::OsStr)],
) -> (ExitStatus, Vec<u8>, Vec<u8>, Duration) {
    use std::io::Write;
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    // A data root that must never be created: the hook touches nothing on disk.
    let home = temp_home();
    let root = home.path().join("never");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_22nd-daemon"));
    cmd.arg("hook")
        .args(args)
        .env("TWENTY2ND_HOME", &root)
        .env_remove(HOOK_SOCKET_ENV)
        .env_remove(HOOK_TOKEN_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let start = Instant::now();
    let mut child = cmd.spawn().expect("spawn hook");
    // The hook always reads or drains stdin to its end: the whole write must succeed (an agent
    // would see EPIPE otherwise).
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin)
        .expect("the hook took the whole event");
    let out = child.wait_with_output().expect("hook output");
    let took = start.elapsed();
    assert!(!root.exists(), "the hook created the data root");
    (out.status, out.stdout, out.stderr, took)
}

fn assert_silent_zero(
    what: &str,
    (status, out, err, took): (ExitStatus, Vec<u8>, Vec<u8>, Duration),
) {
    assert!(status.success(), "{what}: status {status:?}");
    assert!(out.is_empty(), "{what}: stdout {out:?}");
    assert!(err.is_empty(), "{what}: stderr {err:?}");
    assert!(took < Duration::from_secs(1), "{what}: took {took:?}");
}

#[test]
fn hook_subcommand_is_silent_and_exits_zero() {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    let token = twenty2nd_proto::HookToken::from_bytes([7; 16]).to_hex();
    let dir = temp_home();
    let missing = dir.path().join("no-daemon.sock");
    let event = br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#;
    let full_env = [
        (HOOK_SOCKET_ENV, missing.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new(&token)),
    ];

    assert_silent_zero(
        "no env, garbage",
        run_hook(&["claude"], b"\x00garbage\xff", &[]),
    );
    assert_silent_zero("no env, event", run_hook(&["claude"], event, &[]));
    assert_silent_zero("no args", run_hook(&[], event, &full_env));
    assert_silent_zero("unknown tool", run_hook(&["vim"], event, &full_env));
    assert_silent_zero(
        "garbage, daemon down",
        run_hook(&["claude"], b"\x00garbage\xff", &full_env),
    );
    assert_silent_zero(
        "event, daemon down",
        run_hook(&["claude"], event, &full_env),
    );
    assert_silent_zero(
        "oversized stdin",
        run_hook(&["claude"], &vec![b' '; 200_000], &full_env),
    );
    assert_silent_zero(
        "codex, daemon down",
        run_hook(
            &["codex", r#"{"type":"agent-turn-complete"}"#],
            b"",
            &full_env,
        ),
    );
    let bad_token = [
        (HOOK_SOCKET_ENV, missing.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new("not-a-token")),
    ];
    assert_silent_zero("bad token", run_hook(&["claude"], event, &bad_token));
}

#[test]
fn hook_subcommand_sends_one_report_frame() {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    use twenty2nd_proto::HookToken;
    use twenty2nd_term::program::{parse_report, BlockKind, ProgramState, Report};

    let dir = temp_home();
    let sock = dir.path().join("hook.sock");
    let listener = UnixListener::bind(&sock).expect("bind");
    let token = HookToken::from_bytes([0xa5; 16]);
    let hex = token.to_hex();
    let env = [
        (HOOK_SOCKET_ENV, sock.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new(&hex)),
    ];
    let receive = |listener: &UnixListener| {
        let (mut s, _) = listener.accept().expect("accept");
        // macOS refuses socket options (EINVAL) once the peer has closed; the hook has exited
        // by now, so its frame is already buffered and the read cannot hang.
        let _ = s.set_read_timeout(Some(TIMEOUT));
        let msg = read_frame::<ClientMsg>(&mut s, MAX_FRAME).expect("hook frame");
        assert!(
            matches!(
                read_frame::<ClientMsg>(&mut s, MAX_FRAME),
                Err(twenty2nd_proto::frame::FrameError::Closed)
            ),
            "exactly one frame, then closed"
        );
        match msg {
            ClientMsg::HookReport { token: got, report } => {
                assert_eq!(got, token);
                parse_report(report.as_str()).expect("report parses")
            }
            other => panic!("expected HookReport, got {other:?}"),
        }
    };

    let (status, out, err, took) = run_hook(
        &["claude"],
        br#"{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
        &env,
    );
    assert_silent_zero("claude permission", (status, out, err, took));
    match receive(&listener) {
        Report::Set(rec) => {
            assert_eq!(rec.state, ProgramState::Blocked);
            assert_eq!(rec.kind, Some(BlockKind::Permission));
            assert_eq!(rec.app.as_deref(), Some("claude"));
            assert_eq!(rec.msg.as_deref(), Some("Allow Bash?"));
        }
        other => panic!("expected Set, got {other:?}"),
    }

    // The optional event argument names the event; Codex reads its JSON from argv.
    assert_silent_zero(
        "claude event arg",
        run_hook(&["claude", "SessionEnd"], b"{}", &env),
    );
    assert_eq!(receive(&listener), Report::Clear { id: None });
    assert_silent_zero(
        "codex notify",
        run_hook(
            &["codex", r#"{"type":"agent-turn-complete","thread-id":"t"}"#],
            b"",
            &env,
        ),
    );
    match receive(&listener) {
        Report::Set(rec) => {
            assert_eq!(rec.state, ProgramState::Done);
            assert_eq!(rec.app.as_deref(), Some("codex"));
        }
        other => panic!("expected Set, got {other:?}"),
    }

    // An event that reports nothing (idle_prompt) never connects.
    assert_silent_zero(
        "idle prompt",
        run_hook(
            &["claude"],
            br#"{"hook_event_name":"Notification","notification_type":"idle_prompt","message":"m"}"#,
            &env,
        ),
    );
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err(), "idle_prompt must not connect");
}

#[test]
fn hook_subcommand_reports_to_a_running_daemon() {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    let d = Daemon::start();
    let socket = d.paths().socket();
    let hex = twenty2nd_proto::HookToken::from_bytes([3; 16]).to_hex();
    let env = [
        (HOOK_SOCKET_ENV, socket.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new(&hex)),
    ];
    assert_silent_zero(
        "real daemon",
        run_hook(&["claude"], br#"{"hook_event_name":"Stop"}"#, &env),
    );
    // The daemon is unaffected and still serves clients.
    assert!(d.client().list().is_empty());
}

#[test]
fn hook_subcommand_drains_a_large_event() {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    // A PostToolUse with a tool response far larger than a pipe buffer and the parse cap.
    let event = format!(
        r#"{{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_response":"{}"}}"#,
        "x".repeat(200_000)
    );
    let dir = temp_home();
    let sock = dir.path().join("hook.sock");
    let listener = UnixListener::bind(&sock).expect("bind");
    let hex = twenty2nd_proto::HookToken::from_bytes([9; 16]).to_hex();
    let env = [
        (HOOK_SOCKET_ENV, sock.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new(&hex)),
    ];
    assert_silent_zero("200 KB, env", run_hook(&["claude"], event.as_bytes(), &env));
    // Over the parse cap: drained, but nothing is reported.
    listener.set_nonblocking(true).unwrap();
    assert!(
        listener.accept().is_err(),
        "an oversized event must not report"
    );
    assert_silent_zero(
        "200 KB, no env",
        run_hook(&["claude"], event.as_bytes(), &[]),
    );
    let bad = [
        (HOOK_SOCKET_ENV, sock.as_os_str()),
        (HOOK_TOKEN_ENV, std::ffi::OsStr::new("zz")),
    ];
    assert_silent_zero(
        "200 KB, bad token",
        run_hook(&["claude"], event.as_bytes(), &bad),
    );
    assert_silent_zero("200 KB, no args", run_hook(&[], event.as_bytes(), &env));
    assert_silent_zero(
        "200 KB, codex",
        run_hook(&["codex", r#"{"type":"x"}"#], event.as_bytes(), &env),
    );
}

#[test]
fn hook_subcommand_gives_up_on_stdin_that_never_ends() {
    use std::io::Write;
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    let dir = temp_home();
    let sock = dir.path().join("hook.sock");
    let listener = UnixListener::bind(&sock).expect("bind");
    let hex = twenty2nd_proto::HookToken::from_bytes([9; 16]).to_hex();
    for env in [true, false] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_22nd-daemon"));
        cmd.args(["hook", "claude"])
            .env("TWENTY2ND_HOME", dir.path().join("never"))
            .env_remove(HOOK_SOCKET_ENV)
            .env_remove(HOOK_TOKEN_ENV)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if env {
            cmd.env(HOOK_SOCKET_ENV, &sock).env(HOOK_TOKEN_ENV, &hex);
        }
        let start = Instant::now();
        let mut child = cmd.spawn().expect("spawn hook");
        let mut stdin = child.stdin.take().expect("stdin");
        stdin
            .write_all(br#"{"hook_event_name":"Stop""#)
            .expect("partial event");
        // Keep stdin open: the hook must give up on its own.
        let status = wait_exit(&mut child, Duration::from_secs(5)).expect("hook exits");
        let took = start.elapsed();
        drop(stdin);
        let out = child.wait_with_output().expect("output");
        assert!(status.success(), "env {env}: {status:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "env {env}");
        // The hook gives stdin 700 ms (about 0.70 s alone); the slack is process start under
        // parallel test load. The budget is 1 s plus start.
        assert!(
            took < Duration::from_millis(1500),
            "env {env}: took {took:?}"
        );
    }
    listener.set_nonblocking(true).unwrap();
    assert!(
        listener.accept().is_err(),
        "an unfinished event must not report"
    );
    assert!(!dir.path().join("never").exists());
}

#[test]
fn hook_subcommand_with_a_non_socket_path_is_silent() {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    let dir = temp_home();
    let file = dir.path().join("plain-file");
    std::fs::write(&file, b"not a socket").unwrap();
    let hex = twenty2nd_proto::HookToken::from_bytes([9; 16]).to_hex();
    for path in [file.as_path(), dir.path()] {
        let env = [
            (HOOK_SOCKET_ENV, path.as_os_str()),
            (HOOK_TOKEN_ENV, std::ffi::OsStr::new(&hex)),
        ];
        assert_silent_zero(
            "non-socket",
            run_hook(&["claude"], br#"{"hook_event_name":"Stop"}"#, &env),
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"not a socket");
}

// ---------------------------------------------------------------------------------------
// S7: program reports and notices

/// A session that asked for hooks (`TWENTY2ND_AGENT_HOOKS` in its env) has the hook socket
/// and token in its environment; print them so the test can play the hook.
fn hooked_session(c: &mut Client) -> (SessionId, String, String) {
    let mut s =
        sh("echo \"S=[$TWENTY2ND_HOOK_SOCKET]\"; echo \"T=[$TWENTY2ND_HOOK_TOKEN]\"; exec cat");
    s.command.env.push((
        "TWENTY2ND_AGENT_HOOKS".into(),
        "/x/claude-settings.json".into(),
    ));
    let id = c.spawn(s, SIZE);
    c.attach(id);
    c.wait_screen(id, "token printed", |s| row_text(s, 1).ends_with(']'));
    let scr = c.screen(id).unwrap();
    let field = |row: usize| {
        let t = row_text(scr, row);
        t[3..t.len() - 1].to_owned()
    };
    (id, field(0), field(1))
}

fn wait_report(c: &mut Client, id: SessionId) -> twenty2nd_proto::SessionReport {
    c.wait_for("Report", |m| match m {
        DaemonMsg::Report { session, report } if *session == id => Some(report.clone()),
        _ => None,
    })
}

#[test]
fn client_sees_report_after_attach_and_change() {
    use twenty2nd_client::hook::send_report;
    use twenty2nd_proto::{BlockKind, HookToken, ProgramState};

    let d = Daemon::start();
    let mut a = d.client();
    let (id, socket, hex) = hooked_session(&mut a);
    assert_eq!(PathBuf::from(&socket), d.paths().socket());
    let token = HookToken::from_hex(&hex).expect("32 hex digits");

    // A session that did not ask for hooks gets neither variable.
    let plain = a.spawn(
        sh("echo \"S=[$TWENTY2ND_HOOK_SOCKET] T=[$TWENTY2ND_HOOK_TOKEN]\"; exec cat"),
        SIZE,
    );
    a.attach(plain);
    a.wait_screen(plain, "plain env", |s| row_text(s, 0) == "S=[] T=[]");

    // Change: the hook's report reaches the attached client.
    send_report(
        socket.as_ref(),
        &token,
        "state=working:app=claude",
        Duration::from_secs(1),
    )
    .unwrap();
    let r = wait_report(&mut a, id);
    let p = r.program.expect("program");
    assert_eq!(p.state, ProgramState::Working);
    assert_eq!(p.app.as_deref(), Some("claude"));

    // Attach: a second client gets the latest report at once, after it knows the session.
    let mut b = d.client();
    let listed = b.list();
    assert!(listed.iter().any(|s| s.id == id));
    b.attach(id);
    assert_eq!(
        wait_report(&mut b, id).program.map(|p| p.state),
        Some(ProgramState::Working)
    );

    // A third client that only lists, never attaches: reports go to every client.
    let mut lister = d.client();
    assert!(lister.list().iter().any(|s| s.id == id));

    // Another change reaches all three.
    send_report(
        socket.as_ref(),
        &token,
        "state=blocked:kind=permission:msg=QWxsb3cgQmFzaD8=",
        Duration::from_secs(1),
    )
    .unwrap();
    for c in [&mut a, &mut b, &mut lister] {
        // An earlier report may still be in flight (a report is the latest when it was sent).
        let p = c.wait_for("Blocked report", |m| match m {
            DaemonMsg::Report { session, report } if *session == id => report
                .program
                .clone()
                .filter(|p| p.state == ProgramState::Blocked),
            _ => None,
        });
        assert_eq!(p.kind, Some(BlockKind::Permission));
        assert_eq!(p.msg.as_deref(), Some("Allow Bash?"));
    }

    // A wrong token changes nothing.
    send_report(
        socket.as_ref(),
        &HookToken::from_bytes([7; 16]),
        "state=done",
        Duration::from_secs(1),
    )
    .unwrap();
    let stray = a.drain(Duration::from_millis(600));
    assert!(
        !stray
            .iter()
            .any(|m| matches!(m, DaemonMsg::Report { session, .. } if *session == id)),
        "{stray:?}"
    );
    assert_eq!(a.list().len(), 2);
}

/// S9 end to end: a real daemon spawns a shell that asked for hooks (`TWENTY2ND_AGENT_HOOKS`);
/// `claude` there is 22nd's shim, which puts `--settings <claude-settings.json>` first; the fake
/// agent runs the settings file's own hook command (`22nd-daemon hook claude`) with each event
/// on stdin, and the client sees Working, then Blocked (permission), then Done. Temp data root
/// and HOME only; nothing reads or writes the owner's `~/.claude`.
#[test]
fn shim_hooks_reach_the_client_working_blocked_done() {
    use twenty2nd_accounts::hooks::{claude_settings_path, install_hooks};
    use twenty2nd_accounts::shim::install_shims;
    use twenty2nd_accounts::Layout;
    use twenty2nd_proto::{BlockKind, ProgramState};

    let d = Daemon::start();
    let layout = Layout::new(d.paths().root);
    install_shims(&layout).unwrap();
    let hook_exe = PathBuf::from(env!("CARGO_BIN_EXE_22nd-daemon"));
    install_hooks(&layout, &hook_exe).unwrap();

    let dir = tmp_dir();
    let real = dir.path().join("real");
    let go = dir.path().join("go");
    let home = dir.path().join("home");
    for p in [&real, &go, &home] {
        std::fs::create_dir_all(p).unwrap();
    }
    // The fake agent: checks the shim's flag, then plays Claude Code running the settings
    // file's hook command for three events, each once the test saw the previous report.
    let agent = real.join("claude");
    std::fs::write(
        &agent,
        r#"#!/bin/sh
[ "$1" = --settings ] && [ -f "$2" ] || { echo "NO-SETTINGS"; exec cat; }
echo "ARG1=$1"
cmd=$(/usr/bin/sed -n 's/^ *"command": "\(.*\)",$/\1/p' "$2" | /usr/bin/head -n 1)
step() {
  printf '%s' "$2" | eval "$cmd"
  echo "SENT-$1"
  while [ ! -e "$GO/$1" ]; do sleep 0.05; done
}
step 1 '{"hook_event_name":"UserPromptSubmit","session_id":"s"}'
step 2 '{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{}}'
step 3 '{"hook_event_name":"Stop"}'
echo "AGENT-DONE"
exec cat
"#,
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut s = sh("claude");
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        layout.bin_dir().display(),
        real.display()
    );
    let settings = claude_settings_path(&layout).display().to_string();
    s.command.env.extend([
        ("PATH".to_owned(), path),
        ("HOME".to_owned(), home.display().to_string()),
        ("GO".to_owned(), go.display().to_string()),
        ("TWENTY2ND_AGENT_HOOKS".to_owned(), settings),
    ]);
    s.command.env_remove.extend([
        "CLAUDE_CONFIG_DIR".to_owned(),
        "TWENTY2ND_CLAUDE_ACCOUNT".to_owned(),
    ]);

    let mut c = d.client();
    let id = c.spawn(s, SIZE);
    c.attach(id);
    c.wait_screen(id, "the shim added --settings", |scr| {
        let t = screen_text(scr);
        assert!(!t.contains("NO-SETTINGS"), "{t}");
        t.contains("ARG1=--settings")
    });

    let wait_state = |c: &mut Client, want: ProgramState| {
        c.wait_for("hook report", |m| match m {
            DaemonMsg::Report { session, report } if *session == id => {
                report.program.clone().filter(|p| p.state == want)
            }
            _ => None,
        })
    };
    let p = wait_state(&mut c, ProgramState::Working);
    assert_eq!(p.app.as_deref(), Some("claude"));
    std::fs::write(go.join("1"), b"").unwrap();
    let p = wait_state(&mut c, ProgramState::Blocked);
    assert_eq!(p.kind, Some(BlockKind::Permission));
    assert_eq!(p.msg.as_deref(), Some("Allow Bash?"));
    std::fs::write(go.join("2"), b"").unwrap();
    wait_state(&mut c, ProgramState::Done);
    std::fs::write(go.join("3"), b"").unwrap();
    c.wait_screen(id, "agent finished", |scr| {
        screen_text(scr).contains("AGENT-DONE")
    });
    // The hook printed nothing into the terminal, and no owner config appeared.
    let text = screen_text(c.screen(id).unwrap());
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        lines,
        [
            "ARG1=--settings",
            "SENT-1",
            "SENT-2",
            "SENT-3",
            "AGENT-DONE"
        ],
        "{text}"
    );
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
}

/// Terminal-scanned reports and notices (OSC 7501 / 9) reach clients, bounded.
#[test]
fn terminal_report_and_notices_reach_client_bounded() {
    use twenty2nd_proto::ProgramState;

    let d = Daemon::start();
    let mut c = d.client();
    let id = c.spawn(
        sh("printf '\\033]7501;state=working\\033\\\\'; \
            i=0; while [ $i -lt 20 ]; do printf '\\033]9;n%s\\007' $i; i=$((i+1)); done; \
            exec cat"),
        SIZE,
    );
    c.attach(id);
    let msgs = c.drain(Duration::from_secs(2));
    let working = msgs.iter().any(|m| {
        matches!(m, DaemonMsg::Report { session, report }
            if *session == id
                && report.program.as_ref().map(|p| p.state) == Some(ProgramState::Working))
    });
    assert!(working, "no Working report: {msgs:?}");
    let notices = msgs
        .iter()
        .filter(|m| matches!(m, DaemonMsg::Notice { session, .. } if *session == id))
        .count();
    // The session keeps at most 8, a connection queues at most 8.
    assert!((1..=8).contains(&notices), "{notices}");
}

/// F6: a port the session's shell listens on reaches an attached client as `Ports` (within a
/// poll); a client attaching later gets the current set at once.
#[cfg(target_os = "macos")]
#[test]
fn listening_port_reaches_attached_clients() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let d = Daemon::start();
    let mut a = d.client();
    let id = a.spawn(sh(&format!("nc -l 127.0.0.1 {port}; sleep 30")), SIZE);
    a.attach(id);
    a.wait_for("Ports with the listener", |m| match m {
        DaemonMsg::Ports { session, ports } if *session == id && *ports == [port] => Some(()),
        _ => None,
    });
    let mut b = d.client();
    assert!(b.list().iter().any(|s| s.id == id));
    b.attach(id);
    let got = b.wait_for("Ports on attach", |m| match m {
        DaemonMsg::Ports { session, ports } if *session == id => Some(ports.clone()),
        _ => None,
    });
    assert_eq!(got, vec![port]);
}
