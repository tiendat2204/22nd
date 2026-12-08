//! Rex tabs (Rex UI batch 2: §4 close, G18, G20) through `WorkspaceCore`: the last pane closes
//! its tab, the last tab jumps back to the tab viewed before, ⇧⌘T brings it back, a selected
//! tab or worktree that disappears falls back to the previous one, and in the sidebar layout
//! the groups are flattened (idempotent, saved) and never made again. With the flag off
//! (the egui app) nothing of it happens.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use twenty2nd_proto::{AgentState, SessionId};

use super::rig::{rig_featured, worktree, Rig};
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::features::Features;
use crate::models::group_geom::Drop;
use crate::models::sidebar::SidebarAction;
use crate::models::tabs::TabDrag;
use crate::prefs::settings::TabBarPosition;
use crate::workspace::commands::lock_settings;
use crate::workspace::dialogs;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::groups::Side;
use crate::workspace::layout;
use crate::workspace::panes::PaneId;
use crate::workspace::rex_tabs::flatten_layout;

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";
const APP_Y: &str = "/r/app-y";

fn rex() -> Features {
    Features {
        rex_tabs: true,
        focus_history: true,
        ..Features::NONE
    }
}

/// Started (one shell in `/r/app`) with `f` on and ticked once, so the focus history holds
/// the first spot.
fn rig_with(f: Features) -> Rig {
    let mut r = Rig::new();
    r.core.set_features(f);
    r.tick();
    r
}

fn set_position(r: &mut Rig, p: TabBarPosition) {
    lock_settings(&r.core.settings).tab_bar_position = p;
    r.core.refresh_prefs();
}

fn selected(r: &Rig) -> PathBuf {
    r.core.layout.selected.clone().expect("a selection")
}

/// The focused pane of the selected worktree's active tab.
fn focused(r: &Rig) -> PaneId {
    r.tab().focused
}

/// The session of each tab of the selected worktree (its first pane), in order.
fn tab_firsts(r: &Rig) -> Vec<SessionId> {
    r.wt().tabs().map(|t| t.leaves()[0].1).collect()
}

/// Close the focused pane (⌘W) and tick until its kill or park answered.
fn close_pane(r: &mut Rig) {
    r.run(Command::ClosePane);
    r.until(|c| c.closing.is_empty() && !c.undo.busy());
    r.tick();
}

/// `/r/app`'s shell viewed first, then `/r/app-x`'s (its own shell): the history holds both.
fn app_then_app_x(r: &mut Rig) -> PaneId {
    let first = focused(r);
    r.select(APP_X);
    r.tick();
    assert_eq!(selected(r), Path::new(APP_X));
    first
}

/// Started over three worktrees (`/r/app` with its shell, `/r/app-x`, `/r/app-y`) with `f`
/// on and ticked once.
fn three_worktrees(f: Features) -> Rig {
    let ws = Arc::new(twenty2nd_client::MemoryWorkspace::new(vec![(
        twenty2nd_client::Repo {
            name: "app".into(),
            root: APP.into(),
            kind: twenty2nd_client::RepoKind::Git,
        },
        vec![
            worktree(APP, "main", true),
            worktree(APP_X, "x", false),
            worktree(APP_Y, "y", false),
        ],
    )]));
    let mut r = Rig::on(ws);
    r.core.set_features(f);
    r.tick();
    r
}

/// A (`/r/app`), then B (`/r/app-x`), then C (`/r/app-y`), each with one tab, then Navigate
/// Back to B. Returns C's pane.
fn a_b_c_then_back(r: &mut Rig) -> PaneId {
    r.select(APP_X);
    r.tick();
    r.select(APP_Y);
    r.tick();
    let c = focused(r);
    r.core.navigate(-1);
    r.tick();
    assert_eq!(selected(r), Path::new(APP_X));
    c
}

#[test]
fn closing_the_last_pane_closes_the_tab() {
    let mut r = rig_with(rex());
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    r.tick();
    assert_eq!(r.wt().tabs().count(), 2);
    // Two panes: ⌘W closes one, the tab stays.
    close_pane(&mut r);
    assert_eq!(r.wt().tabs().count(), 2);
    assert_eq!(r.tab_sessions().len(), 1);
    // Its last pane: the tab goes, the worktree's other tab shows.
    close_pane(&mut r);
    assert_eq!(r.wt().tabs().count(), 1);
    assert_eq!(selected(&r), Path::new(APP));
}

