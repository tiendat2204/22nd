//! Groups, dividers, zoom, the sidebar toggle and the tab bars through the Harness (twins of
//! egui's `group_tests.rs`, `workspace_view.rs` and `tabs.rs`).

mod support;

use std::path::Path;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::geom::{pos2, Rect};
use twenty2nd_core::models::frame::{
    hidden_title_width, placed_lights_rect, title_tools_rects, HIDDEN_STRIP_H,
    PLACED_LIGHTS_ORIGIN, PLACED_LIGHTS_ROOM, TRAFFIC_LIGHT_SIZE,
};
use twenty2nd_core::models::tabs::{BarFocus, TabAction, ToolsMode, MIN_TAB_W};
use twenty2nd_core::prefs::settings::{TabBarPosition, TabIcons, Visibility};
use twenty2nd_core::workspace::frame_cache::min_group_w;
use twenty2nd_core::workspace::groups::{GroupId, GroupNode};
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::palette::Palette;
use twenty2nd_proto::SessionId;

fn sessions(c: &WorkspaceCore) -> usize {
    c.infos.len()
}

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && sessions(c) == n
    });
    h.settle();
}

fn focused_group(h: &mut Harness) -> GroupId {
    h.core(|c| c.layout.worktrees[c.layout.selected.as_ref().unwrap()].focused)
}

fn group_ids(h: &mut Harness) -> Vec<GroupId> {
    h.groups().into_iter().map(|(g, _)| g).collect()
}

/// Two groups side by side (the second focused). In the sidebar layout (Left, Right) a
/// worktree has one tab list (Rex tabs, G20): ⌘\ splits the pane instead, so the two
/// shells sit side by side in one group.
fn two_groups(h: &mut Harness) {
    h.open_rig();
    h.command(Command::SplitGroupRight);
    wait_sessions(h, 2);
    let left = h.core(|c| c.rex_flat());
    assert_eq!(h.groups().len(), if left { 1 } else { 2 });
    assert_eq!(h.frame().panes.len(), 2);
}

#[test]
fn focus_moves_between_groups_and_the_status_line_follows() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let ids = group_ids(&mut h);
    assert_eq!(focused_group(&mut h), ids[1]);
    let bar_focus = |h: &mut Harness| {
        h.layout()
            .groups
            .iter()
            .map(|g| (g.id, g.bar.as_ref().unwrap().focus))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        bar_focus(&mut h),
        vec![(ids[0], BarFocus::Unfocused), (ids[1], BarFocus::Focused)]
    );
    let second = h.core(|c| c.focused_session_now()).unwrap();
    h.command(Command::FocusPrevGroup);
    assert_eq!(focused_group(&mut h), ids[0]);
    assert_eq!(
        bar_focus(&mut h),
        vec![(ids[0], BarFocus::Focused), (ids[1], BarFocus::Unfocused)]
    );
    let first = h.core(|c| c.focused_session_now()).unwrap();
    assert_ne!(first, second);
    // The keyboard and the status line's facts follow the focused pane.
    let shell = h.shell();
    assert_eq!(h.read_entity(&shell, |s| s.keyboard_session()), Some(first));
    let facts = h.core(|c| c.focused_pane_session());
    assert_eq!(facts, Some(first));
    h.command(Command::FocusNextGroup);
    assert_eq!(
        h.read_entity(&shell, |s| s.keyboard_session()),
        Some(second)
    );
}

#[test]
fn closing_a_group_moves_its_tabs_and_stops_nothing() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let second = group_ids(&mut h)[1];
    let kills = |h: &Harness| {
        h.backend()
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Kill(_)))
            .count()
    };
    let before = kills(&h);
    let close = h_button(&mut h, &format!("bar-tool-{}-close-group", second.0));
    h.click_rect(close);
    let groups = h.groups();
    assert_eq!(groups.len(), 1, "the group went");
    assert_eq!(groups[0].1, 2, "its tab moved beside");
    h.settle();
    assert_eq!(kills(&h), before, "no terminal was stopped");
}

fn h_button(h: &mut Harness, name: &str) -> Rect {
    h.button(name)
}

#[test]
fn closing_the_last_tab_of_a_group_collapses_it() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    h.command(Command::CloseTab);
    h.wait_core("the group collapses", |c| {
        c.layout.worktrees[c.layout.selected.as_ref().unwrap()].group_count() == 1
    });
    h.settle();
    assert_eq!(h.layout().groups.len(), 1);
}

