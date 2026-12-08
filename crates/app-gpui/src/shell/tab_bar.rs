//! A group's tab bar and the title strip, laid out by core's tab model: [`Plan`] for a
//! horizontal bar (tabs at their natural widths, shrinking to `MIN_TAB_W` and then scrolling;
//! the `+` plate after them; the bar's buttons at the right end as icons or a `…` menu) and
//! [`VPlan`] for a Left / Right column (capsules stacked, the `+` and the buttons in a footer
//! row). "Show on hover" keeps the room and draws only the title buttons until hovered.
//!
//! The capsule follows spike 2 (30 pt high, radius 15, an icon square, the ellipsised title,
//! the status mark, close on hover). Colour only where it carries meaning (decision 11): the
//! program plate is the neutral [`Palette::plate`] and its glyph is monochrome, `fg` or `dim`
//! by the "Coloured tab icons" setting (Always: `fg` everywhere; Active only: `fg` on the
//! active tab; Never: `dim`); the capsule stays neutral; the status mark keeps its colour.
//!
//! Program status (G1, [`crate::tab_status`]): while a tab is Waiting on a program that said
//! why, its title is that message, ellipsised, in the subtitle colour `dim` (`fg` under the
//! pointer); a Running program's progress is a static pie; the watched pane's tab has a still
//! mark (spinner frames only for the tabs not being looked at).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    ScrollDelta, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::commands::Platform;
use twenty2nd_core::geom::{pos2, vec2, Rect};
// Rex keys (batch 2): the gpui bars name ⇧⌘P for the launcher, not egui's ⌘T.
use twenty2nd_core::models::controls::{
    close_action, palette_bar_tools as bar_tools, palette_new_tab_tool as new_tab_tool, spec,
    Action, Tool, Variant, CLOSE_TAB_TIP, GROUP_MENU_TIP, PALETTE_NEW_TAB_TIP as NEW_TAB_TIP,
};
use twenty2nd_core::models::measure::{fit_width, Measure, TextStyle};
use twenty2nd_core::models::tabs::{
    capsule_mark, natural_w, tools_mode, tools_w, BarFocus, CapsuleLayout, Plan, Program,
    TabAction, TabDrag, TabInfo, TitleButtons, ToolsMode, VPlan, ACCENT_H, CELL_PAD, DOT_D,
    DOT_INSET, MIN_TAB_W, OVERFLOW_W, TOOL, TOOL_GAP, TOOL_PAD,
};
use twenty2nd_core::prefs::settings::{TabIcons, Visibility};
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::logos::Logo;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::tokens::{COLOR_DESTRUCTIVE, PLATE_ICON_ONLY};
use twenty2nd_design::Rgba;

use super::dnd::DraggedTab;
use super::{place, Act, Intent, Recorder};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::radius::RADIUS_SM;
use crate::kit::status_mark::still_mark;
use crate::kit::{icon, logo::logo, status_mark};
use crate::palette::Palette;
use crate::tab_status::TabStatus;
use crate::title_drag::drag_area;

/// The logo inside a capsule's icon square.
const LOGO: f32 = 14.0;
/// The capsule title's size (egui's `fonts::body`).
const TITLE_SIZE: f32 = 13.0;

/// How a bar is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarOpts {
    pub group: GroupId,
    /// A close-group button (more than one group).
    pub close_plate: bool,
    /// The eye and ⌘ (the title row's top-right bar).
    pub title_buttons: Option<TitleButtons>,
    pub platform: Platform,
    /// The empty strip drags the window (bars in the title row).
    pub drag_window: bool,
    pub focus: BarFocus,
    pub show_status: bool,
    pub icons: TabIcons,
    pub vertical: bool,
    /// The tabs show (Always, or OnHover while hovered); else only the title buttons.
    pub shown: bool,
    /// Its tabs can be dragged (not while the epoch is unknown, as egui's `drag_source`).
    pub tab_drag: bool,
}

