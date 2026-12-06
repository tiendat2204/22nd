// M5 tab groups, driven through the view: two groups render without id clashes, tabs drag
// between bars and onto body edges, the status line follows the focused group, and groups
// survive a restart with their sessions reattached.
// Included from `workspace_view::tests` so it can use the harness.

use super::*;
use crate::groups::WorktreeTabs;

fn wt_of(h: &Harness) -> &WorktreeTabs {
    let sel = h.view.core.layout.selected.as_ref().unwrap();
    &h.view.core.layout.worktrees[sel]
}

fn group_sessions(h: &Harness) -> Vec<Vec<SessionId>> {
    wt_of(h)
        .groups()
        .iter()
        .map(|g| g.tabs.iter().map(|t| t.leaves()[0].1).collect())
        .collect()
}

fn cmd_alt(h: &mut Harness, key: egui::Key) {
    let modifiers = egui::Modifiers {
        mac_cmd: true,
        command: true,
        alt: true,
        ..Default::default()
    };
    h.frame(vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }]);
    h.frame(vec![]);
}

/// Press at `from`, move to `to` in steps, release there.
fn drag(h: &mut Harness, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=6 {
        h.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 6.0))]);
    }
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
}

/// `/r/app-x` with two tabs in the left group and one shell in a right group (focused),
/// made with ⌘T and ⌘\.
fn two_groups() -> Harness {
    let mut h = Harness::with_shared(memory_ws());
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.new_tab();
    h.settle();
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    assert_eq!(wt_of(&h).group_count(), 2);
    let sizes: Vec<usize> = group_sessions(&h).iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![2, 1]);
    assert_eq!(wt_of(&h).focused, wt_of(&h).groups()[1].id);
    // Every shell's info has arrived (tests change their agent status).
    let ids: Vec<SessionId> = group_sessions(&h).concat();
    h.until(|v| ids.iter().all(|id| v.core.infos.contains_key(id)));
    h
}

fn bar_opts(id: GroupId) -> tabs::TabBarOptions {
    tabs::TabBarOptions::new(("22nd-group-bar", id.0))
}

fn body_of(h: &Harness, id: GroupId) -> Rect {
    h.view
        .group_bodies()
        .iter()
        .find(|(g, _)| *g == id)
        .map(|(_, r)| *r)
        .expect("group drawn")
}

fn no_id_clash(out: &egui::FullOutput) {
    let clash = out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) => t.galley.text().contains('\u{1f525}'),
        _ => false,
    });
    assert!(!clash, "egui reported an id clash");
}

#[test]
fn two_groups_have_their_own_bars_without_id_clash() {
    let mut h = two_groups();
    // An in-tab split in each group too: pane dividers of both groups are on screen.
    h.cmd(egui::Key::D, false);
    h.settle();
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    h.cmd(egui::Key::D, true);
    h.settle();
    let out = h.frame(vec![]);
    no_id_clash(&out);
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let (left, right) = (
        tabs::visible_tabs(&h.ctx, &bar_opts(ids[0])),
        tabs::visible_tabs(&h.ctx, &bar_opts(ids[1])),
    );
    assert_eq!((left.len(), right.len()), (2, 1));
    // The bars sit side by side in the title row, each over its own body.
    assert!(left.iter().all(|(_, r)| r.max.x <= body_of(&h, ids[0]).max.x));
    assert!(right[0].1.min.x >= body_of(&h, ids[1]).min.x);
    assert_eq!(left[0].1.min.y, right[0].1.min.y);
}

#[test]
fn focus_moves_between_groups_and_the_status_line_follows() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let tab_count = |h: &Harness| h.view.status_model(&h.view.sidebar_model()).tabs.len();
    assert_eq!(tab_count(&h), 1);
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    assert_eq!(wt_of(&h).focused, ids[0]);
    assert_eq!(tab_count(&h), 2);
    // ⌘1..9 index the focused group's tabs.
    h.cmd(egui::Key::Num1, false);
    assert_eq!(wt_of(&h).focused_group().active, 0);
    h.cmd(egui::Key::Num3, false);
    assert_eq!(wt_of(&h).focused_group().active, 0);
    // The status line's pane is the focused group's focused pane.
    let left_first = group_sessions(&h)[0][0];
    let info = h.view.core.infos.get_mut(&left_first).unwrap();
    info.status.agent = Some(AgentKind::Claude);
    assert_eq!(h.view.focus_facts(0).agent, Some("claude"));
    cmd_alt(&mut h, egui::Key::ArrowRight);
    assert_eq!(wt_of(&h).focused, ids[1]);
    assert_eq!(h.view.focus_facts(0).agent, None);
    // Clicking the left group's body focuses it.
    let body = body_of(&h, ids[0]);
    h.click(body.center());
    assert_eq!(wt_of(&h).focused, ids[0]);
}

#[test]
fn dragging_a_tab_onto_another_bar_moves_it_there() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let before = group_sessions(&h);
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    let right = tabs::visible_tabs(&h.ctx, &bar_opts(ids[1]));
    // The left group's first tab onto the left half of the right group's only tab: slot 0.
    let to = right[0].1.left_center() + egui::vec2(10.0, 0.0);
    drag(&mut h, left[0].1.center(), to);
    let after = group_sessions(&h);
    assert_eq!(after, vec![vec![before[0][1]], vec![before[0][0], before[1][0]]]);
    assert_eq!(wt_of(&h).focused, ids[1]);
    assert_eq!(wt_of(&h).focused_group().active, 0);
    assert!(h.view.core.changed_at.is_some(), "the move is saved");
    // Back again, after the last tab: the right group keeps one.
    let right = tabs::visible_tabs(&h.ctx, &bar_opts(ids[1]));
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    drag(&mut h, right[0].1.center(), left[0].1.right_center() + egui::vec2(-5.0, 0.0));
    assert_eq!(
        group_sessions(&h),
        vec![vec![before[0][1], before[0][0]], vec![before[1][0]]]
    );
    // No session was stopped by any of it.
    assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
}

#[test]
fn dragging_the_last_tab_out_collapses_its_group() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let right = tabs::visible_tabs(&h.ctx, &bar_opts(ids[1]));
    // Onto the middle of the left body: appended there.
    let to = body_of(&h, ids[0]).center();
    drag(&mut h, right[0].1.center(), to);
    assert_eq!(wt_of(&h).group_count(), 1);
    assert_eq!(group_sessions(&h)[0].len(), 3);
    assert_eq!(wt_of(&h).focused_group().active, 2);
}

#[test]
fn dragging_a_tab_onto_a_body_edge_splits_the_group() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    let body = body_of(&h, ids[0]);
    // While dragging over the edge the drop zone is painted (bottom half, drop-zone tint).
    let from = left[1].1.center();
    let to = egui::pos2(body.center().x, body.max.y - 20.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=6 {
        h.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 6.0))]);
    }
    let out = h.frame(vec![Event::PointerMoved(to)]);
    let tinted = out.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == crate::group_view::drop_tint()
                && (r.rect.min.y - body.center().y).abs() < 1.0
                && r.rect.max.y == body.max.y)
    });
    assert!(tinted, "drop zone over the bottom half");
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    assert_eq!(wt_of(&h).group_count(), 3);
    let s = group_sessions(&h);
    assert_eq!(s.iter().map(Vec::len).collect::<Vec<_>>(), vec![1, 1, 1]);
    // Nothing is dragged any more: no overlay, no repaint request from the drop.
    let out = h.frame(vec![]);
    assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.fill == crate::group_view::drop_tint())));
}

#[test]
fn escape_cancels_a_drag() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let before = group_sessions(&h);
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    let from = left[0].1.center();
    let to = body_of(&h, ids[1]).center();
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    for k in 1..=4 {
        h.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 4.0))]);
    }
    h.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    h.frame(vec![Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    h.frame(vec![]);
    assert_eq!(group_sessions(&h), before);
}

#[test]
fn closing_a_group_moves_its_tabs_and_stops_nothing() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let before = group_sessions(&h);
    // Click the right bar's close-group button (left of its eye and ⌘).
    let body = body_of(&h, ids[1]);
    let bar = Rect::from_min_max(
        egui::pos2(body.min.x, body.min.y - group_view::BAR_H),
        egui::pos2(body.max.x, body.min.y),
    );
    let out = h.frame(vec![]);
    let close = glyphs_in(&out, bar, Icon::X);
    assert_eq!(close.len(), 1, "{close:?}");
    assert!(close[0].x < glyphs_in(&out, bar, Icon::Eye)[0].x);
    h.click(close[0]);
    assert_eq!(wt_of(&h).group_count(), 1);
    assert_eq!(
        group_sessions(&h),
        vec![vec![before[0][0], before[0][1], before[1][0]]]
    );
    assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
    // One group left: its bar has no close plate and no accent.
    let out = h.frame(vec![]);
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
}

#[test]
fn closing_the_last_tab_of_a_group_collapses_it() {
    let mut h = two_groups();
    // The right group is focused; ⌘⇧W closes its only tab (a shell: no question).
    h.cmd(egui::Key::W, true);
    h.until(|v| {
        v.core.layout
            .selected
            .as_ref()
            .and_then(|s| v.core.layout.worktrees.get(s))
            .is_some_and(|w| w.group_count() == 1)
    });
    assert_eq!(group_sessions(&h)[0].len(), 2);
}

#[test]
fn a_group_with_an_agent_asks_before_its_tab_closes() {
    let mut h = two_groups();
    let right = group_sessions(&h)[1][0];
    let running = twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state: AgentState::Running,
        attention: false,
    };
    h.view.core.infos.get_mut(&right).unwrap().status = running;
    if let Some(i) = lock(&h.backend.infos).get_mut(&right) {
        i.status = running;
    }
    h.cmd(egui::Key::W, true);
    assert!(matches!(h.view.core.dialog, Some(Dialog::Close { tab: true, agents: 1, .. })));
    assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
}

#[test]
fn groups_survive_a_restart_and_their_sessions_reattach() {
    let h = Harness::seeded(
        memory_ws(),
        None,
        crate::accounts_panel::Startup::default(),
        |path, backend| {
            let mut layout = LayoutFile {
                epoch: Some(1),
                selected: Some("/r/app-x".into()),
                ..LayoutFile::default()
            };
            let (p1, p2) = (layout.alloc_pane(), layout.alloc_pane());
            let mut wt = WorktreeTabs::single(vec![Tab::new(p1, 1), Tab::new(p2, 2)], 0);
            let area = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0));
            wt.move_tab_to_new_group(
                wt.focused,
                1,
                wt.focused,
                Side::Bottom,
                area.to_core(),
                MIN_GROUP,
            )
                .unwrap();
            wt.set_ratio(&[], 0.3);
            layout.worktrees.insert("/r/app-x".into(), wt);
            layout::save(path, &layout).unwrap();
            *lock(&backend.next) = 2;
            for id in [1, 2] {
                backend.add_session(SessionInfo {
                    id,
                    tag: "/r/app-x".into(),
                    title: None,
                    size: SPAWN_SIZE,
                    exit: None,
                    status: Default::default(),
                });
            }
        },
    );
    assert_eq!(group_sessions(&h), vec![vec![1], vec![2]]);
    assert!(matches!(wt_of(&h).groups, crate::groups::GroupNode::Split { ratio, .. } if ratio == 0.3));
    let calls = h.backend.calls();
    assert!(calls.contains(&Call::Attach(1)) && calls.contains(&Call::Attach(2)));
    assert!(!calls.iter().any(|c| matches!(c, Call::Spawn(_))));
}