#[test]
fn group_dividers_resize_and_stay_clamped() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let div = h
        .frame()
        .dividers
        .iter()
        .find(|d| d.0 == "group-divider-0")
        .unwrap()
        .1;
    let column = h.layout().column;
    // Far to the left: the left group keeps its minimum width.
    h.drag_pos(div.center(), pos2(column.min.x + 5.0, div.center().y));
    let first = h.layout().groups[0].body;
    let min = min_group_w(TabBarPosition::Above);
    assert!(first.width() >= min - 1.0, "{} < {min}", first.width());
    assert!(first.width() < 400.0, "it moved: {}", first.width());
    // Then back to the middle.
    let div = h
        .frame()
        .dividers
        .iter()
        .find(|d| d.0 == "group-divider-0")
        .unwrap()
        .1;
    let mid = column.center().x;
    h.drag_pos(div.center(), pos2(mid, div.center().y));
    let first = h.layout().groups[0].body;
    assert!((first.max.x - mid).abs() < 6.0, "{} vs {mid}", first.max.x);
    let ratio = h.core(
        |c| match &c.layout.worktrees[c.layout.selected.as_ref().unwrap()].groups {
            GroupNode::Split { ratio, .. } => *ratio,
            GroupNode::Group(_) => 0.0,
        },
    );
    assert!((ratio - 0.5).abs() < 0.02, "{ratio}");
}

#[test]
fn divider_drag_in_gap_resizes() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let (name, div) = h
        .frame()
        .dividers
        .iter()
        .find(|d| d.0.starts_with("pane-divider-"))
        .cloned()
        .unwrap();
    let before = h.frame().panes[0].rect;
    h.drag_pos(div.center(), pos2(div.center().x - 200.0, div.center().y));
    let after = h.frame().panes[0].rect;
    assert!(
        (before.width() - after.width() - 200.0).abs() < 4.0,
        "{name}: {} → {}",
        before.width(),
        after.width()
    );
}

#[test]
fn click_in_gap_selects_nothing() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let layout = h.frame();
    let focused = layout.panes.iter().find(|p| p.focused).unwrap().pane;
    let other = layout.panes.iter().find(|p| !p.focused).unwrap().rect;
    // The outer gap left of the unfocused pane, and the gap above it.
    h.click(other.min.x - 2.0, other.center().y);
    h.click(other.center().x, other.min.y - 2.0);
    let now = h.frame().panes.iter().find(|p| p.focused).unwrap().pane;
    assert_eq!(now, focused, "the gap focuses no pane");
    // The keyboard stayed with the focused pane.
    let before = h.backend().calls().len();
    h.type_text("z");
    let session = h.frame().panes.iter().find(|p| p.focused).unwrap().session;
    assert!(h.backend().calls()[before..].contains(&Call::Write(session, b"z".to_vec())));
    // A click inside the other pane focuses it.
    h.click_rect(other);
    let now = h.frame().panes.iter().find(|p| p.focused).unwrap().pane;
    assert_ne!(now, focused);
}

#[test]
fn zoom_command_shows_only_the_focused_pane() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let focused = h.frame().panes.iter().find(|p| p.focused).unwrap().pane;
    h.command(Command::ZoomPane);
    let frame = h.frame();
    assert_eq!(frame.panes.len(), 1);
    assert_eq!(frame.panes[0].pane, focused);
    let area = h.layout().groups[0].area;
    assert_eq!(frame.panes[0].rect, area, "it takes the whole area");
    assert!(frame
        .dividers
        .iter()
        .all(|d| !d.0.starts_with("pane-divider")));
    h.command(Command::ZoomPane);
    assert_eq!(h.frame().panes.len(), 2);
}

#[test]
fn exited_zoomed_session_clears_zoom() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    h.command(Command::ZoomPane);
    assert_eq!(h.frame().panes.len(), 1);
    let id: SessionId = h.frame().panes[0].session;
    h.settle();
    lock(&h.backend().infos).get_mut(&id).unwrap().exit =
        Some(twenty2nd_term::Exit { code: Some(0) });
    h.wait_core("the zoom clears", |c| {
        c.layout.worktrees[c.layout.selected.as_ref().unwrap()]
            .active_tab()
            .is_some_and(|t| t.zoomed.is_none())
    });
    h.settle();
    assert_eq!(h.frame().panes.len(), 2);
}

#[test]
fn one_pane_tab_disables_zoom() {
    // Rex (G13): a one-pane tab shows Zoom, greyed; a split enables it.
    let zoom = |h: &mut Harness, p: u64| {
        let f = h.frame();
        let pane = f.panes.iter().find(|x| x.pane.0 == p).unwrap();
        let hdr = pane.header.clone().unwrap();
        assert!(f.button(&format!("hdr-{p}-zoom")).is_some());
        hdr.button(twenty2nd_gpui::shell::header::PaneButton::Zoom)
            .unwrap()
            .enabled
    };
    let mut h = Harness::new();
    h.open_rig();
    let p = h.frame().panes[0].pane;
    assert!(!zoom(&mut h, p.0));
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    assert!(zoom(&mut h, p.0));
}