/// One tab's capsule as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct TabCell {
    pub index: usize,
    /// The capsule's parts (at the current scroll).
    pub layout: CapsuleLayout,
    /// The clickable, visible part of its slot.
    pub visible: Rect,
    /// The title as cut to fit, and the whole one (its tooltip when cut): the blocked
    /// message while [`TabCell::blocked`].
    pub title: String,
    pub full: String,
    /// The tab's own title (what a drag carries).
    pub label: String,
    /// The title is a blocked program's message (G1).
    pub blocked: bool,
    /// A Running program's progress: the mark is the pie.
    pub progress: Option<u8>,
    /// The tab holds the watched pane: its mark stands still.
    pub still: bool,
    /// The tab is muted (E2): a small struck bell before the title.
    pub muted: bool,
    /// The tab's key (its first pane's id): what a drag carries.
    pub key: u64,
    pub program: Program,
    pub active: bool,
    pub mark: Option<MarkKind>,
    /// The neutral plate and the glyph's emphasis.
    pub plate: Rgba,
    pub glyph: Rgba,
    pub fill: Rgba,
    pub text: Rgba,
    pub raised: bool,
    /// Its close plate's action, when the plate fits in the strip.
    pub close: Option<Action>,
}

impl TabCell {
    /// The capsule's tooltip: the whole title when it is cut; a blocked message (up to 2048
    /// characters) is cut by `tab_status::tooltip_text`, like the sidebar's.
    pub fn tip(&self) -> Option<String> {
        if self.title == self.full {
            None
        } else if self.blocked {
            Some(crate::tab_status::tooltip_text(std::slice::from_ref(
                &self.full,
            )))
        } else {
            Some(self.full.clone())
        }
    }
}

/// A bar's plan.
#[derive(Debug, Clone, PartialEq)]
pub struct BarPlan {
    pub group: GroupId,
    pub rect: Rect,
    pub vertical: bool,
    pub shown: bool,
    /// Its tabs start drags ([`BarOpts::tab_drag`]).
    pub tab_drag: bool,
    pub focus: BarFocus,
    pub viewport: Rect,
    pub tabs: Vec<TabCell>,
    /// (index, visible rect) of every tab shown: `TabBarRects::visible`.
    pub visible: Vec<(usize, Rect)>,
    /// The `+` plate (`TabBarRects::new_plate`: what the launcher hangs under).
    pub new_plate: Option<Rect>,
    /// The bar's buttons and where they sit: icons, or the `…` menu that holds them.
    pub tools: Vec<Tool>,
    pub tools_at: Vec<Rect>,
    pub mode: Option<ToolsMode>,
    /// The `…` plate.
    pub more: Option<Rect>,
    /// Plain room that drags the window.
    pub drag: Vec<Rect>,
    pub count: usize,
    /// The strip's scroll: offset now, and how far it can go.
    pub offset: f32,
    pub max_offset: f32,
    pub footer: Option<Rect>,
}

/// A bar's scroll state: the offset and what was active when it last followed the active tab.
pub type Scroll = (f32, Option<(usize, usize)>);

fn glyph_on(icons: TabIcons, active: bool) -> bool {
    match icons {
        TabIcons::Always => true,
        TabIcons::ActiveOnly => active,
        TabIcons::Never => false,
    }
}

/// The program glyph's emphasis (decision 11: emphasis, never colour).
pub fn glyph_color(icons: TabIcons, active: bool) -> Rgba {
    let p = Palette::of(t());
    if glyph_on(icons, active) {
        p.glyph_on
    } else {
        p.glyph
    }
}

