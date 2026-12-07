//! Freeze a live session and adopt it again, as a daemon upgrade does (in one process here).
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use twenty2nd_term::{CommandSpec, EngineKind, Exit, Screen, Session, Size};

const TIMEOUT: Duration = Duration::from_secs(3);

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("22nd-handoff-")
        .tempdir_in("/tmp")
        .expect("tempdir")
}

fn sh(script: &str, cwd: &Path) -> CommandSpec {
    CommandSpec {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        cwd: Some(cwd.to_path_buf()),
        env: Vec::new(),
        env_remove: Vec::new(),
    }
}

fn spawn(script: &str, cwd: &Path) -> Session {
    Session::spawn(sh(script, cwd), Size { cols: 80, rows: 24 }).expect("spawn")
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

fn wait_for(s: &Session, pred: impl Fn(&Screen) -> bool, timeout: Duration) -> Screen {
    let start = Instant::now();
    loop {
        let scr = s.screen();
        if pred(&scr) {
            return scr;
        }
        if start.elapsed() > timeout {
            panic!("timed out; screen was:\n{}", screen_text(&scr));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits for the child to write its pid (`echo $$ > F`) and returns it.
fn wait_pid(path: &Path) -> i32 {
    let start = Instant::now();
    loop {
        if let Ok(s) = std::fs::read_to_string(path) {
            if s.ends_with('\n') {
                return s.trim().parse().expect("pid");
            }
        }
        assert!(start.elapsed() < TIMEOUT, "child never wrote its pid");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Kills the child's process group and reaps it. A frozen child is forgotten by its session,
/// and this test process is still its parent, so nothing else would reap it.
struct Reap(i32);

impl Drop for Reap {
    fn drop(&mut self) {
        // SAFETY: the child is a session leader we spawned, so `-pid` is its own group.
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
            libc::waitpid(self.0, std::ptr::null_mut(), 0);
        }
    }
}

struct Child {
    dir: tempfile::TempDir,
    session: Session,
    pid: i32,
    _reap: Reap,
}

/// Spawns `script` in a temp dir; the script must start with `echo $$ > F;`.
fn start(script: &str) -> Child {
    let dir = tmp();
    let session = spawn(script, dir.path());
    let pid = wait_pid(&dir.path().join("F"));
    assert_eq!(session.pid(), Some(pid));
    Child {
        dir,
        session,
        pid,
        _reap: Reap(pid),
    }
}

fn file(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    dir.path().join(name)
}

/// Rows a full history holds at least: alacritty keeps exactly `scrollback_lines()`, Ghostty
/// trims whole pages (spike: a 5000-line limit kept 4813 lines).
fn full_history(s: &Session) -> usize {
    let lines = twenty2nd_term::scrollback_lines();
    match s.engine() {
        EngineKind::Alacritty => lines,
        EngineKind::Ghostty => lines * 4 / 5,
    }
}

fn handoff(s: Session) -> Session {
    let frozen = s.freeze().expect("freeze");
    Session::adopt(frozen).expect("adopt")
}

#[test]
fn freeze_adopt_keeps_child_alive() {
    let c = start("echo $$ > F; read x; printf \"got:$x\"; sleep 5");
    let frozen = c.session.freeze().expect("freeze");
    assert_eq!(frozen.pid, c.pid);
    assert!(alive(c.pid), "child died on freeze");
    let s = Session::adopt(frozen).expect("adopt");
    assert!(alive(c.pid), "child died on adopt");
    s.write(b"yo\r").expect("write");
    wait_for(&s, |scr| screen_text(scr).contains("got:yo"), TIMEOUT);
    assert!(alive(c.pid), "child died after adopt");
}

#[test]
fn freeze_does_not_signal_child() {
    let c = start("trap 'echo HUP > G' HUP TERM; echo $$ > F; while :; do sleep 0.05; done");
    let s = handoff(c.session);
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !file(&c.dir, "G").exists(),
        "child was signalled during handoff"
    );
    assert!(alive(c.pid));
    assert!(s.exited().is_none());
}

#[test]
fn bytes_written_while_frozen_arrive() {
    let c = start(
        "echo $$ > F; while [ ! -e T ]; do sleep 0.02; done; sleep 0.2; printf late; sleep 5",
    );
    let frozen = c.session.freeze().expect("freeze");
    std::fs::write(file(&c.dir, "T"), b"").expect("touch T");
    std::thread::sleep(Duration::from_millis(500));
    let s = Session::adopt(frozen).expect("adopt");
    wait_for(&s, |scr| screen_text(scr).contains("late"), TIMEOUT);
}

/// Adopting a child of this very process (as the old daemon does when it takes its sessions
/// back after a failed takeover): it is reaped, so it does not linger as a zombie, and its real
/// exit code is reported. (A session adopted by another process reports `code: None`.)
#[test]
fn adopted_own_child_reports_exit_code() {
    let c = start("echo $$ > F; read x; exit 7");
    let s = handoff(c.session);
    assert_eq!(s.exited(), None);
    s.write(b"\r").expect("write");
    let start = Instant::now();
    while s.exited().is_none() {
        assert!(start.elapsed() < TIMEOUT, "exit not reported within 3s");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(s.exited(), Some(Exit { code: Some(7) }));
    assert!(!alive(c.pid), "the child was not reaped");
}

#[test]
fn adopted_resize_reaches_child() {
    let c = start("echo $$ > F; read x; stty size; sleep 5");
    let s = handoff(c.session);
    s.resize(Size {
        cols: 100,
        rows: 30,
    })
    .expect("resize");
    assert_eq!(
        s.screen().size,
        Size {
            cols: 100,
            rows: 30
        }
    );
    s.write(b"\r").expect("write");
    wait_for(&s, |scr| screen_text(scr).contains("30 100"), TIMEOUT);
}

#[test]
fn adopt_restores_screen_and_cursor() {
    let c = start(
        "printf 'one\\r\\ntwo \\033[31mred\\033[0m \\033[1mbold\\033[0m 中\\r\\n\\033[2;5H'; \
         echo $$ > F; read x",
    );
    let before = wait_for(
        &c.session,
        |scr| screen_text(scr).contains("中") && scr.cursor == (4, 1),
        TIMEOUT,
    );
    let s = handoff(c.session);
    assert_eq!(s.screen(), before);
}

#[test]
fn adopt_restores_alt_and_primary() {
    let c = start(
        "printf base; printf '\\033[?1049h\\033[HALT\\033[?1h\\033[?2004h'; echo $$ > F; \
         read x; printf '\\033[?1049l'; sleep 5",
    );
    wait_for(
        &c.session,
        |scr| scr.alt_screen && scr.bracketed_paste && row_text(scr, 0).starts_with("ALT"),
        TIMEOUT,
    );
    let s = handoff(c.session);
    let scr = s.screen();
    assert!(scr.alt_screen && scr.app_cursor && scr.bracketed_paste);
    assert!(
        row_text(&scr, 0).starts_with("ALT"),
        "{}",
        screen_text(&scr)
    );
    s.write(b"\r").expect("write");
    wait_for(
        &s,
        |scr| !scr.alt_screen && row_text(scr, 0).starts_with("base"),
        TIMEOUT,
    );
}

#[test]
fn adopt_restores_scrollback() {
    let c = start("seq 1 200; echo $$ > F; read x");
    wait_for(&c.session, |scr| screen_text(scr).contains("200"), TIMEOUT);
    let s = handoff(c.session);
    s.scroll(1000);
    let scr = s.screen();
    assert_eq!(row_text(&scr, 0).trim_end(), "1", "{}", screen_text(&scr));
}

#[test]
fn adopt_restores_title() {
    let c = start("printf '\\033]2;Tiếng Việt; title\\007'; echo $$ > F; read x");
    let start_t = Instant::now();
    while c.session.title().is_none() {
        assert!(start_t.elapsed() < TIMEOUT, "title never set");
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = handoff(c.session);
    assert_eq!(s.title().as_deref(), Some("Tiếng Việt; title"));
}

/// Freezes a live child, replaces the state with `state`, adopts: adopt must succeed on a
/// blank screen, report the restore error, and keep the child alive and reachable. Returns the
/// error and the engine the blank screen runs on.
fn adopt_with_state(state: Vec<u8>) -> (String, EngineKind) {
    let c = start("trap 'echo HUP > G' HUP TERM; echo $$ > F; read x; printf \"got:$x\"; sleep 5");
    let mut frozen = c.session.freeze().expect("freeze");
    frozen.state = state;
    let s = Session::adopt(frozen).expect("adopt must keep the child");
    let err = s.state_restore_error().expect("restore error reported");
    assert!(alive(c.pid));
    s.write(b"yo\r").expect("write");
    wait_for(&s, |scr| screen_text(scr).contains("got:yo"), TIMEOUT);
    assert!(!file(&c.dir, "G").exists(), "child was signalled");
    assert!(alive(c.pid));
    (err, s.engine())
}

/// A state envelope (state v2) as another build would write it.
fn envelope(tag: &str, inner: &[u8]) -> Vec<u8> {
    postcard::to_stdvec(&(twenty2nd_term::state::STATE_VERSION, tag, inner)).expect("encode")
}

#[test]
fn state_rejects_unknown_version() {
    let (err, engine) = adopt_with_state(postcard::to_stdvec(&99u32).expect("encode"));
    assert!(err.contains("state version"), "unexpected error: {err}");
    assert_eq!(engine, EngineKind::Alacritty);
}

#[test]
fn adopt_with_bad_state_keeps_child() {
    // A corrupt envelope (state v2) and a corrupt bare alacritty payload (v1, as a v3 handoff
    // sends it): both start blank on alacritty and keep the child.
    for version in [
        twenty2nd_term::state::STATE_VERSION,
        twenty2nd_term::state::V1_VERSION,
    ] {
        let mut garbage = postcard::to_stdvec(&version).expect("encode");
        garbage.extend((0..4096u32).map(|i| (i * 31 % 256) as u8));
        let (err, engine) = adopt_with_state(garbage);
        assert!(!err.is_empty());
        assert_eq!(engine, EngineKind::Alacritty, "version {version}");
    }
}

/// Review Focus 2: a Ghostty state reaching a build that cannot read it (rolled back to a
/// build without the engine, or a corrupt snapshot on one with it). The child and PTY are
/// kept, the screen starts blank (on alacritty without the engine), and the restore error
/// names the engine tag.
#[test]
fn ghostty_state_without_ghostty_starts_blank() {
    let tag = EngineKind::Ghostty.tag();
    let (err, engine) = adopt_with_state(envelope(tag, b"not a libghostty-vt snapshot"));
    assert!(err.contains(tag), "unexpected error: {err}");
    if EngineKind::Ghostty.available() {
        assert_eq!(engine, EngineKind::Ghostty);
    } else {
        assert!(err.contains("this build runs alacritty_terminal"), "{err}");
        assert_eq!(engine, EngineKind::Alacritty);
    }
}

/// A different libghostty-vt's snapshot is not read by any build of this version.
#[test]
fn other_ghostty_version_starts_blank_on_alacritty() {
    let (err, engine) = adopt_with_state(envelope("libghostty-vt 1.0.1 snapshot v1", b"bytes"));
    assert!(
        err.starts_with("terminal state from libghostty-vt 1.0.1 snapshot v1, this build runs"),
        "{err}"
    );
    assert_eq!(engine, EngineKind::Alacritty);
}

/// An envelope without bytes (the sender could not fit the state) is a blank screen on the
/// tagged engine when this build has it, with no restore error.
#[test]
fn empty_envelope_starts_blank_on_its_engine() {
    for kind in [EngineKind::Alacritty, EngineKind::Ghostty] {
        let c = start("echo $$ > F; read x; printf \"got:$x\"; sleep 5");
        let mut frozen = c.session.freeze().expect("freeze");
        frozen.state = envelope(kind.tag(), &[]);
        let s = Session::adopt(frozen).expect("adopt");
        assert_eq!(s.state_restore_error(), None);
        let want = if kind.available() {
            kind
        } else {
            EngineKind::Alacritty
        };
        assert_eq!(s.engine(), want);
        s.write(b"yo\r").expect("write");
        wait_for(&s, |scr| screen_text(scr).contains("got:yo"), TIMEOUT);
    }
}

/// The state a freeze hands over is a v2 envelope naming the session's engine (the one
/// `TWENTY2ND_ENGINE` picked for new sessions), and the adopter runs that engine again.
#[test]
fn frozen_state_is_an_engine_tagged_envelope() {
    let c = start("echo $$ > F; read x");
    let engine = c.session.engine();
    assert_eq!(engine, twenty2nd_term::engine_for_new_sessions());
    let frozen = c.session.freeze().expect("freeze");
    let (version, _) = postcard::take_from_bytes::<u32>(&frozen.state).expect("version");
    assert_eq!(version, 2);
    assert_eq!(
        twenty2nd_term::state::engine_of(&frozen.state),
        Some(engine)
    );
    let s = Session::adopt(frozen).expect("adopt");
    assert_eq!(s.state_restore_error(), None);
    assert_eq!(s.engine(), engine);
}

#[test]
fn good_state_reports_no_restore_error() {
    let c = start("echo $$ > F; read x");
    let s = handoff(c.session);
    assert_eq!(s.state_restore_error(), None);
}

#[test]
fn huge_resize_is_capped() {
    use twenty2nd_term::state::{MAX_CELLS, MAX_COLS};
    assert_eq!(MAX_CELLS, 500_000);
    assert_eq!(MAX_COLS, 1000);
    let dir = tmp();
    let s = spawn("sleep 5", dir.path());
    s.resize(Size {
        cols: 1001,
        rows: 500,
    })
    .expect("resize");
    let size = s.screen().size;
    assert!(
        size.cols as usize * size.rows as usize <= MAX_CELLS,
        "{size:?}"
    );
    assert_eq!(size.cols, 1000);
    s.resize(Size {
        cols: 999,
        rows: u16::MAX,
    })
    .expect("resize");
    let size = s.screen().size;
    assert_eq!(
        size,
        Size {
            cols: 999,
            rows: (MAX_CELLS / 999) as u16
        }
    );
    let big = Session::spawn(
        sh("sleep 5", dir.path()),
        Size {
            cols: u16::MAX,
            rows: u16::MAX,
        },
    )
    .expect("spawn");
    let size = big.screen().size;
    assert!(
        size.cols as usize * size.rows as usize <= MAX_CELLS,
        "{size:?}"
    );
}

/// Fix C3: a leader group seen empty before the handoff stays unowned after it, even if by
/// then its pgid names a live, unrelated group (simulated by swapping in such a group's pid).
#[test]
fn adopt_keeps_a_lost_leader_group_unowned() {
    use std::os::unix::process::CommandExt;
    let dir = tmp();
    let s = spawn("exit 0", dir.path());
    let start = Instant::now();
    while s.exited().is_none() {
        assert!(start.elapsed() < TIMEOUT, "leader never exited");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!s.leader_group_owned());
    let mut frozen = s.freeze().expect("freeze");
    assert!(!frozen.leader_group_owned);

    let mut unrelated = std::process::Command::new("/bin/sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    frozen.pid = unrelated.id() as i32;
    let adopted = Session::adopt(frozen).expect("adopt");
    let owned = adopted.leader_group_owned();
    drop(adopted);
    let _ = unrelated.kill();
    let _ = unrelated.wait();
    assert!(!owned, "a reused pgid counted as the session's");
}

/// Fix C3: a running leader's group is still owned after the handoff.
#[test]
fn adopt_carries_an_owned_leader_group() {
    let c = start("echo $$ > F; sleep 5");
    let frozen = c.session.freeze().expect("freeze");
    assert!(frozen.leader_group_owned);
    let s = Session::adopt(frozen).expect("adopt");
    assert!(s.leader_group_owned());
}

/// Fix C2: a session adopted paused reads nothing until `resume`; frozen again before that,
/// it hands back a PTY whose output is all still there.
#[test]
fn paused_adopt_reads_nothing_until_resume() {
    let c = start("echo $$ > F; read x; echo got-$x; sleep 5");
    let frozen = c.session.freeze().expect("freeze");
    let paused = Session::adopt_paused(frozen).expect("adopt paused");
    paused.write(b"one\r").expect("write");
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !screen_text(&paused.screen()).contains("got-one"),
        "a paused session read the PTY"
    );
    let frozen = paused.freeze().expect("freeze paused");
    let s = Session::adopt_paused(frozen).expect("adopt paused again");
    s.resume();
    wait_for(&s, |scr| screen_text(scr).contains("got-one"), TIMEOUT);
}

/// Daemon audit item 7: the state sent to a new daemon drops the oldest history to fit
/// `MAX_STATE_BYTES`, but a failed handover re-adopts in this process from the `Frozen` it
/// kept: that must give back all the history the live session had, not the trimmed copy.
#[test]
fn local_readopt_keeps_history_the_wire_state_trimmed() {
    let lines = twenty2nd_term::scrollback_lines() + 200;
    let script = format!(
        "echo $$ > F; awk 'BEGIN {{ for (i = 0; i < {lines}; i++) {{ s = sprintf(\"\\033[38;2;%d;80;%dm%05d\", i % 256, (i * 7) % 256, i); for (j = 0; j < 290; j++) s = s sprintf(\"%c\", 97 + (i + j) % 26); print s }} }}'; echo; echo done; read x"
    );
    let dir = tmp();
    let session = Session::spawn(
        sh(&script, dir.path()),
        Size {
            cols: 300,
            rows: 24,
        },
    )
    .expect("spawn");
    let pid = wait_pid(&dir.path().join("F"));
    let _reap = Reap(pid);
    wait_for(
        &session,
        |scr| screen_text(scr).lines().any(|l| l.trim_end() == "done"),
        Duration::from_secs(60),
    );
    let history = session.history_size();
    assert!(history >= full_history(&session), "history {history}");
    let frozen = session.freeze().expect("freeze");
    assert!(
        frozen.state.len() <= twenty2nd_term::state::MAX_STATE_BYTES,
        "the state sent on the wire must stay within budget: {} bytes",
        frozen.state.len()
    );
    let back = Session::adopt(frozen).expect("adopt");
    assert_eq!(
        back.history_size(),
        history,
        "history lost on local re-adopt"
    );
}

/// Codex review: the rollback copy kept by `freeze` must be bounded. Serialization gives
/// every linked cell its own copy of the OSC 8 URI, so a long linked scrollback can encode to
/// far more than the live session holds; several such sessions during one upgrade could take
/// the daemon out of memory before the new daemon has the PTYs. Past the rollback cap the
/// copy is not kept (re-adopting here then restores the trimmed wire state).
#[test]
fn rollback_copy_of_a_huge_linked_scrollback_is_bounded() {
    let lines = twenty2nd_term::scrollback_lines() + 200;
    let uri = format!("https://example.invalid/{}", "u".repeat(100));
    let script = format!(
        "echo $$ > F; printf '\\033]8;;{uri}\\033\\\\'; awk 'BEGIN {{ for (i = 0; i < {lines}; i++) {{ s = sprintf(\"%05d\", i); for (j = 0; j < 74; j++) s = s sprintf(\"%c\", 97 + (i + j) % 26); print s }} }}'; printf '\\033]8;;\\033\\\\'; echo; echo done; read x"
    );
    let dir = tmp();
    let session = spawn(&script, dir.path());
    let pid = wait_pid(&dir.path().join("F"));
    let _reap = Reap(pid);
    wait_for(
        &session,
        |scr| screen_text(scr).lines().any(|l| l.trim_end() == "done"),
        Duration::from_secs(60),
    );
    assert!(session.history_size() >= full_history(&session));
    let frozen = session.freeze().expect("freeze");
    let max = twenty2nd_term::state::MAX_STATE_BYTES;
    assert!(frozen.state.len() <= max, "{} bytes", frozen.state.len());
    if let Some(local) = &frozen.local_state {
        assert!(
            local.len() <= twenty2nd_term::state::MAX_ROLLBACK_STATE_BYTES,
            "unbounded rollback copy: {} bytes",
            local.len()
        );
    }
    let back = Session::adopt(frozen).expect("adopt");
    wait_for(
        &back,
        |scr| screen_text(scr).lines().any(|l| l.trim_end() == "done"),
        TIMEOUT,
    );
}
