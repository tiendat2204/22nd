//! Tab groups, panes and their operations through `WorkspaceCore` (`group_tests`,
//! `fix_tests`): drag-and-drop between and within groups, split / close / focus of groups,
//! zoom, the pane header's buttons and the divider clamps.

use std::path::Path;

use twenty2nd_proto::{AgentKind, AgentState, SessionId};

use super::rig::{memory_ws, Rig};
use crate::commands::Command;
use crate::fake_backend::lock;
use crate::geom::{pos2, vec2, Rect};
use crate::models::group_geom::Drop;
use crate::models::tabs::{TabAction, TabBarRects, TabDrag};
use crate::prefs::settings::TabBarPosition;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::frame_cache::{min_extent_ratio, MIN_GROUP_W};
use crate::workspace::groups::{GroupId, GroupNode, MIN_RATIO};
use crate::workspace::layout;
use crate::workspace::panes::PaneId;

/// The drag of the tab whose first pane is `pane`.
fn drag_of(pane: PaneId) -> TabDrag {
    TabDrag {
        source: 0,
        index: 0,
        key: pane.0,
        label: String::new(),
    }
}

impl Rig {
    /// The first pane of tab `index` in group `group`.
    fn tab_pane(&self, group: usize, index: usize) -> PaneId {
        self.wt().groups()[group].tabs[index].leaves()[0].0
    }
}

#[test]
fn dragging_a_tab_onto_another_bar_moves_it_there() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    let before = r.group_sessions();
    // The left group's first tab onto slot 0 of the right group.
    let drag = drag_of(r.tab_pane(0, 0));
    r.core.drop_tab(
        &drag,
        Drop::Insert {
            group: ids[1],
            slot: 0,
        },
    );
    let after = r.group_sessions();
    assert_eq!(
        after,
        vec![vec![before[0][1]], vec![before[0][0], before[1][0]]]
    );
    assert_eq!(r.wt().focused, ids[1]);
    assert_eq!(r.wt().focused_group().active, 0);
    assert!(r.core.changed_at.is_some(), "the move is saved");
    // Back again, after the last tab: the right group keeps one.
    let drag = drag_of(r.tab_pane(1, 0));
    r.core.drop_tab(
        &drag,
        Drop::Insert {
            group: ids[0],
            slot: 1,
        },
    );
    assert_eq!(
        r.group_sessions(),
        vec![vec![before[0][1], before[0][0]], vec![before[1][0]]]
    );
    // No session was stopped by any of it.
    assert!(r.kills().is_empty());
}

#[test]
fn dragging_the_last_tab_out_collapses_its_group() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    // Onto the middle of the left body: appended there.
    let drag = drag_of(r.tab_pane(1, 0));
    r.core.drop_tab(&drag, Drop::Join { group: ids[0] });
    assert_eq!(r.wt().group_count(), 1);
    assert_eq!(r.group_sessions()[0].len(), 3);
    assert_eq!(r.wt().focused_group().active, 2);
}

#[test]
fn dragging_a_tab_onto_a_body_edge_splits_the_group() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    let drag = drag_of(r.tab_pane(0, 1));
    r.core.drop_tab(
        &drag,
        Drop::Split {
            group: ids[0],
            side: crate::workspace::groups::Side::Bottom,
        },
    );
    assert_eq!(r.wt().group_count(), 3);
    let s = r.group_sessions();
    assert_eq!(s.iter().map(Vec::len).collect::<Vec<_>>(), vec![1, 1, 1]);
}

#[test]
fn closing_a_group_moves_its_tabs_and_stops_nothing() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    let before = r.group_sessions();
    r.core.group_action(ids[1], TabAction::CloseGroup);
    assert_eq!(r.wt().group_count(), 1);
    assert_eq!(
        r.group_sessions(),
        vec![vec![before[0][0], before[0][1], before[1][0]]]
    );
    assert!(r.kills().is_empty());
}

