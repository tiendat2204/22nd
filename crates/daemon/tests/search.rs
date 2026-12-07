//! `Search` / `ScrollTo`: scrollback search answered off the connection's reader.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use twenty2nd_proto::frame::{read_frame, write_frame, MAX_FRAME};
use twenty2nd_proto::{apply, ClientMsg, DaemonMsg, ScreenUpdate, SpawnSpec, PROTOCOL_VERSION};
use twenty2nd_term::{CommandSpec, Match, Screen, Size};

struct Daemon {
    child: Child,
    home: tempfile::TempDir,
}

impl Daemon {
    fn start() -> Daemon {
        Daemon::start_with(&[])
    }

    fn start_with(env: &[(&str, &str)]) -> Daemon {
        let home = tempfile::Builder::new()
            .prefix("22nd-dt-")
            .tempdir_in("/tmp")
            .unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_22nd-daemon"))
            .envs(env.iter().copied())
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
    let (m, history) = search(&mut s, 2, id, "row 3 ").unwrap();
    let first = m[0];
    assert!(first.line < 0);
    write_frame(
        &mut s,
        &ClientMsg::ScrollTo {
            session: id,
            line: first.line,
            history,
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

/// Wait until `query` is found, and return the answer.
fn search_until_found(s: &mut UnixStream, id: u64, query: &str) -> (Vec<Match>, u32) {
    let t = Instant::now();
    loop {
        let found = search(s, 1, id, query).unwrap();
        if !found.0.is_empty() {
            return found;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{query} never came");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The next `Screen` update for `id` within `within`; `None` when none came.
fn next_screen(s: &mut UnixStream, id: u64, within: Duration) -> Option<ScreenUpdate> {
    let end = Instant::now() + within;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        s.set_read_timeout(Some(left)).unwrap();
        match read_frame::<DaemonMsg>(s, MAX_FRAME) {
            Ok(DaemonMsg::Screen { session, update }) if session == id => return Some(update),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn row_text(sc: &Screen, row: usize) -> String {
    let cols = sc.size.cols as usize;
    sc.cells[row * cols..(row + 1) * cols]
        .iter()
        .map(|c| c.ch)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// Scrolled back to the top of a full scrollback of identical rows, output lands off-screen:
/// the cells and the offset shown stay the same, but the rows-scrolled count moves, and the
/// client must hear it (Find refreshes on it).
#[test]
fn a_screen_update_carries_a_scrolled_count_that_moved_alone() {
    // Needs a history trimmed to exactly 100 rows (alacritty); Ghostty trims whole pages. Its
    // count past a full history is GE6's `rows_scrolled_counts_past_full_history`.
    let d = Daemon::start_with(&[
        ("TWENTY2ND_SCROLLBACK_LINES", "100"),
        ("TWENTY2ND_ENGINE", "alacritty"),
    ]);
    let mut s = d.connect();
    let id = spawn(
        &mut s,
        "/bin/sh",
        &[
            "-c",
            "i=0; while [ $i -lt 300 ]; do echo AAA; i=$((i+1)); done; echo DONE; read x; \
             i=0; while [ $i -lt 30 ]; do echo AAA; i=$((i+1)); done; echo BBB; \
             i=0; while [ $i -lt 30 ]; do echo AAA; i=$((i+1)); done; sleep 30",
        ],
    );
    search_until_found(&mut s, id, "DONE");
    write_frame(
        &mut s,
        &ClientMsg::Scroll {
            session: id,
            lines: 1000,
        },
    )
    .unwrap();
    write_frame(&mut s, &ClientMsg::Attach { session: id }).unwrap();
    let mut screen: Option<Screen> = None;
    let before = loop {
        let u = next_screen(&mut s, id, Duration::from_secs(5)).expect("a screen");
        let scrolled = u.scrolled;
        apply(&mut screen, u).unwrap();
        if screen.as_ref().unwrap().display_offset == 100 {
            break scrolled;
        }
    };
    let shown = screen.clone().unwrap();
    assert!((0..24).all(|r| row_text(&shown, r) == "AAA"));

    // 62 rows (the echoed Enter, 30 + BBB + 30) go by below the viewport.
    write_frame(
        &mut s,
        &ClientMsg::Input {
            session: id,
            bytes: b"\r".to_vec(),
        },
    )
    .unwrap();
    let after = loop {
        let Some(u) = next_screen(&mut s, id, Duration::from_secs(5)) else {
            panic!("no screen update for output that only moved the count");
        };
        let scrolled = u.scrolled;
        apply(&mut screen, u).unwrap();
        if scrolled.wrapping_sub(before) >= 62 {
            break scrolled;
        }
    };
    assert_eq!(
        screen.as_ref(),
        Some(&shown),
        "the cells shown never changed"
    );
    // The search's base is the same count.
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (m, history) = search_until_found(&mut s, id, "BBB");
    assert_eq!(
        history, after,
        "Matches::history and ScreenUpdate::scrolled agree"
    );
    assert_eq!(m[0].line, 23 - 31, "BBB sits 31 rows above the bottom row");
}

/// `ScrollTo` names its line together with the count it was found at: rows that land between
/// the search and the request do not move the target.
#[test]
fn scroll_to_lands_on_its_line_after_more_output() {
    let d = Daemon::start();
    let mut s = d.connect();
    let id = spawn(
        &mut s,
        "/bin/sh",
        &[
            "-c",
            "for i in $(seq 1 120); do echo \"row $i FooBar\"; done; read x; \
             for i in $(seq 1 15); do echo more $i; done; echo AGAIN; sleep 30",
        ],
    );
    wait_output(&mut s, id);
    let (m, history) = search(&mut s, 2, id, "row 3 ").unwrap();
    let first = m[0];
    // 17 rows of output (the echoed Enter, 15, AGAIN) land after the search.
    write_frame(
        &mut s,
        &ClientMsg::Input {
            session: id,
            bytes: b"\r".to_vec(),
        },
    )
    .unwrap();
    search_until_found(&mut s, id, "AGAIN");
    let (now, _) = search(&mut s, 3, id, "row 3 ").unwrap();
    assert!(now[0].line < first.line, "the output moved it");
    write_frame(
        &mut s,
        &ClientMsg::ScrollTo {
            session: id,
            line: first.line,
            history,
        },
    )
    .unwrap();
    write_frame(&mut s, &ClientMsg::Attach { session: id }).unwrap();
    let mut screen: Option<Screen> = None;
    loop {
        let u = next_screen(&mut s, id, Duration::from_secs(5)).expect("never scrolled");
        apply(&mut screen, u).unwrap();
        let sc = screen.as_ref().unwrap();
        if sc.display_offset > 0 {
            let row = now[0].line + sc.display_offset as i32;
            assert!((0..24).contains(&row), "row 3 is not in view (row {row})");
            assert!(
                row_text(sc, row as usize).starts_with("row 3 "),
                "{:?}",
                row_text(sc, row as usize)
            );
            return;
        }
    }
}
