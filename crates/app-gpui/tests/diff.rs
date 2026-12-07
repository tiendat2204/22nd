//! CHANGES through the Harness (twins of egui's `diff_view.rs` tests and the workspace's
//! `changes_view_*` / `close_shortcuts_*`): the view alone over a temp git repo, then in the
//! shell, where it follows the selected worktree and a close shortcut only dismisses it.

mod support;

use std::path::Path;
use std::process::Command as Git;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity};
use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_core::models::diff::{Doc, GitSource, SCROLL_ROWS};
use twenty2nd_core::workspace::commands::CHANGES_DEBOUNCE;
use twenty2nd_gpui::diff_view::{DiffView, ROW_H};

fn git(d: &Path, args: &[&str]) {
    twenty2nd_core::test_env::isolate_git();
    let st = Git::new("git")
        .current_dir(d)
        .envs([
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
        ])
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .status()
        .expect("git");
    assert!(st.success(), "git {args:?}");
}

fn put(d: &Path, rel: &str, s: &str) {
    std::fs::write(d.join(rel), s).unwrap();
}

/// A temp repo with one commit: `mod.txt`, `del.txt`.
fn repo() -> tempfile::TempDir {
    let d = twenty2nd_core::test_env::tempdir();
    git(d.path(), &["init", "-q", "-b", "main"]);
    put(d.path(), "mod.txt", "one\ntwo\nthree\n");
    put(d.path(), "del.txt", "x\ny\n");
    git(d.path(), &["add", "-A"]);
    git(d.path(), &["commit", "-qm", "init"]);
    d
}

/// The view alone in a window over `wt` (git), with the keyboard.
fn mount(h: &mut Harness, wt: &Path) -> Entity<DiffView> {
    let wt = wt.to_owned();
    let v = h.mount(move |_, cx| {
        cx.new(|cx| DiffView::standalone(wt, "main".into(), Arc::new(GitSource), cx))
    });
    let focus = h.read_entity(&v, |v| v.focus());
    h.focus(&focus);
    v
}

fn texts(h: &mut Harness, v: &Entity<DiffView>) -> Vec<String> {
    h.read_entity(v, |v| v.shown().texts())
}

fn has(t: &[String], s: &str) -> bool {
    t.iter().any(|x| x == s)
}

fn has_sub(t: &[String], s: &str) -> bool {
    t.iter()
        .any(|x| x.to_lowercase().contains(&s.to_lowercase()))
}

