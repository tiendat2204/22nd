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
//! **Rex layout (Rex UI G1 / G2 / G14 / G20):** with the tabs Left or Right (the sidebar
//! layout) no group draws a tab bar: the tabs are the sidebar's rows. A worktree has one tab
//! list there (Rex tabs, `workspace::rex_tabs`): one region shows the selected tab, never one
//! per saved group, and no group divider is drawn. On the Mac there is no title strip
//! either: the main column runs from the window top, the title cell (traffic lights, toggle,
//! eye / ⌘ / +) lives only over the sidebar, and the panes are cards
//! [`CARD_MARGIN`] inside the column ([`CARD_GUTTER`] at the left while the sidebar is
//! hidden), [`CARD_GAP`] apart. While the sidebar is hidden the title cell floats over the
//! top-left pane, whose header then starts after it (§2). Above and Below keep their bars.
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
use twenty2nd_core::workspace::panes::{Dir, PaneId, DIVIDER};
use twenty2nd_core::workspace::spawn::is_provisional;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{LAYOUT_CARD_GAP, LAYOUT_CARD_GUTTER, LAYOUT_CARD_MARGIN};
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use super::header::{plan_header, HeaderPlan};
use super::tab_bar::{plan_bar, plan_strip, BarOpts, BarPlan, StripPlan};
use super::UiState;
use crate::tab_status::{tab_status, TabStatus};
use crate::title_tools::{self, TitleTools};

/// Rex layout: from the window edge (or the sidebar) to the pane cards.
pub const CARD_MARGIN: f32 = LAYOUT_CARD_MARGIN;
/// Rex layout: between two pane cards' outlines.
pub const CARD_GAP: f32 = LAYOUT_CARD_GAP;
/// Rex layout: the cards' left margin while the sidebar is hidden (the title cell's lights
/// sit over the top-left card).
pub const CARD_GUTTER: f32 = LAYOUT_CARD_GUTTER;

/// The sidebar layout (Rex's Left): the tabs live in the sidebar and no group draws a bar.
pub fn sidebar_layout(position: TabBarPosition) -> bool {
    matches!(position, TabBarPosition::Left | TabBarPosition::Right)
}

/// Rex layout: where group `body`'s panes go. Along the `column`'s outer edges the cards keep
/// [`CARD_MARGIN`] (`left` at the left edge); an edge that meets another group has none, the
/// group divider is the gap there.
pub fn card_area(body: Rect, column: Rect, left: f32) -> Rect {
    let on = |edge: f32, of_column: f32, margin: f32| {
        if (edge - of_column).abs() <= 0.5 {
            margin
        } else {
            0.0
        }
    };
    let min = pos2(
        body.min.x + on(body.min.x, column.min.x, left),
        body.min.y + on(body.min.y, column.min.y, CARD_MARGIN),
    );
    let max = pos2(
        body.max.x - on(body.max.x, column.max.x, CARD_MARGIN),
        body.max.y - on(body.max.y, column.max.y, CARD_MARGIN),
    );
    Rect::from_min_max(min, pos2(max.x.max(min.x), max.y.max(min.y)))
}

/// Rex layout: a card laid out by core geometry (its splits and group dividers are
/// [`DIVIDER`] wide) grown into the dividers on its inner edges, so two cards sit
/// [`CARD_GAP`] apart. `cards` is the area all the cards share; edges on it stay.
pub fn card_rect(rect: Rect, cards: Rect) -> Rect {
    let grow = ((DIVIDER - CARD_GAP) / 2.0).max(0.0);
    let inner = |edge: f32, outer: f32| {
        if (edge - outer).abs() <= 0.5 {
            0.0
        } else {
            grow
        }
    };
    Rect::from_min_max(
        pos2(
            rect.min.x - inner(rect.min.x, cards.min.x),
            rect.min.y - inner(rect.min.y, cards.min.y),
        ),
        pos2(
            rect.max.x + inner(rect.max.x, cards.max.x),
            rect.max.y + inner(rect.max.y, cards.max.y),
        ),
    )
}