#[test]
fn group_dividers_resize_and_stay_clamped() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let x = (body_of(&h, ids[0]).max.x + body_of(&h, ids[1]).min.x) / 2.0;
    let y = body_of(&h, ids[0]).center().y;
    // Far past the left edge: the group stops at its minimum width (140 pt), never narrower
    // than the ratio floor either.
    drag(&mut h, egui::pos2(x, y), egui::pos2(0.0, y));
    assert!(matches!(wt_of(&h).groups,
        crate::groups::GroupNode::Split { ratio, .. } if ratio >= crate::groups::MIN_RATIO));
    h.frame(vec![]);
    let w = body_of(&h, ids[0]).width();
    assert!((139.0..150.0).contains(&w), "left group is {w} pt wide");
}

/// One frame of `h` at `size`, its texture updates kept in `tex` (so the font atlas is whole
/// when a frame is rendered).
fn tracked(
    h: &mut Harness,
    tex: &mut crate::raster::Textures,
    size: egui::Vec2,
    events: Vec<Event>,
) -> egui::FullOutput {
    h.time += 0.1;
    let input = egui::RawInput {
        time: Some(h.time),
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let view = &mut h.view;
    let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
    tex.apply(&out.textures_delta);
    out.textures_delta.clear();
    out
}

/// Render `out` (software: no window, no GPU) and save it as a PNG.
fn save_shot(h: &Harness, tex: &crate::raster::Textures, out: egui::FullOutput, path: &Path) {
    let ppp = out.pixels_per_point;
    let size = h.ctx.content_rect().size();
    let prims = h.ctx.tessellate(out.shapes, ppp);
    let px = ((size.x * ppp) as usize, (size.y * ppp) as usize);
    let img = crate::raster::render(&prims, tex, ppp, px, t().bg);
    crate::raster::save_png(path, &img, px).unwrap();
}

/// Screens for the report: two groups (an agent and an in-tab split on the left, a shell
/// focused on the right), and a tab being dragged onto the right group's bottom edge.
/// Run with `TWENTY2ND_SCREENS=<dir> cargo test -p twenty2nd group_screens -- --ignored`.
#[test]
#[ignore = "writes PNGs; run by hand"]
fn group_screens() {
    let Some(dir) = std::env::var_os("TWENTY2ND_SCREENS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = two_groups();
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    h.cmd(egui::Key::D, true);
    h.settle();
    let first = group_sessions(&h)[0][0];
    let running = twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state: AgentState::Running,
        attention: false,
    };
    if let Some(i) = lock(&h.backend.infos).get_mut(&first) {
        i.status = running;
    }
    h.view.core.infos.get_mut(&first).unwrap().status = running;
    cmd_alt(&mut h, egui::Key::ArrowRight);
    // From here on every frame is tracked at 2x, so the atlas is complete.
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    h.ctx.set_pixels_per_point(2.0);
    let size = egui::vec2(1440.0, 900.0);
    let mut tex = crate::raster::Textures::default();
    let mut out = None;
    for _ in 0..4 {
        out = Some(tracked(&mut h, &mut tex, size, Vec::new()));
    }
    save_shot(&h, &tex, out.unwrap(), &dir.join("groups-two.png"));
    // Mid-drag: the left group's second tab over the right body's bottom edge.
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    let body = body_of(&h, ids[1]);
    let from = left[1].1.center();
    let to = egui::pos2(body.center().x + 40.0, body.max.y - 60.0);
    tracked(&mut h, &mut tex, size, vec![Event::PointerMoved(from)]);
    let press = Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    tracked(&mut h, &mut tex, size, vec![press]);
    let mut out = None;
    for k in 1..=6 {
        let p = from.lerp(to, k as f32 / 6.0);
        out = Some(tracked(&mut h, &mut tex, size, vec![Event::PointerMoved(p)]));
    }
    save_shot(&h, &tex, out.unwrap(), &dir.join("groups-drag-to-edge.png"));
}

#[test]
fn dropping_a_tab_on_its_own_body_does_nothing() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    let before = h.view.core.layout.clone();
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    let to = body_of(&h, ids[0]).center();
    // No drop zone over its own group's middle either.
    let from = left[0].1.center();
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    let mut out = None;
    for k in 1..=6 {
        out = Some(h.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 6.0))]));
    }
    assert!(!out.unwrap().shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.fill == crate::group_view::drop_tint())));
    h.frame(vec![Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    h.frame(vec![]);
    assert_eq!(h.view.core.layout.worktrees, before.worktrees);
}

#[test]
fn dropping_a_tab_on_its_own_slot_writes_nothing() {
    let mut h = two_groups();
    let ids: Vec<GroupId> = wt_of(&h).groups().iter().map(|g| g.id).collect();
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    h.view.save_now();
    let before = h.view.core.layout.clone();
    let left = tabs::visible_tabs(&h.ctx, &bar_opts(ids[0]));
    // Tab 0 a little right of its centre: slot 1, right after itself.
    let from = left[0].1.center();
    drag(&mut h, from, left[1].1.min + egui::vec2(10.0, 10.0));
    assert_eq!(h.view.core.layout.worktrees, before.worktrees);
    assert!(h.view.core.changed_at.is_none(), "no layout write for a no-op drop");
}

#[test]
fn split_group_on_a_worktree_without_tabs_opens_one_group() {
    let mut h = Harness::with_shared(memory_ws());
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    let sel = h.view.core.layout.selected.clone().unwrap();
    // Its shell is gone too, so no poll adopts it back before the split.
    for id in group_sessions(&h).concat() {
        lock(&h.backend.infos).remove(&id);
        h.view.core.infos.remove(&id);
    }
    h.view.core.layout.worktrees.remove(&sel);
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    let wt = &h.view.core.layout.worktrees[&sel];
    assert_eq!(wt.group_count(), 1);
    assert_eq!(wt.tabs().count(), 1);
}

#[test]
fn notification_focus_is_the_focused_groups_pane() {
    let mut h = two_groups();
    let s = group_sessions(&h);
    assert_eq!(h.view.focused_session_now(), Some(s[1][0]));
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    let left = wt_of(&h).active_tab().unwrap().focused_session();
    assert!(s[0].contains(&left.unwrap()));
    assert_eq!(h.view.focused_session_now(), left);
}

#[test]
fn an_unwatched_run_marks_its_worktree_done_and_is_counted() {
    let mut h = two_groups();
    // The left group's active session is not focused (the right group is).
    let left = &wt_of(&h).groups()[0];
    let unfocused = left.tabs[left.active].focused_session().unwrap();
    let set = |h: &mut Harness, state: AgentState| {
        let status = twenty2nd_proto::AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention: false,
        };
        if let Some(i) = lock(&h.backend.infos).get_mut(&unfocused) {
            i.status = status;
        }
        h.view.core.infos.get_mut(&unfocused).unwrap().status = status;
        h.frame(vec![]);
    };
    let mark = |h: &Harness| {
        let model = h.view.sidebar_model();
        let wt = model.repos[0]
            .worktrees
            .iter()
            .find(|w| w.path == Path::new("/r/app-x"))
            .unwrap()
            .clone();
        (wt.mark, model.counts)
    };
    set(&mut h, AgentState::Running);
    let (m, c) = mark(&h);
    assert_eq!(m, Some(twenty2nd_ui::status_mark::MarkKind::Running));
    assert_eq!((c.running, c.done), (1, 0));
    set(&mut h, AgentState::Waiting);
    let (m, c) = mark(&h);
    assert_eq!(m, Some(twenty2nd_ui::status_mark::MarkKind::Done));
    assert_eq!((c.running, c.waiting, c.done), (0, 0, 1));
    // Focusing that pane acknowledges it: Idle, no longer counted.
    cmd_alt(&mut h, egui::Key::ArrowLeft);
    h.frame(vec![]);
    let (m, c) = mark(&h);
    assert_eq!(m, Some(twenty2nd_ui::status_mark::MarkKind::Idle));
    assert_eq!(c.done, 0);
}

/// One frame with the OS window focused or not.
fn frame_window(h: &mut Harness, focused: bool) -> egui::FullOutput {
    h.time += 0.1;
    let mut input = egui::RawInput {
        time: Some(h.time),
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .focused = Some(focused);
    let view = &mut h.view;
    let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
    out.textures_delta.clear();
    out
}

/// Set the agent status of `id` in the backend and the view.
fn set_agent(h: &mut Harness, id: SessionId, state: AgentState) {
    h.no_refresh_in_flight();
    let status = twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state,
        attention: false,
    };
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.status = status;
    }
    h.view.core.infos.get_mut(&id).unwrap().status = status;
}

fn selected_mark(h: &Harness) -> Option<twenty2nd_ui::status_mark::MarkKind> {
    let model = h.view.sidebar_model();
    model.repos[0]
        .worktrees
        .iter()
        .find(|w| w.path == Path::new("/r/app-x"))
        .and_then(|w| w.mark)
}

/// The selected worktree's focused pane, with a run in it.
fn running_selected_pane() -> (Harness, SessionId) {
    let mut h = two_groups();
    let id = h.view.focused_pane_session().unwrap();
    set_agent(&mut h, id, AgentState::Running);
    h.frame(vec![]);
    assert_eq!(
        selected_mark(&h),
        Some(twenty2nd_ui::status_mark::MarkKind::Running)
    );
    (h, id)
}

#[test]
fn a_run_ending_in_the_background_is_done() {
    use twenty2nd_ui::status_mark::MarkKind;
    let (mut h, id) = running_selected_pane();
    // 22nd is in the background: the focused pane is not being watched.
    frame_window(&mut h, false);
    set_agent(&mut h, id, AgentState::Waiting);
    frame_window(&mut h, false);
    assert_eq!(selected_mark(&h), Some(MarkKind::Done));
    assert_eq!(h.view.sidebar_model().counts.done, 1);
    // Back to the window: seen, Idle.
    frame_window(&mut h, true);
    assert_eq!(selected_mark(&h), Some(MarkKind::Idle));
}

#[test]
fn a_run_ending_behind_changes_is_done() {
    use twenty2nd_ui::status_mark::MarkKind;
    let (mut h, id) = running_selected_pane();
    h.view.open_changes();
    h.frame(vec![]);
    set_agent(&mut h, id, AgentState::Waiting);
    h.frame(vec![]);
    assert!(h.view.changes.is_some());
    assert_eq!(selected_mark(&h), Some(MarkKind::Done));
}

/// Settings is its own window: with the main window focused, a run ending while Settings is
/// open is seen at once (nothing covers the terminals any more).
#[test]
fn a_run_ending_while_settings_is_open_is_seen() {
    use twenty2nd_ui::status_mark::MarkKind;
    let (mut h, id) = running_selected_pane();
    h.view.settings_window.open(Some(Page::Accounts));
    h.frame(vec![]);
    set_agent(&mut h, id, AgentState::Waiting);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.view.settings_window.is_open());
    assert_eq!(selected_mark(&h), Some(MarkKind::Idle));
}

