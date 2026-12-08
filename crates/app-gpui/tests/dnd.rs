//! Tab drag and drop through the Harness (twins of egui's `group_tests.rs` drag cases and
//! `tabs.rs`'s `drag_reorder_still_works`): the targeting is core's `drop_target`, the drop is
//! `WorkspaceCore::drop_tab`.

mod support;

use std::time::Duration;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_core::geom::{pos2, vec2, Pos2, Rect};
use twenty2nd_core::models::group_geom::Drop;
use twenty2nd_core::models::tabs::TabDrag;
use twenty2nd_core::prefs::settings::{TabBarPosition, Visibility};
use twenty2nd_core::workspace::groups::{GroupId, Side, WorktreeTabs};
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_gpui::shell::dnd::DropState;
use twenty2nd_gpui::shell::tab_bar::BarPlan;
use twenty2nd_proto::SessionId;

fn wt(c: &WorkspaceCore) -> &WorktreeTabs {
    &c.layout.worktrees[c.layout.selected.as_ref().unwrap()]
}

/// Each group's tabs, by their first session.
fn group_sessions(h: &mut Harness) -> Vec<Vec<SessionId>> {
    h.core(|c| {
        wt(c)
            .groups()
            .iter()
            .map(|g| g.tabs.iter().map(|t| t.leaves()[0].1).collect())
            .collect()
    })
}

/// The group whose tabs hold `session`.
fn group_of(h: &mut Harness, session: SessionId) -> GroupId {
    h.core(|c| {
        wt(c)
            .groups()
            .iter()
            .find(|g| {
                g.tabs
                    .iter()
                    .any(|t| t.leaves().iter().any(|l| l.1 == session))
            })
            .map(|g| g.id)
            .expect("the session has a group")
    })
}

fn group_ids(h: &mut Harness) -> Vec<GroupId> {
    h.groups().into_iter().map(|(g, _)| g).collect()
}

fn focused_group(h: &mut Harness) -> GroupId {
    h.core(|c| wt(c).focused)
}

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// Two tabs in the left group and one shell in a right group (focused), made with ⌘T and
/// ⌘\ (egui's `two_groups`).
fn two_groups(h: &mut Harness) {
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(h, 2);
    h.command(Command::SplitGroupRight);
    wait_sessions(h, 3);
    let sizes: Vec<usize> = group_sessions(h).iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![2, 1]);
    let ids = group_ids(h);
    assert_eq!(focused_group(h), ids[1]);
}

fn bar_of(h: &mut Harness, g: GroupId) -> BarPlan {
    h.layout()
        .groups
        .iter()
        .find(|x| x.id == g)
        .and_then(|x| x.bar.clone())
        .expect("the group's bar is drawn")
}

/// Tab `i`'s visible rect in group `g`'s bar.
fn tab(h: &mut Harness, g: GroupId, i: usize) -> Rect {
    bar_of(h, g)
        .visible
        .iter()
        .find(|(k, _)| *k == i)
        .map(|(_, r)| *r)
        .expect("the tab is shown")
}

fn body_of(h: &mut Harness, g: GroupId) -> Rect {
    h.layout()
        .groups
        .iter()
        .find(|x| x.id == g)
        .map(|x| x.body)
        .expect("the group is drawn")
}

fn drop_state(h: &mut Harness) -> DropState {
    let shell = h.shell();
    h.read_entity(&shell, |s| s.drop_state().clone())
}

fn dragging(h: &mut Harness) -> bool {
    h.app(|cx| cx.has_active_drag())
}

fn kills(h: &Harness) -> usize {
    h.backend()
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Kill(_)))
        .count()
}