#[allow(clippy::too_many_arguments)]
fn cell(
    i: usize,
    info: &TabInfo,
    tab: Rect,
    vis: Rect,
    viewport: Rect,
    active: bool,
    opts: &BarOpts,
    m: &dyn Measure,
    status: &TabStatus,
) -> TabCell {
    let theme = t();
    let mark = capsule_mark(info.status, opts.show_status);
    let layout = CapsuleLayout::new(tab, mark.is_some());
    let full = shown_title(info, status);
    let room = layout.title.width() - if status.muted { MUTE_W } else { 0.0 };
    let title = fit_width(m, &measured(full), TextStyle::Body, room.max(0.0));
    let (fill, text, raised) = if active {
        (theme.card, theme.fg, opts.focus != BarFocus::Unfocused)
    } else {
        (theme.surface, theme.dim, false)
    };
    let blocked = status.msg.is_some();
    // The message is a subtitle (decision 11): `dim` on the active capsule too.
    let text = if blocked { theme.dim } else { text };
    TabCell {
        index: i,
        layout,
        visible: vis,
        title,
        full: full.to_owned(),
        label: info.title.clone(),
        blocked,
        progress: status.progress.filter(|_| mark == Some(MarkKind::Running)),
        still: status.still,
        muted: status.muted,
        key: info.key,
        program: info.program,
        active,
        mark,
        plate: Palette::of(theme).plate,
        glyph: glyph_color(opts.icons, active),
        fill,
        text,
        raised,
        close: viewport
            .contains_rect(layout.close)
            .then(|| close_action(info)),
    }
}

/// What a capsule's title says: the blocked message, else the tab's title (G1).
fn shown_title<'a>(info: &'a TabInfo, status: &'a TabStatus) -> &'a str {
    status.msg.as_deref().unwrap_or(&info.title)
}

/// The longest blocked message measured or cut for a capsule, in characters: a message can be
/// 2048, and the capsule shows a few dozen at most (`MAX_CAP_W`).
pub const MSG_MEASURE_MAX: usize = 200;

/// `title` cut to [`MSG_MEASURE_MAX`] characters before it is measured.
fn measured(title: &str) -> std::borrow::Cow<'_, str> {
    match title.char_indices().nth(MSG_MEASURE_MAX) {
        Some((at, _)) => std::borrow::Cow::Owned(format!("{}…", &title[..at])),
        None => std::borrow::Cow::Borrowed(title),
    }
}

/// Tab `i`'s status extras (none when the caller has fewer).
fn status_of(status: &[TabStatus], i: usize) -> &TabStatus {
    static NONE: TabStatus = TabStatus {
        msg: None,
        progress: None,
        still: false,
        muted: false,
    };
    status.get(i).unwrap_or(&NONE)
}