/// Painted texts equal to `text`.
fn painted(out: &egui::FullOutput, text: &str) -> usize {
    fn count(shape: &egui::Shape, text: &str) -> usize {
        match shape {
            egui::Shape::Vec(v) => v.iter().map(|s| count(s, text)).sum(),
            egui::Shape::Text(t) => usize::from(t.galley.text() == text),
            _ => 0,
        }
    }
    out.shapes.iter().map(|c| count(&c.shape, text)).sum()
}

/// Set `id`'s agent status with `attention` in the backend and the view.
fn set_agent_attention(h: &mut Harness, id: SessionId, state: AgentState, attention: bool) {
    set_agent(h, id, state);
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.status.attention = attention;
    }
    h.view.core.infos.get_mut(&id).unwrap().status.attention = attention;
}

#[test]
fn quiet_agents_after_unwatched_runs_are_done_everywhere() {
    let mut h = two_groups();
    let ids: Vec<SessionId> = group_sessions(&h).concat();
    assert_eq!(ids.len(), 3);
    // 22nd is in the background: no pane is watched while the agents run and go quiet.
    for &id in &ids {
        set_agent(&mut h, id, AgentState::Running);
    }
    frame_window(&mut h, false);
    for &id in &ids {
        set_agent(&mut h, id, AgentState::Waiting);
    }
    let out = frame_window(&mut h, false);
    let model = h.view.sidebar_model();
    let m = h.view.status_model(&model);
    assert_eq!((m.running, m.waiting, m.done), (0, 0, 3));
    for &id in &ids {
        assert_eq!(h.view.pane_badge(id), Some(BadgeAgent::Done), "{id}");
    }
    assert_eq!(
        h.view.focus_facts(0).state,
        Some(BadgeAgent::Done),
        "status-line agent fact"
    );
    // Painted: `done` in the two visible pane headers, DONE as the status-line fact; no
    // WAIT anywhere.
    assert_eq!(painted(&out, "done"), 2);
    assert_eq!(painted(&out, "DONE"), 1);
    assert_eq!(painted(&out, "WAIT"), 0);
    assert_eq!(painted(&out, "needs you"), 0);
}

#[test]
fn an_attention_agent_is_wait_everywhere() {
    let mut h = two_groups();
    let id = h.view.focused_pane_session().unwrap();
    set_agent_attention(&mut h, id, AgentState::Running, true);
    let out = frame_window(&mut h, true);
    let model = h.view.sidebar_model();
    let m = h.view.status_model(&model);
    assert_eq!((m.running, m.waiting, m.done), (0, 1, 0));
    assert_eq!(h.view.pane_badge(id), Some(BadgeAgent::Wait));
    assert_eq!(h.view.focus_facts(0).state, Some(BadgeAgent::Wait));
    // The other panes run no agent: no badge, no status-line fact for them.
    for other in group_sessions(&h).concat().into_iter().filter(|s| *s != id) {
        assert_eq!(h.view.pane_badge(other), None);
    }
    assert_eq!(painted(&out, "needs you"), 1, "pane header");
    assert_eq!(painted(&out, "WAIT"), 1, "status-line fact");
}

#[test]
fn gear_badge_lights_when_an_account_needs_attention() {
    let mut h = two_groups();
    assert!(!h.view.sidebar_model().gear_badge);
    h.view.core.accounts.login_failed("no terminal".into());
    assert!(h.view.sidebar_model().gear_badge);
}

#[test]
fn zoom_command_shows_only_the_focused_pane() {
    let mut h = Harness::new();
    h.command(Command::SplitRight);
    h.settle();
    let focused = h.tab().focused;
    h.command(Command::ZoomPane);
    assert_eq!(h.tab().zoomed, Some(focused));
    let body = h.view.focused_body();
    assert_eq!(
        h.tab().layout(body.to_core()),
        vec![(focused, body.to_core())]
    );
    h.command(Command::ZoomPane);
    assert_eq!(h.tab().zoomed, None);
    // Focusing the other pane by command restores the split.
    h.command(Command::ZoomPane);
    h.command(Command::FocusNextPane);
    assert_eq!(h.tab().zoomed, None);
}

#[test]
fn exited_zoomed_session_clears_zoom() {
    let mut h = Harness::new();
    h.command(Command::SplitRight);
    h.settle();
    h.command(Command::ZoomPane);
    let session = h.tab().focused_session().unwrap();
    assert!(h.tab().zoomed.is_some());
    if let Some(i) = lock(&h.backend.infos).get_mut(&session) {
        i.exit = Some(twenty2nd_term::Exit { code: Some(0) });
    }
    h.until(|v| {
        let sel = v.core.layout.selected.as_ref().unwrap();
        v.core.layout.worktrees[sel].active_tab().unwrap().zoomed.is_none()
    });
    // A zoomed session that disappears (its pane goes) clears it too.
    h.command(Command::FocusPrevPane);
    h.command(Command::ZoomPane);
    let other = h.tab().focused_session().unwrap();
    assert!(h.tab().zoomed.is_some());
    lock(&h.backend.infos).remove(&other);
    h.until(|v| {
        let sel = v.core.layout.selected.as_ref().unwrap();
        v.core.layout.worktrees[sel]
            .active_tab()
            .is_some_and(|t| t.leaves().len() == 1)
    });
    // The tab is still there, down to its one pane, and unzoomed.
    assert_eq!(h.tab().leaves().len(), 1);
    assert_eq!(h.tab().zoomed, None);
}

#[test]
fn sidebar_hidden_round_trips_in_layout_json() {
    let mut h = Harness::new();
    assert!(!h.view.sidebar_hidden());
    let shown = h.view.panes_area();
    h.command(Command::ToggleSidebar);
    assert!(h.view.sidebar_hidden());
    // The sidebar goes and the main column takes its width.
    assert_eq!(h.view.panes_area().min.x, 0.0);
    assert_eq!(h.view.panes_area().max.x, shown.max.x);
    assert!(h.view.panes_area().width() > shown.width());
    h.view.save_now();
    let path = h._dir.path().join("layout.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"sidebar_hidden\": true"), "{text}");
    assert!(layout::load(&path).sidebar_hidden);
    h.command(Command::ToggleSidebar);
    assert!(!h.view.sidebar_hidden());
    assert_eq!(h.view.panes_area(), shown);
    // Files written before the field load with the sidebar shown.
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    old.as_object_mut().unwrap().remove("sidebar_hidden");
    std::fs::write(&path, old.to_string()).unwrap();
    assert!(!layout::load(&path).sidebar_hidden);
}

// Sidebar toggle (Task 6).

fn toggle_center(h: &Harness) -> egui::Pos2 {
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, h.size),
        h.view.platform,
        h.view.sidebar_hidden(),
    );
    chrome::toggle_rect(chrome::toggle_slot(&frame, h.view.platform)).center()
}

#[test]
fn toggle_button_hides_and_shows_sidebar() {
    for platform in [Platform::Mac, Platform::Windows] {
        let mut h = Harness::with_shared(memory_ws());
        h.view.platform = platform;
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.frame(vec![]);
        assert!(!h.view.sidebar_hidden());
        let pos = toggle_center(&h);
        h.click(pos);
        assert!(h.view.sidebar_hidden(), "{platform:?}: click hides");
        let out = h.frame(vec![]);
        crate::sidebar::assert_frame_shapes(&out.shapes, platform, h.view.sidebar_hidden(), None);
        // The toggle stays put to show the sidebar again.
        let pos = toggle_center(&h);
        h.click(pos);
        assert!(!h.view.sidebar_hidden(), "{platform:?}: click shows");
    }
}

#[test]
fn hidden_sidebar_keeps_traffic_lights_room() {
    let size = egui::vec2(1280.0, 800.0);
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, size),
        Platform::Mac,
        true,
    );
    assert_eq!(frame.sidebar.width(), 0.0);
    assert_eq!(frame.title_cell.width(), chrome::HIDDEN_TITLE_WIDTH);
    let toggle = chrome::toggle_rect(chrome::toggle_slot(&frame, Platform::Mac));
    assert!(toggle.min.x >= chrome::TRAFFIC_LIGHTS_WIDTH, "{toggle:?}");
    assert!(frame.title_cell.contains_rect(toggle), "{toggle:?}");
    assert!(frame.tabbar.min.x >= toggle.max.x, "{toggle:?}");
    // Drawn: the first tab still starts clear of the traffic lights.
    let mut h = Harness::with_shared(memory_ws());
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.cmd(egui::Key::B, false);
    let out = h.frame(vec![]);
    assert!(h.view.sidebar_hidden());
    for s in &out.shapes {
        if let egui::Shape::Text(t) = &s.shape {
            let r = t.visual_bounding_rect();
            if r.max.y <= twenty2nd_ui::tokens::LAYOUT_TITLE_HEIGHT
                && r.max.x <= frame.title_cell.max.x
            {
                assert!(
                    r.min.x >= chrome::TRAFFIC_LIGHTS_WIDTH,
                    "{:?} under the traffic lights",
                    t.galley.text()
                );
            }
        }
    }
}

#[test]
fn drag_region_excludes_toggle() {
    for platform in [Platform::Mac, Platform::Windows] {
        let mut h = Harness::with_shared(memory_ws());
        h.view.platform = platform;
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.frame(vec![]);
        let pos = toggle_center(&h);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(vec![Event::PointerMoved(pos)]);
        let mut starts = 0;
        for events in [
            vec![button(true)],
            vec![Event::PointerMoved(pos + egui::vec2(1.0, 0.0))],
            vec![Event::PointerMoved(pos + egui::vec2(3.0, 1.0))],
            vec![button(false)],
        ] {
            let out = h.frame(events);
            starts += out
                .viewport_output
                .values()
                .flat_map(|v| v.commands.iter())
                .filter(|c| matches!(c, egui::ViewportCommand::StartDrag))
                .count();
        }
        assert_eq!(starts, 0, "{platform:?}: pressing the toggle drags the window");
    }
}

// Rex pane header (UI refresh phase 2): program icon, title, status, split / maximize /
// close buttons that act on their own pane.

/// Set `id`'s program title and agent status in the backend and the view.
fn set_program(
    h: &mut Harness,
    id: SessionId,
    title: &str,
    agent: Option<AgentKind>,
    state: AgentState,
    attention: bool,
) {
    let status = twenty2nd_proto::AgentStatus {
        agent,
        state,
        attention,
    };
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.status = status;
        i.title = Some(title.to_owned());
    }
    let i = h.view.core.infos.get_mut(&id).unwrap();
    i.status = status;
    i.title = Some(title.to_owned());
}

/// One split-right tab on `/r/app` with both shells' infos in: `(left, right)` panes and
/// their sessions; the right one is focused.
fn split_pair() -> (Harness, [(PaneId, SessionId); 2]) {
    let mut h = Harness::new();
    h.command(Command::SplitRight);
    h.settle();
    let leaves = h.tab().leaves();
    assert_eq!(leaves.len(), 2);
    let ids: Vec<SessionId> = leaves.iter().map(|(_, s)| *s).collect();
    h.until(|v| ids.iter().all(|id| v.core.infos.contains_key(id)));
    h.frame(vec![]);
    assert_eq!(h.tab().focused, leaves[1].0);
    (h, [leaves[0], leaves[1]])
}

