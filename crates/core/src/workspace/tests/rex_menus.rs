//! The Rex sidebar's menus and gestures (Task M: spec §3.2, G6/G8, Codex #1/#2) through
//! `WorkspaceCore`: a header click selects an empty worktree without a shell, New Tab in
//! Worktree, Rename Worktree, Collapse (saved, rows hidden), and each tab row entry acting on
//! its own tab without moving the selection.

use std::path::{Path, PathBuf};

use twenty2nd_proto::{AgentState, SessionId};

use super::rig::Rig;
use crate::commands::Command;
use crate::features::Features;
use crate::models::sidebar::{side_layout, SideRow, SidebarAction, TabOp};
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::layout;
use crate::workspace::panes::PaneId;

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

fn rex() -> Features {
    Features {
        rex_tabs: true,
        focus_history: true,
        program_status: true,
        ..Features::NONE
    }
}

fn rig() -> Rig {
    let mut r = Rig::new();
    r.core.set_features(rex());
    r.tick();
    r
}

fn selected(r: &Rig) -> PathBuf {
    r.core.layout.selected.clone().expect("a selection")
}

/// Each tab of `wt` by its first pane, in order.
fn firsts(r: &Rig, wt: &str) -> Vec<PaneId> {
    r.core
        .layout
        .worktrees
        .get(Path::new(wt))
        .map(|w| w.tabs().map(|t| t.leaves()[0].0).collect())
        .unwrap_or_default()
}

fn active_first(r: &Rig, wt: &str) -> PaneId {
    r.core.layout.worktrees[Path::new(wt)]
        .active_tab()
        .unwrap()
        .leaves()[0]
        .0
}

fn tab_op(r: &mut Rig, wt: &str, pane: PaneId, op: TabOp) {
    r.core.sidebar_action(SidebarAction::Tab {
        worktree: wt.into(),
        pane,
        op,
    });
    r.settle();
}

/// `/r/app` with three tabs, the first one selected.
fn three_tabs() -> (Rig, Vec<PaneId>) {
    let mut r = rig();
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    r.run(Command::SelectTab(0));
    r.tick();
    let tabs = firsts(&r, APP);
    assert_eq!(tabs.len(), 3);
    (r, tabs)
}

/// Codex #2: a header click selects a worktree with no tab and opens no shell (Rex tabs);
/// with the flag off it keeps the old select (a shell opens).
#[test]
fn header_click_selects_an_empty_worktree_without_a_shell() {
    let mut r = rig();
    let spawns = r.core.infos.len();
    r.core
        .sidebar_action(SidebarAction::SelectWorktree(APP_X.into()));
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X));
    assert!(r.core.pending_spawns.is_empty(), "no shell");
    assert_eq!(r.core.infos.len(), spawns);
    assert!(firsts(&r, APP_X).is_empty());
    // The title row's + (⌘T's NewTab) then opens a tab there.
    r.command(Command::NewTab);
    assert_eq!(firsts(&r, APP_X).len(), 1);
    assert_eq!(selected(&r), Path::new(APP_X));
    // Flag off: the plain select.
    let mut r = Rig::new();
    r.core
        .sidebar_action(SidebarAction::SelectWorktree(APP_X.into()));
    r.settle();
    assert_eq!(firsts(&r, APP_X).len(), 1);
}

/// "New Tab in Worktree" selects that worktree and opens a tab at its end.
#[test]
fn new_tab_in_worktree_opens_one_there() {
    let mut r = rig();
    r.core.sidebar_action(SidebarAction::NewTabIn(APP_X.into()));
    r.settle();
    assert_eq!(selected(&r), Path::new(APP_X));
    assert_eq!(firsts(&r, APP_X).len(), 1, "one tab, not two");
    r.core.sidebar_action(SidebarAction::NewTabIn(APP.into()));
    r.settle();
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(firsts(&r, APP).len(), 2);
    assert_eq!(
        active_first(&r, APP),
        firsts(&r, APP)[1],
        "the new tab shows"
    );
}

