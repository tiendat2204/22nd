//! Upgrade takeover: a new `22nd-daemon --takeover` adopts every live PTY from the running
//! daemon. Children are never signalled and keep their ids, screens and output.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::collections::{HashMap, HashSet};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::{Backend, ConnectionState};
use twenty2nd_proto::build_id::build_id;
use twenty2nd_proto::frame::{decode_payload, read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{
    apply, ClientMsg, DaemonMsg, HandoffMsg, SessionId, SessionInfo, SpawnSpec, HANDOFF_VERSION,
    PROTOCOL_VERSION,
};
use twenty2nd_term::{CommandSpec, EngineKind, Screen, Size};

const TIMEOUT: Duration = Duration::from_secs(5);
const SIZE: Size = Size { cols: 80, rows: 24 };
/// Handoff step timeout override (ms), read by the daemon.
const STEP_ENV: &str = "TWENTY2ND_HANDOFF_STEP_MS";
/// How long the old daemon waits for a refused peer to hang up before killing it (ms).
const GRACE_ENV: &str = "TWENTY2ND_HANDOFF_PEER_GRACE_MS";
/// `3` makes a (debug) daemon speak handoff 3 only, on both sides: a previous release's.
const ADVERTISE_HANDOFF_ENV: &str = "TWENTY2ND_ADVERTISE_HANDOFF";
/// The engine of a daemon's new sessions (`alacritty` or `ghostty`); adopted ones keep theirs.
const ENGINE_ENV: &str = "TWENTY2ND_ENGINE";

fn daemon_exe() -> &'static str {
    env!("CARGO_BIN_EXE_22nd-daemon")
}

/// A temp home under `/tmp` plus every process a test starts in it. On drop: sessions are
/// killed through whichever daemon answers, then every recorded child process group, then
/// every daemon. Declare it before any client so clients are dropped first.
struct Home {
    dir: TempDir,
    daemons: Vec<Child>,
    /// Files a child wrote its pid into (`echo $$ > F`).
    pid_files: Vec<PathBuf>,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::Builder::new()
            .prefix("22nd-h-")
            .tempdir_in("/tmp")
            .expect("temp dir");
        Home {
            dir,
            daemons: Vec::new(),
            pid_files: Vec::new(),
        }
    }

    fn paths(&self) -> Paths {
        Paths {
            root: self.dir.path().to_path_buf(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn pid_file(&mut self, name: &str) -> PathBuf {
        let f = self.file(name);
        self.pid_files.push(f.clone());
        f
    }

    fn cmd(&self, exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.env("TWENTY2ND_HOME", self.dir.path())
            .env_remove("TWENTY2ND_IDLE_EXIT_SECS")
            .env_remove(STEP_ENV)
            .env_remove(GRACE_ENV)
            .env_remove(ADVERTISE_HANDOFF_ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }

    /// Start a plain daemon and wait for its socket. Returns its index in `daemons`.
    fn start(&mut self) -> usize {
        let child = self.cmd(Path::new(daemon_exe())).spawn().expect("spawn");
        self.daemons.push(child);
        wait_socket(&self.paths());
        self.daemons.len() - 1
    }

    /// [`start`](Self::start) with extra environment variables.
    fn start_with(&mut self, env: &[(&str, &str)]) -> usize {
        let mut cmd = self.cmd(Path::new(daemon_exe()));
        cmd.envs(env.iter().copied());
        self.daemons.push(cmd.spawn().expect("spawn"));
        wait_socket(&self.paths());
        self.daemons.len() - 1
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.paths().daemon_log()).unwrap_or_default()
    }

    /// Start `22nd-daemon --takeover`. Returns its index in `daemons`.
    fn takeover(&mut self) -> usize {
        self.takeover_with(&[])
    }

    /// [`takeover`](Self::takeover) with extra environment variables.
    fn takeover_with(&mut self, env: &[(&str, &str)]) -> usize {
        let child = self
            .cmd(Path::new(daemon_exe()))
            .arg("--takeover")
            .envs(env.iter().copied())
            .spawn()
            .expect("spawn takeover");
        self.daemons.push(child);
        self.daemons.len() - 1
    }

    fn pid(&self, i: usize) -> u32 {
        self.daemons[i].id()
    }

    fn wait_exit(&mut self, i: usize, within: Duration) -> Option<ExitStatus> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.daemons[i].try_wait().expect("try_wait") {
                return Some(status);
            }
            if start.elapsed() > within {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn running(&mut self, i: usize) -> bool {
        matches!(self.daemons[i].try_wait(), Ok(None))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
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
        for f in &self.pid_files {
            if let Some(pid) = read_pid(f) {
                // The child's own process group (portable-pty makes it a session leader).
                // SAFETY: signalling a process group this test started.
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
            }
        }
        for d in &mut self.daemons {
            if let Ok(None) = d.try_wait() {
                let _ = d.kill();
            }
            let _ = d.wait();
        }
    }
}

fn wait_socket(paths: &Paths) {
    let start = Instant::now();
    while UnixStream::connect(paths.socket()).is_err() {
        assert!(start.elapsed() < TIMEOUT, "daemon socket never came up");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read_pid(f: &Path) -> Option<i32> {
    std::fs::read_to_string(f).ok()?.trim().parse().ok()
}

fn wait_pid(f: &Path) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(pid) = read_pid(f) {
            return pid;
        }
        assert!(start.elapsed() < TIMEOUT, "child never wrote its pid");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// A protocol client whose frames are read on a background thread.
struct Client {
    stream: UnixStream,
    rx: Receiver<DaemonMsg>,
    next_req: u32,
    mirrors: HashMap<SessionId, Option<Screen>>,
    pid: u32,
    epoch: u64,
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
            pid: 0,
            epoch: 0,
        };
        match c.recv(TIMEOUT) {
            Some(DaemonMsg::Welcome { pid, .. }) => c.pid = pid,
            other => return Err(format!("expected Welcome, got {other:?}")),
        }
        match c.recv(TIMEOUT) {
            Some(DaemonMsg::Epoch { epoch }) => c.epoch = epoch,
            other => return Err(format!("expected Epoch, got {other:?}")),
        }
        Ok(c)
    }

    /// Connect, retrying while a takeover is finishing.
    fn connect(paths: &Paths) -> Client {
        let start = Instant::now();
        loop {
            match Client::try_connect(paths) {
                Ok(c) => return c,
                Err(e) => {
                    assert!(start.elapsed() < TIMEOUT, "client connect: {e}");
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    fn send(&mut self, msg: ClientMsg) {
        let _ = write_frame(&mut self.stream, &msg);
    }

    fn recv(&mut self, timeout: Duration) -> Option<DaemonMsg> {
        let msg = self.rx.recv_timeout(timeout).ok()?;
        if let DaemonMsg::Screen { session, update } = &msg {
            let slot = self.mirrors.entry(*session).or_default();
            apply(slot, update.clone()).expect("apply screen update");
        }
        Some(msg)
    }

    fn req(&mut self) -> u32 {
        let r = self.next_req;
        self.next_req += 1;
        r
    }

    fn try_list(&mut self) -> Option<Vec<SessionInfo>> {
        let req = self.req();
        write_frame(&mut self.stream, &ClientMsg::List { req }).ok()?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            if let Some(DaemonMsg::Sessions { req: r, sessions }) = self.recv(left) {
                if r == req {
                    return Some(sessions);
                }
            }
        }
    }

    fn list(&mut self) -> Vec<SessionInfo> {
        self.try_list().expect("list")
    }

    fn spawn(&mut self, spec: SpawnSpec, size: Size) -> SessionId {
        let req = self.req();
        self.send(ClientMsg::Spawn { req, spec, size });
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for Spawned");
            match self.recv(left) {
                Some(DaemonMsg::Spawned { req: r, session }) if r == req => return session,
                Some(DaemonMsg::Error {
                    req: Some(r),
                    message,
                }) if r == req => panic!("spawn failed: {message}"),
                _ => {}
            }
        }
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

    fn wait_screen_for(
        &mut self,
        id: SessionId,
        within: Duration,
        what: &str,
        pred: impl Fn(&Screen) -> bool,
    ) {
        let deadline = Instant::now() + within;
        while !self.screen(id).is_some_and(&pred) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let text = self.screen(id).map(screen_text).unwrap_or_default();
                panic!("timed out waiting for {what}; screen:\n{text}");
            }
            self.recv(left.min(Duration::from_millis(100)));
        }
    }

    fn wait_screen(&mut self, id: SessionId, what: &str, pred: impl Fn(&Screen) -> bool) {
        self.wait_screen_for(id, TIMEOUT, what, pred);
    }

    /// Wait until the mirror of `id` differs from `prev`; `false` if it did not within `d`.
    fn wait_change(&mut self, id: SessionId, prev: &Screen, d: Duration) -> bool {
        let deadline = Instant::now() + d;
        loop {
            if self.screen(id).is_some_and(|s| s != prev) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            self.recv(left.min(Duration::from_millis(100)));
        }
    }
}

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

fn rows(scr: &Screen) -> Vec<String> {
    (0..scr.size.rows as usize)
        .map(|r| row_text(scr, r))
        .collect()
}

fn screen_text(scr: &Screen) -> String {
    rows(scr).join("\n")
}

fn has_line(scr: &Screen, line: &str) -> bool {
    rows(scr).iter().any(|r| r == line)
}

fn shell_quote(p: &Path) -> String {
    format!("'{}'", p.display())
}

/// Run `--takeover` and wait for the old daemon (index `old`) to exit 0. Returns the new
/// daemon's index.
fn take_over(home: &mut Home, old: usize) -> usize {
    take_over_with(home, old, &[])
}

/// [`take_over`] by a daemon with extra environment variables.
fn take_over_with(home: &mut Home, old: usize, env: &[(&str, &str)]) -> usize {
    let new = home.takeover_with(env);
    let status = home
        .wait_exit(old, TIMEOUT)
        .expect("old daemon did not exit within 5 s");
    assert!(status.success(), "old daemon exited with {status}");
    assert!(home.running(new), "takeover daemon is not running");
    new
}

// ---------------------------------------------------------------------------------------
// B2.1

#[test]
fn takeover_keeps_child_alive_and_ids() {
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(sh(&format!("echo $$ > {}; cat", shell_quote(&f))), SIZE);
    let child = wait_pid(&f);
    c.attach(id);
    c.input(id, "one\r");
    c.wait_screen(id, "one", |s| has_line(s, "one"));
    let epoch = c.epoch;

    let new = take_over(&mut home, old);
    drop(c);

    let mut c = Client::connect(&home.paths());
    assert_eq!(c.pid, home.pid(new), "connected to the new daemon");
    assert_eq!(c.epoch, epoch, "the epoch survives the takeover");
    let list = c.list();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].id, id);
    assert_eq!(list[0].tag, "/w");
    assert!(pid_alive(child), "child died in the takeover");
    c.attach(id);
    c.wait_screen(id, "one kept", |s| has_line(s, "one"));
    c.input(id, "two\r");
    c.wait_screen(id, "one and two", |s| {
        has_line(s, "one") && has_line(s, "two")
    });
}

#[test]
fn next_id_continues_after_takeover() {
    let mut home = Home::new();
    let old = home.start();
    let mut c = Client::connect(&home.paths());
    let a = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    let b = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    c.send(ClientMsg::Kill { session: b });
    take_over(&mut home, old);
    drop(c);

    let mut c = Client::connect(&home.paths());
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![a]);
    let next = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);
    assert_eq!(next, b + 1, "ids are never reused across a takeover");
}