/// Each pane of the focused group's active tab with its rect, as laid out last frame.
fn pane_rects(h: &Harness) -> Vec<(PaneId, Rect)> {
    h.tab()
        .layout(h.view.focused_body().to_core())
        .into_iter()
        .map(|(p, r)| (p, r.to_egui()))
        .collect()
}

fn header_of(rect: Rect) -> Rect {
    Rect::from_min_size(rect.min, egui::vec2(rect.width(), PANE_HEAD_H))
}

/// Painted texts equal to `text`: bounds, colour and font of each.
fn texts(out: &egui::FullOutput, text: &str) -> Vec<(Rect, Color32, egui::FontId)> {
    fn walk(shape: &egui::Shape, text: &str, v: &mut Vec<(Rect, Color32, egui::FontId)>) {
        match shape {
            egui::Shape::Vec(s) => s.iter().for_each(|s| walk(s, text, v)),
            egui::Shape::Text(t) if t.galley.text() == text => {
                let f = &t.galley.job.sections[0].format;
                v.push((t.visual_bounding_rect(), f.color, f.font_id.clone()));
            }
            _ => {}
        }
    }
    let mut v = Vec::new();
    out.shapes.iter().for_each(|c| walk(&c.shape, text, &mut v));
    v
}

/// The painted texts inside `area`, in paint order.
fn texts_in(out: &egui::FullOutput, area: Rect) -> Vec<(String, Rect, Color32)> {
    fn walk(shape: &egui::Shape, area: Rect, v: &mut Vec<(String, Rect, Color32)>) {
        match shape {
            egui::Shape::Vec(s) => s.iter().for_each(|s| walk(s, area, v)),
            egui::Shape::Text(t) if area.contains(t.visual_bounding_rect().center()) => {
                let f = &t.galley.job.sections[0].format;
                v.push((t.galley.text().to_owned(), t.visual_bounding_rect(), f.color));
            }
            _ => {}
        }
    }
    let mut v = Vec::new();
    out.shapes.iter().for_each(|c| walk(&c.shape, area, &mut v));
    v
}

/// Centre of `icon`'s glyph in the header of the pane at `rect`.
fn button_in(out: &egui::FullOutput, rect: Rect, icon: Icon) -> Option<egui::Pos2> {
    texts(out, &icon.to_string())
        .into_iter()
        .map(|(r, _, _)| r.center())
        .find(|c| header_of(rect).contains(*c))
}

const HEADER_BUTTONS: [Icon; 4] = [Icon::Columns2, Icon::Rows2, Icon::Maximize2, Icon::X];

#[test]
fn header_shows_icon_title_status_and_buttons() {
    let (mut h, [(_, left), (_, right)]) = split_pair();
    set_program(
        &mut h,
        right,
        "✳ Fix quota bars",
        Some(AgentKind::Claude),
        AgentState::Running,
        false,
    );
    h.frame(vec![]);
    // The run started four minutes ago.
    h.view.core.run_since.insert(right, h.time - 240.0);
    let out = h.frame(vec![]);
    let rects = pane_rects(&h);
    let (l_rect, r_rect) = (rects[0].1, rects[1].1);

    // Title: the display title (status glyph stripped), UI font 14 px semibold, `fg` when
    // focused; a plain shell's is its name in `dim` (unfocused).
    // The tab capsule shows the same title; only the header's copy is checked here.
    let title: Vec<_> = texts(&out, "Fix quota bars")
        .into_iter()
        .filter(|(r, _, _)| header_of(r_rect).contains_rect(*r))
        .collect();
    assert_eq!(title.len(), 1, "{title:?}");
    assert_eq!(title[0].1, t().fg);
    assert_eq!(title[0].2, twenty2nd_ui::fonts::strong(14.0));
    let shell = h.view.name_of(left);
    let shell_title = texts(&out, &shell);
    let in_left: Vec<_> = shell_title
        .iter()
        .filter(|(r, _, _)| header_of(l_rect).contains_rect(*r))
        .collect();
    assert_eq!(in_left.len(), 1, "{shell_title:?}");
    assert_eq!(in_left[0].1, t().dim);

    // Program icon: the shell's terminal glyph in `faint`, the agent's logo as an image.
    let term = texts(&out, &Icon::Terminal.to_string());
    assert!(
        term.iter()
            .any(|(r, c, _)| header_of(l_rect).contains_rect(*r) && *c == t().faint),
        "{term:?}"
    );
    let logo = out.shapes.iter().any(|c| match &c.shape {
        egui::Shape::Mesh(m) => {
            m.texture_id != egui::TextureId::default()
                && header_of(r_rect).contains(m.calc_bounds().center())
                && r_rect.min.x + 10.0 < m.calc_bounds().min.x
                && m.calc_bounds().max.x < title[0].0.min.x
        }
        _ => false,
    });
    assert!(logo, "no logo left of the title");

    // Status: mono 11 px in the running colour, with the run's age.
    let status = texts(&out, "running · 4m");
    assert_eq!(status.len(), 1, "{status:?}");
    assert!(header_of(r_rect).contains_rect(status[0].0));
    assert_eq!(status[0].1, t().running);
    assert_eq!(status[0].2, egui::FontId::monospace(11.0));
    assert!(title[0].0.max.x < status[0].0.min.x);
    // The plain shell has no status text.
    assert!(texts_in(&out, header_of(l_rect))
        .iter()
        .all(|(s, _, _)| !s.starts_with("running") && !s.starts_with('[')));

    // Four buttons on each pane, in order, right of the status; nothing of the old header.
    for rect in [l_rect, r_rect] {
        let xs: Vec<f32> = HEADER_BUTTONS
            .iter()
            .map(|i| button_in(&out, rect, *i).expect("button painted").x)
            .collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
        assert!(rect.max.x - xs[3] < 30.0, "close sits at the right edge");
    }
    assert!(status[0].0.max.x < button_in(&out, r_rect, Icon::Columns2).unwrap().x);
    for old in ["➜", "[", "RUN", "Δ"] {
        assert!(
            texts_in(&out, header_of(r_rect))
                .iter()
                .all(|(s, _, _)| !s.starts_with(old)),
            "{old}"
        );
    }
    // Hovering a button shows its 26 px plate; the frame keeps the approved shapes.
    let pos = button_in(&out, l_rect, Icon::Rows2).unwrap();
    h.frame(vec![Event::PointerMoved(pos)]);
    let out = h.frame(vec![]);
    let plate = out.shapes.iter().any(|c| match &c.shape {
        egui::Shape::Rect(r) => {
            r.fill == t().surface
                && (r.rect.width() - 26.0).abs() < 0.01
                && (r.rect.height() - 26.0).abs() < 0.01
                && r.corner_radius == egui::CornerRadius::same(6)
                && r.rect.contains(pos)
        }
        _ => false,
    });
    assert!(plate, "no hover plate");
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
}

#[test]
fn header_status_texts_follow_pane_status() {
    let (mut h, [_, (_, right)]) = split_pair();
    // needs you: yellow, with the waiting mark; the frame keeps the approved shapes.
    set_program(
        &mut h,
        right,
        "codex",
        Some(AgentKind::Codex),
        AgentState::Running,
        true,
    );
    let out = h.frame(vec![]);
    let needs = texts(&out, "needs you");
    assert_eq!(needs.len(), 1);
    assert_eq!(needs[0].1, t().waiting);
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
    // The texts: running (with the run's age when known), needs you, done; nothing quiet.
    use crate::pane_status::PaneStatus as P;
    let text = |s, age| pane_header_right(s, age);
    assert_eq!(text(P::Running, None), Some(("running".into(), t().running)));
    assert_eq!(
        text(P::Running, Some(42.0)),
        Some(("running · 42s".into(), t().running))
    );
    assert_eq!(
        text(P::Running, Some(4.0 * 60.0 + 59.0)),
        Some(("running · 4m".into(), t().running))
    );
    assert_eq!(
        text(P::Running, Some(3725.0)),
        Some(("running · 1h 2m".into(), t().running))
    );
    assert_eq!(text(P::Waiting, Some(9.0)), Some(("needs you".into(), t().waiting)));
    assert_eq!(text(P::Done, None), Some(("done".into(), t().running)));
    assert_eq!(text(P::Idle, None), None);
    assert_eq!(text(P::None, None), None);
    // Readable on focused and unfocused panes, both themes.
    for th in [twenty2nd_ui::theme::dark(), twenty2nd_ui::theme::light()] {
        for bg in [th.pane, th.pane_inactive] {
            for c in [th.fg, th.dim, th.faint, th.running, th.waiting] {
                assert!(twenty2nd_ui::theme::contrast(c, bg) >= 4.5, "{} {c:?}", th.name);
            }
        }
    }
}

#[test]
fn header_buttons_run_commands_on_this_pane() {
    let (mut h, [(left, _), (right, _)]) = split_pair();
    let out = h.frame(vec![]);
    let l_rect = pane_rects(&h)[0].1;
    // Split right on the unfocused left pane: the left pane is split, not the focused one.
    h.click(button_in(&out, l_rect, Icon::Columns2).unwrap());
    h.settle();
    let tab = h.tab();
    assert_eq!(tab.leaves().len(), 3);
    let rects = pane_rects(&h);
    let new = rects
        .iter()
        .find(|(p, _)| *p != left && *p != right)
        .expect("a new pane")
        .1;
    let left_now = rects.iter().find(|(p, _)| *p == left).unwrap().1;
    let right_now = rects.iter().find(|(p, _)| *p == right).unwrap().1;
    assert!(new.max.x <= right_now.min.x, "the new pane sits in the left half");
    assert!(left_now.max.x <= new.min.x);
    assert_eq!(right_now, pane_rects(&h).iter().find(|(p, _)| *p == right).unwrap().1);
    assert_ne!(tab.focused, right);

    // Split down on the right pane splits it vertically.
    let out = h.frame(vec![]);
    h.click(button_in(&out, right_now, Icon::Rows2).unwrap());
    h.settle();
    assert_eq!(h.tab().leaves().len(), 4);
    let rects = pane_rects(&h);
    let r = rects.iter().find(|(p, _)| *p == right).unwrap().1;
    assert!(r.height() < right_now.height() - 100.0, "{r:?} vs {right_now:?}");
}

#[test]
fn maximize_button_toggles_zoom() {
    let (mut h, [(left, _), _]) = split_pair();
    let out = h.frame(vec![]);
    let l_rect = pane_rects(&h)[0].1;
    h.click(button_in(&out, l_rect, Icon::Maximize2).unwrap());
    assert_eq!(h.tab().zoomed, Some(left));
    assert_eq!(h.tab().focused, left);
    let out = h.frame(vec![]);
    let body = h.view.focused_body();
    assert_eq!(pane_rects(&h), vec![(left, body)]);
    assert!(button_in(&out, body, Icon::Maximize2).is_none());
    let restore = button_in(&out, body, Icon::Minimize2).expect("restore button");
    h.click(restore);
    assert_eq!(h.tab().zoomed, None);
    assert_eq!(pane_rects(&h).len(), 2);
}