/// Draw until some text shown satisfies `want` (30 s at most: git on a loaded machine).
fn until_text(
    h: &mut Harness,
    v: &Entity<DiffView>,
    want: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        h.run_until_idle();
        let t = texts(h, v);
        if want(&t) {
            return t;
        }
        assert!(Instant::now() < deadline, "not reached; shown: {t:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn list_shows_statuses_paths_and_counts() {
    let d = repo();
    let p = d.path();
    put(p, "mod.txt", "one\nTWO\nthree\nfour\n");
    std::fs::remove_file(p.join("del.txt")).unwrap();
    put(p, "new.txt", "a\nb\n");
    put(p, "staged.txt", "s\n");
    git(p, &["add", "staged.txt"]);
    let mut h = Harness::new();
    let v = mount(&mut h, p);
    let t = until_text(&mut h, &v, |t| has(t, "mod.txt") && has(t, "new.txt"));
    for letter in ["M", "D", "?", "A"] {
        assert!(has(&t, letter), "plate {letter} in {t:?}");
    }
    for name in ["del.txt", "staged.txt"] {
        assert!(has(&t, name), "{name} in {t:?}");
    }
    assert!(has(&t, "+2") && has(&t, "−1"), "counts of mod.txt in {t:?}");
    assert!(has(&t, "CHANGES"), "heading");
    assert!(has_sub(&t, "4 files"), "summary in {t:?}");
}

#[test]
fn selecting_a_file_loads_its_diff() {
    let d = repo();
    let p = d.path();
    put(p, "mod.txt", "one\nTWO\nthree\n");
    put(p, "zzz.txt", "last file\n");
    let mut h = Harness::new();
    let v = mount(&mut h, p);
    // Files sort by path: `mod.txt` is first and selected, its diff arrives by job.
    let t = until_text(&mut h, &v, |t| has(t, "TWO"));
    assert!(has(&t, "two"), "deleted line shown: {t:?}");
    assert!(has_sub(&t, "@@ -1,3 +1,3 @@"), "hunk header: {t:?}");
    assert_eq!(h.read_entity(&v, |v| v.state().selected()), 0);
    h.keys("down");
    assert_eq!(h.read_entity(&v, |v| v.state().selected()), 1);
    let t = until_text(&mut h, &v, |t| has(t, "last file"));
    assert!(!has(&t, "TWO"), "old diff replaced");
    h.keys("up");
    until_text(&mut h, &v, |t| has(t, "TWO"));
    // A click on a row selects it too.
    h.click_on("changes-file-1");
    until_text(&mut h, &v, |t| has(t, "last file"));
}

#[test]
fn binary_file_gets_a_notice() {
    let d = repo();
    let p = d.path();
    std::fs::write(p.join("blob.bin"), [0u8, 159, 146, 150, 0, 1, 2]).unwrap();
    let mut h = Harness::new();
    let v = mount(&mut h, p);
    let t = until_text(&mut h, &v, |t| has_sub(t, "binary file"));
    assert!(
        has(&t, "bin"),
        "the list shows bin instead of counts: {t:?}"
    );
}

#[test]
fn truncated_diff_has_a_notice_and_stays_virtual() {
    let d = repo();
    let p = d.path();
    let big: String = (0..25_000).map(|i| format!("line {i}\n")).collect();
    put(p, "big.txt", &big);
    let mut h = Harness::new();
    let v = mount(&mut h, p);
    until_text(&mut h, &v, |t| has_sub(t, "line 5"));
    let (truncated, rows) = h.read_entity(&v, |v| match v.state().doc() {
        Doc::Ready { doc, .. } => (doc.truncated, doc.rows.len()),
        _ => panic!("diff not ready"),
    });
    assert!(truncated && rows > 19_000);
    // Only the visible rows are laid out.
    let laid = h.read_entity(&v, |v| v.shown().rows.len());
    assert!(laid < 200, "{laid} rows laid out");
    // The end of the diff: the notice row.
    h.update_in(&v, |v, cx| {
        let end = v.state().scroll() + 1.0e7;
        v.state_mut().set_scroll(end);
        cx.notify();
    });
    until_text(&mut h, &v, |t| has_sub(t, "truncated"));
    let laid = h.read_entity(&v, |v| v.shown().rows.len());
    assert!(laid < 200, "{laid} rows laid out at the end");
}

#[test]
fn escape_and_back_close_the_view() {
    let d = repo();
    put(d.path(), "mod.txt", "changed\n");
    let mut h = Harness::new();
    let v = mount(&mut h, d.path());
    until_text(&mut h, &v, |t| has(t, "mod.txt"));
    h.keys("escape");
    assert_eq!(h.read_entity(&v, |v| v.closes()), 1);
    h.keys("down");
    assert_eq!(
        h.read_entity(&v, |v| v.closes()),
        1,
        "a file key closes nothing"
    );
    h.click_on("changes-back");
    assert_eq!(h.read_entity(&v, |v| v.closes()), 2);
}

#[test]
fn empty_worktree_says_no_changes() {
    let d = repo();
    let mut h = Harness::new();
    let v = mount(&mut h, d.path());
    let t = until_text(&mut h, &v, |t| has_sub(t, "no changes"));
    assert!(has(&t, "CHANGES"));
}

#[test]
fn j_and_k_scroll_the_diff_and_r_reloads() {
    let d = repo();
    let p = d.path();
    let big: String = (0..300).map(|i| format!("row {i}\n")).collect();
    put(p, "big.txt", &big);
    let mut h = Harness::new();
    let v = mount(&mut h, p);
    until_text(&mut h, &v, |t| has(t, "row 1"));
    let scroll = |h: &mut Harness| h.read_entity(&v, |v| v.state().scroll());
    assert!(scroll(&mut h) < 1.0);
    h.keys("j");
    assert!(
        (scroll(&mut h) - SCROLL_ROWS * ROW_H).abs() < 1.0,
        "{}",
        scroll(&mut h)
    );
    h.keys("k");
    assert!(scroll(&mut h) < 1.0);
    // r picks up a new file.
    put(p, "zz.txt", "z\n");
    h.keys("r");
    until_text(&mut h, &v, |t| has(t, "zz.txt"));
    assert_eq!(h.read_entity(&v, |v| v.state().list().len()), 2);
}

#[test]
fn a_settled_view_asks_for_no_repaint() {
    let d = repo();
    put(d.path(), "mod.txt", "changed\n");
    let mut h = Harness::new();
    let v = mount(&mut h, d.path());
    until_text(&mut h, &v, |t| has(t, "changed"));
    // Let late wakes land, then look for quiet: no job in flight, no frame asked for.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let before = h.read_entity(&v, |v| v.render_count());
        std::thread::sleep(Duration::from_millis(100));
        h.advance(Duration::from_secs(2));
        let after = h.read_entity(&v, |v| v.render_count());
        if after == before {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "still drawing: {before} → {after}"
        );
    }
    let before = h.read_entity(&v, |v| v.render_count());
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        h.advance(Duration::from_secs(1));
    }
    assert_eq!(h.read_entity(&v, |v| v.render_count()), before);
}

