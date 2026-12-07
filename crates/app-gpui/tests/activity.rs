//! G7: the sidebar's Activity mode through the whole shell. ⌘. swaps the worktree list for
//! the panes that need you (blocked, error, done, working), click or Enter focuses a pane
//! in whatever worktree and stays in the mode, ↑ ↓ move, Esc leaves it (and never reaches a
//! terminal); the sidebar's head and footer stay. Reports come from the fake backend.

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use support::{sel, Harness};
use twenty2nd_core::fake_backend::Call;
use twenty2nd_core::workspace::pane_status::PaneStatus;
use twenty2nd_gpui::activity_view::EMPTY_TEXT;
use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

fn report(state: ProgramState, msg: Option<&str>) -> SessionReport {
    SessionReport {
        program: Some(ProgramView {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: msg.map(str::to_owned),
        }),
        cwd: None,
    }
}

fn rig() -> Harness {
    let mut h = Harness::new();
    h.open_rig();
    h
}

fn mode(h: &mut Harness) -> bool {
    h.core(|c| c.activity_mode())
}

fn focused(h: &mut Harness) -> (PathBuf, SessionId) {
    h.core(|c| {
        (
            c.layout.selected.clone().unwrap(),
            c.focused_pane_session().unwrap(),
        )
    })
}

fn select(h: &mut Harness, path: &str) {
    h.core_mut(|c| c.select(Path::new(path)));
    h.wait_core("the worktree's shell", |c| c.pending_spawns.is_empty());
    h.settle();
}

fn set(h: &mut Harness, id: SessionId, state: ProgramState, msg: Option<&str>) {
    h.backend().set_report(id, report(state, msg));
}

fn wait_status(h: &mut Harness, id: SessionId, want: PaneStatus) {
    h.wait_core("the report lands", move |c| {
        c.pane_statuses.get(&id) == Some(&want)
    });
    h.settle();
}

/// Bytes written to any PTY.
fn writes(h: &Harness) -> Vec<Vec<u8>> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(_, b) => Some(b),
            _ => None,
        })
        .collect()
}

fn row(id: SessionId) -> &'static str {
    sel(format!("activity-row:{id}"))
}

/// `/r/app`'s shell `a` blocked, `/r/app-x`'s shell `b` (selected, focused) working.
fn two_worktrees() -> (Harness, SessionId, SessionId) {
    let mut h = rig();
    let (_, a) = focused(&mut h);
    select(&mut h, "/r/app-x");
    let (_, b) = focused(&mut h);
    assert_ne!(a, b);
    set(&mut h, a, ProgramState::Blocked, Some("Allow Bash?"));
    set(&mut h, b, ProgramState::Working, None);
    wait_status(&mut h, a, PaneStatus::Waiting);
    wait_status(&mut h, b, PaneStatus::Running);
    (h, a, b)
}

#[test]
fn cmd_period_toggles_activity() {
    let mut h = rig();
    assert!(h.has_element("side-list"));
    h.keys("cmd-.");
    assert!(mode(&mut h), "⌘. enters");
    assert!(h.has_element("activity"));
    assert!(
        !h.has_element("side-list"),
        "the worktree list is swapped out"
    );
    assert!(h.has_element("side-head"), "the head stays");
    assert!(h.has_element("side-foot"), "the footer stays");
    h.keys("cmd-.");
    assert!(!mode(&mut h), "⌘. again leaves");
    assert!(!h.has_element("activity"));
    assert!(h.has_element("side-list"));
    assert!(writes(&h).is_empty(), "no key reached a terminal");
}