#[test]
fn long_title_is_cut_before_buttons() {
    let long = "Refactor the quota bars ".repeat(9);
    assert!(long.chars().count() >= 200);
    let cjk = format!("🚀 修复配额栏 {}", "長い題名🙂".repeat(40));
    for title in [long.trim_end().to_owned(), cjk] {
        let (mut h, [_, (_, right)]) = split_pair();
        set_program(
            &mut h,
            right,
            &title,
            Some(AgentKind::Claude),
            AgentState::Running,
            true,
        );
        let out = h.frame(vec![]);
        let r_rect = pane_rects(&h)[1].1;
        let head = header_of(r_rect);
        let all = texts_in(&out, head);
        let shown = all
            .iter()
            .find(|(s, _, _)| s.ends_with('…'))
            .unwrap_or_else(|| panic!("no cut title in {all:?}"));
        let first: String = title.chars().take(4).collect();
        assert!(shown.0.starts_with(&first), "{:?}", shown.0);
        let status = texts(&out, "needs you");
        assert_eq!(status.len(), 1);
        // Title < status text < mark < buttons, none overlapping.
        assert!(shown.1.max.x < status[0].0.min.x, "{:?} {:?}", shown.1, status[0].0);
        let first_button = button_in(&out, r_rect, Icon::Columns2).expect("all buttons stay");
        assert!(status[0].0.max.x + 11.0 < first_button.x - 7.5);
        for icon in HEADER_BUTTONS {
            assert!(button_in(&out, r_rect, icon).is_some(), "{icon:?}");
        }
        // The waiting mark sits between the status text and the buttons.
        let mark = out.shapes.iter().any(|c| match &c.shape {
            egui::Shape::Circle(k) => {
                k.fill == t().waiting
                    && head.contains(k.center)
                    && k.center.x > status[0].0.max.x
                    && k.center.x + k.radius < first_button.x - 7.5
            }
            _ => false,
        });
        assert!(mark, "waiting mark between status and buttons");
    }
}

#[test]
fn narrow_pane_drops_buttons_in_order() {
    use HeaderButton as B;
    let all = vec![B::SplitRight, B::SplitDown, B::Zoom, B::Close];
    // A 60 px title, no status text, a mark.
    let fit = |w: f32| header_fit(w, 60.0, 0.0, true, true);
    assert_eq!(fit(600.0).buttons, all);
    let mut seen = Vec::new();
    let mut w = 600.0;
    while w >= 60.0 {
        let b = fit(w).buttons;
        if seen.last() != Some(&b) {
            seen.push(b);
        }
        w -= 1.0;
    }
    assert_eq!(
        seen,
        vec![
            all.clone(),
            vec![B::SplitDown, B::Zoom, B::Close],
            vec![B::Zoom, B::Close],
            vec![B::Close],
            vec![],
        ]
    );
    // Close stays down to 120 px, then goes.
    assert_eq!(fit(120.0).buttons, vec![B::Close]);
    assert_eq!(fit(119.0).buttons, vec![]);
    // A long title never pushes the buttons out of a wide pane (it is cut instead).
    assert_eq!(header_fit(600.0, 5000.0, 80.0, true, true).buttons, all);
    // With status text, the buttons go first, then the status text, before the title is cut.
    let f = header_fit(260.0, 200.0, 80.0, true, true);
    assert!(f.buttons.len() < 4);
    let narrow = header_fit(130.0, 200.0, 80.0, true, true);
    assert_eq!(narrow.buttons, vec![B::Close]);
    assert!(!narrow.status);

    // The view draws what the fit says: a narrow left pane keeps only the trailing buttons.
    let (mut h, [(left, left_s), _]) = split_pair();
    set_program(
        &mut h,
        left_s,
        "Refactor the quota bars",
        Some(AgentKind::Claude),
        AgentState::Waiting,
        false,
    );
    h.size = egui::vec2(300.0 + 2.0 * 240.0, 800.0);
    h.frame(vec![]);
    let out = h.frame(vec![]);
    let l_rect = pane_rects(&h).into_iter().find(|(p, _)| *p == left).unwrap().1;
    let shown: Vec<Icon> = HEADER_BUTTONS
        .into_iter()
        .filter(|i| button_in(&out, l_rect, *i).is_some())
        .collect();
    assert!(shown.len() < 4, "{} px pane kept {shown:?}", l_rect.width());
    assert_eq!(shown, HEADER_BUTTONS[4 - shown.len()..].to_vec());
}

#[test]
fn close_button_confirms_running_agent() {
    let (mut h, [(left, left_s), (right, _)]) = split_pair();
    set_program(
        &mut h,
        left_s,
        "claude",
        Some(AgentKind::Claude),
        AgentState::Running,
        false,
    );
    let out = h.frame(vec![]);
    let l_rect = pane_rects(&h)[0].1;
    h.click(button_in(&out, l_rect, Icon::X).unwrap());
    assert!(
        matches!(&h.view.core.dialog, Some(Dialog::Close { panes, tab: false, agents: 1, .. }) if panes == &vec![left]),
        "the left pane's close asks first"
    );
    assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
    // Cancel; the right pane (a plain shell) closes at once from its own button.
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.view.core.dialog.is_none());
    let out = h.frame(vec![]);
    let r_rect = pane_rects(&h).into_iter().find(|(p, _)| *p == right).unwrap().1;
    h.click(button_in(&out, r_rect, Icon::X).unwrap());
    assert!(h.view.core.dialog.is_none());
    h.until(|v| {
        let sel = v.core.layout.selected.as_ref().unwrap();
        v.core.layout.worktrees[sel].active_tab().unwrap().leaves().len() == 1
    });
    assert_eq!(h.tab().leaves()[0].0, left);
}

// Phase-2 final fix wave.

#[test]
fn run_age_comes_from_the_process_start() {
    let (mut h, [_, (_, right)]) = split_pair();
    set_program(
        &mut h,
        right,
        "Fix quota bars",
        Some(AgentKind::Claude),
        AgentState::Running,
        false,
    );
    // The agent process started two hours ago (before this view existed).
    let detail = twenty2nd_proto::SessionDetail {
        fg_pid: 42,
        fg_name: "claude".into(),
        fg_started_unix: crate::status_line::now_unix() - 2 * 3600 - 5,
    };
    lock(&h.backend.details).insert(right, detail.clone());
    h.view.core.details.insert(right, detail);
    let out = h.frame(vec![]);
    let status = texts(&out, "running · 2h 0m");
    assert_eq!(status.len(), 1, "{:?}", texts_in(&out, header_of(pane_rects(&h)[1].1)));
    // Without a detail: the first-seen time, else plain `running`.
    h.view.core.details.clear();
    lock(&h.backend.details).clear();
    h.view.core.run_since.insert(right, h.time - 240.0);
    let out = h.frame(vec![]);
    assert_eq!(texts(&out, "running · 4m").len(), 1);
    h.view.core.run_since.clear();
    assert_eq!(h.view.run_age(right, h.time, 0), None);
}

#[test]
fn inactive_pane_text_meets_contrast_in_both_themes() {
    use twenty2nd_ui::theme::{contrast, dark, dim_toward, light};
    for th in [dark(), light()] {
        let c = dim_toward(th.term_fg, th.pane_inactive, Prefs::default().dim_level(th.src));
        assert!(
            contrast(c, th.pane_inactive) >= 4.5,
            "{}: {:.2}",
            th.name,
            contrast(c, th.pane_inactive)
        );
    }
    assert_eq!(Prefs::default().dim_level(dark().src), 0.55);
    assert_eq!(Prefs::default().dim_level(light().src), 0.62);
}

#[test]
fn an_exited_pane_can_be_zoomed_to_read_it() {
    let (mut h, [_, (right, right_s)]) = split_pair();
    if let Some(i) = lock(&h.backend.infos).get_mut(&right_s) {
        i.exit = Some(twenty2nd_term::Exit { code: Some(0) });
    }
    h.until(|v| v.core.infos.get(&right_s).is_some_and(|i| i.exit.is_some()));
    assert_eq!(h.tab().focused, right);
    h.command(Command::ZoomPane);
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert_eq!(h.tab().zoomed, Some(right), "an exited pane stays zoomed");
    h.command(Command::ZoomPane);
    assert_eq!(h.tab().zoomed, None);
}

#[test]
fn one_pane_tab_has_no_maximize() {
    use HeaderButton as B;
    let mut h = Harness::new();
    h.frame(vec![]);
    let out = h.frame(vec![]);
    let rects = pane_rects(&h);
    assert_eq!(rects.len(), 1);
    let rect = rects[0].1;
    assert!(button_in(&out, rect, Icon::Maximize2).is_none());
    for icon in [Icon::Columns2, Icon::Rows2, Icon::X] {
        assert!(button_in(&out, rect, icon).is_some(), "{icon:?}");
    }
    assert_eq!(
        header_fit(600.0, 60.0, 0.0, true, false).buttons,
        vec![B::SplitRight, B::SplitDown, B::Close]
    );
    // Narrow: the splits go, close stays.
    assert_eq!(
        header_fit(150.0, 60.0, 0.0, true, false).buttons,
        vec![B::Close]
    );
}

#[test]
fn header_button_tooltips_carry_their_shortcut() {
    use HeaderButton as B;
    let tip = |b: B, zoomed| b.spec(zoomed, Platform::Mac).1;
    assert_eq!(tip(B::SplitRight, false), "Split right ⌘D");
    assert_eq!(tip(B::SplitDown, false), "Split down ⌘⇧D");
    assert_eq!(tip(B::Zoom, false), "Maximize ⌘⇧↩");
    assert_eq!(tip(B::Zoom, true), "Restore ⌘⇧↩");
    assert_eq!(tip(B::Close, false), "Close pane ⌘W");
    let win = B::SplitRight.spec(false, Platform::Windows).1;
    assert_eq!(
        win,
        format!(
            "Split right {}",
            crate::shortcuts::hint(Platform::Windows, Command::SplitRight)
        )
    );
}

#[test]
fn header_fit_holds_while_the_age_ticks() {
    use crate::pane_status::PaneStatus as P;
    // Monospace: the width follows the character count.
    let w = |s: &str| s.chars().count() as f32 * 6.6;
    for width in (100..700).step_by(3) {
        let fits: Vec<_> = [0.0, 9.0, 59.0, 61.0, 600.0, 3599.0]
            .iter()
            .map(|a| {
                let (text, _) = pane_header_right(P::Running, Some(*a)).unwrap();
                header_fit(width as f32, 200.0, w(reserved_status(&text)), true, true)
            })
            .collect();
        assert!(fits.windows(2).all(|p| p[0] == p[1]), "{width}: {fits:?}");
    }
    assert_eq!(reserved_status("running · 4s"), "running · 59m");
    assert_eq!(reserved_status("running"), "running · 59m");
    assert_eq!(reserved_status("running · 1h 2m"), "running · 1h 2m");
    assert_eq!(reserved_status("needs you"), "needs you");
}