/// Lay out a bar in `rect` for `tabs` (the active one `active`; `status[i]` is tab `i`'s
/// program status, [`crate::tab_status::tab_status`]), scrolled by `scroll` (kept following
/// the active tab, as egui).
pub fn plan_bar(
    rect: Rect,
    tabs: &[TabInfo],
    status: &[TabStatus],
    active: usize,
    opts: &BarOpts,
    m: &dyn Measure,
    scroll: &mut Scroll,
) -> BarPlan {
    let mut tools = bar_tools(opts.close_plate, opts.title_buttons, opts.platform);
    let mut plan = BarPlan {
        group: opts.group,
        rect,
        vertical: opts.vertical,
        shown: opts.shown,
        tab_drag: opts.tab_drag,
        focus: opts.focus,
        viewport: rect,
        tabs: Vec::new(),
        visible: Vec::new(),
        new_plate: None,
        tools: Vec::new(),
        tools_at: Vec::new(),
        mode: None,
        more: None,
        drag: Vec::new(),
        count: tabs.len(),
        offset: 0.0,
        max_offset: 0.0,
        footer: None,
    };
    if !opts.shown {
        // Idle: the title row's eye and ⌘ stay; the rest of the room drags the window.
        tools.retain(|t| matches!(t.action, TabAction::Changes | TabAction::Launcher));
        let w = tools_w(tools.len());
        let tools_rect = (!opts.vertical && !tools.is_empty() && w <= rect.width())
            .then(|| Rect::from_min_max(pos2(rect.max.x - w, rect.min.y), rect.max));
        let free = Rect::from_min_max(
            rect.min,
            pos2(tools_rect.map_or(rect.max.x, |r| r.min.x), rect.max.y),
        );
        if opts.drag_window && free.is_positive() {
            plan.drag.push(free);
        }
        if let Some(r) = tools_rect {
            place_icons(&mut plan, r, w, tools);
        }
        return plan;
    }
    if opts.vertical {
        plan_vertical(
            &mut plan, rect, tabs, status, active, opts, m, scroll, tools,
        );
        return plan;
    }
    let natural: Vec<f32> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            natural_w(
                m.width(
                    &measured(shown_title(t, status_of(status, i))),
                    TextStyle::Body,
                ),
                capsule_mark(t.status, opts.show_status).is_some(),
            )
        })
        .collect();
    let bar_w = rect.width();
    let new_w = PLATE_ICON_ONLY + 2.0 * CELL_PAD;
    // When `+` and `…` together would leave less than a tab's minimum, `+` joins the menu.
    let merge_new = !tools.is_empty() && bar_w - new_w - OVERFLOW_W < MIN_TAB_W;
    let (mode, w) = if merge_new {
        tools.insert(0, new_tab_tool());
        (ToolsMode::Overflow, OVERFLOW_W)
    } else {
        tools_mode(bar_w, new_w, tools.len()).unwrap_or((ToolsMode::Icons, 0.0))
    };
    let p = Plan::new(rect, &natural, w, 0.0, !merge_new);
    let mut offset = scroll.0.clamp(0.0, p.max_offset());
    if scroll.1 != Some((active, tabs.len())) {
        offset = p.reveal(active, offset);
    }
    *scroll = (offset, Some((active, tabs.len())));
    plan.viewport = p.viewport;
    plan.offset = offset;
    plan.max_offset = p.max_offset();
    for (i, info) in tabs.iter().enumerate() {
        let Some((tab, vis)) = p.visible_tab(i, offset) else {
            continue;
        };
        plan.visible.push((i, vis));
        let st = status_of(status, i);
        plan.tabs.push(cell(
            i,
            info,
            tab,
            vis,
            p.viewport,
            i == active,
            opts,
            m,
            st,
        ));
    }
    let after_tabs = p.new.map_or(p.viewport.max.x, |n| n.min.x);
    if let Some(new) = p.new {
        plan.new_plate = Some(new.shrink2(vec2(CELL_PAD, 0.0)));
    }
    let fill_start = p.new.map_or(after_tabs, |n| n.max.x);
    let fill_end = p.tools.map_or(rect.max.x, |t| t.min.x);
    let fill = Rect::from_min_max(pos2(fill_start, rect.min.y), pos2(fill_end, rect.max.y));
    if fill.width() > 0.0 && opts.drag_window {
        plan.drag.push(fill);
    }
    if let Some(tr) = p.tools {
        if mode == ToolsMode::Overflow {
            plan.mode = Some(mode);
            plan.more = Some(tr.shrink2(vec2(10.0, 0.0)));
            plan.tools = tools;
        } else {
            place_icons(&mut plan, tr, w, tools);
        }
    }
    plan
}

/// The buttons as icons, right-aligned in `r` (`w` wide with its padding).
fn place_icons(plan: &mut BarPlan, r: Rect, w: f32, tools: Vec<Tool>) {
    let cy = r.center().y;
    let mut x = r.max.x - w + TOOL_PAD;
    for _ in &tools {
        plan.tools_at.push(Rect::from_min_size(
            pos2(x, cy - TOOL / 2.0),
            vec2(TOOL, TOOL),
        ));
        x += TOOL + TOOL_GAP;
    }
    plan.mode = Some(ToolsMode::Icons);
    plan.tools = tools;
}