#[test]
fn dragging_a_tab_onto_another_bar_moves_it_there() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let killed = kills(&h);
    // The left group's first tab onto the left half of the right group's only tab: slot 0.
    let from = tab(&mut h, ids[0], 0).center();
    let right = tab(&mut h, ids[1], 0);
    h.drag_pos(from, pos2(right.min.x + 10.0, right.center().y));
    assert_eq!(
        group_sessions(&mut h),
        vec![vec![before[0][1]], vec![before[0][0], before[1][0]]]
    );
    assert_eq!(focused_group(&mut h), ids[1]);
    assert_eq!(h.core(|c| wt(c).focused_group().active), 0);
    assert!(h.core(|c| c.changed_at.is_some()), "the move is saved");
    // Back again, after the last tab: the right group keeps one.
    let from = tab(&mut h, ids[1], 0).center();
    let left = tab(&mut h, ids[0], 0);
    h.drag_pos(from, pos2(left.max.x - 5.0, left.center().y));
    assert_eq!(
        group_sessions(&mut h),
        vec![vec![before[0][1], before[0][0]], vec![before[1][0]]]
    );
    h.settle();
    assert_eq!(kills(&h), killed, "no session was stopped");
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None, "no overlay after the drop");
}

#[test]
fn dragging_the_last_tab_out_collapses_its_group() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let from = tab(&mut h, ids[1], 0).center();
    let to = body_of(&mut h, ids[0]).center();
    h.drag_pos(from, to);
    assert_eq!(h.groups().len(), 1);
    assert_eq!(group_sessions(&mut h)[0].len(), 3);
    assert_eq!(h.core(|c| wt(c).focused_group().active), 2);
    assert_eq!(h.layout().groups.len(), 1, "the frame has one group");
}

#[test]
fn dragging_a_tab_onto_a_body_edge_splits_the_group() {
    for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
        let mut h = Harness::with_bars();
        two_groups(&mut h);
        let ids = group_ids(&mut h);
        let moved = group_sessions(&mut h)[0][1];
        let body = body_of(&mut h, ids[0]);
        let c = body.center();
        let to = match side {
            Side::Left => pos2(body.min.x + 20.0, c.y),
            Side::Right => pos2(body.max.x - 20.0, c.y),
            Side::Top => pos2(c.x, body.min.y + 20.0),
            Side::Bottom => pos2(c.x, body.max.y - 20.0),
        };
        let from = tab(&mut h, ids[0], 1).center();
        // While it hovers the edge, the half the new group gets is marked (a tint, not the
        // insertion mark), above the panes.
        h.drag_hold(from, to);
        assert_eq!(
            drop_state(&mut h).target,
            Some(Drop::Split {
                group: ids[0],
                side
            }),
            "{side:?}"
        );
        let (zone, mark) = h.frame().drop.expect("a drop zone is drawn");
        assert!(!mark, "{side:?}: a zone, not a mark");
        let want = match side {
            Side::Left => Rect::from_min_max(body.min, pos2(c.x, body.max.y)),
            Side::Right => Rect::from_min_max(pos2(c.x, body.min.y), body.max),
            Side::Top => Rect::from_min_max(body.min, pos2(body.max.x, c.y)),
            Side::Bottom => Rect::from_min_max(pos2(body.min.x, c.y), body.max),
        };
        assert_eq!(zone, want, "{side:?}");
        h.release_at(to);
        assert_eq!(h.groups().len(), 3, "{side:?}");
        let s = group_sessions(&mut h);
        assert_eq!(
            s.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 1, 1],
            "{side:?}"
        );
        // The new group sits on that side of what is left of the old one.
        let l = h.layout();
        let at = |id: GroupId| l.groups.iter().find(|g| g.id == id).unwrap().body;
        let new = group_of(&mut h, moved);
        let (n, o) = (at(new), at(ids[0]));
        match side {
            Side::Left => assert!(n.max.x <= o.min.x),
            Side::Right => assert!(n.min.x >= o.max.x),
            Side::Top => assert!(n.max.y <= o.min.y),
            Side::Bottom => assert!(n.min.y >= o.max.y),
        }
        // Nothing is dragged any more: no overlay.
        assert_eq!(h.frame().drop, None, "{side:?}");
        assert!(!dragging(&mut h));
    }
}

