//! `Detail`: the foreground program of a session, from the process table.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use twenty2nd_proto::frame::{encode_frame, read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::{
    ClientMsg, DaemonMsg, HandoffMsg, SessionDetail, SessionInfo, SpawnSpec, PROTOCOL_VERSION,
};
use twenty2nd_term::{CommandSpec, Size};

struct Daemon {
    child: Child,
    home: tempfile::TempDir,
}

impl Daemon {
    fn start() -> Daemon {
        let home = tempfile::Builder::new()
            .prefix("22nd-dt-")
            .tempdir_in("/tmp")
            .unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_22nd-daemon"))
            .env("TWENTY2ND_HOME", home.path())
            .env_remove("TWENTY2ND_IDLE_EXIT_SECS")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let d = Daemon { child, home };
        let t = Instant::now();
        while UnixStream::connect(d.home.path().join("daemon.sock")).is_err() {
            assert!(t.elapsed() < Duration::from_secs(5), "daemon never came up");
            std::thread::sleep(Duration::from_millis(20));
        }
        d
    }

    fn connect(&self) -> UnixStream {
        let mut s = UnixStream::connect(self.home.path().join("daemon.sock")).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write_frame(
            &mut s,
            &ClientMsg::Hello {
                protocol: PROTOCOL_VERSION,
                build: "test".into(),
            },
        )
        .unwrap();
        assert!(matches!(
            read_frame::<DaemonMsg>(&mut s, MAX_FRAME).unwrap(),
            DaemonMsg::Welcome { .. }
        ));
        s
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        // Kill the sessions first so no child outlives the test.
        let mut s = self.connect();
        write_frame(&mut s, &ClientMsg::List { req: 1 }).unwrap();
        while let Ok(m) = read_frame::<DaemonMsg>(&mut s, MAX_FRAME) {
            if let DaemonMsg::Sessions { sessions, .. } = m {
                for i in sessions {
                    let _ = write_frame(&mut s, &ClientMsg::Kill { session: i.id });
                }
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(300));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn(s: &mut UnixStream, program: &str, args: &[&str]) -> u64 {
    write_frame(
        s,
        &ClientMsg::Spawn {
            req: 1,
            spec: SpawnSpec {
                command: CommandSpec {
                    program: program.into(),
                    args: args.iter().map(|a| (*a).to_owned()).collect(),
                    cwd: None,
                    env: Vec::new(),
                    env_remove: Vec::new(),
                },
                tag: "/w".into(),
            },
            size: Size { cols: 80, rows: 24 },
        },
    )
    .unwrap();
    loop {
        match read_frame::<DaemonMsg>(s, MAX_FRAME).unwrap() {
            DaemonMsg::Spawned { session, .. } => return session,
            DaemonMsg::Error { message, .. } => panic!("spawn: {message}"),
            _ => {}
        }
    }
}

fn detail(s: &mut UnixStream, session: u64) -> Option<SessionDetail> {
    write_frame(s, &ClientMsg::Detail { req: 7, session }).unwrap();
    loop {
        if let DaemonMsg::Detail { req: 7, detail } = read_frame::<DaemonMsg>(s, MAX_FRAME).unwrap()
        {
            return detail;
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Poll until `f` accepts the answer.
fn wait_detail(
    s: &mut UnixStream,
    id: u64,
    what: &str,
    f: impl Fn(&SessionDetail) -> bool,
) -> SessionDetail {
    let t = Instant::now();
    loop {
        if let Some(d) = detail(s, id).filter(|d| f(d)) {
            return d;
        }
        assert!(t.elapsed() < Duration::from_secs(6), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[test]
fn detail_reports_fg_name_and_start() {
    let d = Daemon::start();
    let mut s = d.connect();
    // Interactive, so the foreground job gets its own process group.
    let id = spawn(&mut s, "/bin/sh", &["-ic", "sleep 30; :"]);
    let det = wait_detail(&mut s, id, "fg is sleep", |d| d.fg_name == "sleep");
    assert!(alive(det.fg_pid));
    assert!(det.fg_started_unix <= now() + 1 && det.fg_started_unix + 60 > now());
}

#[test]
fn detail_follows_foreground_change() {
    let d = Daemon::start();
    let mut s = d.connect();
    let id = spawn(&mut s, "/bin/sh", &["-i"]);
    let input = |s: &mut UnixStream, bytes: &[u8]| {
        write_frame(
            s,
            &ClientMsg::Input {
                session: id,
                bytes: bytes.to_vec(),
            },
        )
        .unwrap();
    };
    input(&mut s, b"sleep 30\r");
    let first = wait_detail(&mut s, id, "first sleep", |d| d.fg_name == "sleep");
    // ^C (the line discipline signals the foreground job), then the next foreground program:
    // the change happens when the test says so, not after a sleep it may poll too late for.
    // A new child, not `exec`: an exec'd shell keeps the shell's (earlier) start time.
    input(&mut s, b"\x03");
    input(&mut s, b"sleep 31\r");
    let second = wait_detail(&mut s, id, "a different sleep", |d| {
        d.fg_name == "sleep" && d.fg_pid != first.fg_pid
    });
    assert!(second.fg_started_unix >= first.fg_started_unix);
}

#[test]
fn detail_unknown_session_is_none() {
    let d = Daemon::start();
    let mut s = d.connect();
    assert_eq!(detail(&mut s, 999), None);
}

#[test]
fn detail_exited_session_is_none() {
    let d = Daemon::start();
    let mut s = d.connect();
    let id = spawn(&mut s, "/bin/sh", &["-c", "exit 0"]);
    let t = Instant::now();
    while detail(&mut s, id).is_some() {
        assert!(t.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Frames recorded from `m4` before `Detail` was added: a takeover from an older daemon
/// must still decode.
#[test]
fn handoff_frames_unchanged() {
    let begin = encode_frame(&HandoffMsg::Begin {
        handoff_version: 3,
        old_pid: 300,
        next_id: 3,
        count: 1,
        epoch: 300,
    })
    .unwrap();
    assert_eq!(begin, GOLDEN_BEGIN);
    let session = encode_frame(&HandoffMsg::Session {
        info: SessionInfo {
            id: 1,
            tag: "/w".into(),
            title: None,
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: Default::default(),
        },
        pid: 300,
        state: vec![1, 2],
        leader_group_owned: true,
    })
    .unwrap();
    assert_eq!(session, GOLDEN_SESSION);
}

const GOLDEN_BEGIN: &[u8] = &[8, 0, 0, 0, 0, 3, 172, 2, 3, 1, 172, 2];
const GOLDEN_SESSION: &[u8] = &[
    18, 0, 0, 0, 1, 1, 2, 47, 119, 0, 80, 24, 0, 0, 0, 0, 216, 4, 2, 1, 2, 1,
];