#[allow(clippy::too_many_arguments)]
fn plan_vertical(
    plan: &mut BarPlan,
    rect: Rect,
    tabs: &[TabInfo],
    status: &[TabStatus],
    active: usize,
    opts: &BarOpts,
    m: &dyn Measure,
    scroll: &mut Scroll,
    tools: Vec<Tool>,
) {
    let p = VPlan::new(rect, tabs.len(), true);
    let mut offset = scroll.0.clamp(0.0, p.max_offset());
    if scroll.1 != Some((active, tabs.len())) {
        offset = p.reveal(active, offset);
    }
    *scroll = (offset, Some((active, tabs.len())));
    plan.viewport = p.viewport;
    plan.offset = offset;
    plan.max_offset = p.max_offset();
    for (i, info) in tabs.iter().enumerate() {
        let Some((tab, vis)) = p.visible_tab(i, offset) else {
            continue;
        };
        plan.visible.push((i, vis));
        let st = status_of(status, i);
        plan.tabs.push(cell(
            i,
            info,
            tab,
            vis,
            p.viewport,
            i == active,
            opts,
            m,
            st,
        ));
    }
    plan.footer = p.footer;
    let Some(footer) = p.footer else {
        return;
    };
    let new_w = PLATE_ICON_ONLY + 2.0 * CELL_PAD;
    if new_w <= footer.width() {
        let new = Rect::from_min_size(footer.min, vec2(new_w, footer.height()));
        plan.new_plate = Some(new.shrink2(vec2(CELL_PAD, 0.0)));
    }
    let room = footer.width() - new_w;
    let mode = if tools.is_empty() {
        None
    } else if tools_w(tools.len()) <= room {
        Some((ToolsMode::Icons, tools_w(tools.len())))
    } else {
        (OVERFLOW_W <= room).then_some((ToolsMode::Overflow, OVERFLOW_W))
    };
    if let Some((mode, w)) = mode {
        let at = Rect::from_min_max(pos2(footer.max.x - w, footer.min.y), footer.max);
        if mode == ToolsMode::Overflow {
            plan.mode = Some(mode);
            plan.more = Some(at.shrink2(vec2(10.0, 0.0)));
            plan.tools = tools;
        } else {
            place_icons(plan, at, w, tools);
        }
    }
}

/// The title strip over the main column while the tabs are not the title row.
#[derive(Debug, Clone, PartialEq)]
pub struct StripPlan {
    pub rect: Rect,
    pub tools: Vec<Tool>,
    pub tools_at: Vec<Rect>,
    pub drag: Vec<Rect>,
}

/// Left / Right / Below: a bar-high strip with the eye and ⌘ (`buttons`; none while the title
/// cell has them, G8) at its right end and a drag area elsewhere; Hidden: a plain drag strip.
pub fn plan_strip(
    rect: Rect,
    behaviour: Visibility,
    buttons: Option<TitleButtons>,
    platform: Platform,
) -> StripPlan {
    if behaviour == Visibility::Hidden {
        return StripPlan {
            rect,
            tools: Vec::new(),
            tools_at: Vec::new(),
            drag: rect.is_positive().then_some(rect).into_iter().collect(),
        };
    }
    let tools = bar_tools(false, buttons, platform);
    let w = tools_w(tools.len());
    let tools_rect = (!tools.is_empty() && w <= rect.width())
        .then(|| Rect::from_min_max(pos2(rect.max.x - w, rect.min.y), rect.max));
    let free = Rect::from_min_max(
        rect.min,
        pos2(tools_rect.map_or(rect.max.x, |r| r.min.x), rect.max.y),
    );
    let mut tools_at = Vec::new();
    if let Some(r) = tools_rect {
        let cy = r.center().y;
        let mut x = r.max.x - w + TOOL_PAD;
        for _ in &tools {
            tools_at.push(Rect::from_min_size(
                pos2(x, cy - TOOL / 2.0),
                vec2(TOOL, TOOL),
            ));
            x += TOOL + TOOL_GAP;
        }
    }
    StripPlan {
        rect,
        tools: if tools_rect.is_some() {
            tools
        } else {
            Vec::new()
        },
        tools_at,
        drag: free.is_positive().then_some(free).into_iter().collect(),
    }
}

/// A tool's short name in debug selectors.
pub fn tool_name(a: TabAction) -> &'static str {
    match a {
        TabAction::CloseGroup => "close-group",
        TabAction::Changes => "changes",
        TabAction::Launcher => "launcher",
        TabAction::New => "new",
        TabAction::Select(_) | TabAction::Close(_) => "tab",
    }
}