fn changes_worktree(h: &mut Harness) -> Option<std::path::PathBuf> {
    let shell = h.shell();
    h.app(|cx| {
        shell
            .read(cx)
            .changes_view()
            .map(|v| v.read(cx).state().worktree().to_owned())
    })
}

#[test]
fn changes_view_follows_the_selected_worktree() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::ToggleChanges);
    assert_eq!(
        changes_worktree(&mut h).as_deref(),
        Some(Path::new("/r/app"))
    );
    h.core_mut(|c| c.select(Path::new("/r/app-x")));
    // It follows once the selection has rested (the debounce).
    let deadline = Instant::now() + Duration::from_secs(15);
    while changes_worktree(&mut h).as_deref() != Some(Path::new("/r/app-x")) {
        assert!(Instant::now() < deadline, "CHANGES never followed");
        std::thread::sleep(Duration::from_millis(10));
        h.advance_synced(CHANGES_DEBOUNCE / 4);
    }
    assert!(h.core(|c| c.changes.is_some()), "still open");
    // The pump polls its git jobs: the list leaves "Loading…" (`/r/app-x` is no repo here).
    let shell = h.shell();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let message = h.app(|cx| {
            let v = shell.read(cx).changes_view().cloned().unwrap();
            v.read(cx).shown().message.clone()
        });
        if message
            .as_deref()
            .is_some_and(|m| m.starts_with("Could not read"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "still {message:?}");
        std::thread::sleep(Duration::from_millis(10));
        h.advance_synced(Duration::from_millis(5));
    }
}

#[test]
fn close_shortcuts_only_dismiss_changes_never_the_hidden_pane() {
    let mut h = Harness::new();
    h.open_rig();
    let calls_before = h.backend().calls();
    let leaves = h.frame().panes.len();
    h.command(Command::ToggleChanges);
    assert!(changes_worktree(&mut h).is_some());
    assert!(h.frame().panes.is_empty(), "CHANGES covers the panes");
    let shell = h.shell();
    let keyboard = h.read_entity(&shell, |s| s.keyboard_session());
    assert_eq!(keyboard, None, "no terminal has the keyboard under CHANGES");
    h.keys("cmd-w");
    assert!(h.core(|c| c.changes.is_none()), "⌘W dismisses CHANGES");
    assert!(changes_worktree(&mut h).is_none());
    assert_eq!(h.backend().calls(), calls_before, "no pane was closed");
    assert_eq!(h.frame().panes.len(), leaves);
    // Esc closes it too, and never reaches the terminal behind.
    h.command(Command::ToggleChanges);
    assert!(changes_worktree(&mut h).is_some());
    h.keys("escape");
    assert!(changes_worktree(&mut h).is_none());
    let writes = h
        .backend()
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Write(..)))
        .count();
    assert_eq!(writes, 0, "the Esc reached no terminal");
}

/// G7 merge gate: ⌘W held with CHANGES open dismisses CHANGES once; its repeats close no
/// pane behind it and kill nothing.
#[test]
fn held_cmd_w_with_changes_open_only_dismisses_changes() {
    let mut h = Harness::new();
    h.open_rig();
    let leaves = h.frame().panes.len();
    h.command(Command::ToggleChanges);
    assert!(changes_worktree(&mut h).is_some());
    h.hold("cmd-w", 3);
    h.settle();
    assert!(h.core(|c| c.changes.is_none()), "CHANGES closed");
    assert!(changes_worktree(&mut h).is_none());
    assert_eq!(h.frame().panes.len(), leaves, "no pane closed");
    assert!(
        !h.backend()
            .calls()
            .iter()
            .any(|c| matches!(c, Call::Kill(_))),
        "nothing killed"
    );
}