#[test]
fn closing_the_last_tab_of_a_group_collapses_it() {
    let mut r = Rig::two_groups();
    // The right group is focused; ⌘⇧W closes its only tab (a shell: no question).
    r.run(Command::CloseTab);
    r.until(|c| {
        c.layout
            .selected
            .as_ref()
            .and_then(|s| c.layout.worktrees.get(s))
            .is_some_and(|w| w.group_count() == 1)
    });
    assert_eq!(r.group_sessions()[0].len(), 2);
}

#[test]
fn focus_moves_between_groups_and_the_status_line_follows() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    let tab_count = |r: &Rig| r.core.status_model(&r.core.sidebar_model()).tabs.len();
    assert_eq!(tab_count(&r), 1);
    r.run(Command::FocusPrevGroup);
    assert_eq!(r.wt().focused, ids[0]);
    assert_eq!(tab_count(&r), 2);
    // ⌘1..9 index the focused group's tabs.
    r.run(Command::SelectTab(0));
    assert_eq!(r.wt().focused_group().active, 0);
    r.run(Command::SelectTab(2));
    assert_eq!(r.wt().focused_group().active, 0);
    // The status line's pane is the focused group's focused pane.
    let left_first = r.group_sessions()[0][0];
    let info = r.core.infos.get_mut(&left_first).unwrap();
    info.status.agent = Some(AgentKind::Claude);
    assert_eq!(r.core.focus_facts(0).agent, Some("claude"));
    r.run(Command::FocusNextGroup);
    assert_eq!(r.wt().focused, ids[1]);
    assert_eq!(r.core.focus_facts(0).agent, None);
    // Clicking the left group's body focuses it.
    let pane = r.wt().groups()[0].tabs[r.wt().groups()[0].active].focused;
    r.core.pane_clicked(ids[0], pane, None);
    assert_eq!(r.wt().focused, ids[0]);
}

#[test]
fn dropping_a_tab_on_its_own_body_does_nothing() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    r.run(Command::FocusPrevGroup);
    let before = r.core.layout.clone();
    let drag = drag_of(r.tab_pane(0, 0));
    r.core.drop_tab(&drag, Drop::Join { group: ids[0] });
    assert_eq!(r.core.layout.worktrees, before.worktrees);
}

#[test]
fn dropping_a_tab_on_its_own_slot_writes_nothing() {
    let mut r = Rig::two_groups();
    let ids = r.group_ids();
    r.run(Command::FocusPrevGroup);
    r.core.save_now();
    let before = r.core.layout.clone();
    // Tab 0 at slot 1, right after itself.
    let drag = drag_of(r.tab_pane(0, 0));
    r.core.drop_tab(
        &drag,
        Drop::Insert {
            group: ids[0],
            slot: 1,
        },
    );
    assert_eq!(r.core.layout.worktrees, before.worktrees);
    assert!(
        r.core.changed_at.is_none(),
        "no layout write for a no-op drop"
    );
}

#[test]
fn split_group_on_a_worktree_without_tabs_opens_one_group() {
    let mut r = Rig::on(memory_ws());
    r.select("/r/app-x");
    let sel = r.core.layout.selected.clone().unwrap();
    // Its shell is gone too, so no poll adopts it back before the split.
    for id in r.group_sessions().concat() {
        lock(&r.backend.infos).remove(&id);
        r.core.infos.remove(&id);
    }
    r.core.layout.worktrees.remove(&sel);
    r.command(Command::SplitGroupRight);
    let wt = &r.core.layout.worktrees[&sel];
    assert_eq!(wt.group_count(), 1);
    assert_eq!(wt.tabs().count(), 1);
}

#[test]
fn notification_focus_is_the_focused_groups_pane() {
    let mut r = Rig::two_groups();
    let s = r.group_sessions();
    assert_eq!(r.core.focused_session_now(), Some(s[1][0]));
    r.run(Command::FocusPrevGroup);
    let left = r.wt().active_tab().unwrap().focused_session();
    assert!(s[0].contains(&left.unwrap()));
    assert_eq!(r.core.focused_session_now(), left);
}