/// One bar button: a `TOOL` square plate (`surface` on hover), a `faint` glyph, the eye's
/// accent dot.
pub fn tool_button(
    name: String,
    at: Rect,
    tool: &Tool,
    act: &Act,
    intent: Intent,
    rec: &mut Recorder,
) -> AnyElement {
    let theme = t();
    rec.button(&name, at, Some(&tool.tip));
    let act = act.clone();
    let tip: SharedString = tool.tip.clone().into();
    let surface = hsla(theme.surface);
    place(at)
        .child(
            div()
                .id(SharedString::from(name.clone()))
                .debug_selector(|| name.clone())
                .size_full()
                .rounded(px(RADIUS_SM))
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(surface))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    act(intent.clone(), window, cx);
                })
                .tooltip(move |_, cx| crate::shell::tip(tip.clone(), cx))
                .child(icon(tool.icon, 15.0, hsla(theme.faint))),
        )
        .when(tool.dot, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(at.width() - DOT_INSET - DOT_D / 2.0))
                    .top(px(DOT_INSET - DOT_D / 2.0))
                    .size(px(DOT_D))
                    .rounded_full()
                    .bg(hsla(theme.accent)),
            )
        })
        .into_any_element()
}

/// A small icon plate (the `+`, `…`, a capsule's close) from core's plate table.
fn plate_button(
    name: String,
    at: Rect,
    action: Action,
    tip: &str,
    act: &Act,
    intent: Intent,
    rec: &mut Recorder,
) -> AnyElement {
    let theme = t();
    let _ = rec;
    let (variant, glyph, _) = spec(action);
    let hover_bg = if variant == Variant::IconOnlyDanger {
        hsla(COLOR_DESTRUCTIVE)
    } else {
        hsla(theme.surface)
    };
    let act = act.clone();
    let tip: SharedString = tip.to_owned().into();
    let side = at.width().min(at.height());
    place(at)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id(SharedString::from(name.clone()))
                .debug_selector(|| name.clone())
                .size(px(side))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    act(intent.clone(), window, cx);
                })
                .tooltip(move |_, cx| crate::shell::tip(tip.clone(), cx))
                .child(icon(glyph, (side * 0.55).round(), hsla(theme.dim))),
        )
        .into_any_element()
}

/// The program glyph: a monochrome logo, or the terminal glyph for a shell.
pub fn program_glyph(program: Program, size: f32, ink: Rgba, window: &Window) -> AnyElement {
    match program {
        Program::Shell => icon(Icon::Terminal, size - 1.0, hsla(ink)).into_any_element(),
        Program::Claude => logo(Logo::Claude, size, ink, window.scale_factor()).into_any_element(),
        Program::Codex => logo(Logo::OpenAi, size, ink, window.scale_factor()).into_any_element(),
    }
}

/// The room the mute mark takes before a muted tab's title: the glyph and a gap.
pub(crate) const MUTE_W: f32 = MUTE_SIZE + 3.0;
const MUTE_SIZE: f32 = 9.0;

/// A muted tab's mark (E2): the bell glyph, small, `faint` and struck through (the Lucide
/// subset has no bell-off; a Mac hand check).
pub(crate) fn mute_mark(theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .mr(px(MUTE_W - MUTE_SIZE))
        .line_through()
        .child(icon(Icon::BellDot, MUTE_SIZE, hsla(theme.faint)))
        .into_any_element()
}