/// The margin between a group's `body` top and its cards' `area`, after the title `cell`
/// when that floats over it.
fn top_margin(body: Rect, area: Rect, cell: Option<Rect>) -> Rect {
    let mut top = Rect::from_min_max(body.min, pos2(body.max.x, area.min.y));
    if let Some(cell) = cell.filter(|c| c.intersects(top)) {
        top.min.x = cell.max.x.min(top.max.x);
    }
    top
}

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
    /// Rex layout on the Mac: the margin over its cards at the window's top edge, which drags
    /// the window (no title strip is there any more); it stops short of a floating title cell.
    pub drag_top: Option<Rect>,
}

/// The whole frame's layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub frame: FrameLayout,
    pub sidebar_hidden: bool,
    /// Rex layout on the Mac (G2): no title strip; the title cell is the sidebar's top, or
    /// floats over the top-left card while the sidebar is hidden.
    pub rex_frame: bool,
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
    // Rex UI G1 / G2: the sidebar layout draws no bars, and on the Mac no title strip.
    let rex = sidebar_layout(prefs.tab_bar_position);
    let rex_frame = rex && input.platform == Platform::Mac;
    let strip_h = if rex_frame {
        0.0
    } else {
        title_strip_height(prefs.tab_bar_behaviour, hidden)
    };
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
    } else if rex_frame {
        let top = Rect::from_min_max(frame.main.min, pos2(frame.main.max.x, frame.main.min.y));
        (None, top)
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
        // Rex tabs (G20, §11.3): one tab list per worktree, so one terminal region. The core
        // flattens saved groups on its tick; until it has, only the focused group draws.
        Some(wt) if rex => (vec![(wt.focused_group().id, column)], 1),
        Some(wt) => (wt.rects(column), wt.group_count()),
        None => (vec![(GroupId(1), column)], 1),
    };
    let hidden_bars = rex || prefs.tab_bar_behaviour == Visibility::Hidden;
    // Rex layout: the cards' margins, the area they share, and the title cell floating over
    // the top-left card while the sidebar is hidden.
    let card_left = if rex_frame && hidden {
        CARD_GUTTER
    } else {
        CARD_MARGIN
    };
    let cards = rex.then(|| card_area(column, column, card_left));
    let floating_cell = (rex_frame && hidden).then_some(frame.title_cell);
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
                // Left / Right are the sidebar layout now: no group draws a vertical bar.
                vertical: false,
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
        let area = if rex {
            card_area(body, column, card_left)
        } else {
            pane_area(body, column, bar)
        };
        let rex_cards = cards.map(|c| (c, floating_cell));
        let content = body_content(core, input, id, focused, area, rex_cards, ui);
        geoms.push(GroupGeom {
            id,
            bar,
            body,
            tabs: bar_plan
                .as_ref()
                .map(|b| b.visible.clone())
                .unwrap_or_default(),
            count,
            vertical: false,
        });
        groups.push(GroupPlan {
            id,
            focused,
            bar: bar_plan,
            body,
            area,
            content,
            drag_top: (rex_frame && body.min.y <= column.min.y + 0.5)
                .then(|| top_margin(body, area, floating_cell))
                .filter(|r| r.is_positive()),
        });
    }
    let cache = core.frame_mut();
    cache.group_bodies = geoms.iter().map(|g| (g.id, g.body)).collect();
    cache.group_bars = geoms.iter().map(|g| (g.id, g.bar)).collect();
    cache.pane_areas = groups.iter().map(|g| (g.id, g.area)).collect();
    let dividers = wt
        .as_ref()
        .filter(|_| !rex)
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
        rex_frame,
        strip,
        column,
        groups,
        dividers,
        title_tools,
    }
}

/// Group `group`'s body: the empty state, or its active tab's panes. `rex`: the Rex layout's
/// card area (see [`card_rect`]) and the title cell floating over the top-left card.
fn body_content(
    core: &mut WorkspaceCore,
    input: &LayoutInput,
    group: GroupId,
    group_focused: bool,
    area: Rect,
    rex: Option<(Rect, Option<Rect>)>,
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
        let rect = rex.map_or(rect, |(cards, _)| card_rect(rect, cards));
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
        // Rex §2: the title cell over this header (sidebar hidden): the header starts after it.
        let head_room = match rex.and_then(|(_, cell)| cell) {
            Some(cell) if cell.intersects(head) => Rect::from_min_max(
                pos2(cell.max.x.max(head.min.x).min(head.max.x), head.min.y),
                head.max,
            ),
            _ => head,
        };
        let header = show_head.then(|| {
            plan_header(
                core,
                head_room,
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
