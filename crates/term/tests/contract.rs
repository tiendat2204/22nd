//! Track 0 contract: serde snapshots, exit info, bell/title events, pids.
#![cfg(unix)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_term::{CommandSpec, Exit, Screen, Session, Size, TermEvent};

const TIMEOUT: Duration = Duration::from_secs(3);

fn sh(script: &str) -> CommandSpec {
    CommandSpec {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        cwd: None,
        env: Vec::new(),
        env_remove: Vec::new(),
    }
}

fn spawn(script: &str) -> Session {
    Session::spawn(sh(script), Size { cols: 80, rows: 24 }).expect("spawn")
}

fn wait_until(what: &str, mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(start.elapsed() < TIMEOUT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn screen_serde_round_trip() {
    let s = spawn("printf 'a\\033[31mb'");
    wait_until("output", || s.screen().cells[1].ch == 'b');
    let scr = s.screen();
    let json = serde_json::to_string(&scr).expect("serialize");
    let back: Screen = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, scr);

    let spec = CommandSpec::login_shell();
    let json = serde_json::to_string(&spec).expect("serialize spec");
    assert_eq!(
        serde_json::from_str::<CommandSpec>(&json).expect("spec"),
        spec
    );
}

#[test]
fn bell_and_title_events() {
    let events: Arc<Mutex<Vec<TermEvent>>> = Arc::default();
    // The child waits for a line so the hook is installed before any output is parsed.
    let s = spawn("read x; printf '\\033]0;hi\\007\\007'; sleep 5");
    {
        let events = Arc::clone(&events);
        s.set_event_hook(Box::new(move |e| events.lock().unwrap().push(e)));
    }
    s.write(b"go\r").unwrap();
    wait_until("bell", || events.lock().unwrap().contains(&TermEvent::Bell));
    let got = events.lock().unwrap().clone();
    let title = got
        .iter()
        .position(|e| *e == TermEvent::Title("hi".into()))
        .expect("title event");
    let bell = got.iter().position(|e| *e == TermEvent::Bell).unwrap();
    assert!(title < bell, "events out of order: {got:?}");
    assert_eq!(s.title(), Some("hi".to_owned()));
}

#[test]
fn pid_and_foreground_pgid() {
    let s = spawn("sleep 5");
    assert!(s.pid().is_some());
    assert!(s.foreground_pgid().is_some());
}

#[test]
fn exit_has_code() {
    let s = spawn("exit 3");
    wait_until("exit", || s.exited().is_some());
    assert_eq!(s.exited(), Some(Exit { code: Some(3) }));
}

#[test]
fn wrapped_flag_set_for_soft_wrap() {
    let s = spawn("printf '%0120d' 0");
    wait_until("wrapped output", || s.screen().cells[80 + 39].ch == '0');
    let scr = s.screen();
    assert_eq!(scr.wrapped.len(), 24);
    assert!(scr.wrapped[0], "row 0 continues on row 1");
    assert!(!scr.wrapped[1], "row 1 ends the line");
}
