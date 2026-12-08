//! G7: the Activity mode in the core: items gathered from every worktree, the mode switch,
//! the highlight and Enter (focus the pane, stay in the mode).

use std::path::{Path, PathBuf};
use std::time::Instant;

use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

use super::rig::Rig;
use crate::commands::Command;
use crate::features::Features;
use crate::workspace::pane_status::PaneStatus;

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

/// Tick with the window unfocused (no pane is watched, so a Done stays latched).
fn tick_away(r: &mut Rig) {
    r.core.tick(Instant::now(), false);
}

/// Tick with the window focused (the focused pane and the Activity list are watched).
fn tick_here(r: &mut Rig) {
    r.core.tick(Instant::now(), true);
}

/// `/r/app`'s shell `a` blocked ("Allow Bash?"), `/r/app-x`'s shell `b` working (selected),
/// every gpui feature on.
fn two_worktrees() -> (Rig, SessionId, SessionId) {
    let mut r = Rig::new();
    r.core.set_features(Features::GPUI);
    let a = r.tab_sessions()[0];
    r.select("/r/app-x");
    let b = r.tab_sessions()[0];
    r.backend
        .set_report(a, report(ProgramState::Blocked, Some("Allow Bash?")));
    r.backend.set_report(b, report(ProgramState::Working, None));
    tick_away(&mut r);
    assert_eq!(r.core.pane_statuses[&a], PaneStatus::Waiting);
    assert_eq!(r.core.pane_statuses[&b], PaneStatus::Running);
    (r, a, b)
}

fn focused(r: &Rig) -> (PathBuf, SessionId) {
    (
        r.core.layout.selected.clone().unwrap(),
        r.core.focused_pane_session().unwrap(),
    )
}

#[test]
fn items_come_from_every_worktree_with_labels_msg_and_since() {
    let (r, a, b) = two_worktrees();
    let items = r.core.activity_items();
    let ia = items.iter().find(|i| i.session == a).expect("a listed");
    assert_eq!(ia.worktree, Path::new("/r/app"));
    assert_eq!(ia.worktree_label, "main");
    assert_eq!(ia.tab_label, format!("1:{}", r.core.name_of(a)));
    assert_eq!(ia.status, PaneStatus::Waiting);
    assert_eq!(ia.msg.as_deref(), Some("Allow Bash?"));
    assert!(ia.since.is_some());
    let ib = items.iter().find(|i| i.session == b).expect("b listed");
    assert_eq!(ib.worktree_label, "x");
    assert_eq!(ib.status, PaneStatus::Running);
    assert_eq!(ib.msg, None);
    let rows = r.core.activity_list(r.core.clock(Instant::now()));
    let order: Vec<SessionId> = rows.iter().map(|row| row.item.session).collect();
    assert_eq!(order, [a, b], "blocked before working");
}

/// G37: a Running item carries its program's progress (its row draws the pie, as its tab
/// does); any other state carries none.
#[test]
fn running_items_carry_their_progress() {
    let (mut r, a, b) = two_worktrees();
    let with = |state, pct| SessionReport {
        program: Some(ProgramView {
            progress: pct,
            ..report(state, None).program.unwrap()
        }),
        cwd: None,
    };
    r.backend
        .set_report(b, with(ProgramState::Working, Some(40)));
    r.backend
        .set_report(a, with(ProgramState::Blocked, Some(30)));
    tick_away(&mut r);
    let items = r.core.activity_items();
    let item = |id| items.iter().find(|i| i.session == id).unwrap();
    assert_eq!(item(b).status, PaneStatus::Running);
    assert_eq!(item(b).progress, Some(40));
    assert_eq!(item(a).status, PaneStatus::Waiting);
    assert_eq!(item(a).progress, None, "only a Running mark is a pie");
    let rows = r.core.activity_list(0.0);
    let row = rows.iter().find(|row| row.item.session == b).unwrap();
    assert_eq!(row.item.progress, Some(40), "the row carries it");
    // No progress reported: none (the spinner).
    r.backend.set_report(b, with(ProgramState::Working, None));
    tick_away(&mut r);
    let items = r.core.activity_items();
    assert_eq!(
        items.iter().find(|i| i.session == b).unwrap().progress,
        None
    );
}

#[test]
fn idle_panes_are_not_listed() {
    let mut r = Rig::new();
    r.core.set_features(Features::GPUI);
    tick_away(&mut r);
    assert!(r.core.activity_list(0.0).is_empty());
}