#[test]
fn toggle_button_hides_and_shows_sidebar() {
    let mut h = Harness::with_bars();
    h.open_rig();
    assert!(!h.core(|c| c.sidebar_hidden()));
    h.click_on("sidebar-toggle");
    assert!(h.core(|c| c.sidebar_hidden()));
    assert_eq!(h.layout().frame.sidebar.width(), 0.0);
    h.click_on("sidebar-toggle");
    assert!(!h.core(|c| c.sidebar_hidden()));
    assert!(h.layout().frame.sidebar.width() > 0.0);
    // Its tooltip says what it does, with the key.
    let tip = h
        .frame()
        .button("sidebar-toggle")
        .unwrap()
        .2
        .clone()
        .unwrap();
    assert!(tip.starts_with("Hide sidebar"), "{tip}");
}

#[test]
fn hidden_sidebar_keeps_traffic_lights_room() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::ToggleSidebar);
    let l = h.layout();
    assert_eq!(
        l.frame.title_cell.width(),
        hidden_title_width(PLACED_LIGHTS_ROOM)
    );
    let frame = h.frame();
    for (name, r, _) in &frame.buttons {
        if r.min.y < l.frame.title_cell.max.y {
            assert!(
                r.min.x >= PLACED_LIGHTS_ROOM,
                "{name} sits under the traffic lights"
            );
        }
    }
    let bar = l.groups[0].bar.as_ref().unwrap();
    assert!(
        bar.rect.min.x >= hidden_title_width(PLACED_LIGHTS_ROOM),
        "the bar starts after the title cell"
    );
}

/// UX1, as Rex: the title cell holds the traffic lights' room and the sidebar toggle (no
/// `22nd` wordmark, no version), the toggle centred on the lights' row; G8 adds the eye / ⌘ /
/// + at its right edge while the sidebar shows.
#[test]
fn title_cell_has_only_the_lights_and_the_toggle() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for hidden in [false, true] {
        if hidden {
            h.command(Command::ToggleSidebar);
        }
        let l = h.layout();
        let frame = h.frame();
        assert!(frame.title.is_empty(), "{hidden}: {:?}", frame.title);
        let cell = l.frame.title_cell;
        let in_cell: Vec<&str> = frame
            .buttons
            .iter()
            .filter(|(_, r, _)| cell.contains_rect(*r))
            .map(|(n, _, _)| n.as_str())
            .collect();
        // G8: with the sidebar shown, the eye / ⌘ / + sit at the cell's right edge.
        let want: &[&str] = if hidden {
            &["sidebar-toggle"]
        } else {
            &[
                "sidebar-toggle",
                "title-tool-activity",
                "title-tool-new-tab",
                "title-tool-palette",
            ]
        };
        let mut in_cell = in_cell;
        in_cell.sort_unstable();
        assert_eq!(in_cell, want, "{hidden}");
        let toggle = frame.button("sidebar-toggle").unwrap().1;
        let lights_y = PLACED_LIGHTS_ORIGIN.1 + TRAFFIC_LIGHT_SIZE / 2.0;
        assert_eq!(toggle.center().y, lights_y, "{hidden}");
        assert!(toggle.min.x >= PLACED_LIGHTS_ROOM, "{hidden}: {toggle:?}");
        // UX1 bug A: the toggle never covers the traffic lights.
        assert!(
            !toggle.intersects(placed_lights_rect()),
            "{hidden}: {toggle:?}"
        );
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    let i = a.intersect(b);
    i.width() > 0.5 && i.height() > 0.5
}

#[test]
fn drag_region_excludes_buttons_in_every_position() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    let positions = [
        TabBarPosition::Above,
        TabBarPosition::Below,
        TabBarPosition::Left,
        TabBarPosition::Right,
    ];
    let behaviours = [Visibility::Always, Visibility::OnHover, Visibility::Hidden];
    for hidden in [false, true] {
        if h.core(|c| c.sidebar_hidden()) != hidden {
            h.command(Command::ToggleSidebar);
        }
        for p in positions {
            for b in behaviours {
                h.set_settings(|s| {
                    s.tab_bar_position = p;
                    s.tab_bar_behaviour = b;
                });
                let f = h.frame();
                assert!(
                    !f.drag.is_empty(),
                    "{p:?} {b:?}: some room drags the window"
                );
                for d in &f.drag {
                    for (name, r, _) in &f.buttons {
                        assert!(
                            !overlaps(*d, *r),
                            "{p:?} {b:?} hidden={hidden}: drag {d:?} covers {name} {r:?}"
                        );
                    }
                }
            }
        }
    }
}

/// UX1 bug B: a short title in a wide bar is never cut (the base screenshot showed `z…`).
#[test]
fn short_titles_in_a_wide_bar_are_whole() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for n in 2..=3 {
        h.command(Command::NewTab);
        wait_sessions(&mut h, n);
    }
    for info in lock(&h.backend().infos).values_mut() {
        info.title = Some("zsh".into());
    }
    h.wait_core("the titles", |c| {
        c.infos.values().all(|i| i.title.is_some())
    });
    h.settle();
    let bar = h.layout().groups[0].bar.clone().unwrap();
    assert_eq!(bar.count, 3);
    for c in &bar.tabs {
        assert_eq!(c.title, c.full, "tab {} (active {}) cut", c.index, c.active);
        assert!(!c.title.ends_with('…'), "{}", c.title);
    }
}

