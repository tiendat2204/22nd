#![cfg(unix)]
use std::time::{Duration, Instant};

use twenty2nd_term::{palette, CommandSpec, EngineKind, Rgb, Screen, Session, Size};

/// How long a wait may take. Generous: it only matters when the condition never comes, and a
/// loaded machine can delay a PTY child by seconds.
const TIMEOUT: Duration = Duration::from_secs(30);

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

fn row_text(scr: &Screen, row: usize) -> String {
    let cols = scr.size.cols as usize;
    scr.cells[row * cols..(row + 1) * cols]
        .iter()
        .filter(|c| !c.wide_spacer)
        .map(|c| c.ch)
        .collect()
}

fn screen_text(scr: &Screen) -> String {
    (0..scr.size.rows as usize)
        .map(|r| row_text(scr, r))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the child was doing when a wait timed out (the screen alone cannot tell "never ran"
/// from "ran, output lost"): its exit, foreground group, and `ps` line (state, command).
fn child_state(s: &Session) -> String {
    let pid = s.pid();
    let ps = pid.map(|pid| {
        std::process::Command::new("ps")
            .args(["-o", "stat=,ucomm=,args=", "-p", &pid.to_string()])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_else(|e| format!("ps failed: {e}"))
    });
    format!(
        "pid {pid:?} exited {:?} foreground pgid {:?} ps {ps:?}",
        s.exited(),
        s.foreground_pgid()
    )
}

/// Polls `screen()` until `pred` holds or `timeout` elapses; panics with the last screen on timeout.
fn wait_for(s: &Session, pred: impl Fn(&Screen) -> bool, timeout: Duration) -> Screen {
    let start = Instant::now();
    loop {
        let scr = s.screen();
        if pred(&scr) {
            return scr;
        }
        if start.elapsed() > timeout {
            panic!(
                "timed out; {}; screen was:\n{}",
                child_state(s),
                screen_text(&scr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn echo_appears() {
    let s = spawn("printf hello");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("hello"), TIMEOUT);
}

#[test]
fn sgr_red_foreground() {
    let s = spawn("printf '\\033[31mR'");
    let scr = wait_for(&s, |scr| scr.cells[0].ch == 'R', TIMEOUT);
    let cell = &scr.cells[0];
    assert_ne!(cell.fg, palette::DEFAULT_FG);
    assert_eq!(cell.fg, palette::ANSI[1]);
    assert_eq!(palette::DEFAULT_FG, Rgb(0xfa, 0xfa, 0xfa));
    assert_eq!(palette::DEFAULT_BG, Rgb(0x09, 0x09, 0x0b));
}

#[test]
fn vietnamese_utf8() {
    let s = spawn("printf 'Tiếng Việt'");
    wait_for(
        &s,
        |scr| row_text(scr, 0).starts_with("Tiếng Việt"),
        TIMEOUT,
    );
}

#[test]
fn wide_char_takes_two_cells() {
    let s = spawn("printf '中a'");
    let scr = wait_for(&s, |scr| scr.cells[2].ch == 'a', TIMEOUT);
    assert_eq!(scr.cells[0].ch, '中');
    assert!(scr.cells[0].wide);
    assert!(scr.cells[1].wide_spacer);
    assert_eq!(scr.cells[2].ch, 'a');
}

#[test]
fn alt_screen_round_trip() {
    let s = spawn("printf 'base\\033[?1049hALT'; sleep 1; printf '\\033[?1049l'; sleep 5");
    // `?1049h` saves the cursor but does not home it (xterm semantics), so `ALT` is printed
    // after the 4 columns `base` occupied: row 0 reads "    ALT".
    wait_for(
        &s,
        |scr| scr.alt_screen && row_text(scr, 0).trim_start().starts_with("ALT"),
        TIMEOUT,
    );
    wait_for(
        &s,
        |scr| !scr.alt_screen && row_text(scr, 0).starts_with("base"),
        TIMEOUT,
    );
}

#[test]
fn app_cursor_flag() {
    let s = spawn("printf '\\033[?1h'");
    wait_for(&s, |scr| scr.app_cursor, TIMEOUT);
}

#[test]
fn bracketed_paste_flag() {
    let s = spawn("printf '\\033[?2004h'");
    wait_for(&s, |scr| scr.bracketed_paste, TIMEOUT);
}

#[test]
fn resize_changes_size() {
    // Controller ruling R2: no login shell; the child reads its size after the resize.
    let s = spawn("sleep 1; stty size; sleep 5");
    s.resize(Size {
        cols: 100,
        rows: 30,
    })
    .expect("resize");
    let scr = s.screen();
    assert_eq!(
        scr.size,
        Size {
            cols: 100,
            rows: 30
        }
    );
    assert_eq!(scr.cells.len(), 100 * 30);
    wait_for(&s, |scr| screen_text(scr).contains("30 100"), TIMEOUT);
}

#[test]
fn exit_is_reported() {
    let s = spawn("exit 3");
    let start = Instant::now();
    while s.exited().is_none() {
        assert!(
            start.elapsed() < TIMEOUT,
            "exit not reported within {TIMEOUT:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(s.exited(), Some(twenty2nd_term::Exit { code: Some(3) }));
}

#[test]
fn flood_does_not_block() {
    let s = spawn("yes | head -200000");
    for _ in 0..50 {
        let t = Instant::now();
        let _ = s.screen();
        let took = t.elapsed();
        // Generous bound: under heavy machine load (parallel builds) a call can be delayed by
        // scheduling alone. A reader holding the lock for the whole flood still takes seconds.
        assert!(took < Duration::from_millis(250), "screen() took {took:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn write_does_not_block_when_child_not_reading() {
    // In canonical mode macOS discards input past the line limit instead of blocking, so put
    // the tty in raw mode first; then the input queue fills and a direct write would block.
    let s = spawn("stty raw -echo; printf READY; sleep 5");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("READY"), TIMEOUT);
    let data = vec![b'x'; 1024 * 1024];
    let t = Instant::now();
    s.write(&data).expect("write");
    let took = t.elapsed();
    // A write that waited for the child would block for its whole `sleep 5`.
    assert!(took < Duration::from_secs(2), "write() took {took:?}");
}

#[test]
fn sync_update_times_out() {
    // The child stays alive (no exit flush): only the sync timeout can show SYNC.
    let s = spawn("printf '\\033[?2026hSYNC'; sleep 60");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("SYNC"), TIMEOUT);
}

#[test]
fn sync_update_flushed_at_exit() {
    let s = spawn("printf '\\033[?2026hEND'");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("END"), TIMEOUT);
}

#[test]
fn one_column_is_clamped() {
    let s = Session::spawn(sh("printf '中'"), Size { cols: 1, rows: 1 }).expect("spawn");
    wait_for(&s, |scr| scr.cells[0].ch == '中', TIMEOUT);
    assert_eq!(s.screen().size.cols, 2);
}

#[test]
fn combining_marks_kept() {
    let s = spawn("printf 'Tie\\314\\202\\314\\201ng'");
    let scr = wait_for(&s, |scr| row_text(scr, 0).starts_with("Tieng"), TIMEOUT);
    assert_eq!(scr.cells[2].ch, 'e');
    assert_eq!(scr.cells[2].zerowidth, vec!['\u{302}', '\u{301}']);
}

#[test]
fn dim_flag() {
    let s = spawn("printf '\\033[2mD\\033[0mN'");
    let scr = wait_for(&s, |scr| scr.cells[1].ch == 'N', TIMEOUT);
    assert_eq!(scr.cells[0].ch, 'D');
    assert!(scr.cells[0].dim);
    assert!(!scr.cells[1].dim);
}

#[test]
fn hidden_flag() {
    let s = spawn("printf '\\033[8mH\\033[0mN'");
    let scr = wait_for(&s, |scr| scr.cells[1].ch == 'N', TIMEOUT);
    assert!(scr.cells[0].hidden);
    assert!(!scr.cells[1].hidden);
}

#[test]
fn term_program_is_22nd() {
    let s = spawn("printf \"[$TERM_PROGRAM]\"");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("[22nd]"), TIMEOUT);
}

#[test]
fn env_remove_unsets_inherited_vars() {
    assert!(
        std::env::var_os("HOME").is_some(),
        "test needs HOME inherited"
    );
    let mut cmd = sh("printf '[%s]' \"${HOME-unset}\"");
    cmd.env_remove = vec!["HOME".into()];
    let s = Session::spawn(cmd, Size { cols: 80, rows: 24 }).expect("spawn");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("[unset]"), TIMEOUT);
}

#[test]
fn login_shell_drops_other_terminals_identity() {
    let spec = CommandSpec::login_shell();
    for var in [
        "TERM_PROGRAM_VERSION",
        "LC_TERMINAL",
        "ITERM_SESSION_ID",
        "CLAUDECODE",
    ] {
        assert!(
            spec.env_remove.iter().any(|v| v == var),
            "{var} not removed"
        );
    }
}

#[test]
fn write_reaches_child() {
    // Echo off, so `abc` on the next row is cat's output, not the tty echoing our input.
    let s = spawn("stty -echo; printf 'READY\\n'; cat");
    wait_for(&s, |scr| row_text(scr, 0).starts_with("READY"), TIMEOUT);
    s.write(b"abc\r").expect("write");
    wait_for(&s, |scr| row_text(scr, 1).starts_with("abc"), TIMEOUT);
}

#[test]
fn cursor_position_reply() {
    // Raw mode so the 6-byte reply `ESC [ 1 ; 1 R` reaches `dd` unbuffered and unechoed; the
    // ESC is shown as `E` so the reply is visible on screen.
    let s = spawn(
        "stty raw -echo; printf '\\033[6n'; r=$(dd bs=1 count=6 2>/dev/null); \
         printf '\\r\\n[%s]' \"$r\" | tr '\\033' E; sleep 5",
    );
    wait_for(&s, |scr| row_text(scr, 1).starts_with("[E[1;1R]"), TIMEOUT);
}

/// Owner decision after the M1-M3 review: 5000 lines of scrollback per terminal (was
/// alacritty's 10000), set in one place (`twenty2nd_term::SCROLLBACK_LINES`).
#[test]
fn scrollback_keeps_five_thousand_lines() {
    assert_eq!(twenty2nd_term::SCROLLBACK_LINES, 5000);
    let s = spawn("i=0; while [ $i -lt 7000 ]; do echo $i; i=$((i+1)); done; echo done");
    wait_for(
        &s,
        |scr| screen_text(scr).contains("done"),
        Duration::from_secs(10),
    );
    s.scroll(100_000);
    let scr = s.screen();
    let kept = scr.display_offset;
    assert_eq!(kept, s.history_size(), "scrolled to the top");
    match s.engine() {
        EngineKind::Alacritty => assert_eq!(kept, 5000, "history kept"),
        // Ghostty trims history in whole pages (spike: a 5000-line limit kept 4813 lines).
        EngineKind::Ghostty => assert!((4000..=5000).contains(&kept), "history kept: {kept}"),
    }
}