#[test]
fn group_dividers_resize_and_stay_clamped() {
    let mut r = Rig::two_groups();
    let column = r.core.frame().groups_area;
    let (path, _, dir) = r.wt().dividers(column)[0].clone();
    let area = r.wt().split_area(&path, column);
    // Far past the left edge: the group stops at its minimum width, never narrower than the
    // ratio floor either.
    r.core.drag_group_divider(&path, dir, area, -1.0);
    assert!(matches!(r.wt().groups,
        GroupNode::Split { ratio, .. } if ratio >= MIN_RATIO));
    let left = r.wt().rects(column)[0].1;
    assert!(
        (139.0..150.0).contains(&left.width()),
        "left group is {} pt wide",
        left.width()
    );
    assert!(r.core.changed_at.is_some());
}

#[test]
fn dividers_keep_every_group_a_usable_size() {
    // 1000 pt wide: a drag to the far left stops at 140 pt, the far right at 860.
    assert_eq!(min_extent_ratio(0.0, 1000.0, 140.0), 0.14);
    assert_eq!(min_extent_ratio(1.0, 1000.0, 140.0), 0.86);
    assert_eq!(min_extent_ratio(0.5, 1000.0, 140.0), 0.5);
    // Too small to hold two: no extra limit.
    assert_eq!(min_extent_ratio(0.05, 200.0, 140.0), 0.05);
    const { assert!(MIN_GROUP_W >= 140.0) };
}

#[test]
fn zoom_command_shows_only_the_focused_pane() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let focused = r.tab().focused;
    r.run(Command::ZoomPane);
    assert_eq!(r.tab().zoomed, Some(focused));
    let body = r.core.focused_body();
    assert_eq!(r.tab().layout(body), vec![(focused, body)]);
    r.run(Command::ZoomPane);
    assert_eq!(r.tab().zoomed, None);
    // Focusing the other pane by command restores the split.
    r.run(Command::ZoomPane);
    r.run(Command::FocusNextPane);
    assert_eq!(r.tab().zoomed, None);
}

#[test]
fn an_exited_pane_can_be_zoomed_to_read_it() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let right = r.tab().focused;
    let right_s = r.tab().focused_session().unwrap();
    if let Some(i) = lock(&r.backend.infos).get_mut(&right_s) {
        i.exit = Some(twenty2nd_term::Exit { code: Some(0) });
    }
    r.until(|c| c.infos.get(&right_s).is_some_and(|i| i.exit.is_some()));
    assert_eq!(r.tab().focused, right);
    r.run(Command::ZoomPane);
    for _ in 0..5 {
        r.tick();
    }
    assert_eq!(r.tab().zoomed, Some(right), "an exited pane stays zoomed");
    r.run(Command::ZoomPane);
    assert_eq!(r.tab().zoomed, None);
}

#[test]
fn sidebar_hidden_round_trips_in_layout_json() {
    let mut r = Rig::new();
    assert!(!r.core.sidebar_hidden());
    let fx = r.run(Command::ToggleSidebar);
    assert!(fx.close_popover, "the popover hangs off the sidebar");
    assert!(r.core.sidebar_hidden());
    r.core.save_now();
    let path = r.dir.path().join("layout.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"sidebar_hidden\": true"), "{text}");
    assert!(layout::load(&path).sidebar_hidden);
    r.run(Command::ToggleSidebar);
    assert!(!r.core.sidebar_hidden());
}

/// Two panes side by side (the right one focused).
fn split_pair(r: &mut Rig) -> [(PaneId, SessionId); 2] {
    r.command(Command::SplitRight);
    let leaves = r.tab().leaves();
    [leaves[0], leaves[1]]
}