#[test]
fn many_tabs_shrink_to_min_without_overlap() {
    let mut h = Harness::with_bars();
    h.open_rig();
    for n in 2..=12 {
        h.command(Command::NewTab);
        wait_sessions(&mut h, n);
    }
    // Long titles: their natural widths are past the minimum.
    for info in lock(&h.backend().infos).values_mut() {
        info.title = Some(format!("~/work/a-long-directory-name-{}", info.id));
    }
    h.wait_core("the titles", |c| {
        c.infos.values().all(|i| i.title.is_some())
    });
    h.settle();
    let bar = h.layout().groups[0].bar.clone().unwrap();
    assert_eq!(bar.count, 12);
    assert!(bar.max_offset > 0.0, "the strip scrolls");
    let mut prev: Option<Rect> = None;
    for c in &bar.tabs {
        let slot_w = c.layout.capsule.width() + 6.0;
        assert!(
            (slot_w - MIN_TAB_W).abs() < 0.5,
            "tab {} is {slot_w}",
            c.index
        );
        assert!(c.title.ends_with('…'), "its title is cut: {}", c.title);
        if let Some(p) = prev {
            assert!(c.visible.min.x >= p.max.x - 0.01, "tabs overlap");
        }
        prev = Some(c.visible);
        assert!(bar.viewport.contains_rect(c.visible));
    }
    // Selecting a tab scrolls it into view.
    h.command(Command::SelectTab(0));
    let bar = h.layout().groups[0].bar.clone().unwrap();
    assert!(bar.tabs.iter().any(|c| c.active && c.index == 0));
    h.command(Command::SelectTab(8));
    let bar = h.layout().groups[0].bar.clone().unwrap();
    assert!(bar.tabs.iter().any(|c| c.active && c.index == 8));
    assert!(bar.offset > 0.0);
}

#[test]
fn bar_buttons_degrade_to_a_menu_but_never_vanish() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    h.command(Command::SplitGroupRight);
    wait_sessions(&mut h, 3);
    h.resize(820.0, 600.0);
    let l = h.layout();
    let narrow = l
        .groups
        .iter()
        .filter_map(|g| g.bar.clone())
        .find(|b| b.mode == Some(ToolsMode::Overflow))
        .expect("a narrow bar folds its buttons");
    assert!(!narrow.tools.is_empty(), "its buttons are in the menu");
    for g in &l.groups {
        let b = g.bar.as_ref().unwrap();
        assert!(
            b.mode.is_some() && !b.tools.is_empty(),
            "{:?} lost its buttons",
            g.id
        );
    }
    // The `…` opens the menu; its close-group entry closes the group.
    let before = h.groups().len();
    h.click_rect(narrow.more.unwrap());
    let entry = support::sel(format!("bar-menu-{}-close-group", narrow.group.0));
    assert!(h.has_element(entry));
    h.click_on(entry);
    assert_eq!(h.groups().len(), before - 1);
}

#[test]
fn hidden_bars_keep_a_12px_drag_strip() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.set_settings(|s| s.tab_bar_behaviour = Visibility::Hidden);
    let l = h.layout();
    let strip = l.strip.clone().expect("a strip");
    assert_eq!(strip.rect.height(), HIDDEN_STRIP_H);
    assert_eq!(strip.drag, vec![strip.rect]);
    assert!(l.groups.iter().all(|g| g.bar.is_none()), "no bars");
    // Shortcuts still switch tabs.
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    h.command(Command::SelectTab(0));
    let active = h.core(|c| {
        c.layout.worktrees[Path::new("/r/app")]
            .focused_group()
            .active
    });
    assert_eq!(active, 0);
}

/// Rex UI G1: Left and Right were vertical capsule columns; they are the sidebar layout now
/// and draw no bar at all (the tabs are the sidebar's rows).
#[test]
fn left_and_right_draw_no_capsule_column() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    for p in [TabBarPosition::Left, TabBarPosition::Right] {
        h.set_settings(|s| s.tab_bar_position = p);
        let g = h.layout().groups[0].clone();
        assert!(g.bar.is_none(), "{p:?}: no bar");
        assert_eq!(
            g.body.min.x,
            h.layout().column.min.x,
            "{p:?}: the body takes the column"
        );
        assert_eq!(g.body.max.x, h.layout().column.max.x, "{p:?}");
    }
}