#[test]
fn drop_on_middle_joins_group() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let from = tab(&mut h, ids[0], 0).center();
    let to = body_of(&mut h, ids[1]).center();
    h.drag_hold(from, to);
    assert_eq!(
        drop_state(&mut h).target,
        Some(Drop::Join { group: ids[1] })
    );
    // The whole body is marked.
    assert_eq!(h.frame().drop, Some((body_of(&mut h, ids[1]), false)));
    h.release_at(to);
    assert_eq!(
        group_sessions(&mut h),
        vec![vec![before[0][1]], vec![before[1][0], before[0][0]]]
    );
}

#[test]
fn gap_targets_nearer_group() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let moved = group_sessions(&mut h)[0][0];
    let (left, right) = (body_of(&mut h, ids[0]), body_of(&mut h, ids[1]));
    let gap = right.min.x - left.max.x;
    assert!(gap > 2.0, "the groups have a gap: {gap}");
    // A quarter into the gap at the bodies' middle: the left group's right edge.
    let to = pos2(left.max.x + gap / 4.0, left.center().y);
    let from = tab(&mut h, ids[0], 0).center();
    h.drag_hold(from, to);
    assert_eq!(
        drop_state(&mut h).target,
        Some(Drop::Split {
            group: ids[0],
            side: Side::Right
        })
    );
    // Level with the bars, nearer the right group: its bar, at its nearest slot.
    let bar = bar_of(&mut h, ids[1]).rect;
    h.drag_move(pos2(right.min.x - gap / 4.0, bar.center().y));
    assert_eq!(
        drop_state(&mut h).target,
        Some(Drop::Insert {
            group: ids[1],
            slot: 0
        })
    );
    // Back to the left one's edge, and dropped there: a new group between the two.
    h.drag_move(to);
    h.release_at(to);
    assert_eq!(h.groups().len(), 3);
    let l = h.layout();
    let at = |id: GroupId| l.groups.iter().find(|g| g.id == id).unwrap().body;
    let new = group_of(&mut h, moved);
    assert!(at(new).min.x >= at(ids[0]).max.x);
    assert!(at(new).max.x <= at(ids[1]).min.x);
}

#[test]
fn escape_cancels_a_drag() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let focused = h.core(|c| c.focused_session_now()).unwrap();
    let writes = |h: &Harness| {
        h.backend()
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Write(s, _) if *s == focused))
            .count()
    };
    let written = writes(&h);
    let from = tab(&mut h, ids[0], 0).center();
    let to = body_of(&mut h, ids[1]).center();
    h.drag_hold(from, to);
    assert!(drop_state(&mut h).target.is_some());
    assert!(dragging(&mut h));
    h.keys("escape");
    assert!(!dragging(&mut h), "the drag stopped");
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None, "the zone is cleared");
    // Still held: moving on does not start it again, and the release drops nothing.
    let on = body_of(&mut h, ids[1]).min + vec2(15.0, 15.0);
    h.drag_move(on);
    assert!(!dragging(&mut h), "no restart while the button is held");
    h.release_at(to);
    assert_eq!(group_sessions(&mut h), before);
    assert_eq!(writes(&h), written, "Esc never reached the terminal");
    // Without a drag, Esc is the terminal's again.
    h.keys("escape");
    assert!(
        writes(&h) > written,
        "a plain Esc reaches the focused terminal"
    );
}

#[test]
fn dropping_a_tab_on_its_own_body_does_nothing() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    h.command(Command::FocusPrevGroup);
    let before = h.core(|c| c.layout.worktrees.clone());
    let from = tab(&mut h, ids[0], 0).center();
    let to = body_of(&mut h, ids[0]).center();
    h.drag_hold(from, to);
    // No drop zone over its own group's middle either.
    assert_eq!(drop_state(&mut h).target, None);
    assert_eq!(h.frame().drop, None);
    h.release_at(to);
    assert_eq!(h.core(|c| c.layout.worktrees.clone()), before);
}