#[test]
fn header_buttons_run_commands_on_this_pane() {
    let mut r = Rig::new();
    let [(left, _), (right, _)] = split_pair(&mut r);
    let group = r.wt().focused;
    // Split right on the unfocused left pane: the left pane is split, not the focused one.
    r.core.pane_clicked(group, left, Some(Command::SplitRight));
    r.settle();
    let tab = r.tab();
    assert_eq!(tab.leaves().len(), 3);
    let body = r.core.focused_body();
    let rects = tab.layout(body);
    let new = rects
        .iter()
        .find(|(p, _)| *p != left && *p != right)
        .expect("a new pane")
        .1;
    let left_now = rects.iter().find(|(p, _)| *p == left).unwrap().1;
    let right_now = rects.iter().find(|(p, _)| *p == right).unwrap().1;
    assert!(
        new.max.x <= right_now.min.x,
        "the new pane sits in the left half"
    );
    assert!(left_now.max.x <= new.min.x);
    assert_ne!(tab.focused, right);
    // Split down on the right pane splits it vertically.
    r.core.pane_clicked(group, right, Some(Command::SplitDown));
    r.settle();
    assert_eq!(r.tab().leaves().len(), 4);
    let rects = r.tab().layout(body);
    let rr = rects.iter().find(|(p, _)| *p == right).unwrap().1;
    assert!(
        rr.height() < right_now.height() - 100.0,
        "{rr:?} vs {right_now:?}"
    );
}

#[test]
fn maximize_button_toggles_zoom() {
    let mut r = Rig::new();
    let [(left, _), _] = split_pair(&mut r);
    let group = r.wt().focused;
    r.core.pane_clicked(group, left, Some(Command::ZoomPane));
    assert_eq!(r.tab().zoomed, Some(left));
    assert_eq!(r.tab().focused, left);
    let body = r.core.focused_body();
    assert_eq!(r.tab().layout(body), vec![(left, body)]);
    r.core.pane_clicked(group, left, Some(Command::ZoomPane));
    assert_eq!(r.tab().zoomed, None);
    assert_eq!(r.tab().layout(body).len(), 2);
}

#[test]
fn close_button_confirms_running_agent() {
    let mut r = Rig::new();
    let [(left, left_s), (right, _)] = split_pair(&mut r);
    let group = r.wt().focused;
    r.agent(left_s, AgentState::Running);
    r.tick();
    r.core.pane_clicked(group, left, Some(Command::ClosePane));
    assert!(
        matches!(&r.core.dialog, Some(Dialog::Close { panes, tab: false, agents: 1, .. }) if panes == &vec![left]),
        "the left pane's close asks first"
    );
    assert!(r.kills().is_empty());
    // Cancel; the right pane (a plain shell) closes at once from its own button.
    r.core
        .apply_dialog_outcome(crate::workspace::dialogs_flow::DialogOutcome::Cancel);
    assert!(r.core.dialog.is_none());
    r.core.pane_clicked(group, right, Some(Command::ClosePane));
    assert!(r.core.dialog.is_none());
    r.until(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel].active_tab().unwrap().leaves().len() == 1
    });
    assert_eq!(r.tab().leaves()[0].0, left);
}

#[test]
fn new_tab_and_worktree_switch() {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    let sel = r.core.layout.selected.clone().unwrap();
    assert_eq!(r.core.layout.worktrees[&sel].tabs().count(), 2);
    assert_eq!(r.core.layout.worktrees[&sel].focused_group().active, 1);
    r.run(Command::NextWorktree);
    assert_eq!(
        r.core.layout.selected.as_deref(),
        Some(Path::new("/r/app-x"))
    );
    assert!(r.core.reveal_selected, "the sidebar scrolls to it");
    r.settle();
    let calls = r.backend.calls();
    use crate::fake_backend::Call;
    assert!(calls.contains(&Call::Detach(1)) && calls.contains(&Call::Detach(2)));
    assert!(calls.contains(&Call::Spawn("/r/app-x".into())));
    assert!(calls.contains(&Call::Attach(3)));
}