#[test]
fn toggle_needs_the_feature() {
    let mut r = Rig::new();
    r.core.toggle_activity();
    assert!(!r.core.activity_mode(), "Features::NONE");
    r.core.set_features(Features::GPUI);
    r.run(Command::ToggleActivity);
    assert!(r.core.activity_mode());
    r.run(Command::ToggleActivity);
    assert!(!r.core.activity_mode());
    r.core.toggle_activity();
    r.core.leave_activity();
    assert!(!r.core.activity_mode());
    // Turning the feature off leaves the mode too (it does not come back with it).
    r.core.toggle_activity();
    r.core.set_features(Features::NONE);
    assert!(!r.core.activity_mode());
    r.core.set_features(Features::GPUI);
    assert!(!r.core.activity_mode());
}

#[test]
fn entering_shows_a_hidden_sidebar_for_the_mode_only() {
    let mut r = Rig::new();
    r.core.set_features(Features::GPUI);
    r.run(Command::ToggleSidebar);
    assert!(r.core.sidebar_hidden());
    r.core.toggle_activity();
    assert!(!r.core.sidebar_hidden(), "the mode shows it");
    assert!(
        r.core.layout.sidebar_hidden,
        "the user's ⌘B choice is what is saved"
    );
    r.core.leave_activity();
    assert!(r.core.sidebar_hidden(), "hidden again on leaving");
    // ⌘B in the mode hides it; ⌘. then shows it again and stays in the mode.
    r.core.toggle_activity();
    r.run(Command::ToggleSidebar);
    assert!(r.core.sidebar_hidden());
    assert!(r.core.layout.sidebar_hidden);
    r.run(Command::ToggleActivity);
    assert!(
        r.core.activity_mode(),
        "⌘. shows the sidebar instead of leaving"
    );
    assert!(!r.core.sidebar_hidden());
    r.run(Command::ToggleActivity);
    assert!(!r.core.activity_mode());
    assert!(r.core.sidebar_hidden());
    // A sidebar the user shows (⌘B) while in the mode stays shown after it.
    r.run(Command::ToggleSidebar);
    r.core.toggle_activity();
    r.run(Command::ToggleSidebar);
    r.run(Command::ToggleSidebar);
    r.core.leave_activity();
    assert!(!r.core.sidebar_hidden());
}

#[test]
fn highlight_starts_on_top_moves_and_clamps() {
    let (mut r, a, b) = two_worktrees();
    r.core.toggle_activity();
    assert_eq!(r.core.activity_highlight(), Some(a));
    r.core.activity_move(1);
    assert_eq!(r.core.activity_highlight(), Some(b));
    r.core.activity_move(1);
    assert_eq!(r.core.activity_highlight(), Some(b), "clamped at the end");
    r.core.activity_move(-1);
    r.core.activity_move(-1);
    assert_eq!(r.core.activity_highlight(), Some(a), "clamped at the top");
}

#[test]
fn enter_focuses_the_pane_across_worktrees_and_stays() {
    let (mut r, a, b) = two_worktrees();
    assert_eq!(focused(&r), (PathBuf::from("/r/app-x"), b));
    r.core.toggle_activity();
    assert!(r.core.activity_enter());
    assert_eq!(focused(&r), (PathBuf::from("/r/app"), a));
    assert!(r.core.activity_mode(), "still in Activity");
    r.core.activity_move(1);
    assert!(r.core.activity_enter());
    assert_eq!(focused(&r), (PathBuf::from("/r/app-x"), b));
    assert!(r.core.activity_mode());
}

#[test]
fn open_picks_a_split_pane_and_its_tab() {
    let (mut r, _a, b) = two_worktrees();
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    let c = r.tab_sessions()[0];
    r.backend
        .set_report(c, report(ProgramState::Error, Some("boom")));
    tick_away(&mut r);
    // Back to the first tab: `c` is in a tab not shown.
    r.run(Command::SelectTab(0));
    assert_eq!(focused(&r).1, b);
    r.core.toggle_activity();
    assert!(r.core.activity_open(c));
    assert_eq!(focused(&r).1, c);
    assert_eq!(
        r.core.activity_highlight(),
        Some(c),
        "the highlight follows"
    );
    assert!(!r.core.activity_open(9999), "unknown session");
}

#[test]
fn empty_list_has_no_highlight_and_enter_does_nothing() {
    let mut r = Rig::new();
    r.core.set_features(Features::GPUI);
    r.core.toggle_activity();
    assert_eq!(r.core.activity_highlight(), None);
    r.core.activity_move(1);
    assert!(!r.core.activity_enter());
    assert!(r.core.activity_mode());
}