/// Capsule `c` (window coordinates), drawn in the strip whose top-left is `strip`.
fn capsule(
    c: &TabCell,
    strip: twenty2nd_core::geom::Pos2,
    g: GroupId,
    tab_drag: bool,
    act: &Act,
    window: &Window,
    rec: &mut Recorder,
) -> AnyElement {
    let theme = t();
    let win = c.layout;
    let l = win.map(|r| r.translate(vec2(-strip.x, -strip.y)));
    let name = format!("tab-{}-{}", g.0, c.index);
    rec.button(&name, c.visible, None);
    let group_name: SharedString = name.clone().into();
    let local = |r: Rect| r.translate(vec2(-l.capsule.min.x, -l.capsule.min.y));
    let hover_bg = hsla(theme.surface);
    let hover_fg = hsla(theme.fg);
    let mut cap = place(l.capsule)
        .id(SharedString::from(name.clone()))
        .debug_selector(|| name.clone())
        .group(group_name.clone())
        .rounded_full()
        .bg(hsla(c.fill))
        .text_color(hsla(c.text))
        .when(c.raised, |d| d.shadow_sm())
        .when(!c.active, move |d| {
            d.hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        })
        // G1: the active tab's blocked message swaps to `fg` under the pointer too.
        .when(c.active && c.blocked, move |d| {
            d.hover(move |s| s.text_color(hover_fg))
        });
    {
        let act1 = act.clone();
        let i = c.index;
        cap = cap
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                act1(Intent::Group(g, TabAction::Select(i)), window, cx)
            });
        let act2 = act.clone();
        cap = cap.on_mouse_down(MouseButton::Middle, move |_, window, cx| {
            cx.stop_propagation();
            act2(Intent::Group(g, TabAction::Close(i)), window, cx);
        });
        // A drag moves the tab (G5b): within the bar, to another bar, or onto a body.
        let payload = DraggedTab {
            drag: TabDrag {
                source: g.0,
                index: i,
                key: c.key,
                label: c.label.clone(),
            },
            label: c.label.clone().into(),
            program: c.program,
        };
        if tab_drag {
            cap = cap.on_drag(payload, |tab: &DraggedTab, offset, _, cx| {
                tab.ghost(offset, cx)
            });
        }
    }
    if let Some(tip) = c.tip() {
        let tip: SharedString = tip.into();
        cap = cap.tooltip(move |_, cx| crate::shell::tip(tip.clone(), cx));
    }
    let icon_r = local(l.icon);
    cap = cap.child(
        place(icon_r)
            .rounded_full()
            .bg(hsla(c.plate))
            .flex()
            .items_center()
            .justify_center()
            .child(program_glyph(c.program, LOGO, c.glyph, window)),
    );
    let title_r = local(l.title);
    cap = cap.child(
        place(title_r)
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(MONO)
            .text_size(px(TITLE_SIZE))
            .when(c.muted, |d| d.child(mute_mark(theme)))
            .child(c.title.clone()),
    );
    if let (Some(kind), Some(m)) = (c.mark, l.mark) {
        let phase = rec.phase;
        let mark = if c.still {
            still_mark(kind, theme, c.progress).into_any_element()
        } else {
            status_mark(kind, theme, phase, c.progress).into_any_element()
        };
        cap = cap.child(
            place(local(m))
                .flex()
                .items_center()
                .justify_center()
                .child(mark),
        );
    }
    if let Some(action) = c.close {
        let name = format!("tab-close-{}-{}", g.0, c.index);
        // Recorded where the window has it; placed in the capsule.
        rec.button(&name, win.close, Some(CLOSE_TAB_TIP));
        let close = plate_button(
            name,
            local(l.close),
            action,
            CLOSE_TAB_TIP,
            act,
            Intent::Group(g, TabAction::Close(c.index)),
            rec,
        );
        cap = cap.child(
            div()
                .absolute()
                .size_full()
                .opacity(0.)
                .group_hover(group_name, |s| s.opacity(1.))
                .child(close),
        );
    }
    cap.into_any_element()
}

