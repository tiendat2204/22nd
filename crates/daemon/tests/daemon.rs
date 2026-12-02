//! End-to-end tests of the `22nd-daemon` binary over its Unix socket (raw frames).

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{ClientMsg, DaemonMsg, PROTOCOL_VERSION};

const TIMEOUT: Duration = Duration::from_secs(5);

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
        self.rx.recv_timeout(timeout).ok()
    }

    #[allow(dead_code)] // used from Task A2 on
    /// Next message for which `f` returns `Some`; other messages go to `skip`.
    fn wait_for<T>(&mut self, what: &str, mut f: impl FnMut(&DaemonMsg) -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(msg) => {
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
            if let DaemonMsg::Sessions { req: r, sessions } = msg {
                if r == req {
                    return Some(sessions);
                }
            }
        }
        None
    }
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
            assert_eq!(protocol, 1);
            assert!(!build.is_empty());
            assert_eq!(pid, d.pid());
        }
        other => panic!("expected Welcome, got {other:?}"),
    }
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
            assert!(message.contains("daemon 1, client 999"), "{message}");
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