#[test]
fn idle_pane_header_shows_no_mark() {
    let (mut h, [_, (_, right)]) = split_pair();
    for (state, attention) in [(AgentState::Running, false), (AgentState::Waiting, false)] {
        set_program(
            &mut h,
            right,
            "Fix quota bars",
            Some(AgentKind::Claude),
            state,
            attention,
        );
        h.frame(vec![]);
    }
    let out = h.frame(vec![]);
    let head = header_of(pane_rects(&h)[1].1);
    // The right pane is focused, so its run ending is Idle, not Done.
    assert_eq!(
        h.view.core.pane_statuses.get(&right),
        Some(&crate::pane_status::PaneStatus::Idle)
    );
    let marks = out.shapes.iter().any(|c| {
        fn any(s: &egui::Shape, head: Rect) -> bool {
            match s {
                egui::Shape::Vec(v) => v.iter().any(|s| any(s, head)),
                egui::Shape::Circle(k) => head.contains(k.center),
                egui::Shape::Path(p) => p.points.iter().any(|q| head.contains(*q)),
                _ => false,
            }
        }
        any(&c.shape, head)
    });
    assert!(!marks, "an idle pane header shows no mark");
    let status: Vec<_> = texts_in(&out, head)
        .into_iter()
        .filter(|(s, _, _)| s.starts_with("idle") || s.starts_with("running"))
        .collect();
    assert!(status.is_empty(), "{status:?}");
}

/// Centres of `icon`'s glyphs painted in `out` inside `area`.
fn glyphs_in(out: &egui::FullOutput, area: Rect, icon: Icon) -> Vec<egui::Pos2> {
    texts(out, &icon.to_string())
        .into_iter()
        .map(|(r, _, _)| r.center())
        .filter(|c| area.contains(*c))
        .collect()
}

#[test]
fn title_bar_shows_eye_and_command_buttons() {
    let ws = memory_ws();
    let mut h = Harness::with_shared(Arc::clone(&ws));
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    assert_eq!(wt_of(&h).group_count(), 2);
    let out = h.frame(vec![]);
    let [left, right] = [wt_of(&h).groups()[0].id, wt_of(&h).groups()[1].id];
    let bar = |h: &Harness, id| {
        let body = body_of(h, id);
        Rect::from_min_max(
            egui::pos2(body.min.x, 0.0),
            egui::pos2(body.max.x, body.min.y),
        )
    };
    // Only the top-right bar has them; both bars keep a close-group X (two groups).
    for icon in [Icon::Eye, Icon::Command] {
        assert!(glyphs_in(&out, bar(&h, left), icon).is_empty(), "{icon:?}");
        assert_eq!(glyphs_in(&out, bar(&h, right), icon).len(), 1, "{icon:?}");
    }
    for id in [left, right] {
        assert_eq!(glyphs_in(&out, bar(&h, id), Icon::X).len(), 1);
        for gone in [Icon::Columns2, Icon::Rows2] {
            assert!(glyphs_in(&out, bar(&h, id), gone).is_empty(), "{gone:?}");
        }
    }
    // A clean worktree: no dot on the eye.
    let accent_dot = |out: &egui::FullOutput| {
        out.shapes.iter().any(|c| match &c.shape {
            egui::Shape::Circle(k) => k.fill == t().accent && k.radius == 3.0,
            _ => false,
        })
    };
    assert!(!accent_dot(&out));
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
    // ⌘ opens the launcher.
    let cmd = glyphs_in(&out, bar(&h, right), Icon::Command)[0];
    h.click(cmd);
    assert!(h.view.core.launcher.is_some(), "⌘ opens the launcher");
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.view.core.launcher.is_none());
    // The eye opens the changes.
    let out = h.frame(vec![]);
    let eye = glyphs_in(&out, bar(&h, right), Icon::Eye)[0];
    h.click(eye);
    assert!(h.view.changes.is_some(), "the eye opens the changes");
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.view.changes.is_none());
    // Window-wide buttons: the keyboard stays with the group that had it.
    h.view.run(Command::FocusPrevGroup);
    assert_eq!(wt_of(&h).focused, left);
    let out = h.frame(vec![]);
    for icon in [Icon::Command, Icon::Eye] {
        h.click(glyphs_in(&out, bar(&h, right), icon)[0]);
        h.press(egui::Key::Escape, egui::Modifiers::NONE);
        assert_eq!(wt_of(&h).focused, left, "{icon:?} moved the keyboard");
    }
    // Uncommitted changes: the accent dot at the eye's top-right.
    ws.set_status(
        Path::new("/r/app-x"),
        twenty2nd_client::WorktreeStatus {
            branch: Some("x".into()),
            dirty_files: 2,
            ahead: 0,
            behind: 0,
            has_upstream: false,
        },
    );
    h.view.start_refresh();
    h.until(|v| v.header_parts(Path::new("/r/app-x")).2);
    let out = h.frame(vec![]);
    assert!(accent_dot(&out), "no changes dot");
    // Hovered, the eye shows its plate; the frame keeps the approved shapes.
    h.frame(vec![Event::PointerMoved(eye)]);
    let out = h.frame(vec![]);
    crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), None);
}

#[test]
fn windows_toggle_stays_reachable_over_changes() {
    let mut h = Harness::with_shared(memory_ws());
    h.view.platform = Platform::Windows;
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.command(Command::ToggleChanges);
    assert!(h.view.changes.is_some());
    for hidden in [false, true] {
        let out = h.frame(vec![]);
        let pos = toggle_center(&h);
        let glyph = texts(&out, &Icon::PanelLeft.to_string());
        assert!(
            glyph.iter().any(|(r, _, _)| r.contains(pos)),
            "hidden {hidden}: no toggle at {pos:?}: {glyph:?}"
        );
        // The CHANGES header starts right of the toggle's slot.
        let frame = chrome::frame_layout(
            Rect::from_min_size(egui::Pos2::ZERO, h.size),
            Platform::Windows,
            hidden,
        );
        let slot = chrome::bar_toggle_slot(frame.tabbar);
        let back = texts_in(&out, frame.tabbar)
            .into_iter()
            .find(|(s, _, _)| s.contains("BACK"))
            .expect("the back button");
        assert!(back.1.min.x >= slot.max.x, "{back:?} under the toggle");
        h.frame(vec![Event::PointerMoved(pos)]);
        let out = h.frame(vec![]);
        crate::sidebar::assert_frame_shapes(&out.shapes, Platform::Windows, hidden, None);
        h.click(pos);
        assert_eq!(h.view.sidebar_hidden(), !hidden, "the toggle works over CHANGES");
        assert!(h.view.changes.is_some(), "CHANGES stays open");
    }
}

fn set_prefs(h: &mut Harness, f: impl FnOnce(&mut Settings)) {
    f(&mut lock_settings(&h.view.core.settings));
    h.frame(vec![]);
}

fn grid_of(h: &Harness, s: SessionId) -> twenty2nd_term::Size {
    h.view.core.terminals[&s].last_size().expect("sized")
}

/// Stroke colours of the 1.5 pt pane outlines painted.
fn outline_colors(out: &egui::FullOutput) -> Vec<Color32> {
    fn walk(s: &egui::Shape, v: &mut Vec<Color32>) {
        match s {
            egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, v)),
            egui::Shape::Rect(r) if r.stroke.width == 1.5 => v.push(r.stroke.color),
            _ => {}
        }
    }
    let mut v = Vec::new();
    out.shapes.iter().for_each(|c| walk(&c.shape, &mut v));
    v
}

#[test]
fn pane_metrics_values() {
    assert_eq!(pane_metrics(PaneStyle::Comfortable), PaneMetrics { header_h: 36.0, pad: 16.0 });
    assert_eq!(pane_metrics(PaneStyle::Compact), PaneMetrics { header_h: 26.0, pad: 8.0 });
}

#[test]
fn compact_style_shrinks_header_and_padding() {
    let (mut h, [(_, left_s), _]) = split_pair();
    let before = grid_of(&h, left_s);
    set_prefs(&mut h, |s| s.pane_style = PaneStyle::Compact);
    let out = h.frame(vec![]);
    let rect = pane_rects(&h)[0].1;
    let head = Rect::from_min_size(rect.min, egui::vec2(rect.width(), 26.0));
    let title_y = texts_in(&out, head).iter().map(|(_, r, _)| r.center().y).collect::<Vec<_>>();
    assert!(!title_y.is_empty() && title_y.iter().all(|y| (*y - head.center().y).abs() < 4.0));
    let after = grid_of(&h, left_s);
    assert!(after.rows > before.rows && after.cols > before.cols, "{before:?} -> {after:?}");
}

#[test]
fn hover_header_reserves_its_row() {
    let (mut h, [(_, left_s), _]) = split_pair();
    set_prefs(&mut h, |s| s.pane_header = Visibility::OnHover);
    let rect = pane_rects(&h)[0].1;
    let away = pane_rects(&h)[1].1.center();
    let out = h.frame(vec![Event::PointerMoved(away)]);
    let grid = grid_of(&h, left_s);
    assert!(texts_in(&out, header_of(rect)).is_empty(), "no header shapes off-hover");
    let out = h.frame(vec![Event::PointerMoved(rect.center())]);
    assert!(!texts_in(&out, header_of(rect)).is_empty(), "header while hovered");
    assert_eq!(grid_of(&h, left_s), grid, "the grid never resizes on hover");
}

#[test]
fn hidden_header_gives_the_body_the_whole_pane() {
    let (mut h, [(_, left_s), _]) = split_pair();
    let before = grid_of(&h, left_s);
    set_prefs(&mut h, |s| s.pane_header = Visibility::Hidden);
    let rect = pane_rects(&h)[0].1;
    let out = h.frame(vec![Event::PointerMoved(rect.center())]);
    assert!(texts_in(&out, header_of(rect)).is_empty());
    assert!(button_in(&out, rect, Icon::X).is_none());
    assert!(grid_of(&h, left_s).rows > before.rows);
}

#[test]
fn outline_follows_setting() {
    let (mut h, _) = split_pair();
    let out = h.frame(vec![]);
    assert_eq!(outline_colors(&out), vec![t().accent]);
    set_prefs(&mut h, |s| s.active_outline = Outline::White);
    let out = h.frame(vec![]);
    assert_eq!(outline_colors(&out), vec![t().fg]);
    set_prefs(&mut h, |s| s.active_outline = Outline::Off);
    let out = h.frame(vec![]);
    assert!(outline_colors(&out).is_empty());
}

#[test]
fn dimming_setting_overrides_theme_default() {
    let (mut h, [(_, left_s), _]) = split_pair();
    h.frame(vec![]);
    assert_eq!(h.view.core.terminals[&left_s].text_level(), 0.55);
    set_prefs(&mut h, |s| s.inactive_dimming = Some(30));
    assert_eq!(h.view.core.terminals[&left_s].text_level(), 0.30);
}