/// Draw bar `plan`.
pub fn bar_element(plan: &BarPlan, act: &Act, window: &Window, rec: &mut Recorder) -> AnyElement {
    let theme = t();
    let g = plan.group;
    let r = plan.rect;
    let mut bar = place(r)
        .id(SharedString::from(format!("bar-{}", g.0)))
        .debug_selector(|| format!("bar-{}", g.0))
        // Glass: a bar in the title row lets the row's tint through.
        .when_some(rec.chrome_bg(r), |d, c| d.bg(hsla(c)));
    {
        let act = act.clone();
        bar =
            bar.on_hover(move |hovered, window, cx| act(Intent::HoverBar(g, *hovered), window, cx));
    }
    if plan.max_offset > 0.0 {
        let act = act.clone();
        let vertical = plan.vertical;
        bar = bar.on_scroll(move |ev, window, cx| {
            let d = match ev.delta {
                ScrollDelta::Pixels(p) => {
                    let (x, y) = (f32::from(p.x), f32::from(p.y));
                    if vertical || y.abs() >= x.abs() {
                        y
                    } else {
                        x
                    }
                }
                ScrollDelta::Lines(l) => {
                    if vertical || l.y.abs() >= l.x.abs() {
                        l.y * 30.0
                    } else {
                        l.x * 30.0
                    }
                }
            };
            act(Intent::ScrollBar(g, -d), window, cx);
        });
    }
    let local = |x: Rect| x.translate(vec2(-r.min.x, -r.min.y));
    let mut children: Vec<AnyElement> = Vec::new();
    for d in &plan.drag {
        rec.drag(*d);
        children.push(drag_area(place(local(*d))).into_any_element());
    }
    // The strip: clipped capsules (positions in window points, made local to the strip).
    let vp = plan.viewport;
    let mut strip = place(local(vp)).overflow_hidden();
    for c in &plan.tabs {
        strip = strip.child(capsule(c, vp.min, g, plan.tab_drag, act, window, rec));
    }
    children.push(strip.into_any_element());
    // Window-placed children: a layer offset back to the window's origin.
    let abs = |e: AnyElement| {
        div()
            .absolute()
            .left(px(-r.min.x))
            .top(px(-r.min.y))
            .size_full()
            .child(e)
            .into_any_element()
    };
    if let Some(new) = plan.new_plate {
        rec.button(&format!("bar-new-{}", g.0), new, Some(NEW_TAB_TIP));
        children.push(abs(plate_button(
            format!("bar-new-{}", g.0),
            new,
            Action::NewTab,
            NEW_TAB_TIP,
            act,
            Intent::Group(g, TabAction::New),
            rec,
        )));
    }
    for (tool, at) in plan.tools.iter().zip(&plan.tools_at) {
        let name = format!("bar-tool-{}-{}", g.0, tool_name(tool.action));
        children.push(abs(tool_button(
            name,
            *at,
            tool,
            act,
            Intent::Group(g, tool.action),
            rec,
        )));
    }
    if let Some(more) = plan.more {
        rec.button(&format!("bar-more-{}", g.0), more, Some(GROUP_MENU_TIP));
        children.push(abs(plate_button(
            format!("bar-more-{}", g.0),
            more,
            Action::GroupMenu,
            GROUP_MENU_TIP,
            act,
            Intent::Menu(Some(g)),
            rec,
        )));
    }
    if !plan.vertical {
        children.push(
            div()
                .absolute()
                .left_0()
                .bottom_0()
                .w_full()
                .h(px(1.))
                .bg(hsla(theme.rule))
                .into_any_element(),
        );
    }
    if plan.footer.is_some() {
        let f = plan.footer.unwrap_or(Rect::NOTHING);
        children.push(
            place(local(Rect::from_min_size(f.min, vec2(f.width(), 1.0))))
                .bg(hsla(theme.rule))
                .into_any_element(),
        );
    }
    if plan.focus == BarFocus::Focused {
        children.push(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w_full()
                .h(px(ACCENT_H))
                .bg(hsla(theme.fg))
                .into_any_element(),
        );
    }
    bar.children(children).into_any_element()
}

/// Draw the title strip.
pub fn strip_element(plan: &StripPlan, act: &Act, rec: &mut Recorder) -> AnyElement {
    let theme = t();
    let mut children: Vec<AnyElement> = Vec::new();
    for d in &plan.drag {
        rec.drag(*d);
        children.push(drag_area(place(*d)).into_any_element());
    }
    for (tool, at) in plan.tools.iter().zip(&plan.tools_at) {
        let intent = match tool.action {
            TabAction::Changes => Intent::Run(twenty2nd_core::commands::Command::ToggleChanges),
            _ => Intent::Launcher,
        };
        children.push(tool_button(
            format!("strip-tool-{}", tool_name(tool.action)),
            *at,
            tool,
            act,
            intent,
            rec,
        ));
    }
    let r = plan.rect;
    div()
        .absolute()
        .size_full()
        .child(place(r).when_some(rec.chrome_bg(r), |d, c| d.bg(hsla(c))))
        .child(
            place(Rect::from_min_size(
                pos2(r.min.x, r.max.y - 1.0),
                vec2(r.width(), 1.0),
            ))
            .bg(hsla(theme.rule)),
        )
        .children(children)
        .into_any_element()
}