#[test]
fn another_groups_plus_moves_the_launcher() {
    let mut r = Rig::new();
    r.command(Command::SplitGroupRight);
    let groups = r.group_ids();
    r.core.group_action(groups[0], TabAction::New);
    assert_eq!(r.core.launcher_group, Some(groups[0]));
    assert!(r.core.launcher.is_some());
    r.core.group_action(groups[1], TabAction::New);
    assert!(r.core.launcher.is_some(), "moved, not just closed");
    assert_eq!(r.core.launcher_group, Some(groups[1]));
    r.core.group_action(groups[1], TabAction::New);
    assert!(r.core.launcher.is_none(), "its own plus toggles it off");
}

#[test]
fn launcher_anchors_at_the_group_top_in_every_bar_position() {
    let mut r = Rig::new();
    let group = r.wt().focused;
    let column = r.core.frame().groups_area;
    let body = Rect::from_min_max(pos2(column.min.x, column.min.y + 36.0), column.max);
    let plate = Rect::from_min_size(pos2(900.0, 6.0), vec2(24.0, 24.0));
    let cache = r.core.frame_mut();
    cache.group_bodies = vec![(group, body)];
    cache.tab_rects.insert(
        group,
        TabBarRects {
            visible: Vec::new(),
            new_plate: Some(plate),
        },
    );
    // Above: under the `+` plate.
    assert_eq!(r.core.launcher_anchor(None), (Some(group), plate));
    // Left / Right / Below: from the top of the group's panes.
    for position in [
        TabBarPosition::Left,
        TabBarPosition::Right,
        TabBarPosition::Below,
    ] {
        crate::workspace::commands::lock_settings(&r.core.settings).tab_bar_position = position;
        r.core.refresh_prefs();
        let below = position == TabBarPosition::Below;
        if below {
            // A bar below draws its plate at the group's bottom.
            r.core.frame_mut().tab_rects.insert(
                group,
                TabBarRects {
                    visible: Vec::new(),
                    new_plate: Some(Rect::from_min_size(pos2(900.0, 740.0), vec2(24.0, 24.0))),
                },
            );
        }
        let (_, anchor) = r.core.launcher_anchor(None);
        assert_eq!(anchor.min, body.min + vec2(12.0, 0.0), "{position:?}");
    }
    // A bar that drew no plate this frame (replaced whole): no stale plate.
    r.core
        .frame_mut()
        .tab_rects
        .insert(group, TabBarRects::default());
    crate::workspace::commands::lock_settings(&r.core.settings).tab_bar_position =
        TabBarPosition::Above;
    r.core.refresh_prefs();
    assert_eq!(
        r.core.launcher_anchor(None).1.min,
        body.min + vec2(12.0, 0.0)
    );
    // Nothing drawn yet: from the top of the column.
    r.core.frame_mut().group_bodies.clear();
    assert_eq!(
        r.core.launcher_anchor(Some(GroupId(77))).1.min,
        column.min + vec2(160.0, 0.0)
    );
}

#[test]
fn a_minimum_group_still_holds_a_minimum_pane() {
    let r = Rig::new();
    // A split group at the minimum keeps a minimum pane under its bar.
    let min = crate::workspace::frame_cache::min_group(r.core.prefs.tab_bar_position);
    let gap = twenty2nd_design::tokens::LAYOUT_PANE_GAP;
    let pane = crate::workspace::frame_cache::MIN_PANE;
    assert!(min.x >= pane.x + 2.0 * gap);
    assert!(min.y >= crate::models::group_geom::BAR_H + pane.y + 2.0 * gap);
}

#[test]
fn split_refuses_a_pane_too_small_and_says_so() {
    let mut r = Rig::new();
    r.core.frame_mut().panes_area = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 300.0));
    r.run(Command::SplitRight);
    assert_eq!(r.tab().leaves().len(), 1);
    assert_eq!(r.core.message.as_deref(), Some("pane too small to split"));
}