#[test]
fn header_buttons_still_work_in_compact() {
    let (mut h, [(left, _), _]) = split_pair();
    set_prefs(&mut h, |s| s.pane_style = PaneStyle::Compact);
    let out = h.frame(vec![]);
    let rect = pane_rects(&h)[0].1;
    let at = button_in(&out, rect, Icon::Columns2).expect("split button");
    assert!(at.y < rect.min.y + 26.0);
    h.click(at);
    h.settle();
    assert_eq!(h.tab().leaves().len(), 3);
    assert!(h.tab().leaves().iter().any(|(p, _)| *p == left));
}

// Tab bar preferences (UI refresh phase 3, Task 5): position, behaviour.

use crate::settings::TabBarPosition;

/// One worktree with `n` shells in one group, drawn once more after the last spawn.
fn tabs_harness(platform: Platform, n: usize) -> Harness {
    let mut h = Harness::with_shared(memory_ws());
    h.view.platform = platform;
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    for _ in 1..n {
        h.new_tab();
        h.settle();
    }
    h.frame(vec![]);
    h
}

/// The tab capsules painted (radius 15, 30 tall) whose rect meets `area`.
fn capsules_in(out: &egui::FullOutput, area: Rect) -> Vec<Rect> {
    fn walk(s: &egui::Shape, area: Rect, v: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, area, v)),
            egui::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(tabs::CAP_RADIUS)
                    && r.blur_width == 0.0
                    && (r.rect.height() - tabs::CAP_H).abs() < 0.01
                    && r.rect.intersects(area) =>
            {
                v.push(r.rect)
            }
            _ => {}
        }
    }
    let mut v = Vec::new();
    out.shapes.iter().for_each(|c| walk(&c.shape, area, &mut v));
    v
}

/// The frame audit for the frame as drawn, with the Left / Right columns as tab bars.
fn audit_view(h: &Harness, out: &egui::FullOutput) {
    let vertical = matches!(
        h.view.core.prefs.tab_bar_position,
        TabBarPosition::Left | TabBarPosition::Right
    );
    let side: Vec<Rect> = if vertical {
        h.view.group_bars().iter().map(|(_, r)| *r).collect()
    } else {
        Vec::new()
    };
    crate::sidebar::assert_frame_shapes_in(&out.shapes, &h.view.frame(), h.view.platform, None, &side);
}

/// Window drags a press at `pos` (moved a little, released) starts.
fn drags_from(h: &mut Harness, pos: egui::Pos2) -> usize {
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(pos)]);
    let mut starts = 0;
    for events in [
        vec![button(true)],
        vec![Event::PointerMoved(pos + egui::vec2(2.0, 0.0))],
        vec![Event::PointerMoved(pos + egui::vec2(6.0, 1.0))],
        vec![Event::PointerMoved(pos + egui::vec2(12.0, 1.0))],
        vec![button(false)],
    ] {
        let out = h.frame(events);
        starts += out
            .viewport_output
            .values()
            .flat_map(|v| v.commands.iter())
            .filter(|c| matches!(c, egui::ViewportCommand::StartDrag))
            .count();
    }
    starts
}

#[test]
fn hover_bar_reserves_space_and_draws_on_hover() {
    let mut h = tabs_harness(Platform::Mac, 1);
    let s = h.tab().leaves()[0].1;
    let body = h.view.group_bodies()[0].1;
    let grid = grid_of(&h, s);
    let away = body.center();
    let out = h.frame(vec![Event::PointerMoved(away)]);
    let always_delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    set_prefs(&mut h, |s| s.tab_bar_behaviour = Visibility::OnHover);
    let out = h.frame(vec![Event::PointerMoved(away)]);
    let out_idle = h.frame(vec![]);
    let bar = h.view.group_bars()[0].1;
    assert!(capsules_in(&out, bar).is_empty(), "no capsules off-hover");
    assert!(capsules_in(&out_idle, bar).is_empty(), "no capsules off-hover");
    assert_eq!(h.view.group_bodies()[0].1, body, "the bar's room stays reserved");
    assert_eq!(grid_of(&h, s), grid, "the grid never resizes");
    // Resting off the bar schedules nothing sooner than the bar shown always does.
    let idle_delay = out_idle.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(
        idle_delay.saturating_add(Duration::from_millis(250)) >= always_delay,
        "{idle_delay:?} < {always_delay:?}"
    );
    // Review B5: the title row's eye and ⌘ stay drawn off-hover, as in every other position.
    for icon in [Icon::Eye, Icon::Command] {
        assert!(
            texts(&out_idle, &icon.to_string())
                .iter()
                .any(|(r, _, _)| bar.contains_rect(*r)),
            "{icon:?} off-hover"
        );
    }
    audit_view(&h, &out_idle);
    // Off-hover the empty title row drags the window.
    assert!(drags_from(&mut h, egui::pos2(bar.max.x - 200.0, bar.center().y)) > 0);
    // And the ⌘ works without hovering the tabs into view first.
    let cmd = texts(&out_idle, &Icon::Command.to_string())
        .into_iter()
        .find(|(r, _, _)| bar.contains_rect(*r))
        .expect("the ⌘")
        .0
        .center();
    h.click(cmd);
    assert!(h.view.core.launcher.is_some(), "⌘ opens the launcher");
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    // Hovered: the capsules show; the grid stays.
    let out = h.frame(vec![Event::PointerMoved(bar.center())]);
    assert_eq!(capsules_in(&out, bar).len(), 1, "capsules on hover");
    assert_eq!(grid_of(&h, s), grid);
    audit_view(&h, &out);
    // A tab being dragged keeps the bars drawn after the pointer leaves them.
    let cap = capsules_in(&out, bar)[0].center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(cap)]);
    h.frame(vec![button(cap, true)]);
    // The drag starts inside the bar (past egui's click distance), then leaves it.
    for dx in [4.0, 10.0] {
        h.frame(vec![Event::PointerMoved(cap + egui::vec2(dx, 0.0))]);
    }
    for k in 1..=4 {
        h.frame(vec![Event::PointerMoved(cap.lerp(away, k as f32 / 4.0))]);
    }
    let out = h.frame(vec![]);
    assert!(egui::DragAndDrop::has_any_payload(&h.ctx));
    assert_eq!(capsules_in(&out, bar).len(), 1, "capsules while a tab drags");
    h.frame(vec![button(away, false)]);
    let out = h.frame(vec![]);
    assert!(capsules_in(&out, bar).is_empty());
}

#[test]
fn hidden_bars_keep_a_12px_drag_strip() {
    use chrome::title_strip_height as strip;
    for shown in [Visibility::Always, Visibility::OnHover] {
        for hidden in [false, true] {
            assert_eq!(strip(shown, hidden), 36.0, "{shown:?}");
        }
    }
    assert_eq!(strip(Visibility::Hidden, false), 12.0);
    // R7, Mac and Windows: the toggle (the only mouse path back to the sidebar) keeps a row.
    assert_eq!(strip(Visibility::Hidden, true), 36.0);
    for platform in [Platform::Mac, Platform::Windows] {
        let mut h = tabs_harness(platform, 2);
        let s = h.tab().leaves()[0].1;
        let grid = grid_of(&h, s);
        set_prefs(&mut h, |s| s.tab_bar_behaviour = Visibility::Hidden);
        let out = h.frame(vec![]);
        let main = h.view.frame().main;
        assert_eq!(main.min.y, 12.0, "{platform:?}");
        assert_eq!(h.view.frame().tabbar.height(), 12.0);
        assert!(capsules_in(&out, Rect::EVERYTHING).is_empty(), "{platform:?}: no bars");
        assert!(h.view.group_bars().iter().all(|(_, b)| !b.is_positive()));
        assert_eq!(h.view.group_bodies()[0].1.min.y, 12.0);
        assert!(grid_of(&h, s).rows > grid.rows, "{platform:?}: the panes take the room");
        audit_view(&h, &out);
        // The strip drags the window.
        let strip_at = egui::pos2(main.center().x, 6.0);
        assert!(drags_from(&mut h, strip_at) > 0, "{platform:?}: the strip drags");
        // Shortcuts still switch tabs.
        h.command(Command::NextTab);
        let first = wt_of(&h).groups()[0].active;
        h.command(Command::NextTab);
        assert_ne!(wt_of(&h).groups()[0].active, first, "{platform:?}: ⌘⇧] switches");
    }
    // Mac with the sidebar hidden: the strip stays 36 for the traffic lights and the toggle.
    let mut h = tabs_harness(Platform::Mac, 1);
    set_prefs(&mut h, |s| s.tab_bar_behaviour = Visibility::Hidden);
    h.command(Command::ToggleSidebar);
    let out = h.frame(vec![]);
    assert!(h.view.sidebar_hidden());
    assert_eq!(h.view.frame().main.min.y, 36.0);
    audit_view(&h, &out);
    h.click(toggle_center(&h));
    assert!(!h.view.sidebar_hidden(), "the toggle still shows the sidebar");
    // R7 / review B1, Windows: the strip keeps 36 and the toggle at its left end; the drag
    // area stays off the toggle.
    let mut h = tabs_harness(Platform::Windows, 1);
    set_prefs(&mut h, |s| s.tab_bar_behaviour = Visibility::Hidden);
    h.command(Command::ToggleSidebar);
    let out = h.frame(vec![]);
    assert!(h.view.sidebar_hidden());
    assert_eq!(h.view.frame().main.min.y, 36.0);
    let pos = toggle_center(&h);
    let glyph = texts(&out, &Icon::PanelLeft.to_string());
    assert!(
        glyph.iter().any(|(r, _, _)| r.contains(pos)),
        "no toggle at {pos:?}: {glyph:?}"
    );
    audit_view(&h, &out);
    h.frame(vec![Event::PointerMoved(pos)]);
    let out = h.frame(vec![]);
    audit_view(&h, &out);
    let strip_at = egui::pos2(h.view.frame().main.center().x, 18.0);
    assert!(drags_from(&mut h, strip_at) > 0, "the rest of the strip drags");
    h.click(pos);
    assert!(!h.view.sidebar_hidden(), "the Windows toggle shows the sidebar");
}