/// Collapse hides a header's rows from the layout, is saved, and toggles back.
#[test]
fn collapse_hides_rows_and_is_saved() {
    let mut r = rig();
    r.core
        .sidebar_action(SidebarAction::ToggleWorktreeCollapse(APP.into()));
    let list = r.core.side_list();
    let s = list
        .sections
        .iter()
        .position(|s| s.path == Path::new(APP))
        .unwrap();
    assert!(list.sections[s].collapsed);
    assert_eq!(list.sections[s].rows.len(), 1, "the rows stay in the model");
    assert!(!side_layout(0.0, &list)
        .iter()
        .any(|(row, _)| matches!(row, SideRow::Tab(i, _) if *i == s)));
    let path = r.core.layout_path.clone();
    r.core.save_now();
    assert_eq!(
        layout::load(&path).collapsed_worktrees,
        vec![PathBuf::from(APP)]
    );
    r.core
        .sidebar_action(SidebarAction::ToggleWorktreeCollapse(APP.into()));
    assert!(!r.core.side_list().sections[s].collapsed);
    assert!(r.core.layout.collapsed_worktrees.is_empty());
}

/// Rename Worktree…: the prompt is prefilled with the header; Enter sets a display label
/// (saved; the branch is untouched); the branch's own name or an empty answer clears it.
#[test]
fn rename_worktree_sets_a_display_label() {
    let mut r = rig();
    let fx = r
        .core
        .sidebar_action(SidebarAction::RenameWorktree(APP_X.into()));
    assert!(fx.open_launcher);
    let prompt = r.core.launcher.as_ref().unwrap().prompt().unwrap().clone();
    assert_eq!(
        (prompt.value.as_str(), prompt.title.as_str()),
        ("x", "Rename worktree")
    );
    r.core.launcher_set_query("  feature x ");
    r.core.launcher_accept();
    let label = |r: &Rig| {
        let list = r.core.side_list();
        list.sections
            .iter()
            .find(|s| s.path == Path::new(APP_X))
            .unwrap()
            .label
            .clone()
    };
    assert_eq!(label(&r), "feature x");
    assert_eq!(selected(&r), Path::new(APP), "the selection stays");
    // Prefilled with the label next time; the branch's name clears it.
    r.core
        .sidebar_action(SidebarAction::RenameWorktree(APP_X.into()));
    assert_eq!(
        r.core.launcher.as_ref().unwrap().prompt().unwrap().value,
        "feature x"
    );
    r.core.launcher_set_query("x");
    r.core.launcher_accept();
    assert_eq!(label(&r), "x");
    assert!(r.core.layout.worktree_labels.is_empty());
}

/// Rename Tab… from a row: the prompt is for that row's tab, not the selected one.
#[test]
fn rename_tab_from_a_row_names_that_tab() {
    let (mut r, tabs) = three_tabs();
    tab_op(&mut r, APP, tabs[2], TabOp::Rename);
    assert!(r.core.launcher.as_ref().unwrap().prompt().is_some());
    r.core.launcher_set_query("logs");
    r.core.launcher_accept();
    let labels: Vec<Option<String>> = r.core.layout.worktrees[Path::new(APP)]
        .tabs()
        .map(|t| t.label.clone())
        .collect();
    assert_eq!(labels, vec![None, None, Some("logs".into())]);
    assert_eq!(active_first(&r, APP), tabs[0], "the selection stays");
}

/// Move Tab Up / Down move one place and keep the selected tab selected; the ends refuse.
#[test]
fn move_tab_up_and_down_keep_the_selection() {
    let (mut r, tabs) = three_tabs();
    tab_op(&mut r, APP, tabs[2], TabOp::MoveUp);
    assert_eq!(firsts(&r, APP), vec![tabs[0], tabs[2], tabs[1]]);
    assert_eq!(active_first(&r, APP), tabs[0]);
    tab_op(&mut r, APP, tabs[0], TabOp::MoveDown);
    assert_eq!(firsts(&r, APP), vec![tabs[2], tabs[0], tabs[1]]);
    assert_eq!(
        active_first(&r, APP),
        tabs[0],
        "the moved selected tab stays selected"
    );
    for (pane, op) in [(tabs[2], TabOp::MoveUp), (tabs[1], TabOp::MoveDown)] {
        assert!(!r.core.tab_op_enabled(Path::new(APP), pane, &op));
        tab_op(&mut r, APP, pane, op);
        assert_eq!(firsts(&r, APP), vec![tabs[2], tabs[0], tabs[1]]);
    }
}