#[test]
fn program_plate_is_neutral_and_glyph_follows_tab_icons() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    let palette = Palette::of(t());
    for (icons, active_fg, other_fg) in [
        (TabIcons::Always, true, true),
        (TabIcons::ActiveOnly, true, false),
        (TabIcons::Never, false, false),
    ] {
        h.set_settings(|s| s.coloured_tab_icons = icons);
        let bar = h.layout().groups[0].bar.clone().unwrap();
        for c in &bar.tabs {
            assert_eq!(c.plate, palette.plate, "{icons:?}: the plate is neutral");
            let want = if (c.active && active_fg) || (!c.active && other_fg) {
                t().fg
            } else {
                t().dim
            };
            assert_eq!(
                c.glyph, want,
                "{icons:?} tab {} active={}",
                c.index, c.active
            );
        }
    }
}

/// Fix round 1: the `…` menu takes the keyboard, Esc closes it, and the keyboard goes back
/// to the pane.
#[test]
fn bar_menu_takes_the_keyboard_and_esc_closes_it() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    h.command(Command::SplitGroupRight);
    wait_sessions(&mut h, 3);
    h.resize(820.0, 600.0);
    let narrow = h
        .layout()
        .groups
        .iter()
        .filter_map(|g| g.bar.clone())
        .find(|b| b.mode == Some(ToolsMode::Overflow))
        .expect("a narrow bar");
    let session = h.core(|c| c.focused_session_now()).unwrap();
    h.click_rect(narrow.more.unwrap());
    assert!(h.has_element(support::sel(format!(
        "bar-menu-{}-close-group",
        narrow.group.0
    ))));
    let shell = h.shell();
    assert_eq!(
        h.read_entity(&shell, |s| s.keyboard_session()),
        None,
        "the menu has it"
    );
    h.keys("escape");
    assert_eq!(
        h.read_entity(&shell, |s| s.ui().menu),
        None,
        "Esc closed it"
    );
    assert!(!h.has_element(support::sel(format!(
        "bar-menu-{}-close-group",
        narrow.group.0
    ))));
    let before = h.backend().calls().len();
    h.type_text("k");
    let focused = h.core(|c| c.focused_session_now()).unwrap();
    assert_eq!(focused, session);
    assert!(h.backend().calls()[before..].contains(&Call::Write(focused, b"k".to_vec())));
}

/// A `…` menu whose overflow button goes away (the window widened) closes, and the pane gets
/// the keyboard back instead of every pane staying locked out.
#[test]
fn bar_menu_closes_when_the_bar_widens() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    h.command(Command::SplitGroupRight);
    wait_sessions(&mut h, 3);
    h.resize(820.0, 600.0);
    let narrow = h
        .layout()
        .groups
        .iter()
        .filter_map(|g| g.bar.clone())
        .find(|b| b.mode == Some(ToolsMode::Overflow))
        .expect("a narrow bar");
    h.click_rect(narrow.more.unwrap());
    let shell = h.shell();
    assert_eq!(h.read_entity(&shell, |s| s.ui().menu), Some(narrow.group));
    h.resize(2400.0, 900.0);
    let still_narrow = h
        .layout()
        .groups
        .iter()
        .filter_map(|g| g.bar.clone())
        .any(|b| b.group == narrow.group && b.more.is_some());
    assert!(!still_narrow, "the bar has room for its buttons now");
    assert_eq!(
        h.read_entity(&shell, |s| s.ui().menu),
        None,
        "the menu closed with its button"
    );
    let focused = h.core(|c| c.focused_session_now()).unwrap();
    let before = h.backend().calls().len();
    h.type_text("k");
    assert!(h.backend().calls()[before..].contains(&Call::Write(focused, b"k".to_vec())));
}

/// The sidebar's right-click menu closes when the sidebar is hidden (its own Esc and outside
/// click went with it), and the pane gets the keyboard back.
#[test]
fn sidebar_menu_closes_when_the_sidebar_hides() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.activate_window();
    assert!(h.has_element("side-head:main"), "the rig's worktree header");
    let b = h.bounds_of("side-head:main");
    let (x, y) = (
        f32::from(b.origin.x + b.size.width / 2.0),
        f32::from(b.origin.y + b.size.height / 2.0),
    );
    h.right_click(x, y);
    let shell = h.shell();
    assert!(h.read_entity(&shell, |s| s.sidebar_menu_open()));
    h.command(Command::ToggleSidebar);
    assert!(
        !h.read_entity(&shell, |s| s.sidebar_menu_open()),
        "hiding the sidebar closed its menu"
    );
    let focused = h.core(|c| c.focused_session_now()).unwrap();
    let before = h.backend().calls().len();
    h.type_text("k");
    assert!(h.backend().calls()[before..].contains(&Call::Write(focused, b"k".to_vec())));
}

// Rex (G11): the eye (Activity) / ⌘ (palette) / + (New Tab) at the right edge of the
// sidebar's title cell.

const TITLE_TOOLS: [&str; 3] = [
    "title-tool-activity",
    "title-tool-palette",
    "title-tool-new-tab",
];

fn set_sidebar(h: &mut Harness, hidden: bool) {
    if h.core(|c| c.sidebar_hidden()) != hidden {
        h.command(Command::ToggleSidebar);
    }
}