/// Review Focus 3: a notification click lands on exactly the pane whose session raised it.
#[test]
fn focus_session_selects_worktree_group_tab_pane() {
    let mut r = Rig::two_groups();
    let left = r.group_ids()[0];
    // The left group's first tab gets two panes; the target is the unfocused one.
    r.core.step_group(-1);
    assert_eq!(r.wt().focused, left);
    assert!(r.core.selected_tabs_mut().unwrap().select_tab(0));
    r.command(Command::SplitRight);
    let tab = r.tab();
    let (pane, target) = tab.leaves()[0];
    assert_ne!(tab.focused, pane);
    r.core.active_tab_mut().unwrap().zoomed = Some(tab.focused);
    // Look elsewhere: the other tab, the other group, the other worktree, CHANGES open.
    assert!(r.core.selected_tabs_mut().unwrap().select_tab(1));
    r.core.step_group(1);
    r.select("/r/app");
    r.run(Command::ToggleChanges);
    assert!(r.core.changes.is_some());

    assert!(r.core.focus_session(target));
    assert_eq!(
        r.core.layout.selected.as_deref(),
        Some(Path::new("/r/app-x"))
    );
    assert_eq!(r.wt().focused, left);
    let tab = r.tab();
    assert_eq!(tab.focused, pane);
    assert_eq!(tab.zoomed, None);
    assert_eq!(r.core.focused_session_now(), Some(target));
    assert!(r.core.changes.is_none());
    assert!(r.core.attached.contains(&target));
}

#[test]
fn focus_session_of_unknown_id_is_false() {
    let mut r = Rig::two_groups();
    let state = |r: &Rig| (r.core.layout.selected.clone(), r.wt().clone());
    let before = state(&r);
    let provisional = crate::workspace::core::PROVISIONAL_BASE + 1;
    assert!(!r.core.focus_session(9_999));
    assert!(!r.core.focus_session(provisional));
    assert_eq!(state(&r), before);
    // A closed pane's session (closed, or parked for Undo Close) is no longer in the layout.
    let kept = r.core.focused_pane_session().unwrap();
    r.command(Command::NewTab);
    let gone = r.core.focused_pane_session().unwrap();
    r.command(Command::ClosePane);
    r.until(|c| {
        c.layout
            .worktrees
            .values()
            .flat_map(|w| w.tabs())
            .all(|t| t.leaves().iter().all(|(_, s)| *s != gone))
    });
    let after_close = state(&r);
    assert!(!r.core.focus_session(gone));
    assert_eq!(state(&r), after_close);
    assert!(r.core.focus_session(kept));
}

/// E3 (Rex parity): Split Best Fit cuts the focused pane across its longer side, its shell
/// started exactly as ⌘D's; Balance Splits evens the ratios and keeps the panes and the focus.
#[test]
fn best_fit_split_and_balance_splits() {
    use crate::features::Features;
    use crate::workspace::panes::{Dir, Node};
    let mut r = Rig::new();
    r.core.set_features(Features {
        full_palette: true,
        ..Features::NONE
    });
    // The rig's pane area is 1000 x 736: side by side.
    r.command(Command::SplitBestFit);
    assert!(matches!(
        r.tab().root,
        Node::Split {
            dir: Dir::Right,
            ..
        }
    ));
    // The focused right half is 496 wide, 736 tall: stacked.
    r.command(Command::SplitBestFit);
    let best = lock(&r.backend.specs).last().cloned().unwrap();
    match &r.tab().root {
        Node::Split { b, .. } => assert!(matches!(**b, Node::Split { dir: Dir::Down, .. })),
        other => panic!("unexpected {other:?}"),
    }
    r.command(Command::SplitDown);
    let plain = lock(&r.backend.specs).last().cloned().unwrap();
    assert_eq!(best, plain, "the same shell, cwd and tag as a plain split");
    // A | (B / (C / D)), skewed: Balance gives the column half the width and each of B, C and
    // D a third of its height.
    r.core.active_tab_mut().unwrap().set_ratio(&[], 0.8);
    let leaves = r.tab().leaves();
    let focused = r.tab().focused;
    r.run(Command::BalanceSplits);
    let tab = r.tab();
    assert_eq!(tab.leaves(), leaves);
    assert_eq!(tab.focused, focused);
    let body = r.core.focused_body();
    let rects = tab.rects(body);
    assert!((rects[0].1.width() - rects[1].1.width()).abs() < 1.0);
    let h: Vec<f32> = rects[1..].iter().map(|(_, r)| r.height()).collect();
    for y in &h {
        assert!(
            (y - h[0]).abs() <= crate::workspace::panes::DIVIDER,
            "{h:?}"
        );
    }
    // Without the flag (the egui app) neither command does anything.
    r.core.set_features(Features::NONE);
    r.core.active_tab_mut().unwrap().set_ratio(&[], 0.8);
    let before = r.tab();
    r.run(Command::BalanceSplits);
    r.run(Command::SplitBestFit);
    r.settle();
    assert_eq!(r.tab(), before);
}