/// Move into Current Tab: a tab's panes join the selected tab as a split; refused for the
/// current tab itself.
#[test]
fn move_into_current_tab_joins_the_selected_tab() {
    let (mut r, tabs) = three_tabs();
    assert!(!r
        .core
        .tab_op_enabled(Path::new(APP), tabs[0], &TabOp::MoveIntoCurrent));
    tab_op(&mut r, APP, tabs[2], TabOp::MoveIntoCurrent);
    assert_eq!(firsts(&r, APP), vec![tabs[0], tabs[1]]);
    let cur = r.tab();
    let panes: Vec<PaneId> = cur.leaves().into_iter().map(|(p, _)| p).collect();
    assert_eq!(panes, vec![tabs[0], tabs[2]]);
    assert_eq!(cur.focused, tabs[2], "the moved pane has the focus");
    assert_eq!(active_first(&r, APP), tabs[0]);
}

/// Move to Worktree: the tab goes to the end of another worktree's list. Another tab leaves
/// the selection where it is (its sessions detach); the selected tab takes the selection.
#[test]
fn move_to_worktree_moves_the_tab() {
    let (mut r, tabs) = three_tabs();
    tab_op(&mut r, APP, tabs[1], TabOp::MoveTo(APP_X.into()));
    assert_eq!(firsts(&r, APP), vec![tabs[0], tabs[2]]);
    assert_eq!(firsts(&r, APP_X), vec![tabs[1]]);
    assert_eq!(selected(&r), Path::new(APP));
    let moved: SessionId = r.core.layout.worktrees[Path::new(APP_X)]
        .tabs()
        .next()
        .unwrap()
        .leaves()[0]
        .1;
    assert!(!r.core.attached.contains(&moved), "not shown: detached");
    // The selected tab: the selection follows it.
    tab_op(&mut r, APP, tabs[0], TabOp::MoveTo(APP_X.into()));
    assert_eq!(selected(&r), Path::new(APP_X));
    assert_eq!(firsts(&r, APP_X), vec![tabs[1], tabs[0]]);
    assert_eq!(active_first(&r, APP_X), tabs[0]);
    assert!(r.core.attached.contains(&moved), "shown again: attached");
    assert!(!r
        .core
        .tab_op_enabled(Path::new(APP_X), tabs[0], &TabOp::MoveTo(APP_X.into())));
}

/// Close (the menu's and the hover ×) closes that tab, not the selected one, without moving
/// the selection; an agent in it asks first.
#[test]
fn close_from_a_row_closes_that_tab() {
    let (mut r, tabs) = three_tabs();
    let ids = r.all_sessions();
    tab_op(&mut r, APP, tabs[1], TabOp::Close);
    r.until(|c| c.closing.is_empty() && c.layout.worktrees[Path::new(APP)].tabs().count() == 2);
    assert_eq!(r.kills(), vec![ids[1]]);
    assert_eq!(firsts(&r, APP), vec![tabs[0], tabs[2]]);
    assert_eq!(active_first(&r, APP), tabs[0]);
    // An agent: the close band asks, nothing stops yet.
    let id = ids[2];
    r.agent(id, AgentState::Running);
    tab_op(&mut r, APP, tabs[2], TabOp::Close);
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close {
            agents: 1,
            tab: true,
            ..
        })
    ));
    assert_eq!(r.kills(), vec![ids[1]]);
}

/// Mute Tab and Mark as Unread on a row act on that tab.
#[test]
fn mute_from_a_row_mutes_that_tab() {
    let (mut r, tabs) = three_tabs();
    tab_op(&mut r, APP, tabs[1], TabOp::Mute);
    let tab = |r: &Rig, i: usize| {
        r.core.layout.worktrees[Path::new(APP)]
            .tabs()
            .nth(i)
            .unwrap()
            .clone()
    };
    assert!(r.core.tab_muted(&tab(&r, 1)));
    assert!(!r.core.tab_muted(&tab(&r, 0)));
    assert!(!r.core.focused_tab_muted(), "the selected tab is untouched");
    tab_op(&mut r, APP, tabs[1], TabOp::Mute);
    assert!(!r.core.tab_muted(&tab(&r, 1)));
    // Mark as Unread with nothing seen: nothing happens, nothing breaks.
    tab_op(&mut r, APP, tabs[1], TabOp::MarkUnread);
    assert_eq!(firsts(&r, APP), tabs);
}