#[test]
fn dropping_a_tab_on_its_own_slot_writes_nothing() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    h.command(Command::FocusPrevGroup);
    h.core_mut(|c| c.save_now());
    let file = h.paths().layout();
    let modified = || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let (bytes, stamp) = (std::fs::read(&file).ok(), modified());
    assert!(bytes.is_some(), "the layout was saved");
    let before = h.core(|c| c.layout.worktrees.clone());
    // Tab 0 a little right of its centre (in tab 1's left half): slot 1, right after itself.
    let from = tab(&mut h, ids[0], 0).center();
    let to = tab(&mut h, ids[0], 1).min + vec2(10.0, 10.0);
    h.drag_pos(from, to);
    assert_eq!(h.core(|c| c.layout.worktrees.clone()), before);
    assert!(
        h.core(|c| c.changed_at.is_none()),
        "no layout write for a no-op drop"
    );
    // Past the save debounce: the file is untouched.
    h.advance_synced(Duration::from_secs(3));
    assert_eq!(std::fs::read(&file).ok(), bytes);
    assert_eq!(modified(), stamp, "the layout file is not rewritten");
}

/// Rex UI G1: Left was a vertical column of tabs to drag; it is the sidebar layout now, with
/// no bar (tab drags start from the sidebar rows, task S). The bars' drag is covered in Above
/// by `drag_reorder_still_works`.
#[test]
fn the_left_layout_has_no_bar_to_drag_tabs_from() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for n in 2..=3 {
        h.command(Command::NewTab);
        wait_sessions(&mut h, n);
    }
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Left);
    let gid = group_ids(&mut h)[0];
    let g = h.layout().groups.into_iter().find(|g| g.id == gid).unwrap();
    assert!(g.bar.is_none(), "no bar in Left");
    let rects = h.core(|c| c.frame().tab_rects.get(&gid).cloned().unwrap_or_default());
    assert!(rects.visible.is_empty(), "no tab to grab");
    // A press where the column used to be drags no tab.
    let at = pos2(g.body.min.x + 20.0, g.body.min.y + 60.0);
    h.drag_hold(at, pos2(at.x, at.y + 80.0));
    assert_eq!(drop_state(&mut h).target, None);
    h.release_at(pos2(at.x, at.y + 80.0));
    assert_eq!(group_sessions(&mut h)[0].len(), 3, "nothing moved");
}

#[test]
fn drag_reorder_still_works() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for n in 2..=3 {
        h.command(Command::NewTab);
        wait_sessions(&mut h, n);
    }
    let before = group_sessions(&mut h)[0].clone();
    let gid = group_ids(&mut h)[0];
    let seen = bar_of(&mut h, gid).visible;
    let (key, label) = h.core(|c| {
        let info = c.tab_info(&wt(c).groups()[0].tabs[0]);
        (info.key, info.title)
    });
    let from = seen[0].1.center();
    // Past the third tab's centre: it goes to the end.
    let to = pos2(seen[2].1.center().x + 1.0, from.y);
    h.drag_hold(from, to);
    assert_eq!(
        drop_state(&mut h).drag,
        Some(TabDrag {
            source: gid.0,
            index: 0,
            key,
            label,
        }),
        "a tab is being dragged"
    );
    assert_eq!(
        drop_state(&mut h).target,
        Some(Drop::Insert {
            group: gid,
            slot: 3
        })
    );
    let (mark, is_mark) = h.frame().drop.expect("an insertion mark");
    assert!(is_mark);
    assert!(mark.height() > mark.width());
    h.release_at(to);
    assert_eq!(
        group_sessions(&mut h)[0],
        vec![before[1], before[2], before[0]]
    );
}

