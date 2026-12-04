//! `Search` / `ScrollTo`: scrollback search answered off the connection's reader.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::{apply, ClientMsg, DaemonMsg, SpawnSpec, PROTOCOL_VERSION};
use twenty2nd_term::{CommandSpec, Match, Screen, Size};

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

fn search(
    s: &mut UnixStream,
    req: u32,
    session: u64,
    query: &str,
) -> Result<(Vec<Match>, u32), String> {
    write_frame(
        s,
        &ClientMsg::Search {
            req,
            session,
            query: query.into(),
            case_sensitive: false,
        },
    )
    .unwrap();
    loop {
        match read_frame::<DaemonMsg>(s, MAX_FRAME).unwrap() {
            DaemonMsg::Matches {
                req: r,
                session: sid,
                matches,
                history,
            } if r == req => {
                assert_eq!(sid, session);
                return Ok((matches, history));
            }
            DaemonMsg::Error {
                req: Some(r),
                message,
            } if r == req => return Err(message),
            _ => {}
        }
    }
}

const FILL: &str = "for i in $(seq 1 120); do echo \"row $i FooBar\"; done; sleep 30";

fn wait_output(s: &mut UnixStream, id: u64) {
    let t = Instant::now();
    loop {
        let (m, _) = search(s, 1, id, "row 120").unwrap();
        if !m.is_empty() {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "no output");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn search_finds_scrollback_matches_with_history() {
    let d = Daemon::start();
    let mut s = d.connect();
    let id = spawn(&mut s, "/bin/sh", &["-c", FILL]);
    wait_output(&mut s, id);
    let (m, history) = search(&mut s, 2, id, "foobar").unwrap();
    assert_eq!(m.len(), 120, "case-insensitive, every row");
    assert!(history >= 90, "history {history}");
    assert!(m[0].line < 0 && m.windows(2).all(|w| w[0].line < w[1].line));
    assert!(
        m[0].line + history as i32 >= 0,
        "absolute position is within the buffer"
    );
    let (m, _) = search(&mut s, 3, id, "nothing like this").unwrap();
    assert!(m.is_empty());
}

#[test]
fn search_of_unknown_session_errors_with_its_request_id() {
    let d = Daemon::start();
    let mut s = d.connect();
    let e = search(&mut s, 9, 4242, "x").unwrap_err();
    assert!(e.contains("no such session"), "{e}");
}

#[test]
fn scroll_to_moves_the_viewport_to_a_history_line() {
    let d = Daemon::start();
    let mut s = d.connect();
    let id = spawn(&mut s, "/bin/sh", &["-c", FILL]);
    wait_output(&mut s, id);
    let (m, _) = search(&mut s, 2, id, "row 3 ").unwrap();
    let first = m[0];
    assert!(first.line < 0);
    write_frame(
        &mut s,
        &ClientMsg::ScrollTo {
            session: id,
            line: first.line,
        },
    )
    .unwrap();
    write_frame(&mut s, &ClientMsg::Attach { session: id }).unwrap();
    let mut screen: Option<Screen> = None;
    let t = Instant::now();
    loop {
        if let DaemonMsg::Screen { update, .. } =
            read_frame::<DaemonMsg>(&mut s, MAX_FRAME).unwrap()
        {
            apply(&mut screen, update).unwrap();
            let sc = screen.as_ref().unwrap();
            if sc.display_offset > 0 {
                let row = (first.line + sc.display_offset as i32) as usize;
                let text: String = sc.cells[row * 80..row * 80 + 12]
                    .iter()
                    .map(|c| c.ch)
                    .collect();
                assert!(text.starts_with("row 3 "), "{text:?}");
                return;
            }
        }
        assert!(t.elapsed() < Duration::from_secs(5), "never scrolled");
    }
}