#[test]
fn highlight_keeps_its_place_when_its_row_goes() {
    let (mut r, a, b) = two_worktrees();
    r.core.toggle_activity();
    assert_eq!(r.core.activity_highlight(), Some(a));
    // `a` goes idle: the highlight lands on the row now in its place.
    r.backend.set_report(a, report(ProgramState::Idle, None));
    tick_away(&mut r);
    assert_eq!(r.core.activity_highlight(), Some(b));
}

// G11: the title row's Activity eye and its unseen dot.

/// Blocked in another worktree: unseen. Focusing it sees it, and it stays seen after the
/// focus leaves; a new blocked status (after working) is unseen again.
#[test]
fn activity_dot_clears_once_seen_and_returns_on_a_new_status() {
    let (mut r, a, _b) = two_worktrees();
    assert!(r.core.activity_dot(), "a blocked pane nobody looked at");
    r.select("/r/app");
    assert_eq!(focused(&r).1, a);
    // Seen only with the window focused (Codex #5).
    tick_here(&mut r);
    assert!(!r.core.activity_dot(), "seen while focused");
    r.select("/r/app-x");
    assert!(!r.core.activity_dot(), "still seen after the focus left");
    r.backend.set_report(a, report(ProgramState::Working, None));
    tick_away(&mut r);
    assert!(!r.core.activity_dot(), "working is not activity to see");
    r.backend
        .set_report(a, report(ProgramState::Blocked, Some("Again?")));
    tick_away(&mut r);
    assert!(r.core.activity_dot(), "a new block is unseen");
}

/// The Activity list shows every item: with it open nothing is unseen (Rex's eye has no
/// dot over its own list), and what it showed stays seen after it closes.
#[test]
fn activity_dot_clears_while_the_list_shows() {
    let (mut r, a, _b) = two_worktrees();
    r.backend
        .set_report(a, report(ProgramState::Error, Some("boom")));
    tick_away(&mut r);
    assert!(r.core.activity_dot());
    r.core.toggle_activity();
    tick_here(&mut r);
    assert!(!r.core.activity_dot(), "listed");
    r.core.leave_activity();
    assert!(!r.core.activity_dot(), "seen in the list");
}

/// A Done the focus has not reached is unseen; muted tabs never light the eye; without
/// `Features::activity` there is no dot.
#[test]
fn activity_dot_counts_done_skips_muted_and_needs_the_feature() {
    let (mut r, a, _b) = two_worktrees();
    r.backend.set_report(a, report(ProgramState::Done, None));
    tick_away(&mut r);
    assert_eq!(r.core.pane_statuses[&a], PaneStatus::Done);
    assert!(r.core.activity_dot(), "an unseen Done");
    r.select("/r/app");
    r.run(Command::MuteTab);
    r.select("/r/app-x");
    r.backend
        .set_report(a, report(ProgramState::Blocked, Some("muted?")));
    tick_away(&mut r);
    assert!(!r.core.activity_dot(), "a muted tab's block");
    r.select("/r/app");
    r.run(Command::MuteTab);
    r.core.set_features(crate::features::Features::NONE);
    assert!(!r.core.activity_dot(), "no Activity, no dot");
}

/// Codex #5: a status counts as seen only while the 22nd window has the keyboard. With the
/// window in the background, a new Blocked or Error in the selected, focused pane (and an item
/// in the open Activity list) stays unseen, so the eye gets its dot; it clears once the window
/// is focused again.
#[test]
fn activity_dot_needs_the_window_focused() {
    let (mut r, a, _b) = two_worktrees();
    r.select("/r/app");
    assert_eq!(focused(&r).1, a);
    // The window is in the background (`two_worktrees` ticked away): not watched.
    assert!(r.core.activity_dot(), "focused pane, window not focused");
    r.backend
        .set_report(a, report(ProgramState::Error, Some("boom")));
    tick_away(&mut r);
    assert!(r.core.activity_dot(), "a new Error while away");
    // The Activity list showing in a background window does not see it either.
    r.core.toggle_activity();
    assert!(r.core.activity_dot(), "listed, window not focused");
    r.core.leave_activity();
    // The window comes back: the focused pane's Error is seen.
    tick_here(&mut r);
    assert!(!r.core.activity_dot(), "seen once the window is focused");
}