/// The ratio of the split at `path` in `tab`, and whether its divider was dragged.
fn split_at(tab: &crate::workspace::panes::Tab, path: &[bool]) -> (f32, bool) {
    use crate::workspace::panes::Node;
    let mut node = &tab.root;
    for &side in path {
        match node {
            Node::Split { a, b, .. } => node = if side { b } else { a },
            Node::Leaf { .. } => panic!("no split at {path:?}"),
        }
    }
    match node {
        Node::Split {
            ratio, user_sized, ..
        } => (*ratio, *user_sized),
        Node::Leaf { .. } => panic!("no split at {path:?}"),
    }
}

/// The widths of the selected tab's panes in the focused body, and whether they are equal
/// (within a divider).
fn pane_widths(r: &Rig) -> (Vec<f32>, bool) {
    let w: Vec<f32> = r
        .tab()
        .rects(r.core.focused_body())
        .iter()
        .map(|(_, r)| r.width())
        .collect();
    let even = w
        .iter()
        .all(|x| (x - w[0]).abs() <= crate::workspace::panes::DIVIDER);
    (w, even)
}

/// G8 (Rex's Autobalance Splits): with it on, ⌘D thrice gives even columns, a dragged
/// divider survives a split elsewhere, a close evens the rest, and Balance Splits resets.
#[test]
fn autobalance_splits_evens_on_split_and_close_keeping_dragged_dividers() {
    use crate::features::Features;
    use crate::workspace::commands::lock_settings;
    let mut r = Rig::new();
    r.core.set_features(Features {
        autobalance_splits: true,
        full_palette: true,
        ..Features::NONE
    });
    lock_settings(&r.core.settings).autobalance_splits = true;
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let (w, even) = pane_widths(&r);
    assert_eq!(w.len(), 3);
    assert!(even, "three equal columns: {w:?}");
    assert!(r.core.changed_at.is_some(), "the layout is saved");
    // Drag the first divider, then split the last pane: the dragged ratio stays.
    let group = r.wt().focused;
    r.core.drag_pane_divider(group, &[], 0.25);
    assert_eq!(split_at(&r.tab(), &[]), (0.25, true));
    r.command(Command::SplitRight);
    assert_eq!(split_at(&r.tab(), &[]), (0.25, true));
    let (w, _) = pane_widths(&r);
    assert_eq!(w.len(), 4);
    let rest = &w[1..];
    assert!(
        rest.iter()
            .all(|x| (x - rest[0]).abs() <= crate::workspace::panes::DIVIDER),
        "the other three share the rest: {w:?}"
    );
    // Close the focused (last) pane: the remaining right part is evened, the drag kept.
    let gone = r.core.focused_pane_session().unwrap();
    r.command(Command::ClosePane);
    r.until(|c| c.focused_session_now() != Some(gone) && c.closing.is_empty());
    assert_eq!(r.tab().leaves().len(), 3);
    assert_eq!(split_at(&r.tab(), &[]), (0.25, true));
    assert!((split_at(&r.tab(), &[true]).0 - 0.5).abs() < 1e-5);
    // Balance Splits evens everything and clears the mark.
    r.run(Command::BalanceSplits);
    let (ratio, dragged) = split_at(&r.tab(), &[]);
    assert!((ratio - 1.0 / 3.0).abs() < 1e-5, "{ratio}");
    assert!(!dragged);
    assert!(pane_widths(&r).1);
}