/// Every eye or ⌘ the bars and the title strip draw (by button name).
fn bar_eyes_and_launchers(h: &mut Harness) -> Vec<String> {
    h.frame()
        .buttons
        .iter()
        .map(|(n, _, _)| n.clone())
        .filter(|n| {
            (n.starts_with("bar-tool-") || n.starts_with("strip-tool-"))
                && (n.ends_with("-changes") || n.ends_with("-launcher"))
        })
        .collect()
}

#[test]
fn title_tools_at_sidebar_right_edge() {
    let mut h = Harness::with_bars();
    h.open_rig();
    let cell = h.layout().frame.title_cell;
    let want = title_tools_rects(cell, PLACED_LIGHTS_ROOM).expect("room beside the toggle");
    let frame = h.frame();
    for (name, r) in TITLE_TOOLS.iter().zip(want) {
        let (_, at, tip) = frame.button(name).unwrap_or_else(|| panic!("no {name}"));
        assert_eq!(*at, r, "{name}");
        assert!(cell.contains_rect(*at), "{name} inside the cell");
        assert!(tip.as_deref().is_some_and(|t| !t.is_empty()), "{name} tip");
    }
    // As Rex: the `+` is 8 pt inside the cell's 1 pt right rule.
    assert_eq!(want[2].max.x, cell.max.x - 1.0 - 8.0);
    let toggle = frame.button("sidebar-toggle").unwrap().1;
    assert!(want[0].min.x > toggle.max.x, "clear of the toggle");
    let tips: Vec<_> = TITLE_TOOLS
        .iter()
        .map(|n| frame.button(n).unwrap().2.clone().unwrap())
        .collect();
    assert_eq!(tips[0], "Activity ⌘.");
    assert!(tips[1].starts_with("Command Palette"), "{tips:?}");
    assert_eq!(tips[2], "New Tab ⌘T", "Rex keys: ⌘T is New Tab");
}

#[test]
fn bar_loses_eye_and_launcher_when_title_has_them() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    for p in [TabBarPosition::Above, TabBarPosition::Below] {
        h.set_settings(|s| s.tab_bar_position = p);
        assert!(h.frame().button(TITLE_TOOLS[0]).is_some(), "{p:?}");
        assert_eq!(
            bar_eyes_and_launchers(&mut h),
            Vec::<String>::new(),
            "{p:?}"
        );
        for g in h.layout().groups {
            let bar = g.bar.unwrap();
            assert!(
                !bar.tools
                    .iter()
                    .any(|t| matches!(t.action, TabAction::Changes | TabAction::Launcher)),
                "{p:?} {:?}",
                g.id
            );
        }
    }
    // The bars keep their own `+` and close-group.
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Above);
    let frame = h.frame();
    for g in group_ids(&mut h) {
        assert!(frame.button(&format!("bar-new-{}", g.0)).is_some());
        assert!(frame
            .button(&format!("bar-tool-{}-close-group", g.0))
            .is_some());
    }
    // Left draws no bars (Rex UI G1): its title cell still has the tools. Last, since Left
    // flattens the groups (Rex tabs, G20).
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Left);
    assert!(h.frame().button(TITLE_TOOLS[0]).is_some());
    assert!(h.layout().groups.iter().all(|g| g.bar.is_none()));
}

#[test]
fn hidden_sidebar_restores_bar_buttons() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    set_sidebar(&mut h, true);
    let corner = *group_ids(&mut h).last().unwrap();
    let frame = h.frame();
    for name in TITLE_TOOLS {
        assert!(frame.button(name).is_none(), "{name}");
    }
    for tool in ["changes", "launcher"] {
        assert!(
            frame
                .button(&format!("bar-tool-{}-{tool}", corner.0))
                .is_some(),
            "{tool}"
        );
    }
    // The title strip (bars Below) gets them back too.
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Below);
    assert_eq!(
        bar_eyes_and_launchers(&mut h),
        ["strip-tool-changes", "strip-tool-launcher"]
    );
    // Left (Rex §2): with the sidebar hidden only the lights and the toggle remain.
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Left);
    assert_eq!(bar_eyes_and_launchers(&mut h), Vec::<String>::new());
    for name in TITLE_TOOLS {
        assert!(h.frame().button(name).is_none(), "{name}");
    }
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Below);
    // Shown again: the title cell has them, the strip not.
    set_sidebar(&mut h, false);
    assert!(h.frame().button(TITLE_TOOLS[2]).is_some());
    assert_eq!(bar_eyes_and_launchers(&mut h), Vec::<String>::new());
}