/// G18: the last tab of the selected worktree closes; the selection jumps back to the tab
/// viewed before (another worktree), and the worktree stays with no tabs and no new shell.
#[test]
fn closing_the_last_tab_jumps_back_to_the_previous_worktree() {
    let mut r = rig_with(rex());
    let first = app_then_app_x(&mut r);
    let spawns = r.backend.calls().len();
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP), "back where focus was before");
    assert_eq!(focused(&r), first);
    assert!(
        !r.core.layout.worktrees.contains_key(Path::new(APP_X)),
        "no tabs left there"
    );
    assert!(
        r.core.snapshot.find(Path::new(APP_X)).is_some(),
        "the worktree is not deleted"
    );
    for _ in 0..5 {
        r.tick();
    }
    assert_eq!(selected(&r), Path::new(APP), "it stays there");
    assert!(
        !r.backend.calls()[spawns..]
            .iter()
            .any(|c| matches!(c, Call::Spawn(_))),
        "no shell opens in the emptied worktree"
    );
}

/// A worktree selected and its last tab closed before any tick (one pump turn, e.g. a
/// background window): the close still jumps back to the tab viewed before.
#[test]
fn closing_the_last_tab_right_after_selecting_it_jumps_back() {
    // With Undo Close the tab parks (leaves the layout) at once, as in the gpui app.
    let mut r = rig_with(Features {
        undo_close: true,
        ..rex()
    });
    r.run(Command::SplitRight);
    r.until(|c| c.pending_spawns.is_empty());
    r.tick();
    r.select(APP_X);
    r.until(|c| c.pending_spawns.is_empty());
    r.tick();
    let x = focused(&r);
    // Back to `/r/app` and close its only tab (both panes) with no tick in between.
    r.core.select(Path::new(APP));
    r.run(Command::CloseTab);
    r.until(|c| c.closing.is_empty() && !c.undo.busy());
    r.tick();
    assert!(!r.core.layout.worktrees.contains_key(Path::new(APP)));
    assert_eq!(
        selected(&r),
        Path::new(APP_X),
        "back to the tab viewed before"
    );
    assert_eq!(focused(&r), x);
}

/// egui unchanged: without the flag the emptied worktree stays selected (its empty state).
#[test]
fn without_rex_tabs_the_emptied_worktree_stays_selected() {
    let mut r = rig_with(Features {
        focus_history: true,
        ..Features::NONE
    });
    app_then_app_x(&mut r);
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP_X));
    assert!(!r.core.layout.worktrees.contains_key(Path::new(APP_X)));
}

/// Without any history to go back to, the nearest worktree above (else below) that has
/// tabs takes the selection.
#[test]
fn without_history_the_nearest_worktree_with_tabs_is_selected() {
    let mut r = rig_with(Features {
        rex_tabs: true,
        ..Features::NONE
    });
    app_then_app_x(&mut r);
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP));
}

/// G18 / §4: ⇧⌘T after the jump back reopens the tab in its worktree and selects it again.
#[test]
fn undo_close_brings_the_last_tab_back_and_selects_it() {
    let mut r = rig_with(Features {
        undo_close: true,
        ..rex()
    });
    app_then_app_x(&mut r);
    let closed = r.tab_sessions();
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(r.core.undo.len(), 1, "parked for ⇧⌘T");
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy());
    r.settle();
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X));
    assert_eq!(r.tab_sessions(), closed, "the same session is back");
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X), "no fallback after the undo");
}

/// Closing the selected (not last) tab goes to the tab viewed before in that worktree, not
/// to its neighbour.
#[test]
fn closing_a_tab_goes_back_to_the_tab_viewed_before() {
    let mut r = rig_with(rex());
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    let tabs = tab_firsts(&r);
    assert_eq!(tabs.len(), 3);
    r.run(Command::SelectTab(0));
    r.tick();
    r.run(Command::SelectTab(2));
    r.tick();
    close_pane(&mut r);
    assert_eq!(tab_firsts(&r), tabs[..2]);
    assert_eq!(r.tab_sessions(), vec![tabs[0]], "the one viewed before");
    // Off: the neighbour, as today.
    let mut r = rig_with(Features {
        focus_history: true,
        ..Features::NONE
    });
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    let tabs = tab_firsts(&r);
    r.run(Command::SelectTab(0));
    r.tick();
    r.run(Command::SelectTab(2));
    r.tick();
    close_pane(&mut r);
    assert_eq!(r.tab_sessions(), vec![tabs[1]]);
}

