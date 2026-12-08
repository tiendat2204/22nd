//! The frame's layout pass, before anything is drawn: the window frame (`frame_layout_room`),
//! the title row or strip, the selected worktree's tab groups (each a bar beside its body, at
//! the tab bar position; none while the bars are hidden), their panes and the dividers. It
//! reads the core and writes its [`FrameCache`] (the groups area, each bar's rects whole,
//! bodies, bars and pane areas), exactly what egui's `groups_ui` records. Geometry and texts
//! only: [`super::Shell`]'s render turns the plan into elements.
//!
//! **The cache is written during `render`** (this pass is the layout: every rect comes from
//! core geometry and elements are placed absolutely). It is only as fresh as the last render
//! of the shell: if the shell, or a subtree that runs this pass, were ever drawn through
//! `.cached()`, a reused frame would leave the cache stale. Keep the shell uncached, or move
//! the writes to a prepaint that runs every frame.
//!
//! The group layout follows spike 4 (each group laid out by core geometry, absolutely placed);
//! no Zed workspace code is used.

use std::collections::HashMap;

use twenty2nd_core::commands::Platform;
use twenty2nd_core::geom::{pos2, Rect};
use twenty2nd_core::models::frame::{
    frame_layout_room, title_strip_height, FrameLayout, PLACED_LIGHTS_ROOM,
};
use twenty2nd_core::models::group_geom::{bar_and_body, divider_hit, pane_area, GroupGeom};
use twenty2nd_core::models::measure::Measure;
use twenty2nd_core::models::tabs::{BarFocus, TabBarRects, TabInfo, TitleButtons};
use twenty2nd_core::prefs::settings::{TabBarPosition, Visibility};
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_core::workspace::models::pane_metrics;
use twenty2nd_core::workspace::panes::{Dir, PaneId};
use twenty2nd_core::workspace::spawn::is_provisional;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::theme::t;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use super::header::{plan_header, HeaderPlan};
use super::tab_bar::{plan_bar, plan_strip, BarOpts, BarPlan, StripPlan};
use super::UiState;
use crate::tab_status::{tab_status, TabStatus};
use crate::title_tools::{self, TitleTools};

/// One divider's drag: which split it moves and the area that split divides.
#[derive(Debug, Clone, PartialEq)]
pub enum DividerKind {
    /// Between groups (the selected worktree's group tree).
    Group { path: Vec<bool>, area: Option<Rect> },
    /// Between panes of group `group`'s active tab.
    Pane {
        group: GroupId,
        path: Vec<bool>,
        area: Option<Rect>,
    },
}

/// A divider: its drag strip (the gap and a little either side), its direction and its split.
#[derive(Debug, Clone, PartialEq)]
pub struct DividerPlan {
    pub hit: Rect,
    pub dir: Dir,
    pub kind: DividerKind,
}

/// One pane of a group's active tab.
#[derive(Debug, Clone, PartialEq)]
pub struct PanePlan {
    pub pane: PaneId,
    pub session: SessionId,
    /// The rounded card.
    pub rect: Rect,
    /// Where the terminal draws (the card under its header row).
    pub body: Rect,
    /// This pane has the keyboard focus (its group's focused pane, in the focused group).
    pub focused: bool,
    pub fill: Rgba,
    /// How strongly its text shows (1.0 when focused; the dimming setting otherwise).
    pub level: f32,
    /// The grid's inset (the pane style).
    pub pad: f32,
    /// The header, when it shows this frame (Hidden never; OnHover while hovered).
    pub header: Option<HeaderPlan>,
    /// The header's row (kept while OnHover hides it, so the grid never resizes).
    pub head: Rect,
    /// The shell is still starting (a placeholder id): "starting…".
    pub provisional: bool,
}

/// What a group's body shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// The active tab's panes and the dividers between them.
    Panes(Vec<PanePlan>, Vec<DividerPlan>),
    /// The empty state card with its hint.
    Empty(&'static str),
}

/// One tab group.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupPlan {
    pub id: GroupId,
    pub focused: bool,
    /// Its tab bar (`None` while the bars are hidden).
    pub bar: Option<BarPlan>,
    pub body: Rect,
    /// Where its panes go (the body inside the gap).
    pub area: Rect,
    pub content: Body,
}

/// The whole frame's layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub frame: FrameLayout,
    pub sidebar_hidden: bool,
    /// The title strip over the main column while the bars are not the title row.
    pub strip: Option<StripPlan>,
    /// The column the groups share.
    pub column: Rect,
    pub groups: Vec<GroupPlan>,
    pub dividers: Vec<DividerPlan>,
    /// The eye (Activity) / ⌘ (palette) / + (New Tab) at the title cell's right edge (G11);
    /// while `Some`, no bar or strip draws an eye or ⌘.
    pub title_tools: Option<TitleTools>,
}