/// Autobalance Splits off (the default), or without its feature (the egui app, even with the
/// setting hand-edited on): a split halves the focused pane and a drag marks nothing, as before.
#[test]
fn without_autobalance_splits_halve_and_drags_are_unmarked() {
    use crate::features::Features;
    use crate::workspace::commands::lock_settings;
    for (features, setting) in [
        (
            Features {
                autobalance_splits: true,
                ..Features::NONE
            },
            false,
        ),
        (Features::NONE, true),
    ] {
        let mut r = Rig::new();
        r.core.set_features(features);
        lock_settings(&r.core.settings).autobalance_splits = setting;
        r.command(Command::SplitRight);
        r.command(Command::SplitRight);
        assert_eq!(split_at(&r.tab(), &[]), (0.5, false));
        assert_eq!(split_at(&r.tab(), &[true]), (0.5, false));
        assert!(!pane_widths(&r).1, "half, quarter, quarter");
        let group = r.wt().focused;
        r.core.drag_pane_divider(group, &[], 0.25);
        assert_eq!(
            split_at(&r.tab(), &[]),
            (0.25, features.autobalance_splits),
            "only the gpui feature marks a drag"
        );
        let json = serde_json::to_string(&r.core.layout).unwrap();
        assert_eq!(
            json.contains("user_sized"),
            features.autobalance_splits,
            "{json}"
        );
    }
}

/// Review I1 and M3 through `WorkspaceCore`: ⌘D nests, so the B | C divider of A | (B | C) is
/// not at the root. Dragged, it stays where it is on screen when B is split, and when a
/// session gone from the sessions poll (killed elsewhere) takes B's new neighbour away.
#[test]
fn autobalance_keeps_a_nested_dragged_divider_through_splits_and_the_sessions_poll() {
    use crate::features::Features;
    use crate::workspace::commands::lock_settings;
    let mut r = Rig::new();
    r.core.set_features(Features {
        autobalance_splits: true,
        ..Features::NONE
    });
    lock_settings(&r.core.settings).autobalance_splits = true;
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let body = r.core.focused_body();
    let divider = |r: &Rig| {
        r.tab()
            .dividers(body)
            .into_iter()
            .find(|(p, _, _)| p == &[true])
            .map(|(_, d, _)| d.min.x)
            .unwrap()
    };
    let group = r.wt().focused;
    r.core.drag_pane_divider(group, &[true], 0.7);
    let x = divider(&r);
    // Focus B (left of the dragged divider, now the widest pane) and split it.
    let b = r.tab().leaves()[1].0;
    r.core.active_tab_mut().unwrap().focused = b;
    r.command(Command::SplitRight);
    assert_eq!(r.tab().leaves().len(), 4);
    assert!((divider(&r) - x).abs() < 1e-3, "{} vs {x}", divider(&r));
    let w: Vec<f32> = r.tab().rects(body).iter().map(|(_, r)| r.width()).collect();
    assert!(
        (w[0] - w[1]).abs() < 1e-3 && (w[1] - w[2]).abs() < 1e-3,
        "A, B and B' share the left part: {w:?}"
    );
    // B's new neighbour's session vanishes from the poll: the tab is evened again, the
    // dragged divider still in place.
    let gone = r.tab().leaves()[2].1;
    let sessions: Vec<_> = r
        .core
        .infos
        .values()
        .filter(|i| i.id != gone)
        .cloned()
        .collect();
    r.core.apply_sessions(sessions);
    let tab = r.tab();
    assert_eq!(tab.leaves().len(), 3);
    assert!((divider(&r) - x).abs() < 1e-3);
    let w: Vec<f32> = tab.rects(body).iter().map(|(_, r)| r.width()).collect();
    assert!(
        (w[0] - w[1]).abs() < 1e-3,
        "A and B share the left part: {w:?}"
    );
}