#[test]
fn drag_region_excludes_title_tools() {
    let mut h = Harness::with_bars();
    h.open_rig();
    let cell = h.layout().frame.title_cell;
    let frame = h.frame();
    let tools: Vec<Rect> = TITLE_TOOLS
        .iter()
        .map(|n| frame.button(n).unwrap().1)
        .collect();
    for d in &frame.drag {
        for t in &tools {
            assert!(!overlaps(*d, *t), "drag {d:?} covers {t:?}");
        }
    }
    // The room between the toggle and the eye still drags the window.
    let toggle = frame.button("sidebar-toggle").unwrap().1;
    let gap = pos2((toggle.max.x + tools[0].min.x) / 2.0, cell.center().y);
    assert!(
        frame.drag.iter().any(|d| d.contains(gap)),
        "{gap:?} drags: {:?}",
        frame.drag
    );
    // So does the room right of the `+`.
    let right = pos2((tools[2].max.x + cell.max.x - 1.0) / 2.0, cell.center().y);
    assert!(frame.drag.iter().any(|d| d.contains(right)), "{right:?}");
}

/// G11: the `+` runs New Tab: a shell tab at the end of the focused group of the selected
/// worktree (no launcher).
#[test]
fn plus_opens_new_tab_in_focused_group() {
    let mut h = Harness::with_bars();
    two_groups(&mut h);
    // The second group (focused after the split), not the fallback `GroupId(1)`.
    let second = group_ids(&mut h)[1];
    assert_eq!(focused_group(&mut h), second);
    assert_ne!(second, GroupId(1));
    let before = h.core(|c| c.infos.len());
    let plus = h.button(TITLE_TOOLS[2]);
    h.click_rect(plus);
    wait_sessions(&mut h, before + 1);
    assert!(h.core(|c| c.launcher.is_none()), "no launcher");
    let (focused, last) = h.core(|c| {
        let wt = &c.layout.worktrees[c.layout.selected.as_ref().unwrap()];
        let g = wt.group(second).unwrap();
        (wt.focused, (g.active, g.tabs.len()))
    });
    assert_eq!(focused, second);
    assert_eq!(
        last.0 + 1,
        last.1,
        "the new tab is the group's last, selected"
    );
}

/// G11: ⌘ opens the command palette (the launcher), and a second click leaves it open.
#[test]
fn command_button_opens_the_palette() {
    let mut h = Harness::new();
    h.open_rig();
    let cmd = h.button(TITLE_TOOLS[1]);
    h.click_rect(cmd);
    assert!(h.core(|c| c.launcher.is_some()), "⌘ opens the palette");
}

/// G11: the eye toggles Activity mode, as ⌘. does, and sits on its plate while on.
#[test]
fn eye_toggles_activity() {
    let mut h = Harness::new();
    h.open_rig();
    let eye = h.button(TITLE_TOOLS[0]);
    h.click_rect(eye);
    assert!(h.core(|c| c.activity_mode()), "on");
    assert!(h.layout().title_tools.unwrap().tools[0].on);
    assert!(h
        .frame()
        .fills
        .iter()
        .any(|f| f.0 == "title-tool-activity-on"));
    let eye = h.button(TITLE_TOOLS[0]);
    h.click_rect(eye);
    assert!(!h.core(|c| c.activity_mode()), "off");
    assert!(!h.layout().title_tools.unwrap().tools[0].on);
}

/// G16: ⌘/ toggles the sidebar as ⌘B does.
#[test]
fn cmd_slash_toggles_the_sidebar() {
    let mut h = Harness::new();
    h.open_rig();
    h.keys("cmd-/");
    assert!(h.core(|c| c.sidebar_hidden()));
    h.keys("cmd-/");
    assert!(!h.core(|c| c.sidebar_hidden()));
    h.keys("cmd-b");
    assert!(h.core(|c| c.sidebar_hidden()), "⌘B still toggles it");
}

/// Rex UI G1: the sidebar layout (Left) is the gpui default, and Left and Right draw no tab
/// bars, no title strip and record no tab rects (the tabs are the sidebar's rows).
#[test]
fn sidebar_layout_is_the_default_and_draws_no_bars() {
    let mut h = Harness::new();
    two_groups(&mut h);
    h.command(Command::NewTab);
    wait_sessions(&mut h, 3);
    assert_eq!(
        h.core(|c| c.prefs.tab_bar_position),
        TabBarPosition::Left,
        "the default"
    );
    for p in [TabBarPosition::Left, TabBarPosition::Right] {
        h.set_settings(|s| s.tab_bar_position = p);
        let layout = h.layout();
        assert!(layout.strip.is_none(), "{p:?}: no title strip");
        assert_eq!(layout.frame.tabbar.height(), 0.0, "{p:?}: no title row");
        for g in &layout.groups {
            assert!(g.bar.is_none(), "{p:?} {:?}: no bar", g.id);
        }
        let rects = h.core(|c| c.frame().tab_rects.clone());
        assert!(
            rects
                .values()
                .all(|r| r.visible.is_empty() && r.new_plate.is_none()),
            "{p:?}: no tab rects {rects:?}"
        );
        let bars: Vec<String> = h
            .frame()
            .buttons
            .iter()
            .map(|b| b.0.clone())
            .filter(|n| n.starts_with("bar-") || n.starts_with("strip-") || n.starts_with("tab-"))
            .collect();
        assert!(bars.is_empty(), "{p:?}: {bars:?}");
    }
    // Above keeps its bars.
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Above);
    assert!(h.layout().groups.iter().all(|g| g.bar.is_some()));
}