/// The version after this one is refused with the fixed text a newer daemon falls back on.
#[test]
fn takeover_refused_on_unknown_version() {
    let mut home = Home::new();
    let old = home.start();
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(spec("/bin/cat", &[], "/w"), SIZE);

    let mut s = UnixStream::connect(home.paths().socket()).expect("connect");
    write_frame(
        &mut s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION + 1,
            build: "test".into(),
        },
    )
    .unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    match read_frame::<HandoffMsg>(&mut s, MAX_FRAME).expect("reply") {
        HandoffMsg::Refused { reason } => {
            assert_eq!(HANDOFF_VERSION + 1, 5);
            assert!(reason.starts_with("handoff version 5 "), "{reason}");
        }
        other => panic!("expected Refused, got {other:?}"),
    }
    drop(s);

    assert!(home.running(old));
    c.attach(id);
    c.input(id, "still\r");
    c.wait_screen(id, "still", |s| has_line(s, "still"));
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
}

#[test]
fn failed_takeover_keeps_sessions_on_old_daemon() {
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let g = home.file("G");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(
        sh(&format!(
            "trap 'echo HUP > {g}' HUP; echo $$ > {f}; cat",
            g = shell_quote(&g),
            f = shell_quote(&f)
        )),
        SIZE,
    );
    let child = wait_pid(&f);
    c.attach(id);
    c.input(id, "before\r");
    c.wait_screen(id, "before", |s| has_line(s, "before"));

    // A peer that starts a takeover, reads Begin, then goes away.
    let s = UnixStream::connect(home.paths().socket()).expect("connect");
    write_frame(
        &mut &s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    let (payload, fds) =
        twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("read Begin");
    assert!(matches!(
        decode_payload::<HandoffMsg>(&payload),
        Ok(HandoffMsg::Begin { .. })
    ));
    drop(fds);
    drop(s);

    // The old daemon takes its sessions back: the same client keeps its mirror and its input
    // reaches `cat` again.
    let deadline = Instant::now() + TIMEOUT;
    loop {
        c.input(id, "after\r");
        let got = Instant::now() + Duration::from_millis(500);
        while Instant::now() < got && !c.screen(id).is_some_and(|s| has_line(s, "after")) {
            c.recv(Duration::from_millis(50));
        }
        if c.screen(id).is_some_and(|s| has_line(s, "after")) {
            break;
        }
        assert!(Instant::now() < deadline, "input never reached cat again");
    }
    assert!(has_line(c.screen(id).unwrap(), "before"));
    assert!(home.running(old), "old daemon exited");
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    std::thread::sleep(Duration::from_millis(300));
    assert!(pid_alive(child));
    assert!(!g.exists(), "child got SIGHUP");
}

#[test]
fn takeover_nudges_resize() {
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(
        sh(&format!(
            "trap 'echo WINCH' WINCH; echo $$ > {}; echo ready; while :; do sleep 0.05; done",
            shell_quote(&f)
        )),
        SIZE,
    );
    c.attach(id);
    c.wait_screen(id, "ready", |s| has_line(s, "ready"));
    assert!(!has_line(c.screen(id).unwrap(), "WINCH"));

    take_over(&mut home, old);
    drop(c);

    let mut c = Client::connect(&home.paths());
    c.attach(id);
    c.wait_screen(id, "WINCH after takeover", |s| has_line(s, "WINCH"));
    let info = c.list().into_iter().find(|s| s.id == id).expect("listed");
    assert_eq!(info.size, SIZE, "the nudge restores the size");
}

/// Review Focus 3: an agent streaming output during an upgrade keeps running, loses no lines
/// and gets no SIGHUP.
#[test]
fn takeover_during_flood_loses_nothing() {
    const LINES: usize = 3000;
    let size = Size {
        cols: 40,
        rows: 200,
    };
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let g = home.file("G");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(
        sh(&format!(
            "trap 'echo HUP > {g}' HUP; echo $$ > {f}; i=0; \
             while [ $i -lt {LINES} ]; do echo line$i; i=$((i+1)); sleep 0.001; done; \
             echo END; cat",
            g = shell_quote(&g),
            f = shell_quote(&f)
        )),
        size,
    );
    let child = wait_pid(&f);
    c.attach(id);
    // Start the takeover mid-stream.
    c.wait_screen_for(id, Duration::from_secs(30), "line300", |s| {
        has_line(s, "line300")
    });
    take_over(&mut home, old);
    drop(c);

    let mut c = Client::connect(&home.paths());
    c.attach(id);
    c.wait_screen_for(id, Duration::from_secs(60), "END", |s| has_line(s, "END"));
    assert!(pid_alive(child), "child died");

    // Walk the whole history, top to bottom.
    c.send(ClientMsg::Scroll {
        session: id,
        lines: 1_000_000,
    });
    let bottom = c.screen(id).unwrap().clone();
    assert!(c.wait_change(id, &bottom, TIMEOUT), "scroll had no effect");
    let mut seen: HashSet<String> = HashSet::new();
    loop {
        let scr = c.screen(id).unwrap().clone();
        seen.extend(rows(&scr));
        if scr.display_offset == 0 {
            break;
        }
        c.send(ClientMsg::Scroll {
            session: id,
            lines: -i32::from(size.rows),
        });
        assert!(c.wait_change(id, &scr, TIMEOUT), "scroll down stalled");
    }
    let missing: Vec<usize> = (0..LINES)
        .filter(|i| !seen.contains(&format!("line{i}")))
        .collect();
    assert!(missing.is_empty(), "lost lines: {missing:?}");
    assert!(seen.contains("END"));

    // Still running and never hung up.
    c.input(id, "alive\r");
    c.wait_screen(id, "alive", |s| has_line(s, "alive"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(pid_alive(child));
    assert!(!g.exists(), "child got SIGHUP");
}

// ---------------------------------------------------------------------------------------
// B2 fix round 1: failure paths

/// Fix I1: the old daemon dies after handing over fds (here: Begin and one of two Session
/// frames, then every copy closed, as an exit would). The new daemon must keep what it
/// adopted: releasing would close the last copy of the master and SIGHUP the child.
#[test]
fn old_daemon_dies_mid_handoff_children_survive() {
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixListener;
    use twenty2nd_daemon::fdpass::send_with_fds;
    use twenty2nd_proto::frame::encode_frame;

    let mut home = Home::new();
    let paths = home.paths();
    paths.ensure().unwrap();
    let f = home.pid_file("F");
    let g = home.file("G");
    // Play the old daemon: its listener, lock file and one PTY child.
    let listener = UnixListener::bind(paths.socket()).expect("bind");
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths.lock())
        .unwrap();
    let session = twenty2nd_term::Session::spawn(
        sh(&format!(
            "trap 'echo HUP > {g}' HUP; echo $$ > {f}; cat",
            g = shell_quote(&g),
            f = shell_quote(&f)
        ))
        .command,
        SIZE,
    )
    .expect("spawn");
    let child = wait_pid(&f);
    let frozen = session.freeze().expect("freeze");

    let new = home.takeover();
    let (conn, _) = listener.accept().expect("accept the takeover daemon");
    match read_frame::<ClientMsg>(&mut &conn, MAX_FRAME).expect("Takeover") {
        ClientMsg::Takeover { .. } => {}
        other => panic!("expected Takeover, got {other:?}"),
    }
    let begin = encode_frame(&HandoffMsg::Begin {
        handoff_version: HANDOFF_VERSION,
        old_pid: std::process::id(),
        next_id: 8,
        count: 2,
        epoch: 42,
    })
    .unwrap();
    send_with_fds(&conn, &begin, &[lock.as_fd(), listener.as_fd()], None).expect("Begin");
    let session_frame = encode_frame(&HandoffMsg::Session {
        info: SessionInfo {
            id: 7,
            tag: "/w".into(),
            title: None,
            size: SIZE,
            exit: None,
            status: Default::default(),
        },
        pid: frozen.pid,
        state: frozen.state.clone(),
        leader_group_owned: frozen.leader_group_owned,
    })
    .unwrap();
    send_with_fds(&conn, &session_frame, &[frozen.master.as_fd()], None).expect("Session");
    // "Exit": every copy this old daemon had closes.
    drop(conn);
    drop(frozen);
    drop(listener);
    drop(lock);

    let mut c = Client::connect(&paths);
    assert_eq!(c.pid, home.pid(new), "the takeover daemon serves");
    assert_eq!(c.epoch, 42);
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![7]);
    c.attach(7);
    c.input(7, "alive\r");
    c.wait_screen(7, "alive", |s| has_line(s, "alive"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(pid_alive(child), "child died");
    assert!(!g.exists(), "child got SIGHUP");
}

/// Wait until input typed into `id` shows up again (the old daemon serves it once more).
fn wait_input_echoes(c: &mut Client, id: SessionId, line: &str, within: Duration) {
    let deadline = Instant::now() + within;
    loop {
        c.input(id, &format!("{line}\r"));
        let got = Instant::now() + Duration::from_millis(500);
        while Instant::now() < got && !c.screen(id).is_some_and(|s| has_line(s, line)) {
            c.recv(Duration::from_millis(50));
        }
        if c.screen(id).is_some_and(|s| has_line(s, line)) {
            return;
        }
        assert!(Instant::now() < deadline, "input never reached cat again");
    }
}

/// Spawn `trap HUP; <pre>; echo $$ > F; cat` on `c`; returns the session, the child pid and
/// the file the HUP trap writes.
fn spawn_hup_cat(home: &mut Home, c: &mut Client, pre: &str) -> (SessionId, i32, PathBuf) {
    let f = home.pid_file("F");
    let g = home.file("G");
    let id = c.spawn(
        sh(&format!(
            "trap 'echo HUP > {g}' HUP; {pre} echo $$ > {f}; cat",
            g = shell_quote(&g),
            f = shell_quote(&f)
        )),
        SIZE,
    );
    let child = wait_pid(&f);
    (id, child, g)
}

/// Fix I2: a new daemon that adopts slowly still holds every master when the old daemon gives
/// up on it. The old daemon must not read the PTYs again (two readers lose output) until that
/// new daemon has hung up, however long that takes.
#[test]
fn slow_adopter_never_shares_ptys() {
    let mut home = Home::new();
    let old = home.start_with(&[(STEP_ENV, "1000")]);
    let mut c = Client::connect(&home.paths());
    let (id, child, g) = spawn_hup_cat(&mut home, &mut c, "");
    c.attach(id);
    c.input(id, "before\r");
    c.wait_screen(id, "before", |s| has_line(s, "before"));

    // A new daemon that receives everything, then takes its time.
    let s = UnixStream::connect(home.paths().socket()).expect("connect");
    write_frame(
        &mut &s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    let mut held = Vec::new();
    loop {
        let (payload, fds) =
            twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("handoff frame");
        held.extend(fds);
        match decode_payload::<HandoffMsg>(&payload).expect("decode") {
            HandoffMsg::End => break,
            HandoffMsg::Begin { .. } | HandoffMsg::Session { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    let (payload, _) =
        twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("Refused");
    assert!(matches!(
        decode_payload::<HandoffMsg>(&payload),
        Ok(HandoffMsg::Refused { .. })
    ));
    let refused = Instant::now();
    while refused.elapsed() < Duration::from_secs(6) {
        assert!(
            !home.log().contains("adopt id="),
            "the old daemon took its sessions back while the new one still held them"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(held);
    drop(s);

    wait_input_echoes(&mut c, id, "after", TIMEOUT);
    assert!(has_line(c.screen(id).unwrap(), "before"));
    assert!(home.running(old), "old daemon exited");
    std::thread::sleep(Duration::from_millis(300));
    assert!(pid_alive(child));
    assert!(!g.exists(), "child got SIGHUP");
}

/// Kills and reaps a helper process on drop.
struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Fix I3: a new daemon that asks for the sessions and then never reads (stopped, or
/// deadlocked) must not hang the old daemon with every session frozen. The peer is a separate
/// process (`perl`) because the old daemon kills a peer that will not hang up.
#[test]
fn stalled_new_daemon_does_not_hang_old() {
    let mut home = Home::new();
    let old = home.start_with(&[(STEP_ENV, "1000"), (GRACE_ENV, "1000")]);
    let mut c = Client::connect(&home.paths());
    // Lots of scrollback, so the handed-over screen does not fit the socket buffers.
    let (id, child, g) = spawn_hup_cat(
        &mut home,
        &mut c,
        "seq -f 'line %g ................................................' 1 5000;",
    );
    c.attach(id);
    c.input(id, "before\r");
    c.wait_screen(id, "before", |s| has_line(s, "before"));

    let hello = twenty2nd_proto::frame::encode_frame(&ClientMsg::Takeover {
        handoff_version: HANDOFF_VERSION,
        build: "test".into(),
    })
    .unwrap();
    let hex: String = hello.iter().map(|b| format!("{b:02x}")).collect();
    let script = "use Socket; socket(my $s, PF_UNIX, SOCK_STREAM, 0) or die \"socket: $!\"; \
                  connect($s, pack_sockaddr_un($ARGV[0])) or die \"connect: $!\"; \
                  syswrite($s, pack('H*', $ARGV[1])) or die \"write: $!\"; sleep 600;";
    let mut peer = KillOnDrop(
        Command::new("/usr/bin/perl")
            .arg("-e")
            .arg(script)
            .arg(home.paths().socket())
            .arg(&hex)
            .stdin(Stdio::null())
            .spawn()
            .expect("spawn perl"),
    );
    wait_until(
        "the stalled peer to be dealt with",
        Duration::from_secs(15),
        || matches!(peer.0.try_wait(), Ok(Some(_))),
    );

    wait_input_echoes(&mut c, id, "after", TIMEOUT);
    assert!(has_line(c.screen(id).unwrap(), "before"));
    assert!(home.running(old), "old daemon exited");
    std::thread::sleep(Duration::from_millis(300));
    assert!(pid_alive(child));
    assert!(!g.exists(), "child got SIGHUP");
}

/// Start a daemon (`--takeover` if asked) whose stderr is a pipe nobody reads (its read end is
/// closed, so every write fails with EPIPE). With `daemon.log` read-only the daemon keeps that
/// stderr. Returns its index in `daemons`.
fn start_with_broken_stderr(home: &mut Home, takeover: bool) -> usize {
    let mut cmd = home.cmd(Path::new(daemon_exe()));
    if takeover {
        cmd.arg("--takeover");
    }
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    drop(child.stderr.take());
    home.daemons.push(child);
    home.daemons.len() - 1
}

/// Fix C1: nothing between accepting `Adopted` and exiting may fail. Logging to a stderr that
/// cannot be written (a full disk, here a closed pipe) used to panic, which could unwind only
/// the connection thread and leave the old daemon alive with every session frozen.
#[test]
fn takeover_with_unwritable_log() {
    use std::os::unix::fs::PermissionsExt;
    let mut home = Home::new();
    let paths = home.paths();
    paths.ensure().unwrap();
    std::fs::write(paths.daemon_log(), b"").unwrap();
    std::fs::set_permissions(paths.daemon_log(), std::fs::Permissions::from_mode(0o400)).unwrap();

    let old = start_with_broken_stderr(&mut home, false);
    wait_socket(&paths);
    let mut c = Client::connect(&paths);
    let (id, child, g) = spawn_hup_cat(&mut home, &mut c, "");
    c.attach(id);
    c.input(id, "before\r");
    c.wait_screen(id, "before", |s| has_line(s, "before"));

    let new = start_with_broken_stderr(&mut home, true);
    let status = home
        .wait_exit(old, TIMEOUT)
        .expect("old daemon did not exit within 5 s");
    assert!(status.success(), "old daemon exited with {status}");
    assert!(home.running(new), "takeover daemon is not running");
    drop(c);

    let mut c = Client::connect(&paths);
    assert_eq!(c.pid, home.pid(new));
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    c.attach(id);
    c.input(id, "after\r");
    c.wait_screen(id, "after", |s| has_line(s, "after"));
    assert!(pid_alive(child));
    assert!(!g.exists(), "child got SIGHUP");
}

/// Fix C2: a new daemon that adopted a session must not read its PTY before the handoff
/// commits. Here the old daemon (played by the test) hands over one streaming session, then
/// refuses instead of sending the second; after the rollback its scrollback has no gap.
#[test]
fn rollback_loses_no_output() {
    use std::io::Read;
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixListener;
    use twenty2nd_daemon::fdpass::send_with_fds;
    use twenty2nd_proto::frame::encode_frame;
    const LINES: usize = 1500;
    let size = Size {
        cols: 40,
        rows: 200,
    };

    let mut home = Home::new();
    let paths = home.paths();
    paths.ensure().unwrap();
    let f = home.pid_file("F");
    let listener = UnixListener::bind(paths.socket()).expect("bind");
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths.lock())
        .unwrap();
    let session = twenty2nd_term::Session::spawn(
        sh(&format!(
            "echo $$ > {f}; i=0; while [ $i -lt {LINES} ]; do echo line$i; i=$((i+1)); \
             sleep 0.002; done; echo END; cat",
            f = shell_quote(&f)
        ))
        .command,
        size,
    )
    .expect("spawn");
    wait_pid(&f);
    let start = Instant::now();
    while !has_line(&session.screen(), "line100") {
        assert!(start.elapsed() < Duration::from_secs(30), "no output");
        std::thread::sleep(Duration::from_millis(10));
    }
    let frozen = session.freeze().expect("freeze");

    home.takeover();
    let (conn, _) = listener.accept().expect("accept the takeover daemon");
    match read_frame::<ClientMsg>(&mut &conn, MAX_FRAME).expect("Takeover") {
        ClientMsg::Takeover { .. } => {}
        other => panic!("expected Takeover, got {other:?}"),
    }
    let begin = encode_frame(&HandoffMsg::Begin {
        handoff_version: HANDOFF_VERSION,
        old_pid: std::process::id(),
        next_id: 3,
        count: 2,
        epoch: 42,
    })
    .unwrap();
    send_with_fds(&conn, &begin, &[lock.as_fd(), listener.as_fd()], None).expect("Begin");
    let session_frame = encode_frame(&HandoffMsg::Session {
        info: SessionInfo {
            id: 1,
            tag: "/w".into(),
            title: None,
            size,
            exit: None,
            status: Default::default(),
        },
        pid: frozen.pid,
        state: frozen.state.clone(),
        leader_group_owned: frozen.leader_group_owned,
    })
    .unwrap();
    send_with_fds(&conn, &session_frame, &[frozen.master.as_fd()], None).expect("Session");
    // The new daemon has adopted it; the child keeps streaming meanwhile.
    std::thread::sleep(Duration::from_millis(700));
    let refused = encode_frame(&HandoffMsg::Refused {
        reason: "test rollback".into(),
    })
    .unwrap();
    send_with_fds(&conn, &refused, &[], None).expect("Refused");
    // Only once it has hung up do we read the PTY again.
    conn.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut buf = [0u8; 256];
    loop {
        match (&conn).read(&mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => panic!("the new daemon did not hang up: {e}"),
        }
    }
    drop(conn);

    let restored = twenty2nd_term::Session::adopt(frozen).expect("re-adopt");
    let start = Instant::now();
    while !has_line(&restored.screen(), "END") {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "END never arrived"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // Walk the whole history, top to bottom.
    restored.scroll(1_000_000);
    let mut seen: HashSet<String> = HashSet::new();
    loop {
        let scr = restored.screen();
        seen.extend(rows(&scr));
        if scr.display_offset == 0 {
            break;
        }
        restored.scroll(-i32::from(size.rows));
    }
    let missing: Vec<usize> = (0..LINES)
        .filter(|i| !seen.contains(&format!("line{i}")))
        .collect();
    assert!(missing.is_empty(), "lost lines: {missing:?}");
}

// ---------------------------------------------------------------------------------------
// B2.2: client-triggered upgrade

/// Daemons a test reached through `DaemonClient` (launched detached, so not our children),
/// SIGKILLed on drop. Declare it before the clients so they are dropped first.
#[derive(Default)]
struct DaemonPids(Vec<u32>);

impl Drop for DaemonPids {
    fn drop(&mut self) {
        for &pid in &self.0 {
            if pid_alive(pid as i32) {
                // SAFETY: plain syscall on a daemon this test launched.
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
        }
    }
}

/// Two copies of the daemon binary, `b` looking 60 s newer than `a`.
fn two_builds(home: &Home) -> (PathBuf, PathBuf) {
    let a = home.file("a");
    let b = home.file("b");
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir(&b).unwrap();
    let a = a.join("22nd-daemon");
    let b = b.join("22nd-daemon");
    std::fs::copy(daemon_exe(), &a).unwrap();
    std::fs::copy(daemon_exe(), &b).unwrap();
    let mtime = std::fs::metadata(&a).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(mtime + Duration::from_secs(60))
        .unwrap();
    assert_ne!(build_id(&a).unwrap(), build_id(&b).unwrap());
    (a, b)
}

/// Kill every session through `client` so no child outlives the test.
fn kill_sessions(client: &DaemonClient) {
    if let Ok(list) = client.sessions() {
        for s in list {
            let _ = client.kill(s.id);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn wait_until(what: &str, within: Duration, mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(start.elapsed() < within, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn mirror_has(client: &DaemonClient, id: SessionId, line: &str) -> bool {
    client.screen(id).is_some_and(|s| has_line(&s, line))
}

#[test]
fn stale_build_triggers_takeover() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();

    let first = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(first.daemon_pid());
    assert_eq!(first.daemon_build(), build_id(&a).unwrap());
    let id = first.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();
    drop(first);

    let client = DaemonClient::connect_upgrading(&paths, &b).expect("upgrade");
    pids.0.push(client.daemon_pid());
    assert_eq!(client.daemon_build(), build_id(&b).unwrap());
    let ids: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    client.attach(id).unwrap();
    client.write(id, b"echoed\r").unwrap();
    wait_until("echo after upgrade", TIMEOUT, || {
        mirror_has(&client, id, "echoed")
    });
    kill_sessions(&client);
}

/// I5: a daemon of an older protocol (here: advertising 3) rejects this client's `Hello`, but
/// the app must still replace it by takeover, which only needs the handoff version.
#[test]
fn upgrade_across_protocol_versions_keeps_sessions() {
    let mut pids = DaemonPids::default();
    let mut home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();

    // The previous release's protocol (N-1): its daemon refuses this build's `Hello`.
    let previous = PROTOCOL_VERSION - 1;
    let mut old = home.cmd(&a);
    old.env("TWENTY2ND_ADVERTISE_PROTOCOL", previous.to_string());
    let old = old.spawn().expect("spawn old daemon");
    let old_pid = old.id();
    home.daemons.push(old);
    wait_socket(&paths);
    // A client of that protocol starts a session on it.
    let f = home.pid_file("pid");
    let mut s = UnixStream::connect(paths.socket()).unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    write_frame(
        &mut s,
        &ClientMsg::Hello {
            protocol: previous,
            build: "old".into(),
        },
    )
    .unwrap();
    assert!(matches!(
        read_frame::<DaemonMsg>(&mut s, MAX_FRAME).unwrap(),
        DaemonMsg::Welcome { protocol, .. } if protocol == previous
    ));
    let script = format!("echo $$ > {}; cat", shell_quote(&f));
    write_frame(
        &mut s,
        &ClientMsg::Spawn {
            req: 1,
            spec: sh(&script),
            size: SIZE,
        },
    )
    .unwrap();
    let id = loop {
        if let DaemonMsg::Spawned { session, .. } =
            read_frame::<DaemonMsg>(&mut s, MAX_FRAME).unwrap()
        {
            break session;
        }
    };
    let child = wait_pid(&f);
    drop(s);

    // This client speaks `PROTOCOL_VERSION`: the old daemon refuses its Hello, so it must
    // upgrade (`--takeover` speaks only `Takeover` and the handoff, which did not change).
    let client = DaemonClient::connect_upgrading(&paths, &b).expect("upgrade across protocols");
    pids.0.push(client.daemon_pid());
    assert_ne!(client.daemon_pid(), old_pid);
    assert_eq!(client.daemon_build(), build_id(&b).unwrap());
    assert!(pid_alive(child), "the session's shell died");
    let ids: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    client.attach(id).unwrap();
    client.write(id, b"echoed\r").unwrap();
    wait_until("echo after upgrade", TIMEOUT, || {
        mirror_has(&client, id, "echoed")
    });
    // The adopted session's screen comes with this protocol's rows-scrolled count.
    assert!(client.scrolled_rows(id).is_some());
    kill_sessions(&client);
}

#[test]
fn same_build_does_not_takeover() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, _) = two_builds(&home);
    let paths = home.paths();

    let first = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    let pid = first.daemon_pid();
    pids.0.push(pid);
    let client = DaemonClient::connect_upgrading(&paths, &a).expect("connect");
    assert_eq!(client.daemon_pid(), pid);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(first.connection(), ConnectionState::Connected);
    assert_eq!(first.daemon_pid(), pid);
    assert!(pid_alive(pid as i32));
}

#[test]
fn client_survives_takeover() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();

    let early = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(early.daemon_pid());
    let id = early.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();
    early.attach(id).unwrap();
    early.write(id, b"before\r").unwrap();
    wait_until("before", TIMEOUT, || mirror_has(&early, id, "before"));

    let upgrader = DaemonClient::connect_upgrading(&paths, &b).expect("upgrade");
    pids.0.push(upgrader.daemon_pid());
    let want = build_id(&b).unwrap();
    wait_until(
        "early client back on the new daemon",
        Duration::from_secs(10),
        || early.connection() == ConnectionState::Connected && early.daemon_build() == want,
    );
    // Same epoch: the mirror and the session were kept, and updates keep coming.
    assert!(early.info(id).is_some());
    assert!(mirror_has(&early, id, "before"), "mirror was dropped");
    early.write(id, b"after\r").unwrap();
    wait_until("after", TIMEOUT, || mirror_has(&early, id, "after"));
    kill_sessions(&upgrader);
}

/// Fix I4: two apps upgrading at once. The second takeover is refused ("another takeover is
/// in progress") or finds the first one done; either way both callers end up connected to
/// the new build instead of failing while a usable daemon is right there.
#[test]
fn concurrent_upgrades_both_succeed() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();
    let first = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(first.daemon_pid());
    let id = first.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();
    drop(first);

    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let upgraders: Vec<_> = (0..2)
        .map(|_| {
            let paths = paths.clone();
            let b = b.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                DaemonClient::connect_upgrading(&paths, &b)
            })
        })
        .collect();
    let clients: Vec<DaemonClient> = upgraders
        .into_iter()
        .map(|h| h.join().unwrap().expect("upgrade"))
        .collect();
    let want = build_id(&b).unwrap();
    for c in &clients {
        pids.0.push(c.daemon_pid());
        wait_until("client on the new build", Duration::from_secs(10), || {
            c.connection() == ConnectionState::Connected && c.daemon_build() == want
        });
        let ids: Vec<SessionId> = c.sessions().unwrap().iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![id]);
    }
    kill_sessions(&clients[0]);
}

/// Fix I4, deterministic: while another takeover holds the daemon busy, the upgrade's own
/// takeover is refused. The caller still gets a working client, on the old build, rather than
/// an error.
#[test]
fn upgrade_refused_as_busy_returns_usable_client() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();
    let first = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(first.daemon_pid());
    let id = first.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();
    drop(first);

    // Another takeover in progress: it got Begin and holds on.
    let s = UnixStream::connect(paths.socket()).expect("connect");
    write_frame(
        &mut &s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    let (_, held) = twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("Begin");

    let started = Instant::now();
    let upgrader = {
        let paths = paths.clone();
        std::thread::spawn(move || DaemonClient::connect_upgrading(&paths, &b))
    };
    wait_until("the upgrade's takeover to be refused", TIMEOUT, || {
        home.log().contains("another takeover is in progress")
    });
    // The other takeover gives up; the old daemon keeps serving.
    drop(held);
    drop(s);

    let client = upgrader
        .join()
        .unwrap()
        .expect("a usable client, not an error");
    // Fix M1: once the takeover daemon has given up, only a short settle, not the full 10 s.
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
    pids.0.push(client.daemon_pid());
    assert_eq!(client.daemon_build(), build_id(&a).unwrap());
    assert_eq!(client.connection(), ConnectionState::Connected);
    let warning = client
        .upgrade_warning()
        .expect("the caller learns the upgrade failed");
    assert!(warning.contains("upgrade failed"), "{warning}");
    let ids: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    kill_sessions(&client);
}

/// Hardening H2: while a takeover drains the daemon, `List` still reports the frozen sessions
/// but `Kill` is refused. The client must report that refusal instead of treating the written
/// request as a kill (the app would then delete the worktree under a live agent).
#[test]
fn kill_refused_while_draining_is_an_error() {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, _) = two_builds(&home);
    let paths = home.paths();
    let client = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(client.daemon_pid());
    let id = client.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();

    // A takeover in progress: it got Begin and holds on, so the daemon is draining.
    let s = UnixStream::connect(paths.socket()).expect("connect");
    write_frame(
        &mut &s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    let (_, held) = twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("Begin");
    let listed: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(listed, vec![id], "the frozen session is still listed");

    let err = client
        .kill(id)
        .expect_err("a kill the daemon refused must not succeed");
    assert!(format!("{err:#}").contains("handed over"), "{err:#}");
    assert!(
        client.info(id).is_some(),
        "a refused kill forgot the session"
    );

    // The takeover gives up; the old daemon serves its sessions again and the kill works.
    drop(held);
    drop(s);
    wait_until("the session to be served again", TIMEOUT, || {
        client.write(id, b"x").is_ok() && client.kill(id).is_ok()
    });
    assert!(client.info(id).is_none());
}

/// Hardening H3: the repaint nudge after a takeover must not touch the restored grid. A
/// shrink-then-grow loses the bottom row of an alternate screen (no scrollback) when the
/// program does not redraw on SIGWINCH.
#[test]
fn takeover_nudge_keeps_alt_screen_bottom_row() {
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(
        sh(&format!(
            "echo $$ > {}; printf '\\033[?1049h\\033[H\\033[2JTOP\\033[24;1HBOTTOM'; \
             while :; do sleep 1; done",
            shell_quote(&f)
        )),
        SIZE,
    );
    c.attach(id);
    c.wait_screen(id, "BOTTOM on the last row", |s| {
        row_text(s, 23) == "BOTTOM"
    });

    take_over(&mut home, old);
    drop(c);

    let mut c = Client::connect(&home.paths());
    c.attach(id);
    c.wait_screen(id, "TOP after takeover", |s| has_line(s, "TOP"));
    // Give a nudge time to land.
    std::thread::sleep(Duration::from_millis(500));
    c.recv(Duration::from_millis(100));
    let scr = c.screen(id).unwrap();
    assert_eq!(row_text(scr, 0), "TOP", "{}", screen_text(scr));
    assert_eq!(row_text(scr, 23), "BOTTOM", "{}", screen_text(scr));
    let info = c.list().into_iter().find(|s| s.id == id).expect("listed");
    assert_eq!(info.size, SIZE);
}

/// Hardening H4: when the takeover daemon cannot even be launched, the healthy connection to
/// the running daemon is kept (with a warning) instead of being dropped for an error.
fn launch_failure_keeps_the_old_daemon(break_launch: impl FnOnce(&Paths, &Path)) {
    let mut pids = DaemonPids::default();
    let home = Home::new();
    let (a, b) = two_builds(&home);
    let paths = home.paths();
    let first = DaemonClient::connect_or_launch(&paths, &a).expect("launch a");
    pids.0.push(first.daemon_pid());
    let id = first.spawn(spec("/bin/cat", &[], "/w"), SIZE).unwrap();
    drop(first);

    break_launch(&paths, &b);
    let client =
        DaemonClient::connect_upgrading(&paths, &b).expect("a usable client, not an error");
    pids.0.push(client.daemon_pid());
    assert_eq!(client.daemon_build(), build_id(&a).unwrap());
    assert_eq!(client.connection(), ConnectionState::Connected);
    let warning = client
        .upgrade_warning()
        .expect("the caller learns the upgrade failed");
    assert!(warning.contains("upgrade failed"), "{warning}");
    let ids: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    kill_sessions(&client);
}

#[test]
fn takeover_spawn_failure_returns_usable_client() {
    use std::os::unix::fs::PermissionsExt;
    launch_failure_keeps_the_old_daemon(|_, b| {
        // Still a file with a build id, but it cannot be executed.
        std::fs::set_permissions(b, std::fs::Permissions::from_mode(0o644)).unwrap();
    });
}

#[test]
fn takeover_log_open_failure_returns_usable_client() {
    launch_failure_keeps_the_old_daemon(|paths, _| {
        // The running daemon keeps its open log; a new one cannot open the path.
        std::fs::remove_file(paths.daemon_log()).unwrap();
        std::fs::create_dir(paths.daemon_log()).unwrap();
    });
}

/// Daemon audit item 15: a takeover that starts while a kill is still in its SIGHUP grace must
/// not hand over (and `_exit`) before the kill is over: the old daemon's kill thread would die
/// with it and a child ignoring SIGHUP would never get its SIGKILL. The kill finishes first,
/// so the child is gone and the new daemon does not list it.
#[test]
fn takeover_during_a_kill_still_kills_the_child() {
    let mut home = Home::new();
    let old = home.start();
    let f = home.pid_file("F");
    let hup = home.file("HUP");
    let mut c = Client::connect(&home.paths());
    let id = c.spawn(
        sh(&format!(
            "trap 'echo hup > {}' HUP; echo $$ > {}; while :; do sleep 1; done",
            shell_quote(&hup),
            shell_quote(&f)
        )),
        SIZE,
    );
    let child = wait_pid(&f);
    c.send(ClientMsg::Kill { session: id });
    // The kill thread has sent SIGHUP: the session is terminating, its SIGKILL a grace away.
    wait_until("the kill's SIGHUP", TIMEOUT, || hup.exists());
    let new = take_over(&mut home, old);
    drop(c);

    wait_until("the child to be killed", TIMEOUT, || !pid_alive(child));
    let mut c = Client::connect(&home.paths());
    assert_eq!(c.pid, home.pid(new));
    assert!(
        !c.list().iter().any(|s| s.id == id),
        "a killed session was handed over"
    );
}

/// Daemon audit item 12: a spawn that lands while a takeover drains the daemon (the daemon
/// refuses it for that moment) is retried by the client until the takeover is over, instead
/// of failing (an account login started at that moment showed an error).
#[test]
fn spawn_during_a_takeover_is_retried() {
    let mut home = Home::new();
    home.start();
    let f = home.pid_file("F");
    let client = std::sync::Arc::new(DaemonClient::connect(&home.paths()).expect("connect"));

    // A peer that starts a takeover and holds it after Begin: the daemon is draining.
    let s = UnixStream::connect(home.paths().socket()).expect("connect");
    write_frame(
        &mut &s,
        &ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "test".into(),
        },
    )
    .unwrap();
    let (payload, fds) =
        twenty2nd_daemon::fdpass::recv_with_fds(&s, MAX_FRAME, None).expect("read Begin");
    assert!(matches!(
        decode_payload::<HandoffMsg>(&payload),
        Ok(HandoffMsg::Begin { .. })
    ));

    let (tx, rx) = mpsc::channel();
    std::thread::spawn({
        let client = std::sync::Arc::clone(&client);
        let spec = sh(&format!("echo $$ > {}; exec cat", shell_quote(&f)));
        move || {
            let _ = tx.send(client.spawn(spec, SIZE).map_err(|e| format!("{e:#}")));
        }
    });
    // Refused at once while draining, unless retried: still waiting is the expected state.
    match rx.recv_timeout(Duration::from_millis(500)) {
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        other => panic!("spawn answered while the daemon was draining: {other:?}"),
    }
    // The takeover fails; the daemon serves again and the retried spawn goes through.
    drop(fds);
    drop(s);
    let id = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("spawn never returned")
        .expect("spawn failed after the takeover ended");
    wait_pid(&f);
    let ids: Vec<SessionId> = client.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    kill_sessions(&client);
}

// ---------------------------------------------------------------------------------------
// R4: parked sessions never cross a takeover

#[test]
fn takeover_kills_parked_first() {
    let mut home = Home::new();
    let old = home.start();
    let pf = home.pid_file("parked");
    let lf = home.pid_file("live");
    let mut c = Client::connect(&home.paths());
    let parked = c.spawn(
        sh(&format!("echo $$ > {}; exec sleep 1000", shell_quote(&pf))),
        SIZE,
    );
    let live = c.spawn(
        sh(&format!("echo $$ > {}; exec cat", shell_quote(&lf))),
        SIZE,
    );
    let parked_pid = wait_pid(&pf);
    let live_pid = wait_pid(&lf);
    let req = c.req();
    c.send(ClientMsg::Park {
        req,
        session: parked,
        ttl_secs: 600,
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match c.recv(deadline.saturating_duration_since(Instant::now())) {
            Some(DaemonMsg::Parked { req: r, .. }) if r == req => break,
            Some(DaemonMsg::Error {
                req: Some(r),
                message,
            }) if r == req => panic!("{message}"),
            Some(_) => {}
            None => panic!("no Parked"),
        }
    }
    assert!(pid_alive(parked_pid));

    let _new = take_over(&mut home, old);
    drop(c);
    assert!(
        !pid_alive(parked_pid),
        "a parked session survived the takeover"
    );
    assert!(pid_alive(live_pid), "the live session is handed over");
    let mut c = Client::connect(&home.paths());
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![live]);
    let req = c.req();
    c.send(ClientMsg::Unpark {
        req,
        session: parked,
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match c.recv(deadline.saturating_duration_since(Instant::now())) {
            Some(DaemonMsg::Error {
                req: Some(r),
                message,
            }) if r == req => {
                assert_eq!(message, twenty2nd_proto::no_such_session(parked));
                break;
            }
            Some(DaemonMsg::Unparked { .. }) => panic!("unparked after a takeover"),
            Some(_) => {}
            None => panic!("no answer to Unpark"),
        }
    }
}

// ---------------------------------------------------------------------------------------
// GE8: handoff 4 (engine-tagged state); a 4 daemon still serves and takes 3

/// A session that answers each line it reads with `<line> from <its pid>`, so an answer
/// proves the same process is still behind the PTY. It writes its pid to `f` first.
fn pid_echo(f: &Path) -> SpawnSpec {
    sh(&format!(
        "echo $$ > {}; while read -r l; do echo \"$l from $$\"; done",
        shell_quote(f)
    ))
}

/// Spawn [`pid_echo`] through `c`, type `marker` into it and wait for the answer. Returns the
/// session, the child's pid and the answer line.
fn echo_session(
    home: &mut Home,
    c: &mut Client,
    pid_file: &str,
    marker: &str,
) -> (SessionId, i32, String) {
    let f = home.pid_file(pid_file);
    let id = c.spawn(pid_echo(&f), SIZE);
    let child = wait_pid(&f);
    c.attach(id);
    c.input(id, &format!("{marker}\r"));
    let line = format!("{marker} from {child}");
    c.wait_screen(id, &line, |s| has_line(s, &line));
    (id, child, line)
}

/// The engine tag the last daemon to take session `id` over adopted it on (its log line).
fn received_engine(home: &Home, id: SessionId) -> Option<String> {
    let key = format!("takeover: received id={id} engine=");
    home.log()
        .lines()
        .rev()
        .find_map(|l| l.split_once(&key).map(|(_, tag)| tag.trim().to_owned()))
}

/// After a takeover by daemon `new`: `id` is its only session, its screen shows `line` before
/// anything is typed (restored from the handed-over state), and the child `pid` still answers.
fn assert_kept(home: &Home, new: usize, id: SessionId, pid: i32, line: &str) {
    let mut c = Client::connect(&home.paths());
    assert_eq!(c.pid, home.pid(new), "connected to the new daemon");
    let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![id]);
    assert!(pid_alive(pid), "the child died in the takeover");
    c.attach(id);
    c.wait_screen(id, "the screen kept", |s| has_line(s, line));
    c.input(id, "after\r");
    let after = format!("after from {pid}");
    c.wait_screen(id, "the same child answers", |s| has_line(s, &after));
}

/// Review Focus 1: the previous release's daemon (handoff 3) refuses 4 with its fixed text;
/// this daemon asks again with 3, and every session keeps its screen and its child.
#[test]
fn takeover_from_v3_daemon_keeps_screens() {
    let mut home = Home::new();
    // A previous release: handoff 3, alacritty only.
    let old = home.start_with(&[(ADVERTISE_HANDOFF_ENV, "3"), (ENGINE_ENV, "alacritty")]);
    let mut c = Client::connect(&home.paths());
    let (id, child, line) = echo_session(&mut home, &mut c, "F", "marker-v3");

    let new = take_over(&mut home, old);
    drop(c);

    let log = home.log();
    assert!(
        log.contains("handoff version 4 is not supported (this daemon speaks 3)"),
        "the old daemon did not refuse 4 with the v3 text:\n{log}"
    );
    assert!(!log.contains("not restored"), "{log}");
    assert_eq!(
        received_engine(&home, id).as_deref(),
        Some(EngineKind::Alacritty.tag())
    );
    assert_kept(&home, new, id, child, &line);
}

/// The reverse: a daemon that speaks only handoff 3 takes over from this one, which sends it
/// version 1 states (all a 3 daemon restores; it would log any other as not restored).
#[test]
fn v3_new_daemon_takes_over_from_v4() {
    let mut home = Home::new();
    let old = home.start_with(&[(ENGINE_ENV, "alacritty")]);
    let mut c = Client::connect(&home.paths());
    let (id, child, line) = echo_session(&mut home, &mut c, "F", "marker-v4");

    let new = take_over_with(&mut home, old, &[(ADVERTISE_HANDOFF_ENV, "3")]);
    drop(c);

    let log = home.log();
    assert!(!log.contains("not restored"), "{log}");
    assert_eq!(
        received_engine(&home, id).as_deref(),
        Some(EngineKind::Alacritty.tag())
    );
    assert_kept(&home, new, id, child, &line);
}

/// Ghostty sessions across takeovers. They need a build with the engine (macOS with
/// `--features twenty2nd-term/ghostty`) and skip themselves in any other.
#[cfg(target_os = "macos")]
mod ghostty {
    use super::*;

    fn has_ghostty() -> bool {
        let has = EngineKind::Ghostty.available();
        if !has {
            eprintln!("skipped: this build has no ghostty engine");
        }
        has
    }

    /// An alacritty and a ghostty session in one daemon: a takeover keeps each on its own
    /// engine with its screen, whatever engine the new daemon gives new sessions.
    #[test]
    fn mixed_engine_sessions_survive_takeover() {
        if !has_ghostty() {
            return;
        }
        let mut home = Home::new();
        let first = home.start_with(&[(ENGINE_ENV, "alacritty")]);
        let mut c = Client::connect(&home.paths());
        let (a, a_pid, a_line) = echo_session(&mut home, &mut c, "A", "alpha");
        // The second daemon runs new sessions on ghostty; `a` stays on alacritty.
        let second = take_over_with(&mut home, first, &[(ENGINE_ENV, "ghostty")]);
        drop(c);
        let mut c = Client::connect(&home.paths());
        assert_eq!(c.pid, home.pid(second));
        let (b, b_pid, b_line) = echo_session(&mut home, &mut c, "B", "beta");
        // The third runs new sessions on alacritty: only the states say what each runs on.
        let third = take_over_with(&mut home, second, &[(ENGINE_ENV, "alacritty")]);
        drop(c);

        let log = home.log();
        assert!(!log.contains("not restored"), "{log}");
        assert_eq!(
            received_engine(&home, a).as_deref(),
            Some(EngineKind::Alacritty.tag())
        );
        assert_eq!(
            received_engine(&home, b).as_deref(),
            Some(EngineKind::Ghostty.tag())
        );
        let mut c = Client::connect(&home.paths());
        assert_eq!(c.pid, home.pid(third));
        let mut ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![a, b]);
        for (id, pid, line, next) in [(a, a_pid, &a_line, "a2"), (b, b_pid, &b_line, "b2")] {
            assert!(pid_alive(pid), "child of {id} died");
            c.attach(id);
            c.wait_screen(id, line, |s| has_line(s, line));
            c.input(id, &format!("{next}\r"));
            let want = format!("{next} from {pid}");
            c.wait_screen(id, &want, |s| has_line(s, &want));
        }
    }

    /// Handoff 3 carries only alacritty screens: a ghostty session handed to a daemon that
    /// speaks only 3 comes back blank, on alacritty, with its child; not as a failed restore.
    #[test]
    fn ghostty_session_to_v3_daemon_comes_back_blank_and_alive() {
        if !has_ghostty() {
            return;
        }
        let mut home = Home::new();
        let old = home.start_with(&[(ENGINE_ENV, "ghostty")]);
        let mut c = Client::connect(&home.paths());
        let (id, child, line) = echo_session(&mut home, &mut c, "F", "gamma");

        let new = take_over_with(&mut home, old, &[(ADVERTISE_HANDOFF_ENV, "3")]);
        drop(c);

        let log = home.log();
        assert!(!log.contains("not restored"), "{log}");
        assert_eq!(
            received_engine(&home, id).as_deref(),
            Some(EngineKind::Alacritty.tag())
        );
        let mut c = Client::connect(&home.paths());
        assert_eq!(c.pid, home.pid(new));
        let ids: Vec<SessionId> = c.list().iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![id]);
        assert!(pid_alive(child), "the child died in the takeover");
        c.attach(id);
        c.wait_screen(id, "a screen", |_| true);
        assert!(
            !has_line(c.screen(id).unwrap(), &line),
            "a ghostty screen crossed handoff 3"
        );
        c.input(id, "back\r");
        let back = format!("back from {child}");
        c.wait_screen(id, &back, |s| has_line(s, &back));
        assert!(!has_line(c.screen(id).unwrap(), &line));
    }
}