#[test]
fn side_positions_keep_toggle_and_corner_buttons() {
    for platform in [Platform::Mac, Platform::Windows] {
        for position in [TabBarPosition::Left, TabBarPosition::Right] {
            let what = format!("{platform:?} {position:?}");
            let mut h = tabs_harness(platform, 2);
            set_prefs(&mut h, |s| s.tab_bar_position = position);
            let out = h.frame(vec![]);
            let strip = h.view.frame().tabbar;
            assert_eq!(strip.height(), 36.0, "{what}");
            // The title row: toggle, eye and ⌘ (at its right end); no capsules.
            let toggle = toggle_center(&h);
            assert!(
                texts(&out, &Icon::PanelLeft.to_string()).iter().any(|(r, _, _)| r.contains(toggle)),
                "{what}: no toggle"
            );
            for icon in [Icon::Eye, Icon::Command] {
                let at = glyphs_in(&out, strip, icon);
                assert_eq!(at.len(), 1, "{what}: {icon:?}");
                assert!(at[0].x > strip.max.x - 100.0, "{what}: {icon:?} at {at:?}");
            }
            assert!(capsules_in(&out, strip).is_empty(), "{what}: tabs moved out");
            // The tabs: a column on that side of the main area, under the strip.
            let main = h.view.frame().main;
            let bar = h.view.group_bars()[0].1;
            assert_eq!(bar.width(), group_view::SIDE_TABS_W, "{what}");
            assert!(bar.min.y >= strip.max.y);
            match position {
                TabBarPosition::Left => assert_eq!(bar.min.x, main.min.x, "{what}"),
                _ => assert_eq!(bar.max.x, main.max.x, "{what}"),
            }
            let caps = capsules_in(&out, bar);
            assert_eq!(caps.len(), 2, "{what}");
            assert!(caps.iter().all(|c| bar.contains_rect(*c)), "{what}");
            assert!(!h.view.group_bodies()[0].1.intersects(bar.shrink(1.0)), "{what}");
            audit_view(&h, &out);
            // They work, and the eye / ⌘ leave the keyboard where it was.
            let cmd = glyphs_in(&out, strip, Icon::Command)[0];
            h.click(cmd);
            assert!(h.view.core.launcher.is_some(), "{what}: ⌘ opens the launcher");
            h.press(egui::Key::Escape, egui::Modifiers::NONE);
            let eye = glyphs_in(&out, strip, Icon::Eye)[0];
            h.click(eye);
            assert!(h.view.changes.is_some(), "{what}: the eye opens the changes");
            h.press(egui::Key::Escape, egui::Modifiers::NONE);
            h.click(toggle);
            assert!(h.view.sidebar_hidden(), "{what}: the toggle hides");
            let out = h.frame(vec![]);
            audit_view(&h, &out);
            h.click(toggle_center(&h));
            assert!(!h.view.sidebar_hidden(), "{what}: the toggle shows");
        }
    }
}

#[test]
fn drag_region_excludes_buttons_in_every_position() {
    for platform in [Platform::Mac, Platform::Windows] {
        for position in [
            TabBarPosition::Above,
            TabBarPosition::Left,
            TabBarPosition::Right,
            TabBarPosition::Below,
        ] {
            let what = format!("{platform:?} {position:?}");
            let mut h = tabs_harness(platform, 1);
            set_prefs(&mut h, |s| s.tab_bar_position = position);
            let out = h.frame(vec![]);
            let row = Rect::from_min_max(
                egui::Pos2::ZERO,
                egui::pos2(h.size.x, twenty2nd_ui::tokens::LAYOUT_TITLE_HEIGHT),
            );
            let eye = glyphs_in(&out, row, Icon::Eye)[0];
            let cmd = glyphs_in(&out, row, Icon::Command)[0];
            for pos in [toggle_center(&h), eye, cmd] {
                assert_eq!(drags_from(&mut h, pos), 0, "{what}: {pos:?} drags the window");
                // Undo what the click did.
                if h.view.sidebar_hidden() {
                    h.command(Command::ToggleSidebar);
                }
                h.press(egui::Key::Escape, egui::Modifiers::NONE);
                h.frame(vec![]);
            }
            // The empty rest of the title row does drag.
            let free = egui::pos2(eye.x - 150.0, row.center().y);
            assert!(drags_from(&mut h, free) > 0, "{what}: the title row's free part");
        }
    }
}

#[test]
fn dragging_a_tab_down_the_left_column_reorders_it() {
    let mut h = tabs_harness(Platform::Mac, 3);
    set_prefs(&mut h, |s| s.tab_bar_position = TabBarPosition::Left);
    h.frame(vec![]);
    let before = group_sessions(&h)[0].clone();
    assert_eq!(before.len(), 3);
    let gid = wt_of(&h).groups()[0].id;
    let seen = tabs::visible_tabs(&h.ctx, &bar_opts(gid));
    assert_eq!(seen.len(), 3);
    // The first tab, dropped just above the third one's centre: it lands second.
    let from = seen[0].1.center();
    let to = egui::pos2(from.x, seen[2].1.center().y - 2.0);
    drag(&mut h, from, to);
    let after = group_sessions(&h)[0].clone();
    assert_eq!(after, vec![before[1], before[0], before[2]]);
}

// ---- the update check (phase 4, task 6) ----

mod update_view {
    use super::*;
    use crate::settings_window::Page;
    use crate::update_check::fake::{settle, FakeSource};
    use crate::update_check::{endpoint, now_unix, LastCheck, UpdateChannel, UpdateChecker};

    fn with_source(h: &mut Harness, tag: &str) -> Arc<FakeSource> {
        let source = FakeSource::new(tag);
        h.view.set_updates(UpdateChecker::new(source.clone()));
        source
    }

    fn stored(at_unix: u64, channel: UpdateChannel, tag: &str) -> LastCheck {
        LastCheck {
            at_unix,
            channel,
            latest_tag: tag.into(),
        }
    }

    fn rect_of(out: &egui::FullOutput, text: &str) -> Option<Rect> {
        fn walk(s: &egui::Shape, text: &str) -> Option<Rect> {
            match s {
                egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                egui::Shape::Text(t) if t.galley.job.text == text => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            }
        }
        out.shapes.iter().find_map(|c| walk(&c.shape, text))
    }

    #[test]
    fn auto_off_skips_launch_check() {
        let mut h = Harness::new();
        let source = with_source(&mut h, "v999.0.0");
        lock_settings(&h.view.core.settings).auto_update_check = false;
        h.view.start_update_check(now_unix());
        h.frame(vec![]);
        assert_eq!(h.view.core.updates.state(), UpdateState::NotChecked);
        assert!(source.urls().is_empty());
    }

    #[test]
    fn due_launch_checks_once() {
        let mut h = Harness::new();
        let source = with_source(&mut h, "v999.0.0");
        h.view.start_update_check(now_unix());
        settle(&h.view.core.updates);
        for _ in 0..5 {
            h.frame(vec![]);
        }
        assert_eq!(source.urls(), [endpoint(UpdateChannel::Stable)]);
        assert!(h.view.core.updates.update_available());
    }

    #[test]
    fn fresh_last_check_restores_without_a_request() {
        let mut h = Harness::new();
        let source = with_source(&mut h, "v0.0.1");
        let now = now_unix();
        lock_settings(&h.view.core.settings).last_update_check =
            Some(stored(now - 3600, UpdateChannel::Stable, "v999.0.0"));
        h.view.start_update_check(now);
        h.frame(vec![]);
        assert!(source.urls().is_empty(), "no request within a day");
        assert!(h.view.core.updates.update_available(), "the stored result shows");
    }

    /// A stored result for the other channel is not this channel's result, even with
    /// automatic checks off (no request either).
    #[test]
    fn stored_result_of_another_channel_is_not_shown() {
        let mut h = Harness::new();
        let source = with_source(&mut h, "v0.0.1");
        let now = now_unix();
        {
            let mut s = lock_settings(&h.view.core.settings);
            s.auto_update_check = false;
            s.last_update_check = Some(stored(now - 60, UpdateChannel::Preview, "v999.0.0"));
        }
        h.view.start_update_check(now);
        assert_eq!(h.view.core.updates.state(), UpdateState::NotChecked);
        assert!(!h.view.core.updates.update_available());
        assert!(source.urls().is_empty());
    }

    #[test]
    fn finished_check_is_saved_to_settings_json() {
        let mut h = Harness::new();
        with_source(&mut h, "v999.0.0");
        let root = h.view.core.settings_root.clone().expect("harness root");
        h.view.start_update_check(1_700_000_000);
        settle(&h.view.core.updates);
        h.frame(vec![]);
        assert!(h.view.core.settings_changed_at.is_some(), "a save is pending");
        h.view.save_settings_now();
        assert_eq!(
            Settings::load(&root).last_update_check,
            Some(stored(1_700_000_000, UpdateChannel::Stable, "v999.0.0"))
        );
    }

    /// A failed check writes nothing.
    #[test]
    fn failed_check_is_not_saved() {
        let mut h = Harness::new();
        // The view's own source never reaches the network and always fails.
        h.view.start_update_check(now_unix());
        settle(&h.view.core.updates);
        h.frame(vec![]);
        assert!(h.view.core.settings_changed_at.is_none());
        assert_eq!(lock_settings(&h.view.core.settings).last_update_check, None);
    }

    #[test]
    fn gear_badge_lights_for_update() {
        let mut h = Harness::new();
        with_source(&mut h, "v0.0.1");
        h.view.start_update_check(now_unix());
        settle(&h.view.core.updates);
        assert!(!h.view.sidebar_model().gear_badge, "up to date: no badge");
        with_source(&mut h, "v999.0.0");
        h.view.start_update_check(now_unix() + 2 * 86_400);
        settle(&h.view.core.updates);
        assert!(h.view.sidebar_model().gear_badge);
    }

    #[test]
    fn popover_update_row_opens_general() {
        let mut h = Harness::new();
        with_source(&mut h, "v999.0.0");
        h.view.start_update_check(now_unix());
        settle(&h.view.core.updates);
        h.view.popover.toggle();
        h.frame(vec![]);
        let out = h.frame(vec![]);
        assert!(
            rect_of(&out, "Update available: v999.0.0").is_some(),
            "the row is shown"
        );
        let details = rect_of(&out, "Details").expect("Details button");
        h.click(details.center());
        assert!(h.view.settings_window.is_open());
        assert_eq!(h.view.settings_window.page(), Page::General);
        assert!(!h.view.popover.is_open(), "the popover gave way");
    }
}

/// Review B2: ⌘T opens the launcher hanging from the top of the focused group's panes in every
/// bar position (and with the bars hidden after being shown, where the `+` plate of the last
/// shown bar is stale): never a cramped list at the window's bottom or in a side column.
#[test]
fn launcher_anchors_at_the_group_top_in_every_bar_position() {
    let launcher_rect = |h: &Harness| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::unique("22nd-launcher")))
            .expect("launcher drawn")
    };
    let cases = [
        (TabBarPosition::Above, Visibility::Always),
        (TabBarPosition::Below, Visibility::Always),
        (TabBarPosition::Left, Visibility::Always),
        (TabBarPosition::Right, Visibility::Always),
        (TabBarPosition::Above, Visibility::Hidden),
        (TabBarPosition::Below, Visibility::Hidden),
    ];
    // The Above bar's launcher: the same rows everywhere, so the same height.
    let mut full = None;
    for (position, behaviour) in cases {
        let what = format!("{position:?} {behaviour:?}");
        let mut h = tabs_harness(Platform::Mac, 2);
        set_prefs(&mut h, |s| s.tab_bar_position = position);
        h.frame(vec![]);
        set_prefs(&mut h, |s| s.tab_bar_behaviour = behaviour);
        h.frame(vec![]);
        let body = h.view.group_bodies()[0].1;
        h.command(Command::OpenLauncher);
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(h.view.core.launcher.is_some(), "{what}");
        let r = launcher_rect(&h);
        assert!(r.min.y <= h.size.y / 2.0, "{what}: {r:?} hangs low");
        assert!(r.min.y >= body.min.y - group_view::BAR_H, "{what}: {r:?} vs {body:?}");
        let full = *full.get_or_insert(r.height());
        assert!(r.height() >= full - 0.5, "{what}: {r:?} is a cramped list");
        assert!(r.min.x >= body.min.x - 0.5, "{what}: {r:?} over the bar column");
        h.press(egui::Key::Escape, egui::Modifiers::NONE);
    }
}