/// Rex UI G2 / G14: in Left the panes are cards from the window top: 7 pt margins (14 at the
/// left while the sidebar is hidden), 7 pt gaps between panes and between groups, radius
/// 12, no focus outline and inactive panes at 70 %.
#[test]
fn sidebar_layout_cards_keep_rex_margins_and_gaps() {
    use twenty2nd_gpui::kit::radius::RADIUS_PANE;
    use twenty2nd_gpui::shell::groups::{CARD_GAP, CARD_GUTTER, CARD_MARGIN};
    assert_eq!((CARD_MARGIN, CARD_GAP, CARD_GUTTER), (7.0, 7.0, 14.0));
    assert_eq!(RADIUS_PANE, 12.0);
    let mut h = Harness::new();
    two_groups(&mut h);
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 3);
    for hidden in [false, true] {
        set_sidebar(&mut h, hidden);
        let layout = h.layout();
        let f = layout.frame;
        let mut panes: Vec<Rect> = h.frame().panes.iter().map(|p| p.rect).collect();
        panes.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        assert_eq!(panes.len(), 3);
        let left = if hidden { CARD_GUTTER } else { CARD_MARGIN };
        assert_eq!(panes[0].min.x, f.main.min.x + left, "hidden {hidden}");
        for p in &panes {
            assert_eq!(p.min.y, f.main.min.y + CARD_MARGIN, "from the window top");
            assert_eq!(f.main.min.y, 0.0, "no title strip over the panes");
            assert_eq!(p.max.y, f.main.max.y - CARD_MARGIN);
        }
        assert_eq!(panes[2].max.x, f.main.max.x - CARD_MARGIN);
        for w in panes.windows(2) {
            let gap = w[1].min.x - w[0].max.x;
            assert!((gap - CARD_GAP).abs() < 0.01, "gap {gap}");
        }
    }
    set_sidebar(&mut h, false);
    let frame = h.frame();
    assert!(frame.panes.iter().all(|p| p.outline.is_none()), "no ring");
    let inactive: Vec<f32> = frame
        .panes
        .iter()
        .filter(|p| !p.focused)
        .map(|p| p.level)
        .collect();
    assert!(!inactive.is_empty());
    assert!(
        inactive.iter().all(|l| (l - 0.7).abs() < 1e-6),
        "{inactive:?}"
    );
}

/// Rex UI §2: with the sidebar hidden the title cell (lights and toggle) floats over the
/// top-left card, unfilled; that card's header starts after it.
#[test]
fn hidden_sidebar_title_cell_shares_the_top_left_header() {
    let mut h = Harness::new();
    h.open_rig();
    set_sidebar(&mut h, true);
    let layout = h.layout();
    let cell = layout.frame.title_cell;
    assert!(layout.rex_frame);
    let frame = h.frame();
    assert!(
        !frame.fills.iter().any(|f| f.0 == "title-cell"),
        "the cell draws no fill over the pane"
    );
    let pane = &frame.panes[0];
    assert!(pane.rect.intersects(cell), "the cell sits over the card");
    let header = pane.header.as_ref().expect("a header");
    assert!(
        header.icon.min.x >= cell.max.x,
        "{:?} vs {cell:?}",
        header.icon
    );
    let toggle = frame.button("sidebar-toggle").unwrap().1;
    assert!(toggle.max.x <= cell.max.x);
}

/// Rex UI G2: the window drags from the sidebar's title area and from the empty margin over
/// the cards, never from a button.
#[test]
fn sidebar_layout_drags_from_the_title_area_and_the_top_margin() {
    let mut h = Harness::new();
    two_groups(&mut h);
    for hidden in [false, true] {
        set_sidebar(&mut h, hidden);
        let layout = h.layout();
        let frame = h.frame();
        let cell = layout.frame.title_cell;
        assert!(
            frame.drag.iter().any(|d| overlaps(*d, cell)),
            "hidden {hidden}: the title cell drags"
        );
        for g in &layout.groups {
            let top = g.drag_top.expect("the top margin drags");
            assert_eq!(top.min.y, 0.0);
            assert_eq!(top.max.y, g.area.min.y);
            assert!(
                frame.drag.contains(&top),
                "hidden {hidden}: the margin over {:?} drags",
                g.id
            );
        }
        for d in &frame.drag {
            for (name, r, _) in &frame.buttons {
                assert!(!overlaps(*d, *r), "drag {d:?} covers {name}");
            }
            for p in &frame.panes {
                assert!(
                    !overlaps(*d, p.rect) || overlaps(*d, cell),
                    "drag over a pane"
                );
            }
        }
    }
}
