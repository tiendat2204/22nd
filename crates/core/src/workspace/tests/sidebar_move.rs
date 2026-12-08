//! Rex UI G7 through `WorkspaceCore`: a sidebar row dropped elsewhere
//! (`SidebarAction::MoveTab`) reorders the tab within its worktree, or moves it to another
//! worktree's list; the moved tab becomes the selected one, and the layout is saved. The
//! daemon keeps the session's tag (see `WorkspaceCore::drop_tab_row`).

use std::path::Path;

use twenty2nd_proto::SessionId;

use super::rig::Rig;
use crate::commands::Command;
use crate::fake_backend::Call;
use crate::models::sidebar::SidebarAction;
use crate::workspace::layout;
use crate::workspace::panes::PaneId;

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

/// The first pane of each tab of `wt`, in sidebar order.
fn panes_of(r: &Rig, wt: &str) -> Vec<PaneId> {
    r.core
        .layout
        .worktrees
        .get(Path::new(wt))
        .map(|w| w.tabs().map(|t| t.leaves()[0].0).collect())
        .unwrap_or_default()
}

/// `/r/app` with three tabs (the last one active).
fn three_tabs() -> Rig {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    r.tick();
    assert_eq!(panes_of(&r, APP).len(), 3);
    r
}

fn spawns(r: &Rig) -> usize {
    r.backend
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Spawn(_)))
        .count()
}

fn move_tab(r: &mut Rig, pane: PaneId, wt: &str, at: usize) {
    r.core.sidebar_action(SidebarAction::MoveTab {
        pane,
        worktree: wt.into(),
        at,
    });
    r.settle();
}

#[test]
fn a_row_dropped_lower_in_its_worktree_reorders_and_is_selected() {
    let mut r = three_tabs();
    let p = panes_of(&r, APP);
    // The first row dropped after the third (flat slot 3, counted before the move).
    move_tab(&mut r, p[0], APP, 3);
    assert_eq!(panes_of(&r, APP), vec![p[1], p[2], p[0]]);
    assert_eq!(r.tab().leaves()[0].0, p[0], "the dragged tab is selected");
    // And back up to the top.
    move_tab(&mut r, p[0], APP, 0);
    assert_eq!(panes_of(&r, APP), p);
}

#[test]
fn a_drop_on_its_own_slot_changes_nothing() {
    let mut r = three_tabs();
    r.core.save_now();
    let p = panes_of(&r, APP);
    let before = r.core.layout.clone();
    for at in [1, 2] {
        move_tab(&mut r, p[1], APP, at);
    }
    assert_eq!(r.core.layout.worktrees, before.worktrees);
    assert!(
        r.core.changed_at.is_none(),
        "no layout write for a no-op drop"
    );
}

#[test]
fn a_row_dropped_on_another_worktree_moves_there_and_is_saved() {
    let mut r = three_tabs();
    r.select(APP_X);
    r.tick();
    let x = panes_of(&r, APP_X);
    assert_eq!(x.len(), 1, "the worktree's own shell");
    let p = panes_of(&r, APP);
    let session: SessionId = r.core.layout.worktrees[Path::new(APP)]
        .tabs()
        .nth(1)
        .unwrap()
        .leaves()[0]
        .1;
    // `/r/app`'s middle tab dropped above `/r/app-x`'s shell.
    move_tab(&mut r, p[1], APP_X, 0);
    assert_eq!(panes_of(&r, APP), vec![p[0], p[2]]);
    assert_eq!(panes_of(&r, APP_X), vec![p[1], x[0]]);
    assert_eq!(r.core.layout.selected.as_deref(), Some(Path::new(APP_X)));
    assert_eq!(r.tab().leaves()[0].0, p[1], "the moved tab is selected");
    assert!(r.core.attached.contains(&session), "its session is shown");
    assert_eq!(r.core.focused_session_now(), Some(session));
    // layout.json holds the move.
    r.core.save_now();
    let on_disk = layout::load(&r.dir.path().join("layout.json"));
    let firsts = |wt: &str| -> Vec<PaneId> {
        on_disk.worktrees[Path::new(wt)]
            .tabs()
            .map(|t| t.leaves()[0].0)
            .collect()
    };
    assert_eq!(firsts(APP), vec![p[0], p[2]]);
    assert_eq!(firsts(APP_X), vec![p[1], x[0]]);
    // No session was killed or spawned for it, and it survives a tick (no fallback).
    assert!(r.kills().is_empty());
    r.tick();
    assert_eq!(panes_of(&r, APP_X), vec![p[1], x[0]]);
}

#[test]
fn moving_a_worktrees_last_tab_away_empties_it_without_a_new_shell() {
    let mut r = Rig::new();
    let p = panes_of(&r, APP);
    assert_eq!(p.len(), 1);
    let before = spawns(&r);
    // Past the end of a worktree that has no tabs yet: it gets the tab.
    move_tab(&mut r, p[0], APP_X, usize::MAX);
    assert_eq!(panes_of(&r, APP_X), p);
    assert!(
        !r.core.layout.worktrees.contains_key(Path::new(APP)),
        "no tabs left there"
    );
    assert_eq!(r.core.layout.selected.as_deref(), Some(Path::new(APP_X)));
    for _ in 0..3 {
        r.tick();
    }
    assert_eq!(spawns(&r), before, "no shell opens in either worktree");
}

#[test]
fn a_move_to_an_unknown_worktree_or_of_an_unknown_pane_is_refused() {
    let mut r = three_tabs();
    let before = r.core.layout.clone();
    let p = panes_of(&r, APP);
    move_tab(&mut r, p[0], "/nowhere", 0);
    move_tab(&mut r, PaneId(9999), APP, 0);
    assert_eq!(r.core.layout.worktrees, before.worktrees);
}