/// What the layout needs besides the core.
pub struct LayoutInput<'a> {
    pub window: Rect,
    pub platform: Platform,
    pub measure: &'a dyn Measure,
    /// The frontend's clock (seconds, `core.clock`) and the wall clock, for the run age.
    pub now: f64,
    pub now_unix: u64,
}

/// Lay out the frame and record it in the core's frame cache.
pub fn plan(core: &mut WorkspaceCore, input: &LayoutInput, ui: &mut UiState) -> Layout {
    let prefs = core.prefs;
    let hidden = core.sidebar_hidden();
    let strip_h = title_strip_height(prefs.tab_bar_behaviour, hidden);
    // The window places the traffic lights itself (`PLACED_LIGHTS_ORIGIN`): their room.
    let frame = frame_layout_room(
        input.window,
        input.platform,
        hidden,
        strip_h,
        PLACED_LIGHTS_ROOM,
    );
    core.frame_mut().frame = frame;
    core.frame_mut().panes_area = frame.main;
    let title_row = core.bars_in_title_row();
    let changes_dot = core.changes_dot();
    // The selected worktree (none while an epoch is pending): its focused group gets the
    // title cell's `+` and the bars' focus.
    let wt = core
        .layout
        .selected
        .as_ref()
        .and_then(|s| core.layout.worktrees.get(s))
        .filter(|_| !core.epoch_pending)
        .cloned();
    let focused_group = wt.as_ref().map_or(GroupId(1), |w| w.focused);
    let (activity, unseen) = (core.activity_mode(), core.activity_dot());
    let title_tools = title_tools::plan(&frame, input.platform, hidden, activity, unseen);
    // The title cell's tools replace the bars' (and the strip's) eye and ⌘.
    let title_buttons = title_tools
        .is_none()
        .then_some(TitleButtons { changes_dot });
    let (strip, bar_row) = if title_row {
        (None, frame.tabbar)
    } else {
        let strip = plan_strip(
            frame.tabbar,
            prefs.tab_bar_behaviour,
            title_buttons,
            input.platform,
        );
        let top = Rect::from_min_max(frame.main.min, pos2(frame.main.max.x, frame.main.min.y));
        (Some(strip), top)
    };
    let column = bar_row.union(frame.main);
    core.frame_mut().groups_area = column;

    let (rects, n) = match &wt {
        Some(wt) => (wt.rects(column), wt.group_count()),
        None => (vec![(GroupId(1), column)], 1),
    };
    let hidden_bars = prefs.tab_bar_behaviour == Visibility::Hidden;
    let vertical = matches!(
        prefs.tab_bar_position,
        TabBarPosition::Left | TabBarPosition::Right
    );
    let mut groups = Vec::new();
    let mut geoms = Vec::new();
    for (id, rect) in rects {
        let (mut bar, body) = if hidden_bars {
            (Rect::NOTHING, rect)
        } else {
            bar_and_body(rect, prefs.tab_bar_position)
        };
        let top_row = title_row && bar.min.y <= column.min.y + 0.5;
        if top_row {
            // The title cell (traffic lights, toggle) holds the top row's left end while the
            // sidebar is hidden: the bar starts after it.
            bar.min.x = bar.min.x.max(bar_row.min.x).min(bar.max.x);
        }
        let corner = top_row && bar.max.x >= column.max.x - 0.5;
        let focused = id == focused_group;
        let group = wt.as_ref().and_then(|w| w.group(id));
        let (infos, active): (Vec<TabInfo>, usize) = match group {
            Some(g) => (g.tabs.iter().map(|t| core.tab_info(t)).collect(), g.active),
            None => (Vec::new(), 0),
        };
        // G1: each tab's blocked message, progress and whether it holds the watched pane.
        let status: Vec<TabStatus> = group.map_or_else(Vec::new, |g| {
            let watched = core.focused_session_now();
            g.tabs
                .iter()
                .zip(&infos)
                .map(|(t, i)| tab_status(core, t, i.status, watched))
                .collect()
        });
        let count = infos.len();
        let bar_plan = (!hidden_bars).then(|| {
            let opts = BarOpts {
                group: id,
                close_plate: n > 1,
                title_buttons: title_buttons.filter(|_| corner),
                platform: input.platform,
                drag_window: top_row,
                focus: match (n, focused) {
                    (0 | 1, _) => BarFocus::Only,
                    (_, true) => BarFocus::Focused,
                    (_, false) => BarFocus::Unfocused,
                },
                show_status: prefs.status_on_tabs,
                icons: prefs.coloured_tab_icons,
                vertical,
                shown: match prefs.tab_bar_behaviour {
                    Visibility::Always => true,
                    Visibility::Hidden => false,
                    // gpui reports no hover while a drag is live: a hover-only bar shows
                    // during a tab drag (as egui with a `TabDrag` payload).
                    Visibility::OnHover => ui.hover_bar == Some(id) || ui.tab_drag,
                },
                tab_drag: !core.epoch_pending,
            };
            plan_bar(
                bar,
                &infos,
                &status,
                active,
                &opts,
                input.measure,
                ui.offset(id),
            )
        });
        // Each drawn bar's rects replace its entry as a whole; a hidden bar records none.
        let rects = bar_plan
            .as_ref()
            .map_or_else(TabBarRects::default, |b| TabBarRects {
                visible: b.visible.clone(),
                new_plate: b.new_plate,
            });
        core.frame_mut().tab_rects.insert(id, rects);
        let area = pane_area(body, column, bar);
        let content = body_content(core, input, id, focused, area, ui);
        geoms.push(GroupGeom {
            id,
            bar,
            body,
            tabs: bar_plan
                .as_ref()
                .map(|b| b.visible.clone())
                .unwrap_or_default(),
            count,
            vertical: vertical && !hidden_bars,
        });
        groups.push(GroupPlan {
            id,
            focused,
            bar: bar_plan,
            body,
            area,
            content,
        });
    }
    let cache = core.frame_mut();
    cache.group_bodies = geoms.iter().map(|g| (g.id, g.body)).collect();
    cache.group_bars = geoms.iter().map(|g| (g.id, g.bar)).collect();
    cache.pane_areas = groups.iter().map(|g| (g.id, g.area)).collect();
    let dividers = wt
        .as_ref()
        .map(|wt| {
            wt.dividers(column)
                .into_iter()
                .map(|(path, div, dir)| DividerPlan {
                    hit: divider_hit(div, dir),
                    dir,
                    kind: DividerKind::Group {
                        area: wt.split_area(&path, column),
                        path,
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    ui.geoms = geoms;
    Layout {
        frame,
        sidebar_hidden: hidden,
        strip,
        column,
        groups,
        dividers,
        title_tools,
    }
}

/// Group `group`'s body: the empty state, or its active tab's panes.
fn body_content(
    core: &mut WorkspaceCore,
    input: &LayoutInput,
    group: GroupId,
    group_focused: bool,
    area: Rect,
    ui: &UiState,
) -> Body {
    if core.epoch_pending {
        // No session id is safe to draw, resize or scroll until the epoch is known.
        return Body::Empty("reconnecting…");
    }
    let Some(sel) = core.layout.selected.clone() else {
        return Body::Empty("⌘O add a repo");
    };
    let Some(tab) = core
        .layout
        .worktrees
        .get(&sel)
        .and_then(|w| w.group(group))
        .and_then(|g| g.tabs.get(g.active))
        .cloned()
    else {
        return Body::Empty("⌘T new tab");
    };
    let prefs = core.prefs;
    let metrics = pane_metrics(prefs.pane_style);
    let zoomable = tab.leaves().len() > 1;
    let leaves: HashMap<PaneId, SessionId> = tab.leaves().into_iter().collect();
    let theme = t();
    let mut panes = Vec::new();
    for (pane, rect) in tab.layout(area) {
        let Some(&session) = leaves.get(&pane) else {
            continue;
        };
        let focused = pane == tab.focused && group_focused;
        let fill = if focused {
            theme.pane
        } else {
            theme.pane_inactive
        };
        let head_h = if prefs.pane_header == Visibility::Hidden {
            0.0
        } else {
            metrics.header_h
        };
        let head = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + head_h));
        let body = Rect::from_min_max(pos2(rect.min.x, head.max.y), rect.max);
        let show_head = match prefs.pane_header {
            Visibility::Always => true,
            Visibility::OnHover => ui.hover_pane == Some(pane),
            Visibility::Hidden => false,
        };
        let header = show_head.then(|| {
            plan_header(
                core,
                head,
                session,
                focused,
                (tab.zoomed == Some(pane), zoomable),
                input,
            )
        });
        let level = if focused { 1.0 } else { prefs.dim_level(theme) };
        panes.push(PanePlan {
            pane,
            session,
            rect,
            body,
            focused,
            fill,
            level,
            pad: metrics.pad,
            header,
            head,
            provisional: is_provisional(session),
        });
    }
    // A zoomed tab has no dividers.
    let dividers = if tab.zoomed.is_some() {
        Vec::new()
    } else {
        tab.dividers(area)
            .into_iter()
            .map(|(path, div, dir)| DividerPlan {
                hit: divider_hit(div, dir),
                dir,
                kind: DividerKind::Pane {
                    group,
                    area: tab.split_area(&path, area),
                    path,
                },
            })
            .collect()
    };
    Body::Panes(panes, dividers)
}