#[test]
fn release_outside_window_clears_drop_state() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let from = tab(&mut h, ids[0], 0).center();
    let body = body_of(&mut h, ids[1]);
    let to: Pos2 = pos2(body.max.x - 10.0, body.center().y);
    h.drag_hold(from, to);
    assert!(drop_state(&mut h).drag.is_some());
    assert!(h.frame().drop.is_some());
    h.release_outside();
    assert!(!dragging(&mut h));
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None, "no zone left behind");
    assert_eq!(group_sessions(&mut h), before);
}

#[test]
fn hover_only_bar_stays_shown_while_a_tab_is_dragged() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for n in 2..=3 {
        h.command(Command::NewTab);
        wait_sessions(&mut h, n);
    }
    h.set_settings(|s| s.tab_bar_behaviour = Visibility::OnHover);
    let gid = group_ids(&mut h)[0];
    let before = group_sessions(&mut h)[0].clone();
    // Hovered, the bar shows its tabs.
    let bar = bar_of(&mut h, gid).rect;
    h.hover(bar.center().x, bar.center().y);
    let seen = bar_of(&mut h, gid).visible;
    assert_eq!(seen.len(), 3, "the hovered bar shows its tabs");
    // The first tab, held just left of the third one's centre: slot 2, marked there. The bar
    // keeps its tabs although gpui reports no hover while a drag is live.
    let from = seen[0].1.center();
    let to = pos2(seen[2].1.center().x - 2.0, from.y);
    h.drag_hold(from, to);
    assert_eq!(bar_of(&mut h, gid).visible.len(), 3, "still shown mid-drag");
    assert_eq!(
        drop_state(&mut h).target,
        Some(Drop::Insert {
            group: gid,
            slot: 2
        })
    );
    let (mark, is_mark) = h.frame().drop.expect("an insertion mark");
    assert!(is_mark);
    assert_eq!(mark.min.x, seen[2].1.min.x, "the mark sits at slot 2");
    h.release_at(to);
    assert_eq!(
        group_sessions(&mut h)[0],
        vec![before[1], before[0], before[2]]
    );
}

#[test]
fn window_deactivation_stops_a_drag() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let from = tab(&mut h, ids[0], 0).center();
    let to = body_of(&mut h, ids[1]).center();
    h.drag_hold(from, to);
    assert!(dragging(&mut h));
    h.set_window_active(false);
    assert!(!dragging(&mut h));
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None);
    h.release_at(to);
    assert_eq!(group_sessions(&mut h), before);
}

/// Bytes written to `id`'s PTY so far.
fn written_to(h: &Harness, id: SessionId) -> Vec<u8> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(s, b) if s == id => Some(b),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The session of group `g`'s active tab.
fn active_session(h: &mut Harness, g: GroupId) -> SessionId {
    h.core(|c| {
        let group = wt(c).groups().into_iter().find(|x| x.id == g).unwrap();
        group.tabs[group.active].leaves()[0].1
    })
}

#[test]
fn files_dropped_on_a_body_type_paths_and_move_no_tab() {
    // E4: Finder files are `ExternalPaths`, never a `DraggedTab`.
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let left = active_session(&mut h, ids[0]);
    let right = active_session(&mut h, ids[1]);
    let (left_before, right_before) = (written_to(&h, left), written_to(&h, right));
    // While the files hover the left body: no tab-drop zone, no drop target.
    let to = body_of(&mut h, ids[0]).center();
    let at = gpui::point(gpui::px(to.x), gpui::px(to.y));
    h.with_window(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::FileDrop(gpui::FileDropEvent::Entered {
                position: at,
                paths: gpui::ExternalPaths(vec![std::path::PathBuf::from("/tmp/a b.png")].into()),
            }),
            cx,
        );
        window.dispatch_event(
            gpui::PlatformInput::FileDrop(gpui::FileDropEvent::Pending { position: at }),
            cx,
        );
    });
    h.run_until_idle();
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None, "no tab-drop zone under a file drag");
    h.with_window(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::FileDrop(gpui::FileDropEvent::Submit { position: at }),
            cx,
        );
    });
    h.settle();
    // Typed into the left pane (the right group was focused), which takes the keys.
    let typed = written_to(&h, left)[left_before.len()..].to_vec();
    assert!(
        typed.windows(14).any(|w| w == br"/tmp/a\ b.png "),
        "{:?}",
        String::from_utf8_lossy(&typed)
    );
    assert_eq!(written_to(&h, right), right_before);
    assert_eq!(focused_group(&mut h), ids[0]);
    assert_eq!(group_sessions(&mut h), before, "no tab moved");
    assert_eq!(drop_state(&mut h), DropState::default());
    assert_eq!(h.frame().drop, None);
    // On a tab bar: nothing typed, nothing moved.
    let (l, r) = (written_to(&h, left), written_to(&h, right));
    let on_tab = tab(&mut h, ids[1], 0).center();
    h.drop_files(on_tab.x, on_tab.y, vec!["/tmp/c.png".into()]);
    h.settle();
    assert_eq!((written_to(&h, left), written_to(&h, right)), (l, r));
    assert_eq!(group_sessions(&mut h), before);
    assert!(!dragging(&mut h));
}