/// Rex's session "Close" as Close All Tabs: every tab of the worktree closes, the worktree
/// stays and the selection jumps back. An agent asks first.
#[test]
fn closing_a_worktrees_tabs_keeps_the_worktree() {
    let mut r = rig_with(rex());
    app_then_app_x(&mut r);
    r.command(Command::NewTab);
    let ids = r.all_sessions();
    assert_eq!(ids.len(), 2);
    r.core
        .sidebar_action(SidebarAction::CloseWorktreeTabs(APP_X.into()));
    r.until(|c| c.closing.is_empty() && !c.layout.worktrees.contains_key(Path::new(APP_X)));
    r.tick();
    let mut killed = r.kills();
    killed.sort_unstable();
    assert_eq!(killed, ids);
    assert_eq!(selected(&r), Path::new(APP));
    assert!(r.core.snapshot.find(Path::new(APP_X)).is_some());
    assert!(r.core.dialog.is_none());
    // An agent in one of the tabs: the close band asks first, nothing stops yet.
    let mut r = rig_with(rex());
    app_then_app_x(&mut r);
    let id = r.all_sessions()[0];
    r.agent(id, AgentState::Running);
    r.core
        .sidebar_action(SidebarAction::CloseWorktreeTabs(APP_X.into()));
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close { agents: 1, .. })
    ));
    assert!(r.kills().is_empty());
}

/// The selected worktree disappears (deleted): the selection goes to the tab viewed before.
#[test]
fn a_deleted_worktree_falls_back_to_the_previous_selection() {
    let mut r = rig_with(rex());
    let first = app_then_app_x(&mut r);
    dialogs::forget_worktree(&mut r.core.layout, Path::new(APP_X));
    assert_eq!(r.core.layout.selected, None);
    r.tick();
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(focused(&r), first);
}

/// The selected tab's sessions are gone from the daemon (the sessions poll drops them): the
/// selection falls back.
#[test]
fn a_tab_gone_from_the_daemon_falls_back() {
    let mut r = rig_with(rex());
    let first = app_then_app_x(&mut r);
    let gone = r.all_sessions();
    for id in &gone {
        lock(&r.backend.infos).remove(id);
    }
    r.until(|c| !c.layout.worktrees.contains_key(Path::new(APP_X)));
    r.tick();
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(focused(&r), first);
}