#[test]
fn rows_ordered_by_urgency() {
    let (mut h, a, b) = two_worktrees();
    // A second tab in `/r/app-x` whose shell errors.
    h.command(twenty2nd_core::commands::Command::NewTab);
    h.wait_core("the tab's shell", |c| c.pending_spawns.is_empty());
    h.settle();
    let (_, e) = focused(&mut h);
    set(&mut h, e, ProgramState::Error, Some("boom"));
    wait_status(&mut h, e, PaneStatus::Error);
    // Watch `b` again so `e`'s Error is the only change.
    h.command(twenty2nd_core::commands::Command::SelectTab(0));
    h.keys("cmd-.");
    let y = |h: &mut Harness, id| h.bounds_of(row(id)).origin.y;
    let (ya, ye, yb) = (y(&mut h, a), y(&mut h, e), y(&mut h, b));
    assert!(
        ya < ye && ye < yb,
        "blocked, error, working: {ya:?} {ye:?} {yb:?}"
    );
    let order: Vec<SessionId> = h.core(|c| {
        c.activity_list(0.0)
            .iter()
            .map(|r| r.item.session)
            .collect()
    });
    assert_eq!(order, [a, e, b]);
}

#[test]
fn enter_focuses_pane_across_worktrees() {
    let (mut h, a, b) = two_worktrees();
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app-x"), b));
    h.keys("cmd-.");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(a), "top row");
    h.keys("enter");
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app"), a));
    assert!(mode(&mut h), "still in Activity");
    h.keys("down");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(b));
    h.keys("enter");
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app-x"), b));
    h.keys("up");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(a));
    // A click on a row does the same.
    h.click_on(row(a));
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app"), a));
    assert!(mode(&mut h));
    // The keys stay with the list after a click.
    h.keys("down");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(b));
    assert!(writes(&h).is_empty(), "no key reached a terminal");
}

#[test]
fn esc_leaves_activity_mode() {
    let (mut h, _a, b) = two_worktrees();
    h.keys("cmd-.");
    assert!(mode(&mut h));
    h.keys("escape");
    assert!(!mode(&mut h), "Esc leaves");
    assert!(h.has_element("side-list"));
    assert!(writes(&h).is_empty(), "that Esc never reached a terminal");
    // The keyboard is back on the focused pane: typing goes to it.
    h.type_text("x");
    h.wait_core("the typed key", |_| true);
    let w = writes(&h);
    assert_eq!(w.concat(), b"x", "typed into the pane");
    assert_eq!(focused(&mut h).1, b);
    // A second Esc does nothing more to the shell (the mode stays off).
    h.keys("escape");
    assert!(!mode(&mut h));
}

#[test]
fn empty_state_text() {
    assert_eq!(EMPTY_TEXT, "Nothing needs you");
    let mut h = rig();
    h.keys("cmd-.");
    assert!(h.has_element("activity-empty"));
    let (_, a) = focused(&mut h);
    assert!(!h.has_element(row(a)), "an idle shell is not listed");
    set(&mut h, a, ProgramState::Blocked, Some("Allow?"));
    wait_status(&mut h, a, PaneStatus::Waiting);
    assert!(h.has_element(row(a)));
    assert!(!h.has_element("activity-empty"));
}

/// In Activity mode with a blocked row (static mark) and nothing changing: no frame.
#[test]
fn activity_idle_renders_flat() {
    let mut h = rig();
    let (_, a) = focused(&mut h);
    select(&mut h, "/r/app-x");
    set(&mut h, a, ProgramState::Blocked, Some("Allow Bash?"));
    wait_status(&mut h, a, PaneStatus::Waiting);
    h.keys("cmd-.");
    assert!(h.has_element(row(a)));
    h.settle();
    h.settle();
    let renders = h.render_count();
    let shell = h.shell_renders();
    for _ in 0..50 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(h.render_count(), renders, "no repaint while idle");
    assert_eq!(h.shell_renders(), shell);
}

#[test]
fn activity_pairs_meet_4_5() {
    use twenty2nd_design::theme::{contrast, dark, light};
    for theme in [dark(), light()] {
        let pairs = twenty2nd_gpui::activity_view::contrast_pairs(theme);
        assert!(pairs.len() >= 6, "every Activity text pair is listed");
        for (name, text, bg) in pairs {
            let ratio = contrast(text, bg);
            assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
        }
    }
}