#[test]
fn a_tab_dropped_on_a_body_moves_it_and_types_nothing() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let before = group_sessions(&mut h);
    let right = active_session(&mut h, ids[1]);
    let left = active_session(&mut h, ids[0]);
    let (l, r) = (written_to(&h, left), written_to(&h, right));
    let from = tab(&mut h, ids[0], 0).center();
    let to = body_of(&mut h, ids[1]).center();
    h.drag_pos(from, to);
    h.settle();
    // The pane's `ExternalPaths` drop neither ran nor stopped the shell's `DraggedTab` drop.
    assert_eq!(
        group_sessions(&mut h),
        vec![vec![before[0][1]], vec![before[1][0], before[0][0]]]
    );
    assert_eq!((written_to(&h, left), written_to(&h, right)), (l, r));
}

#[test]
fn a_drop_closes_the_launcher_as_an_outside_press() {
    // Review I1: a drop has no mouse-down, so the shell closes what an outside press would.
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    h.command(Command::FocusPrevGroup);
    assert_eq!(focused_group(&mut h), ids[0]);
    let left = active_session(&mut h, ids[0]);
    let right = active_session(&mut h, ids[1]);
    h.keys("cmd-shift-p");
    assert!(h.core(|c| c.launcher.is_some()));
    let (l, r0) = (written_to(&h, left), written_to(&h, right).len());
    let to = body_of(&mut h, ids[1]).center();
    h.drop_files(to.x, to.y, vec!["/tmp/a b.png".into()]);
    h.settle();
    assert!(
        h.core(|c| c.launcher.is_none()),
        "the drop closed the launcher"
    );
    assert_eq!(focused_group(&mut h), ids[1]);
    let typed = written_to(&h, right)[r0..].to_vec();
    assert!(
        typed.windows(14).any(|w| w == br"/tmp/a\ b.png "),
        "{:?}",
        String::from_utf8_lossy(&typed)
    );
    // The keys are the drop pane's now, not a closed launcher's.
    let n = written_to(&h, right).len();
    h.type_text("x");
    h.settle();
    assert_eq!(&written_to(&h, right)[n..], b"x");
    assert_eq!(written_to(&h, left), l);
}

#[test]
fn a_refused_name_leaves_a_warning_and_types_nothing() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    let right = active_session(&mut h, ids[1]);
    let r = written_to(&h, right);
    let to = body_of(&mut h, ids[1]).center();
    h.drop_files(to.x, to.y, vec!["/tmp/two\nlines.png".into()]);
    h.settle();
    assert_eq!(written_to(&h, right), r);
    assert_eq!(
        h.core(|c| (c.message.clone(), c.info_message.clone())),
        (
            Some(
                "Skipped 1 dropped file: its name has a control character or is not UTF-8."
                    .to_owned()
            ),
            None
        )
    );
}