/// A rebuild after a daemon restart drops the selected worktree's tabs (its directory is
/// gone): the selection falls back to the rebuilt tab viewed before.
#[test]
fn a_rebuild_that_drops_the_selected_worktree_falls_back() {
    let dir = crate::test_env::tempdir();
    let (app, app_x) = (dir.path().join("app"), dir.path().join("app-x"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&app_x).unwrap();
    let s = |p: &Path| p.to_str().unwrap().to_owned();
    let ws = Arc::new(twenty2nd_client::MemoryWorkspace::new(vec![(
        twenty2nd_client::Repo {
            name: "app".into(),
            root: app.clone(),
            kind: twenty2nd_client::RepoKind::Git,
        },
        vec![
            worktree(&s(&app), "main", true),
            worktree(&s(&app_x), "x", false),
        ],
    )]));
    let features = Features {
        rebuild_layout: true,
        ..rex()
    };
    let mut r = Rig::started(rig_featured(ws, None, features, |_, _| {}));
    r.tick();
    let first = focused(&r);
    r.select(app_x.to_str().unwrap());
    r.tick();
    std::fs::remove_dir_all(&app_x).unwrap();
    r.backend.restart_daemon();
    *lock(&r.backend.next) = 100;
    r.backend.set_epoch(Some(2));
    r.tick();
    r.settle();
    r.tick();
    assert!(!r.core.layout.worktrees.contains_key(&app_x));
    assert_eq!(selected(&r), app);
    assert_eq!(focused(&r), first, "the rebuilt pane viewed before");
}

/// G20: in the sidebar layout the saved groups become one tab list (reading order, the
/// active tab kept), written to `layout.json`; a second pass changes nothing.
#[test]
fn the_sidebar_layout_flattens_groups_once_and_saves_it() {
    let mut r = Rig::two_groups();
    let order: Vec<SessionId> = r.group_sessions().concat();
    let active = r.tab_sessions();
    r.core.set_features(rex());
    // Above keeps its groups (its bars show them).
    r.tick();
    assert_eq!(r.wt().group_count(), 2);
    set_position(&mut r, TabBarPosition::Left);
    r.tick();
    assert_eq!(r.wt().group_count(), 1);
    assert_eq!(r.group_sessions(), vec![order.clone()]);
    assert_eq!(r.tab_sessions(), active, "the active tab stays active");
    r.core.save_now();
    let saved = layout::load(&r.core.layout_path);
    assert_eq!(saved.worktrees[Path::new(APP_X)].group_count(), 1);
    // Idempotent: nothing more to flatten, and the next ticks change nothing.
    let before = r.core.layout.clone();
    assert!(!flatten_layout(&mut r.core.layout));
    r.tick();
    assert_eq!(r.core.layout.worktrees, before.worktrees);
    assert_eq!(r.core.changed_at, None, "nothing new to save");
    // Back in Above: still one group (the flatten is not undone).
    set_position(&mut r, TabBarPosition::Above);
    r.tick();
    assert_eq!(r.wt().group_count(), 1);
}

/// G20: off (the egui app), the sidebar position never flattens.
#[test]
fn without_rex_tabs_groups_stay_in_left() {
    let mut r = Rig::two_groups();
    set_position(&mut r, TabBarPosition::Left);
    r.tick();
    assert_eq!(r.wt().group_count(), 2);
}

/// G20 / §11.3: in Left the split-group commands split the pane, and a tab dropped on a
/// group's edge makes no group.
#[test]
fn the_sidebar_layout_makes_no_new_group() {
    let mut r = rig_with(rex());
    set_position(&mut r, TabBarPosition::Left);
    r.command(Command::SplitGroupRight);
    assert_eq!(r.wt().group_count(), 1);
    assert_eq!(r.tab_sessions().len(), 2, "a pane split instead");
    r.command(Command::SplitGroupDown);
    assert_eq!(r.wt().group_count(), 1);
    assert_eq!(r.tab_sessions().len(), 3);
    r.command(Command::NewTab);
    let pane = r.tab().leaves()[0].0;
    let group = r.wt().focused;
    let drag = TabDrag {
        source: group.0,
        index: 1,
        key: pane.0,
        label: String::new(),
    };
    r.core.drop_tab(
        &drag,
        Drop::Split {
            group,
            side: Side::Right,
        },
    );
    assert_eq!(r.wt().group_count(), 1);
    // Reordering still works.
    r.core.drop_tab(&drag, Drop::Insert { group, slot: 0 });
    assert_eq!(r.wt().groups()[0].tabs[0].leaves()[0].0, pane);
    // Above still splits groups.
    set_position(&mut r, TabBarPosition::Above);
    r.command(Command::SplitGroupRight);
    assert_eq!(r.wt().group_count(), 2);
}

/// The fallback is the tab viewed last (most recently used), not the back/forward cursor's
/// older spot: A, B, C, Navigate Back to B, close B: C, viewed just before B.
#[test]
fn closing_after_navigating_back_lands_on_the_tab_viewed_last() {
    let mut r = three_worktrees(rex());
    let c = a_b_c_then_back(&mut r);
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP_Y));
    assert_eq!(focused(&r), c);
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_Y), "it stays there");
}

/// A tab whose recorded pane went is still the tab viewed before: B's split tab lost the pane
/// the history recorded (its other pane was never recorded) while C was selected; closing
/// C lands on B's surviving pane, not on A.
#[test]
fn a_tab_whose_recorded_pane_went_is_still_the_fallback() {
    let mut r = three_worktrees(rex());
    r.select(APP_X);
    r.tick();
    let recorded = focused(&r);
    // No tick: the history never records the new pane.
    r.run(Command::SplitRight);
    let fresh = focused(&r);
    assert_ne!(fresh, recorded);
    r.select(APP_Y);
    r.tick();
    let session = r.core.layout.worktrees[Path::new(APP_X)]
        .tabs()
        .flat_map(|t| t.leaves())
        .find(|(p, _)| *p == recorded)
        .map(|(_, s)| s)
        .expect("the recorded pane");
    lock(&r.backend.infos).remove(&session);
    r.until(|c| {
        c.layout.worktrees[Path::new(APP_X)]
            .locate_pane(recorded)
            .is_none()
    });
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_Y));
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP_X));
    assert_eq!(focused(&r), fresh);
}

/// ⇧⌘T after the most-recently-used fallback still reopens the closed tab and selects it.
#[test]
fn undo_close_after_the_mru_fallback_restores_the_tab() {
    let mut r = three_worktrees(Features {
        undo_close: true,
        ..rex()
    });
    a_b_c_then_back(&mut r);
    let closed = r.tab_sessions();
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP_Y));
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy());
    r.settle();
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X));
    assert_eq!(r.tab_sessions(), closed, "the same session is back");
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X), "no fallback after the undo");
}

/// egui unchanged: without Rex tabs the same steps leave the emptied worktree selected.
#[test]
fn without_rex_tabs_navigating_back_then_closing_stays() {
    let mut r = three_worktrees(Features {
        focus_history: true,
        ..Features::NONE
    });
    a_b_c_then_back(&mut r);
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP_X));
    assert!(!r.core.layout.worktrees.contains_key(Path::new(APP_X)));
}

/// Codex: the close fallback does not branch the history. A → B → C, Back twice to A, Forward
/// to B, close B: focus lands on A (viewed right before B) and Forward still reaches C.
#[test]
fn closing_after_back_and_forward_keeps_the_forward_history() {
    let mut r = three_worktrees(rex());
    let a = focused(&r);
    r.select(APP_X);
    r.tick();
    r.select(APP_Y);
    r.tick();
    let c = focused(&r);
    r.core.navigate(-1);
    r.tick();
    r.core.navigate(-1);
    r.tick();
    assert_eq!(selected(&r), Path::new(APP));
    r.core.navigate(1);
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_X));
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(focused(&r), a);
    r.core.navigate(1);
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_Y), "Forward still reaches C");
    assert_eq!(focused(&r), c);
}

/// Codex: a tab moved to another worktree keeps its place in the recently used list, so the
/// close fallback lands on it at its new home, not on an older tab.
#[test]
fn a_moved_tab_stays_the_close_fallback() {
    let mut r = three_worktrees(rex());
    r.select(APP_X);
    r.tick();
    let x = focused(&r);
    r.select(APP_Y);
    r.tick();
    // While app-y shows, app-x's tab moves into app.
    r.core.sidebar_action(SidebarAction::Tab {
        worktree: APP_X.into(),
        pane: x,
        op: crate::models::sidebar::TabOp::MoveTo(APP.into()),
    });
    r.tick();
    assert_eq!(selected(&r), Path::new(APP_Y));
    close_pane(&mut r);
    assert_eq!(selected(&r), Path::new(APP));
    assert_eq!(focused(&r), x, "the moved tab, viewed right before app-y's");
}

/// Codex: a pane header menu outlives the group it was planned in (⇧⌘S flattens the groups
/// while it is open); its command then runs on its own pane, found where it is now, never on
/// the focused one.
#[test]
fn a_pane_click_with_a_stale_group_acts_on_its_own_pane() {
    let mut r = rig_with(rex());
    let first = focused(&r);
    r.command(Command::SplitRight);
    r.tick();
    let second = focused(&r);
    assert_ne!(first, second);
    r.command(Command::FocusPrevPane);
    r.tick();
    assert_eq!(focused(&r), first);
    let stale = crate::workspace::groups::GroupId(u64::MAX);
    r.core.pane_clicked(stale, second, Some(Command::ClosePane));
    r.until(|c| c.closing.is_empty() && !c.undo.busy());
    r.tick();
    let left: Vec<PaneId> = r.tab().leaves().into_iter().map(|(p, _)| p).collect();
    assert_eq!(left, [first], "the menu's pane closed, not the focused one");
    // A pane that is gone: nothing happens.
    r.core.pane_clicked(stale, second, Some(Command::ClosePane));
    r.tick();
    assert_eq!(r.tab().leaves().len(), 1);
}

/// Codex: the menu was opened on a pane of the unfocused group, then ⇧⌘S flattened the groups
/// (the other group's tab stays active). Close Pane brings the menu's tab front and closes
/// its pane, leaving the focused tab alone.
#[test]
fn a_pane_menu_across_a_flatten_closes_its_own_pane() {
    let mut r = Rig::two_groups();
    r.core.set_features(rex());
    r.tick();
    let ids = r.group_ids();
    let g1 = &r.wt().groups()[1];
    let theirs = g1.tabs[g1.active].focused;
    r.run(Command::FocusPrevGroup);
    assert_eq!(r.wt().focused, ids[0]);
    let mine = r.tab().focused;
    set_position(&mut r, TabBarPosition::Left);
    r.tick();
    assert_eq!(r.wt().group_count(), 1);
    r.core
        .pane_clicked(ids[1], theirs, Some(Command::ClosePane));
    r.until(|c| c.closing.is_empty() && !c.undo.busy());
    r.tick();
    assert!(
        r.wt().locate_pane(theirs).is_none(),
        "the menu's pane closed"
    );
    assert!(
        r.wt().locate_pane(mine).is_some(),
        "the focused tab's pane stays"
    );
}
