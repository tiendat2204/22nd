//! Tab bar of capsules (mockup v5 `.capx`): each tab a rounded capsule with its program's icon
//! square, its title and its status mark (close on hover), the active one raised; then a
//! new-tab plate, the hatched drag strip and the group plates (split right / down, close). One
//! bar per tab group: tabs drag between bars (see [`TabDrag`]).

use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, PointerButton, Rect, Sense};
use twenty2nd_proto::{AgentKind, SessionInfo};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::logos::{self, Logo};
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::status_mark::{status_mark, MarkKind};
use twenty2nd_ui::tokens::{PLATE_ICON_ONLY, PLATE_SM_ICON_ONLY};
use twenty2nd_ui::widgets;

use crate::chrome;
use crate::controls::{self, Action};
use crate::draw;
use crate::pane_status::PaneStatus;
use crate::theme::t;

/// Gap between a capsule's icon square and its title.
const GAP: f32 = 8.0;
/// Padding either side of the new-tab plate and the tool plates.
const CELL_PAD: f32 = 5.0;

/// `1:zsh*` for the active tab, `2:cargo` otherwise.
pub fn tab_label(index: usize, name: &str, active: bool) -> String {
    format!("{}:{}{}", index + 1, name, if active { "*" } else { "" })
}

/// Short name of what runs in a session: the agent, else the terminal title's last word or
/// path component, else `shell`.
pub fn session_name(info: Option<&SessionInfo>, shell: &str) -> String {
    let Some(info) = info else {
        return shell.to_owned();
    };
    match info.status.agent {
        Some(AgentKind::Claude) => return "claude".to_owned(),
        Some(AgentKind::Codex) => return "codex".to_owned(),
        None => {}
    }
    let title = info.title.as_deref().map(str::trim).unwrap_or("");
    if title.is_empty() {
        return shell.to_owned();
    }
    // Shells often title the window `user@host:~/path` or `~/path`: keep the last component.
    let last = title
        .rsplit(['/', ':', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or(title);
    draw::ellipsize(last, 18)
}

/// Title to show for a session: an agent's own (OSC) title with leading spinner/status glyphs
/// stripped, else [`session_name`].
pub fn display_title(info: Option<&SessionInfo>, shell: &str) -> String {
    if let Some(info) = info.filter(|i| i.status.agent.is_some()) {
        let title = strip_status_glyphs(info.title.as_deref().unwrap_or(""));
        if !title.is_empty() {
            return title.to_owned();
        }
    }
    session_name(info, shell)
}

/// `title` without leading spinner/status glyphs (and the whitespace after them), trimmed.
pub fn strip_status_glyphs(title: &str) -> &str {
    let is_glyph = |c: char| ('\u{2800}'..='\u{28FF}').contains(&c) || "✢✳✶✻✽✱*·●○".contains(c);
    let mut title = title.trim();
    loop {
        let mut chars = title.chars();
        match chars.next() {
            Some(c) if is_glyph(c) => {
                let rest = chars.as_str();
                if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                    title = rest.trim();
                } else {
                    return title;
                }
            }
            _ => return title,
        }
    }
}

/// What runs in a tab: its capsule's icon and tint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Claude,
    Codex,
    Shell,
}

impl Program {
    /// The program of an agent kind (`None`: a shell).
    pub fn of(agent: Option<AgentKind>) -> Self {
        match agent {
            Some(AgentKind::Claude) => Program::Claude,
            Some(AgentKind::Codex) => Program::Codex,
            None => Program::Shell,
        }
    }
}

/// What one tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    /// Stable key the caller finds the tab by when it is dropped (e.g. one of its pane ids).
    pub key: u64,
    /// Short session name (`claude`, `zsh`): the launcher's label.
    pub name: String,
    /// The capsule's label: [`display_title`] of the tab's focused session.
    pub title: String,
    pub program: Program,
    /// The most urgent status of the tab's sessions.
    pub status: PaneStatus,
    /// Closing it stops a running agent: the close plate hovers red.
    pub agent_running: bool,
}

/// The tab's icon (launcher rows): a bot for an agent, a terminal otherwise.
pub fn tab_icon(info: &TabInfo) -> Icon {
    if info.program == Program::Shell {
        Icon::SquareTerminal
    } else {
        Icon::Bot
    }
}

/// The close plate's action: red hover when it would stop an agent.
pub fn close_action(info: &TabInfo) -> Action {
    if info.agent_running {
        Action::CloseTabWithAgent
    } else {
        Action::CloseTab
    }
}

/// Capsule height and corner radius (mockup v5 `.capx`).
pub const CAP_H: f32 = 30.0;
pub const CAP_RADIUS: u8 = 15;
/// Room between capsules (and before the first).
pub const CAP_GAP: f32 = 6.0;
/// Program icon square (`.ap`): side and corner radius.
pub const ICON_BOX: f32 = 22.0;
pub const ICON_RADIUS: u8 = 7;
/// The logo inside the icon square.
const LOGO: f32 = 14.0;
/// Capsule padding left of the icon square.
const CAP_PAD_L: f32 = 5.0;
/// Room between the status mark and the title.
const MARK_GAP: f32 = 6.0;
/// The status mark's box.
const MARK_W: f32 = 12.0;
/// Room left of the close plate.
const CLOSE_GAP: f32 = 4.0;
/// The close plate (small icon-only plate) and the room right of it.
const CLOSE_W: f32 = PLATE_SM_ICON_ONLY;
const CLOSE_PAD_R: f32 = 6.0;
/// A capsule never grows past this (mockup `max-width: 260px`); longer titles are cut.
const MAX_CAP_W: f32 = 260.0;

/// The capsule title font (13 px).
pub fn title_font() -> egui::FontId {
    fonts::body()
}

/// Width of everything in a tab slot but its title.
fn fixed_w(mark: bool) -> f32 {
    let mark = if mark { MARK_GAP + MARK_W } else { 0.0 };
    CAP_GAP + CAP_PAD_L + ICON_BOX + GAP + mark + CLOSE_GAP + CLOSE_W + CLOSE_PAD_R
}

/// Where a capsule's parts sit in its tab slot (the slot also holds the gap before it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapsuleLayout {
    pub capsule: Rect,
    pub icon: Rect,
    /// The room the (cut) title is drawn in.
    pub title: Rect,
    /// The status mark's box, when the status shows one.
    pub mark: Option<Rect>,
    /// The close plate (shown on hover); right of the mark, else where the mark would be.
    pub close: Rect,
}

impl CapsuleLayout {
    pub fn new(slot: Rect, mark: bool) -> Self {
        let cy = slot.center().y;
        let capsule = Rect::from_min_max(
            pos2((slot.min.x + CAP_GAP).min(slot.max.x), cy - CAP_H / 2.0),
            pos2(slot.max.x, cy + CAP_H / 2.0),
        );
        let icon = Rect::from_min_size(
            pos2(capsule.min.x + CAP_PAD_L, cy - ICON_BOX / 2.0),
            vec2(ICON_BOX, ICON_BOX),
        );
        let close = Rect::from_min_size(
            pos2(capsule.max.x - CLOSE_PAD_R - CLOSE_W, cy - CLOSE_W / 2.0),
            vec2(CLOSE_W, CLOSE_W),
        );
        let mark = mark.then(|| {
            Rect::from_min_size(
                pos2(close.min.x - CLOSE_GAP - MARK_W, cy - MARK_W / 2.0),
                vec2(MARK_W, MARK_W),
            )
        });
        let title_end = mark.map_or(close.min.x - CLOSE_GAP, |m| m.min.x - MARK_GAP);
        let title_start = icon.max.x + GAP;
        let title = Rect::from_min_max(
            pos2(title_start, capsule.min.y),
            pos2(title_end.max(title_start), capsule.max.y),
        );
        Self {
            capsule,
            icon,
            title,
            mark,
            close,
        }
    }
}

/// Fill, label colour and whether the capsule is raised (highlight and shadow).
fn capsule_style(active: bool, focus: BarFocus, hovered: bool) -> (Color32, Color32, bool) {
    if active {
        (t().card, t().fg, focus != BarFocus::Unfocused)
    } else if hovered {
        (t().surface, t().fg, false)
    } else {
        (t().surface, t().dim, false)
    }
}

/// The icon square's tint: the program colour at about 20 %.
fn program_tint(p: Program) -> Color32 {
    match p {
        Program::Claude => t().claude.gamma_multiply(0.2),
        Program::Codex => t().codex_ink.gamma_multiply(0.14),
        Program::Shell => t().running.gamma_multiply(0.2),
    }
}

/// The capsule, its icon square and logo (or terminal glyph). Everything stays inside
/// `l.capsule` (the shadow just under it).
fn paint_capsule(
    painter: &egui::Painter,
    l: &CapsuleLayout,
    program: Program,
    fill: Color32,
    raised: bool,
) {
    if raised {
        let shade = if t().dark { t().term_bg } else { t().fg };
        let alpha = if t().dark { 0.35 } else { 0.12 };
        painter.add(
            egui::Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: shade.gamma_multiply(alpha),
            }
            .as_shape(l.capsule, egui::CornerRadius::same(CAP_RADIUS)),
        );
    }
    painter.rect_filled(l.capsule, CAP_RADIUS, fill);
    if raised && t().dark {
        let r = f32::from(CAP_RADIUS);
        hline(
            painter,
            l.capsule.min.y + 0.5,
            egui::Rangef::new(l.capsule.min.x + r, l.capsule.max.x - r),
            t().fg.gamma_multiply(0.06),
        );
    }
    paint_program_icon(painter, l.icon, program, LOGO);
}

/// `program`'s icon: a square at `rect` (radius [`ICON_RADIUS`]) tinted with its colour,
/// holding its logo, or the terminal glyph for a shell, `size` px wide (centred). Shared with
/// the pane header.
pub(crate) fn paint_program_icon(painter: &egui::Painter, rect: Rect, program: Program, size: f32) {
    painter.rect_filled(rect, ICON_RADIUS, program_tint(program));
    let logo = match program {
        Program::Claude => Logo::Claude,
        Program::Codex => Logo::OpenAi,
        Program::Shell => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                Icon::Terminal.to_string(),
                fonts::icon(size - 1.0),
                t().running,
            );
            return;
        }
    };
    let ctx = painter.ctx();
    // The smallest raster at least as large as the physical size: scaled down, never up.
    let px = match (size * ctx.pixels_per_point()).ceil() as u32 {
        0..=16 => 16,
        17..=32 => 32,
        _ => 48,
    };
    let tex = logos::texture(ctx, logo, px, t().dark);
    let r = Rect::from_center_size(rect.center(), vec2(size, size));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(tex.id(), r, uv, Color32::WHITE);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Select(usize),
    Close(usize),
    New,
    SplitRight,
    SplitDown,
    /// The bar's close plate (its group goes).
    CloseGroup,
}

/// The drag-and-drop payload of a tab being dragged (`egui::DragAndDrop`): which bar it left
/// (`TabBarOptions::drag_source`), its index and key there, and its label for the ghost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabDrag {
    pub source: u64,
    pub index: usize,
    pub key: u64,
    pub label: String,
}

/// How the bar shows group focus when the window holds several groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarFocus {
    /// The only group: the active capsule is raised (card, highlight, shadow), no accent.
    Only,
    /// The focused group: the active capsule is raised and an accent rule runs along the top.
    Focused,
    /// Another group: its active capsule is the card, flat (no highlight or shadow).
    Unfocused,
}

/// Height of the accent rule on the focused group's bar.
pub const ACCENT_H: f32 = 2.0;

/// A tab never shrinks below this (it ellipsizes its title instead); past that the strip
/// scrolls. Room for the icon square, six characters and `…` at 13 px, the status mark and
/// the close plate.
pub const MIN_TAB_W: f32 = 150.0;

/// What one tab bar shows and how its ids are salted.
#[derive(Debug, Clone, Copy)]
pub struct TabBarOptions {
    /// Salts every id the bar creates (tabs, drag strip, scroll state): two bars in one frame,
    /// e.g. one per split group, must be given different salts.
    pub id_salt: egui::Id,
    /// Show the split-right / split-down plates at the right end.
    pub split_plates: bool,
    /// Show the new-tab plate after the last tab.
    pub new_tab_plate: bool,
    /// Show a close plate after the split plates.
    pub close_plate: bool,
    /// Tabs can be dragged; their payload names this source.
    pub drag_source: Option<u64>,
    /// The hatched strip drags the window (only bars in the title row should).
    pub drag_window: bool,
    /// Width kept free at the left of the bar (the sidebar toggle's slot on Windows); the
    /// caller draws there.
    pub leading: f32,
    pub focus: BarFocus,
    /// Width kept free at the bar's left end (e.g. for a sidebar toggle drawn by the caller).
    pub leading: f32,
}

impl TabBarOptions {
    /// All plates on, ids salted with `id_salt`.
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id_salt: egui::Id::unique(id_salt),
            split_plates: true,
            new_tab_plate: true,
            close_plate: false,
            drag_source: None,
            drag_window: true,
            leading: 0.0,
            focus: BarFocus::Only,
            leading: 0.0,
        }
    }

    /// The `i`th tab's id.
    pub fn tab_id(&self, i: usize) -> egui::Id {
        self.id_salt.with(("tab", i))
    }

    fn drag_id(&self) -> egui::Id {
        self.id_salt.with("drag")
    }

    fn scroll_id(&self) -> egui::Id {
        self.id_salt.with("scroll")
    }

    fn rects_id(&self) -> egui::Id {
        self.id_salt.with("visible")
    }

    fn new_plate_id(&self) -> egui::Id {
        self.id_salt.with("new-plate")
    }
}

/// Where this bar's `+` plate was drawn last frame (what the launcher hangs under).
pub fn new_plate(ctx: &egui::Context, opts: &TabBarOptions) -> Option<Rect> {
    ctx.data(|d| d.get_temp(opts.new_plate_id()))
}

/// The tabs this bar showed last frame (index, visible rect), for drop targeting.
pub fn visible_tabs(ctx: &egui::Context, opts: &TabBarOptions) -> Vec<(usize, Rect)> {
    ctx.data(|d| d.get_temp(opts.rects_id()))
        .unwrap_or_default()
}

/// The slot a tab dropped at `x` goes to: before the first visible tab whose centre is right
/// of `x`, else after the last visible one (`count` when none is visible).
pub fn drop_slot(visible: &[(usize, Rect)], count: usize, x: f32) -> usize {
    visible
        .iter()
        .find(|(_, r)| x < r.center().x)
        .map(|(i, _)| *i)
        .or_else(|| visible.last().map(|(i, _)| i + 1))
        .unwrap_or(count)
}

/// Where the insertion mark for `slot` goes: the left edge of that tab, or the right edge of
/// the last visible one.
pub fn slot_x(visible: &[(usize, Rect)], slot: usize, bar: Rect) -> f32 {
    visible
        .iter()
        .find(|(i, _)| *i == slot)
        .map(|(_, r)| r.min.x)
        .or_else(|| {
            visible
                .iter()
                .find(|(i, _)| i + 1 == slot)
                .map(|(_, r)| r.max.x)
        })
        .unwrap_or(bar.min.x)
}

/// Widths of the tabs in a strip `viewport` wide: natural widths while they fit, else the
/// longest ones shrink to a common cap, never below `min` (the strip then scrolls).
pub fn fit_widths(natural: &[f32], viewport: f32, min: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= viewport {
        return natural.to_vec();
    }
    // Water-filling: the cap `c` where `sum(min(w, c)) == viewport`, floored at `min`.
    let mut sorted: Vec<f32> = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = viewport;
    let mut cap = viewport / natural.len().max(1) as f32;
    for (k, w) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - k) as f32;
        if *w <= share {
            left -= w;
        } else {
            cap = share;
            break;
        }
    }
    let cap = cap.max(min);
    natural.iter().map(|w| w.min(cap)).collect()
}

/// How the group plates (split right / down, close) are laid out in the room a bar has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsMode {
    /// Icon plates with their key hints.
    Full,
    /// Icon plates only.
    Compact,
    /// One `…` plate that opens them as a menu.
    Overflow,
}

/// The widest layout of `count` plates (with `hints_w` of key hints) that still leaves a tab
/// its minimum width next to the new-tab plate in a bar `bar_w` wide, with its width; `None`
/// when not even the `…` plate fits (a tiny bar).
pub fn tools_mode(bar_w: f32, new_w: f32, count: usize, hints_w: f32) -> Option<(ToolsMode, f32)> {
    if count == 0 {
        return None;
    }
    let room = bar_w - new_w - MIN_TAB_W;
    let compact = 2.0 * 10.0 + count as f32 * (PLATE_ICON_ONLY + 4.0);
    let overflow = 2.0 * 10.0 + PLATE_ICON_ONLY + 4.0;
    [
        (ToolsMode::Full, compact + hints_w),
        (ToolsMode::Compact, compact),
    ]
    .into_iter()
    .find(|(_, w)| *w <= room)
    // The `…` plate holds close and the splits: it is reserved before the tab strip gets
    // its width, so a narrow bar's strip shrinks (and scrolls) instead of losing it.
    .or_else(|| (overflow + new_w <= bar_w).then_some((ToolsMode::Overflow, overflow)))
}

/// `rect` without the `leading` width kept free at its left end.
fn after_leading(rect: Rect, leading: f32) -> Rect {
    Rect::from_min_max(
        pos2((rect.min.x + leading.max(0.0)).min(rect.max.x), rect.min.y),
        rect.max,
    )
}

/// Where everything sits in one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The scrolling strip of tabs.
    pub viewport: Rect,
    /// Tab rects at scroll offset 0 (may run past `viewport`).
    pub tabs: Vec<Rect>,
    pub content_w: f32,
    pub new: Option<Rect>,
    pub tools: Option<Rect>,
}

impl Plan {
    /// Lay out `widths` (already fitted) inside `rect`. `tools_w` is the split plates' width
    /// (0 for none); they are dropped when they would leave no room for a tab.
    pub fn new(rect: Rect, natural: &[f32], tools_w: f32, opts: &TabBarOptions) -> Self {
        let rect = after_leading(rect, opts.leading);
        let new_w = if opts.new_tab_plate {
            PLATE_ICON_ONLY + 2.0 * CELL_PAD
        } else {
            0.0
        };
        let tools_w = if (opts.split_plates || opts.close_plate)
            && tools_w > 0.0
            && tools_w + new_w <= rect.width()
        {
            tools_w
        } else {
            0.0
        };
        let strip_max = rect.max.x - tools_w;
        let viewport = Rect::from_min_max(
            rect.min,
            pos2((strip_max - new_w).max(rect.min.x), rect.max.y),
        );
        let widths = fit_widths(natural, viewport.width(), MIN_TAB_W);
        let mut x = rect.min.x;
        let tabs: Vec<Rect> = widths
            .iter()
            .map(|w| {
                let r = Rect::from_min_size(pos2(x, rect.min.y), vec2(*w, rect.height()));
                x += w;
                r
            })
            .collect();
        let content_w = x - rect.min.x;
        // After the last tab while they fit, else pinned to the strip's right end.
        let new = opts.new_tab_plate.then(|| {
            let nx = x.min(viewport.max.x);
            Rect::from_min_size(pos2(nx, rect.min.y), vec2(new_w, rect.height()))
        });
        let tools =
            (tools_w > 0.0).then(|| Rect::from_min_max(pos2(strip_max, rect.min.y), rect.max));
        Self {
            viewport,
            tabs,
            content_w,
            new,
            tools,
        }
    }

    /// How far the strip can scroll.
    pub fn max_offset(&self) -> f32 {
        (self.content_w - self.viewport.width()).max(0.0)
    }

    /// The offset that brings tab `i` fully into view from `offset`.
    pub fn reveal(&self, i: usize, offset: f32) -> f32 {
        let Some(t) = self.tabs.get(i) else {
            return offset;
        };
        let (a, b) = (t.min.x - self.viewport.min.x, t.max.x - self.viewport.min.x);
        let vw = self.viewport.width();
        let o = if a < offset {
            a
        } else if b > offset + vw {
            b - vw
        } else {
            offset
        };
        o.clamp(0.0, self.max_offset())
    }

    /// The part of tab `i` that is visible and so clickable at `offset`.
    pub fn visible_tab(&self, i: usize, offset: f32) -> Option<(Rect, Rect)> {
        let t = self.tabs[i].translate(vec2(-offset, 0.0));
        let vis = t.intersect(self.viewport);
        (vis.width() > 0.0).then_some((t, vis))
    }
}

/// Draw the tab bar for `tabs` with `active` highlighted inside `rect`. Tabs shrink and
/// ellipsize, then the strip scrolls (wheel / trackpad), keeping the active tab in view. The
/// hatched strip drags the window. Everything stays inside `rect`, right of `opts.leading`
/// (that slot is the caller's: nothing is painted or sensed there).
pub fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    tabs: &[TabInfo],
    active: usize,
    opts: &TabBarOptions,
) -> Option<TabAction> {
    let rect = after_leading(rect, opts.leading);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t().bg);
    // The leading slot is the caller's: the bar lives right of it.
    let rect = Rect::from_min_max(
        pos2((rect.min.x + opts.leading).min(rect.max.x), rect.min.y),
        rect.max,
    );
    let mut action = None;
    let font = title_font();
    let natural: Vec<f32> = tabs
        .iter()
        .map(|t| {
            let w = fixed_w(t.status.shows_mark()) + draw::width(&painter, &t.title, font.clone());
            w.min(CAP_GAP + MAX_CAP_W)
        })
        .collect();
    let bar_w = rect.width();

    let hint_font = egui::FontId::monospace(11.5);
    // Group plates: split this group right / down (in-tab splits stay on ⌘D / ⌘⇧D), close it.
    let mut tools: Vec<(Action, &str, &str, TabAction)> = Vec::new();
    if opts.split_plates {
        tools.push((
            Action::SplitRight,
            "⌘\\",
            "Split group right (⌘\\)",
            TabAction::SplitRight,
        ));
        tools.push((
            Action::SplitDown,
            "⌘⇧\\",
            "Split group down (⌘⇧\\)",
            TabAction::SplitDown,
        ));
    }
    if opts.close_plate {
        tools.push((
            Action::CloseGroup,
            "",
            "Close group (its tabs move beside it)",
            TabAction::CloseGroup,
        ));
    }
    let hints_w: f32 = tools
        .iter()
        .map(|(_, k, _, _)| {
            if k.is_empty() {
                0.0
            } else {
                draw::width(&painter, k, hint_font.clone()) + 4.0 + 10.0
            }
        })
        .sum();
    let new_w = if opts.new_tab_plate {
        PLATE_ICON_ONLY + 2.0 * CELL_PAD
    } else {
        0.0
    };
    // Close Group and the splits stay reachable on a narrow bar: icon plates without their
    // hints, then one `…` menu.
    let overflow_w = 2.0 * 10.0 + PLATE_ICON_ONLY + 4.0;
    // When `+` and `…` together would leave less than one tab's minimum width, `+` moves into
    // the `…` menu: the bar then holds `…` and as much of the active tab as fits.
    let merge_new =
        opts.new_tab_plate && !tools.is_empty() && bar_w - new_w - overflow_w < MIN_TAB_W;
    let (mode, tools_w) = if merge_new {
        tools.insert(
            0,
            (
                Action::NewTab,
                "⌘T",
                "New tab or launcher (⌘T)",
                TabAction::New,
            ),
        );
        (ToolsMode::Overflow, overflow_w)
    } else {
        tools_mode(bar_w, new_w, tools.len(), hints_w).unwrap_or((ToolsMode::Full, 0.0))
    };
    let mut plan_opts = *opts;
    plan_opts.new_tab_plate = opts.new_tab_plate && !merge_new;
    // `rect` already starts right of the leading slot.
    plan_opts.leading = 0.0;
    let plan = Plan::new(rect, &natural, tools_w, &plan_opts);

    // Scroll state: the offset, and what was active when it last followed the active tab.
    let state_id = opts.scroll_id();
    let (mut offset, seen): (f32, Option<(usize, usize)>) =
        ui.data(|d| d.get_temp(state_id)).unwrap_or((0.0, None));
    offset = offset.clamp(0.0, plan.max_offset());
    if plan.max_offset() > 0.0 && ui.rect_contains_pointer(plan.viewport) {
        let d = ui.input(|i| i.smooth_scroll_delta);
        let d = if d.x.abs() > d.y.abs() { d.x } else { d.y };
        offset = (offset - d).clamp(0.0, plan.max_offset());
    }
    if seen != Some((active, tabs.len())) {
        offset = plan.reveal(active, offset);
    }
    ui.data_mut(|d| d.insert_temp(state_id, (offset, Some((active, tabs.len())))));

    let strip = painter.with_clip_rect(plan.viewport);
    let mut visible = Vec::new();
    let sense = if opts.drag_source.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let time = ui.input(|i| i.time);
    for (i, info) in tabs.iter().enumerate() {
        let Some((tab, vis)) = plan.visible_tab(i, offset) else {
            continue;
        };
        visible.push((i, vis));
        let mark = Option::<MarkKind>::from(info.status).filter(|_| info.status.shows_mark());
        let l = CapsuleLayout::new(tab, mark.is_some());
        let label = draw::fit_width(&painter, &info.title, font.clone(), l.title.width());
        let mut resp = ui
            .interact(vis, opts.tab_id(i), sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        if label != info.title {
            resp = resp.on_hover_text(&info.title);
        }
        if let Some(source) = opts.drag_source {
            if resp.drag_started_by(PointerButton::Primary) {
                egui::DragAndDrop::set_payload(
                    ui.ctx(),
                    TabDrag {
                        source,
                        index: i,
                        key: info.key,
                        label: info.title.clone(),
                    },
                );
            }
        }
        // Hovered even while the pointer is on the close plate (a widget above the tab).
        let hovered =
            ui.rect_contains_pointer(vis) && !egui::DragAndDrop::has_any_payload(ui.ctx());
        let (fill, fg, raised) = capsule_style(i == active, opts.focus, hovered);
        paint_capsule(&strip, &l, info.program, fill, raised);
        if !label.is_empty() {
            strip.with_clip_rect(l.title.intersect(plan.viewport)).text(
                pos2(l.title.min.x, l.title.center().y),
                Align2::LEFT_CENTER,
                &label,
                font.clone(),
                fg,
            );
        }
        if let (Some(kind), Some(m)) = (mark, l.mark) {
            status_mark(&strip, m.center(), kind, time, t());
        }
        // The close plate shows on hover; one cut by the strip's edge is not drawn (nor
        // clickable).
        let closed = hovered
            && plan.viewport.contains_rect(l.close)
            && controls::in_rect(ui, l.close, false, |ui| {
                controls::button(ui, close_action(info), true)
                    .on_hover_text("Close tab (⌘⇧W)")
                    .clicked()
            });
        if closed {
            action = Some(TabAction::Close(i));
        } else if resp.clicked() {
            action = Some(TabAction::Select(i));
        }
        // Middle click closes. TODO(context menu): a right click may open one later.
        if resp.clicked_by(PointerButton::Middle) {
            action = Some(TabAction::Close(i));
        }
    }
    ui.data_mut(|d| d.insert_temp(opts.rects_id(), visible));
    let after_tabs = plan.new.map_or(plan.viewport.max.x, |n| n.min.x);
    if let Some(new) = plan.new {
        let at = new.shrink2(vec2(CELL_PAD, 0.0));
        ui.data_mut(|d| d.insert_temp(opts.new_plate_id(), at));
        let clicked = controls::in_rect(ui, new.shrink2(vec2(CELL_PAD, 0.0)), false, |ui| {
            controls::button(ui, Action::NewTab, false)
                .on_hover_text("Open (⌘T): new tab, tabs, worktrees, commands")
                .clicked()
        });
        if clicked {
            action = Some(TabAction::New);
        }
        vline(&painter, new.max.x - 0.5, new.y_range(), t().rule);
    }

    // Right of the tabs: the hatched drag strip, then the split plates.
    let fill_start = plan.new.map_or(after_tabs, |n| n.max.x);
    let fill_end = plan.tools.map_or(rect.max.x, |t| t.min.x);
    let fill = Rect::from_min_max(pos2(fill_start, rect.min.y), pos2(fill_end, rect.max.y));
    if fill.width() > 0.0 {
        hatch_clipped(&painter, fill.shrink2(vec2(0.0, 0.5)));
        if opts.drag_window {
            chrome::drag_area(ui, fill, opts.drag_id());
        }
    }
    if let Some(tools_rect) = plan.tools {
        vline(&painter, tools_rect.min.x + 0.5, rect.y_range(), t().rule);
        let inner = tools_rect.shrink2(vec2(10.0, 0.0));
        controls::in_rect(ui, inner, false, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if mode == ToolsMode::Overflow {
                let more =
                    controls::button(ui, Action::GroupMenu, false).on_hover_text("Group actions");
                egui::Popup::menu(&more).show(|ui| {
                    for (_, _, hover, out) in &tools {
                        // The hover text already names the key.
                        if widgets::text_button(ui, hover).clicked() {
                            action = Some(*out);
                            ui.close();
                        }
                    }
                });
                return;
            }
            for (act, key, hover, out) in tools {
                if controls::button(ui, act, false)
                    .on_hover_text(hover)
                    .clicked()
                {
                    action = Some(out);
                }
                if key.is_empty() || mode == ToolsMode::Compact {
                    continue;
                }
                let g = ui
                    .painter()
                    .layout_no_wrap(key.to_owned(), hint_font.clone(), t().faint);
                let (r, _) =
                    ui.allocate_exact_size(vec2(g.size().x + 10.0, g.size().y), Sense::hover());
                ui.painter()
                    .galley(pos2(r.min.x + 2.0, r.min.y), g, t().faint);
            }
        });
    }
    hline(&painter, rect.max.y - 0.5, rect.x_range(), t().rule);
    if opts.focus == BarFocus::Focused {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(rect.width(), ACCENT_H)),
            0.0,
            t().fg,
        );
    }
    action
}

/// `shapes` with the tab capsules' rounding made square for the shape audit: inside a tab bar
/// (a clip as tall as a capsule up to a group bar) rects of radius [`CAP_RADIUS`] and capsule height (and
/// the active one's shadow), the [`ICON_RADIUS`] icon squares inside them, and the status-mark
/// dots inside them. The same shapes anywhere else stay as they are.
#[cfg(test)]
pub(crate) fn square_capsules(
    shapes: &[egui::epaint::ClippedShape],
) -> Vec<egui::epaint::ClippedShape> {
    use egui::epaint::CornerRadius;
    let in_bar =
        |clip: Rect| (CAP_H - 0.5..=crate::group_view::BAR_H + 0.5).contains(&clip.height());
    let is_capsule = |r: &egui::epaint::RectShape| {
        r.corner_radius == CornerRadius::same(CAP_RADIUS) && (r.rect.height() - CAP_H).abs() < 0.01
    };
    fn each(s: &egui::Shape, f: &mut dyn FnMut(&egui::Shape)) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| each(s, f)),
            s => f(s),
        }
    }
    let mut caps = Vec::new();
    for c in shapes.iter().filter(|c| in_bar(c.clip_rect)) {
        each(&c.shape, &mut |s| {
            if let egui::Shape::Rect(r) = s {
                if is_capsule(r) && r.blur_width == 0.0 {
                    caps.push(r.rect);
                }
            }
        });
    }
    fn fix(s: &mut egui::Shape, f: &dyn Fn(&mut egui::Shape)) {
        match s {
            egui::Shape::Vec(v) => v.iter_mut().for_each(|s| fix(s, f)),
            s => f(s),
        }
    }
    let inside = |r: Rect| caps.iter().any(|c| c.expand(1.5).contains_rect(r));
    shapes
        .iter()
        .cloned()
        .map(|mut c| {
            if in_bar(c.clip_rect) {
                fix(&mut c.shape, &|s| match s {
                    egui::Shape::Rect(r)
                        if is_capsule(r)
                            || (r.corner_radius == CornerRadius::same(ICON_RADIUS)
                                && (r.rect.width() - ICON_BOX).abs() < 0.01
                                && (r.rect.height() - ICON_BOX).abs() < 0.01
                                && inside(r.rect)) =>
                    {
                        if is_capsule(r) && r.blur_width > 0.0 && !inside(r.rect) {
                            return;
                        }
                        r.corner_radius = CornerRadius::ZERO;
                        r.blur_width = 0.0;
                    }
                    egui::Shape::Circle(ci)
                        if inside(Rect::from_center_size(
                            ci.center,
                            egui::Vec2::splat(2.0 * ci.radius),
                        )) =>
                    {
                        *s = egui::Shape::Noop;
                    }
                    _ => {}
                });
            }
            c
        })
        .collect()
}

/// The portfolio shape audit with the tab capsules allowed (see [`square_capsules`]).
#[cfg(test)]
pub(crate) fn assert_tab_bar_shapes(shapes: &[egui::epaint::ClippedShape]) {
    twenty2nd_ui::audit::assert_portfolio_shapes(&square_capsules(shapes));
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentStatus;
    use twenty2nd_term::Size;

    fn info(title: Option<&str>, agent: Option<AgentKind>) -> SessionInfo {
        SessionInfo {
            id: 1,
            tag: "/w".into(),
            title: title.map(Into::into),
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: AgentStatus {
                agent,
                ..Default::default()
            },
        }
    }

    #[test]
    fn group_plates_degrade_to_icons_then_a_menu_but_never_vanish() {
        let new_w = PLATE_ICON_ONLY + 2.0 * CELL_PAD;
        let hints = 90.0;
        let mode = |w: f32| tools_mode(w, new_w, 3, hints).map(|(m, _)| m);
        assert_eq!(mode(1000.0), Some(ToolsMode::Full));
        assert_eq!(mode(250.0), Some(ToolsMode::Overflow));
        // Every width down to the smallest bar that has room for a tab gets some form.
        let mut last = ToolsMode::Full;
        for w in (200..=1000).rev().step_by(5) {
            let m = mode(w as f32);
            if let Some(m) = m {
                let rank = |m: ToolsMode| match m {
                    ToolsMode::Full => 0,
                    ToolsMode::Compact => 1,
                    ToolsMode::Overflow => 2,
                };
                assert!(rank(m) >= rank(last), "narrower never gets a wider form");
                last = m;
            }
        }
        assert!(
            (200..=1000)
                .map(|w| mode(w as f32))
                .any(|m| m == Some(ToolsMode::Compact)),
            "a width in between uses icon-only plates"
        );
        // Icons and hints keep a tab's minimum width next to them; the `…` plate is reserved
        // first, at any width that holds it and the new-tab plate.
        for w in 150..1000 {
            if let Some((m, tw)) = tools_mode(w as f32, new_w, 3, hints) {
                assert!(tw + new_w <= w as f32);
                assert!(m == ToolsMode::Overflow || tw + new_w + MIN_TAB_W <= w as f32);
            }
        }
        for w in [120.0, 190.0] {
            assert_eq!(
                tools_mode(w, new_w, 3, hints).map(|(m, _)| m),
                Some(ToolsMode::Overflow),
                "{w}"
            );
        }
        assert_eq!(tools_mode(1000.0, new_w, 0, 0.0), None);
    }

    /// Text shapes of one frame with the top-left of each: `(text, pos)`.
    fn texts(out: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
        fn walk(s: &egui::Shape, v: &mut Vec<(String, egui::Pos2)>) {
            match s {
                egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, v)),
                egui::Shape::Text(t) => v.push((t.galley.text().to_owned(), t.pos)),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    #[test]
    fn narrow_bars_keep_close_group_and_the_splits_at_120_190_and_250() {
        for width in [60.0, 86.0, 120.0, 190.0, 250.0] {
            reaches_group_actions(width);
        }
    }

    fn reaches_group_actions(width: f32) {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        let tabs = [tab("zsh", false, false)];
        let mut opts = TabBarOptions::new("narrow");
        opts.close_plate = true;
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(width, 36.0));
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            time += 0.1;
            let mut got = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| got = show(ui, bar, &tabs, 0, &opts));
            out.textures_delta.clear();
            (got, out)
        };
        frame(vec![]);
        // The `…` plate sits at the bar's right end.
        let more = pos2(bar.max.x - 10.0 - PLATE_ICON_ONLY / 2.0 - 4.0, 18.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(more)]);
        frame(vec![button(more, true)]);
        frame(vec![button(more, false)]);
        let (_, out) = frame(vec![]);
        let items = texts(&out);
        let find = |what: &str| {
            items
                .iter()
                .find(|(t, _)| t.contains(what))
                .map(|(_, p)| *p + vec2(6.0, 6.0))
                .unwrap_or_else(|| panic!("menu has no {what:?}: {items:?}"))
        };
        let mut wanted = vec![
            ("Close group", TabAction::CloseGroup),
            ("Split group right", TabAction::SplitRight),
            ("Split group down", TabAction::SplitDown),
        ];
        // `+` joins the menu when the two plates would leave under a tab's minimum width.
        let merged =
            width - (PLATE_ICON_ONLY + 2.0 * CELL_PAD) - (2.0 * 10.0 + PLATE_ICON_ONLY + 4.0)
                < MIN_TAB_W;
        if merged {
            wanted.insert(0, ("New tab or launcher", TabAction::New));
        }
        // The active tab keeps some visible, clickable width either way.
        let seen = visible_tabs(&ctx, &opts);
        assert!(
            seen.first().is_some_and(|(_, r)| r.width() > 8.0),
            "no tab reachable at {width}: {seen:?}"
        );
        for (what, want) in wanted {
            let at = find(what);
            let mut got = None;
            frame(vec![egui::Event::PointerMoved(at)]);
            let (a, _) = frame(vec![button(at, true)]);
            got = got.or(a);
            let (b, _) = frame(vec![button(at, false)]);
            got = got.or(b);
            let (c, _) = frame(vec![]);
            got = got.or(c);
            assert_eq!(got, Some(want), "{what} at {width}");
            // Reopen the menu for the next one.
            frame(vec![egui::Event::PointerMoved(more)]);
            frame(vec![button(more, true)]);
            frame(vec![button(more, false)]);
            frame(vec![]);
        }
    }

    #[test]
    fn labels_are_tmux_style() {
        assert_eq!(tab_label(0, "claude", true), "1:claude*");
        assert_eq!(tab_label(2, "zsh", false), "3:zsh");
    }

    #[test]
    fn session_names() {
        assert_eq!(session_name(None, "zsh"), "zsh");
        assert_eq!(session_name(Some(&info(None, None)), "zsh"), "zsh");
        assert_eq!(
            session_name(Some(&info(Some("x"), Some(AgentKind::Claude))), "zsh"),
            "claude"
        );
        assert_eq!(
            session_name(Some(&info(Some("me@mac:~/code/api"), None)), "zsh"),
            "api"
        );
        assert_eq!(session_name(Some(&info(Some("vim"), None)), "zsh"), "vim");
    }

    #[test]
    fn strips_spinner_and_status_glyphs() {
        for (from, to) in [
            ("⠋ Fix quota bars", "Fix quota bars"),
            ("✳ Claude Code", "Claude Code"),
            ("✻  Editing  ", "Editing"),
            ("plain", "plain"),
            ("⠋", ""),
            ("✻ ⠋ Editing", "Editing"),
            ("● *foo", "*foo"),
        ] {
            assert_eq!(strip_status_glyphs(from), to, "{from:?}");
        }
    }

    #[test]
    fn agent_uses_trimmed_osc_title() {
        let i = info(Some("⠋ Fix quota bars "), Some(AgentKind::Claude));
        assert_eq!(display_title(Some(&i), "zsh"), "Fix quota bars");
    }

    #[test]
    fn shell_keeps_last_path_component() {
        let i = info(Some("user@host:~/src/22nd"), None);
        assert_eq!(display_title(Some(&i), "zsh"), "22nd");
    }

    #[test]
    fn empty_agent_title_falls_back_to_session_name() {
        for t in [None, Some(""), Some("  "), Some("⠋")] {
            let i = info(t, Some(AgentKind::Codex));
            assert_eq!(display_title(Some(&i), "zsh"), "codex", "{t:?}");
        }
        assert_eq!(display_title(None, "zsh"), "zsh");
    }

    fn tab(name: &str, agent: bool, running: bool) -> TabInfo {
        let status = match (agent, running) {
            (_, true) => PaneStatus::Running,
            (true, false) => PaneStatus::Idle,
            (false, false) => PaneStatus::None,
        };
        TabInfo {
            key: 0,
            name: name.into(),
            title: name.into(),
            program: if agent {
                Program::Claude
            } else {
                Program::Shell
            },
            status,
            agent_running: running,
        }
    }

    fn cap(title: &str, program: Program, status: PaneStatus) -> TabInfo {
        TabInfo {
            key: 0,
            name: title.into(),
            title: title.into(),
            program,
            status,
            agent_running: status == PaneStatus::Running,
        }
    }

    /// Every leaf shape of a frame with its clip rect.
    fn leaves(out: &egui::FullOutput) -> Vec<(egui::Shape, Rect)> {
        fn walk(s: &egui::Shape, clip: Rect, v: &mut Vec<(egui::Shape, Rect)>) {
            match s {
                egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, clip, v)),
                s => v.push((s.clone(), clip)),
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, c.clip_rect, &mut v);
        }
        v
    }

    fn rounded(out: &egui::FullOutput, radius: u8) -> Vec<egui::epaint::RectShape> {
        leaves(out)
            .into_iter()
            .filter_map(|(s, _)| match s {
                egui::Shape::Rect(r)
                    if r.corner_radius == egui::CornerRadius::same(radius)
                        && r.blur_width == 0.0 =>
                {
                    Some(r)
                }
                _ => None,
            })
            .collect()
    }

    /// Text shapes with their painted bounds.
    fn text_rects(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        leaves(out)
            .into_iter()
            .filter_map(|(s, _)| match &s {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), s.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    fn click_at(ctx: &egui::Context, run: &mut dyn FnMut(&mut egui::Ui), at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, &mut *run, vec![egui::Event::PointerMoved(at)]);
        frame(ctx, &mut *run, vec![button(true)]);
        frame(ctx, &mut *run, vec![button(false)]);
    }

    #[test]
    fn capsule_shows_program_icon_title_and_status() {
        let ctx = ctx();
        let tabs = [
            cap("Fix quota bars", Program::Claude, PaneStatus::Running),
            cap("Theme colours", Program::Codex, PaneStatus::Waiting),
            cap("zsh · 22nd", Program::Shell, PaneStatus::None),
        ];
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 36.0));
        let out = frame(
            &ctx,
            |ui| {
                show(ui, bar, &tabs, 1, &TabBarOptions::new("caps"));
            },
            Vec::new(),
        );
        let texts = text_rects(&out);
        for t in &tabs {
            assert!(
                texts.iter().any(|(s, _)| s == &t.title),
                "{:?} missing: {texts:?}",
                t.title
            );
        }
        assert!(
            !texts
                .iter()
                .any(|(s, _)| s.starts_with("1:") || s.starts_with("2:")),
            "no tmux index prefix: {texts:?}"
        );
        // One 30 px capsule (radius 15) per tab, 6 px apart, each with a 22 px icon square.
        let caps = rounded(&out, CAP_RADIUS);
        assert_eq!(caps.len(), 3, "{caps:?}");
        let mut caps: Vec<Rect> = caps.iter().map(|r| r.rect).collect();
        caps.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        for c in &caps {
            assert!((c.height() - CAP_H).abs() < 0.01, "{c:?}");
        }
        for w in caps.windows(2) {
            assert!((w[1].min.x - w[0].max.x - CAP_GAP).abs() < 0.01, "{w:?}");
        }
        let squares = rounded(&out, ICON_RADIUS);
        assert_eq!(squares.len(), 3);
        for (sq, c) in squares.iter().zip(&caps) {
            assert!((sq.rect.width() - ICON_BOX).abs() < 0.01);
            assert!(c.contains_rect(sq.rect));
        }
        // The active capsule is the card (with a shadow), the others the surface.
        let fills: Vec<_> = rounded(&out, CAP_RADIUS).iter().map(|r| r.fill).collect();
        assert!(fills.contains(&t().card) && fills.contains(&t().surface));
        assert!(leaves(&out).iter().any(|(s, _)| matches!(s,
            egui::Shape::Rect(r) if r.blur_width > 0.0)));
        // Logos for Claude and Codex (textures), the terminal glyph for the shell.
        let images = leaves(&out)
            .iter()
            .filter(|(s, _)| {
                matches!(s, egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default())
            })
            .count();
        assert_eq!(images, 2);
        assert!(texts.iter().any(|(s, _)| s == &Icon::Terminal.to_string()));
        // Running: the spinner arc in `running`; Waiting: the dot in `waiting`; none: nothing.
        let spinner = leaves(&out).iter().any(|(s, _)| {
            matches!(s,
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(t().running))
        });
        assert!(spinner);
        let dots: Vec<_> = leaves(&out)
            .into_iter()
            .filter_map(|(s, _)| match s {
                egui::Shape::Circle(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(dots.iter().any(|c| c.fill == t().waiting));
        assert!(dots.iter().all(|c| caps[1].contains(c.center)), "{dots:?}");
    }

    #[test]
    fn capsule_text_meets_contrast_in_both_themes() {
        use twenty2nd_ui::theme::{contrast, dark, light};
        for th in [dark(), light()] {
            assert!(contrast(th.fg, th.card) >= 4.5, "{}", th.name);
            assert!(contrast(th.dim, th.surface) >= 4.5, "{}", th.name);
            assert!(contrast(th.fg, th.surface) >= 4.5, "{}", th.name);
        }
    }

    #[test]
    fn min_width_shows_icon_six_chars_and_ellipsis() {
        let ctx = ctx();
        let _ = frame(
            &ctx,
            |ui| {
                let painter = ui.painter();
                let slot = Rect::from_min_size(pos2(0.0, 0.0), vec2(MIN_TAB_W, 36.0));
                let l = CapsuleLayout::new(slot, true);
                let fit = draw::fit_width(
                    painter,
                    "abcdefghijklmnopqrstuvwxyz",
                    title_font(),
                    l.title.width(),
                );
                assert!(fit.chars().count() >= 7, "{fit:?} at {MIN_TAB_W}");
                assert!(fit.ends_with('…'));
            },
            Vec::new(),
        );
    }

    #[test]
    fn long_title_is_ellipsized_inside_capsule() {
        let ctx = ctx();
        let long = "x".repeat(200);
        let emoji = "🚀🔥✨ deploy 🎉".repeat(20);
        let cjk = "修复配额栏的显示问题并更新主题颜色".repeat(8);
        let tabs = [
            cap(&long, Program::Claude, PaneStatus::Running),
            cap(&emoji, Program::Codex, PaneStatus::Done),
            cap(&cjk, Program::Shell, PaneStatus::None),
        ];
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 36.0));
        let opts = TabBarOptions::new("long");
        let mut run = |ui: &mut egui::Ui| {
            show(ui, bar, &tabs, 0, &opts);
        };
        for hover in 0..3 {
            frame(&ctx, &mut run, Vec::new());
            let seen = visible_tabs(&ctx, &opts);
            assert_eq!(seen.len(), 3, "{seen:?}");
            let at = CapsuleLayout::new(seen[hover].1, true).title.center();
            let out = frame(&ctx, &mut run, vec![egui::Event::PointerMoved(at)]);
            let texts = text_rects(&out);
            for (i, slot) in &seen {
                let l = CapsuleLayout::new(*slot, tabs[*i].status.shows_mark());
                let (s, r) = texts
                    .iter()
                    .find(|(_, r)| l.capsule.contains(r.center()) && l.title.contains(r.center()))
                    .unwrap_or_else(|| panic!("no title in tab {i}: {texts:?}"));
                assert!(s.ends_with('…'), "tab {i} not cut: {s:?}");
                assert!(
                    l.title.expand(0.5).contains_rect(*r),
                    "tab {i}: {r:?} vs {:?}",
                    l.title
                );
                if let Some(m) = l.mark {
                    assert!(!r.intersects(m), "tab {i} title over its mark");
                }
                assert!(!r.intersects(l.close), "tab {i} title over its close");
            }
        }
    }

    #[test]
    fn many_tabs_shrink_to_min_without_overlap() {
        let ctx = ctx();
        let tabs: Vec<TabInfo> = (0..20)
            .map(|i| {
                cap(
                    &format!("a long agent task title number {i}"),
                    Program::Claude,
                    if i % 2 == 0 {
                        PaneStatus::Running
                    } else {
                        PaneStatus::Idle
                    },
                )
            })
            .collect();
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 36.0));
        let mut opts = TabBarOptions::new("twenty");
        opts.close_plate = true;
        let natural = vec![400.0; 20];
        let plan = Plan::new(bar, &natural, 120.0, &opts);
        assert!(plan
            .tabs
            .iter()
            .all(|t| (t.width() - MIN_TAB_W).abs() < 0.01));
        assert!(plan.max_offset() > 0.0, "overflow scrolls");
        let caps: Vec<Rect> = plan
            .tabs
            .iter()
            .map(|s| CapsuleLayout::new(*s, true).capsule)
            .collect();
        for w in caps.windows(2) {
            assert!(w[1].min.x - w[0].max.x >= CAP_GAP - 0.01, "{w:?}");
        }
        for s in &plan.tabs {
            let l = CapsuleLayout::new(*s, true);
            assert!(l.capsule.contains_rect(l.icon));
            assert!(l.icon.max.x <= l.title.min.x);
            assert!(l.title.max.x <= l.mark.unwrap().min.x);
            assert!(l.mark.unwrap().max.x <= l.close.min.x);
            assert!(l.capsule.contains_rect(l.close));
        }
        // Drawn: everything stays inside the bar, the active (last) tab is revealed.
        for active in [0, 19] {
            let out = frame(
                &ctx,
                |ui| {
                    show(ui, bar, &tabs, active, &opts);
                },
                Vec::new(),
            );
            for s in &out.shapes {
                let seen = s.shape.visual_bounding_rect().intersect(s.clip_rect);
                assert!(
                    seen.is_negative() || bar.expand(0.5).contains_rect(seen),
                    "{seen:?}"
                );
            }
            assert_tab_bar_shapes(&out.shapes);
            let seen = visible_tabs(&ctx, &opts);
            assert!(
                seen.iter()
                    .any(|(i, r)| *i == active && r.width() >= MIN_TAB_W - 0.01),
                "{seen:?}"
            );
        }
    }

    #[test]
    fn leading_keeps_room_free_at_the_left() {
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 36.0));
        let mut opts = TabBarOptions::new("lead");
        assert_eq!(opts.leading, 0.0);
        let plan = Plan::new(bar, &[200.0], 120.0, &opts);
        assert_eq!(plan.tabs[0].min.x, 0.0);
        opts.leading = 40.0;
        let plan = Plan::new(bar, &[200.0], 120.0, &opts);
        assert_eq!(plan.viewport.min.x, 40.0);
        assert_eq!(plan.tabs[0].min.x, 40.0);
        // Nothing is painted in the slot: not the bar fill, its rules nor the focus accent.
        opts.focus = BarFocus::Focused;
        let ctx = ctx();
        let tabs = many(3);
        let out = frame(
            &ctx,
            |ui| {
                show(ui, bar, &tabs, 0, &opts);
            },
            Vec::new(),
        );
        for (s, clip) in leaves(&out) {
            let r = s.visual_bounding_rect().intersect(clip);
            if !r.is_negative() && r.width() > 0.0 {
                assert!(r.min.x >= 40.0 - 0.01, "{s:?} in the leading slot");
            }
        }
    }

    #[test]
    fn close_appears_on_hover_and_closes() {
        let ctx = ctx();
        let tabs = [
            cap("one", Program::Shell, PaneStatus::None),
            cap("two", Program::Claude, PaneStatus::Running),
        ];
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 36.0));
        let opts = TabBarOptions::new("close");
        let mut got = None;
        let x = Icon::X.to_string();
        let out = frame(
            &ctx,
            |ui| {
                show(ui, bar, &tabs, 0, &opts);
            },
            Vec::new(),
        );
        assert!(
            !text_rects(&out).iter().any(|(s, _)| *s == x),
            "no close until hovered"
        );
        let seen = visible_tabs(&ctx, &opts);
        for (i, slot) in seen.clone() {
            let l = CapsuleLayout::new(slot, tabs[i].status.shows_mark());
            let out = frame(
                &ctx,
                |ui| {
                    show(ui, bar, &tabs, 0, &opts);
                },
                vec![egui::Event::PointerMoved(l.title.center())],
            );
            let closes: Vec<_> = text_rects(&out)
                .into_iter()
                .filter(|(s, _)| *s == x)
                .collect();
            assert_eq!(closes.len(), 1, "tab {i}: {closes:?}");
            assert!(
                l.close.contains(closes[0].1.center()),
                "tab {i}: {closes:?}"
            );
            if let Some(m) = l.mark {
                assert!(m.max.x <= l.close.min.x, "the close sits right of the mark");
            }
        }
        let l = CapsuleLayout::new(seen[1].1, true);
        let mut run = |ui: &mut egui::Ui| {
            got = got.or(show(ui, bar, &tabs, 0, &opts));
        };
        frame(
            &ctx,
            &mut run,
            vec![egui::Event::PointerMoved(l.title.center())],
        );
        click_at(&ctx, &mut run, l.close.center());
        frame(&ctx, &mut run, Vec::new());
        assert_eq!(got, Some(TabAction::Close(1)));
    }

    #[test]
    fn drag_reorder_still_works() {
        let ctx = ctx();
        let mut tabs = many(3);
        for (i, t) in tabs.iter_mut().enumerate() {
            t.key = 100 + i as u64;
        }
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 36.0));
        let mut opts = TabBarOptions::new("drag");
        opts.drag_source = Some(7);
        let mut run = |ui: &mut egui::Ui| {
            show(ui, bar, &tabs, 0, &opts);
        };
        frame(&ctx, &mut run, Vec::new());
        let seen = visible_tabs(&ctx, &opts);
        let from = CapsuleLayout::new(seen[0].1, false).title.center();
        let press = egui::Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut run, vec![egui::Event::PointerMoved(from)]);
        frame(&ctx, &mut run, vec![press]);
        for dx in [10.0, 40.0, 200.0] {
            frame(
                &ctx,
                &mut run,
                vec![egui::Event::PointerMoved(from + vec2(dx, 0.0))],
            );
        }
        let drag = egui::DragAndDrop::payload::<TabDrag>(&ctx).expect("a tab is being dragged");
        assert_eq!(
            *drag,
            TabDrag {
                source: 7,
                index: 0,
                key: 100,
                label: tabs[0].title.clone()
            }
        );
        // Dropped past the third tab's centre, it goes to the end.
        let at = from.x + 200.0;
        let seen = visible_tabs(&ctx, &opts);
        assert_eq!(drop_slot(&seen, 3, seen[2].1.center().x + 1.0), 3);
        assert!(drop_slot(&seen, 3, at) >= 1);
    }

    #[test]
    fn capsule_audit_accepts_rounding_only_inside_tab_bars() {
        use egui::epaint::{CircleShape, ClippedShape, RectShape};
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 36.0));
        let capsule = Rect::from_min_size(pos2(6.0, 3.0), vec2(150.0, CAP_H));
        let icon = Rect::from_min_size(pos2(11.0, 7.0), vec2(ICON_BOX, ICON_BOX));
        let shapes = |clip: Rect| {
            vec![
                ClippedShape::new(
                    clip,
                    egui::Shape::Rect(RectShape::filled(capsule, CAP_RADIUS, t().surface)),
                ),
                ClippedShape::new(
                    clip,
                    egui::Shape::Rect(RectShape::filled(icon, ICON_RADIUS, t().claude)),
                ),
                ClippedShape::new(
                    clip,
                    egui::Shape::Circle(CircleShape::filled(pos2(120.0, 18.0), 4.0, t().waiting)),
                ),
            ]
        };
        assert!(twenty2nd_ui::audit::audit(&square_capsules(&shapes(bar))).is_empty());
        // Outside a tab bar (a clip taller than the bar), the same shapes are flagged.
        let tall = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 400.0));
        assert_eq!(
            twenty2nd_ui::audit::audit(&square_capsules(&shapes(tall))).len(),
            3
        );
        // Nor in a clip too short to hold a capsule (a row, a plate).
        let short = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 20.0));
        assert_eq!(
            twenty2nd_ui::audit::audit(&square_capsules(&shapes(short))).len(),
            3
        );
        // Another radius in a tab bar is still flagged.
        let odd = vec![ClippedShape::new(
            bar,
            egui::Shape::Rect(RectShape::filled(capsule, 4, t().surface)),
        )];
        assert_eq!(twenty2nd_ui::audit::audit(&square_capsules(&odd)).len(), 1);
    }

    #[test]
    fn icons_and_close_follow_the_agent() {
        assert_eq!(
            tab_icon(&cap("x", Program::Codex, PaneStatus::Idle)),
            Icon::Bot
        );
        assert_eq!(tab_icon(&tab("claude", true, true)), Icon::Bot);
        assert_eq!(tab_icon(&tab("zsh", false, false)), Icon::SquareTerminal);
        assert_eq!(
            close_action(&tab("claude", true, true)),
            Action::CloseTabWithAgent
        );
        assert_eq!(close_action(&tab("zsh", false, false)), Action::CloseTab);
    }

    #[test]
    fn tabbar_passes_audit() {
        let tabs = [
            tab("claude", true, true),
            tab("cargo", false, false),
            tab("zsh", false, false),
        ];
        for ppp in [1.0, 1.5, 2.0] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::install_style(&ctx);
            ctx.set_pixels_per_point(ppp);
            for hover in [None, Some(pos2(500.0, 18.0))] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
                    events: hover.map(egui::Event::PointerMoved).into_iter().collect(),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let bar = Rect::from_min_max(pos2(300.0, 0.0), pos2(1440.0, 36.0));
                    assert_eq!(show(ui, bar, &tabs, 0, &TabBarOptions::new("bar")), None);
                });
                out.textures_delta.clear();
                assert_tab_bar_shapes(&out.shapes);
            }
        }
    }

    fn many(n: usize) -> Vec<TabInfo> {
        (0..n)
            .map(|i| tab(&format!("session-number-{i}"), false, false))
            .collect()
    }

    fn frame(
        ctx: &egui::Context,
        run: impl FnMut(&mut egui::Ui),
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, run);
        out.textures_delta.clear();
        out
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        ctx
    }

    #[test]
    fn widths_shrink_to_the_min_then_scroll() {
        assert_eq!(fit_widths(&[100.0, 120.0], 300.0, 50.0), [100.0, 120.0]);
        // 100 + 300 does not fit in 250: the long one gives way to the common cap.
        assert_eq!(fit_widths(&[100.0, 300.0], 250.0, 50.0), [100.0, 150.0]);
        assert_eq!(fit_widths(&[200.0; 10], 400.0, 50.0), [50.0; 10]);
        assert_eq!(fit_widths(&[200.0; 10], 4000.0, 50.0), [200.0; 10]);
    }

    #[test]
    fn thirty_tabs_stay_inside_a_narrow_bar() {
        let bar = Rect::from_min_max(pos2(300.0, 0.0), pos2(700.0, 36.0));
        let opts = TabBarOptions::new("bar");
        let natural = vec![220.0; 30];
        let plan = Plan::new(bar, &natural, 120.0, &opts);
        assert!(plan.tabs.iter().all(|t| t.width() >= MIN_TAB_W));
        assert!(plan.max_offset() > 0.0);
        let new = plan.new.unwrap();
        assert!(bar.contains_rect(new), "{new:?}");
        assert!(bar.contains_rect(plan.tools.unwrap()));
        assert!(new.min.x >= plan.viewport.max.x - 0.01);
        for offset in [0.0, 500.0, plan.max_offset()] {
            for i in 0..30 {
                if let Some((_, vis)) = plan.visible_tab(i, offset) {
                    assert!(bar.contains_rect(vis), "{i} at {offset}: {vis:?}");
                    assert!(plan.viewport.contains_rect(vis));
                }
            }
        }
        // The last tab can be scrolled to, and revealing the active one finds it.
        let last = plan.reveal(29, 0.0);
        assert_eq!(last, plan.max_offset());
        let (t, vis) = plan.visible_tab(29, last).unwrap();
        assert_eq!(t, vis);
        assert_eq!(plan.reveal(29, last), last);
        assert!(plan.reveal(0, last) < 1.0);
    }

    #[test]
    fn plates_are_optional_and_a_tiny_bar_drops_the_tools() {
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 36.0));
        let mut opts = TabBarOptions::new("bar");
        opts.split_plates = false;
        opts.new_tab_plate = false;
        let plan = Plan::new(bar, &[100.0], 120.0, &opts);
        assert!(plan.new.is_none() && plan.tools.is_none());
        assert_eq!(plan.viewport, bar);
        let tiny = Rect::from_min_max(pos2(0.0, 0.0), pos2(150.0, 36.0));
        let plan = Plan::new(tiny, &[100.0], 120.0, &TabBarOptions::new("bar"));
        assert!(plan.tools.is_none() && plan.new.is_some());
    }

    #[test]
    fn narrow_bar_paints_only_inside_itself() {
        let ctx = ctx();
        let bar = Rect::from_min_max(pos2(300.0, 0.0), pos2(700.0, 36.0));
        let tabs = many(30);
        let hover = vec![egui::Event::PointerMoved(pos2(400.0, 18.0))];
        for events in [Vec::new(), hover] {
            let out = frame(
                &ctx,
                |ui| {
                    show(ui, bar, &tabs, 17, &TabBarOptions::new("bar"));
                },
                events,
            );
            assert_tab_bar_shapes(&out.shapes);
            for s in &out.shapes {
                let seen = s.shape.visual_bounding_rect().intersect(s.clip_rect);
                assert!(
                    seen.is_negative() || bar.expand(0.5).contains_rect(seen),
                    "{seen:?}"
                );
            }
        }
    }

    #[test]
    fn two_bars_in_one_frame_do_not_clash() {
        let (a, b) = (TabBarOptions::new("group-a"), TabBarOptions::new("group-b"));
        for i in 0..3 {
            assert_ne!(a.tab_id(i), b.tab_id(i));
        }
        assert_ne!(a.tab_id(0), a.tab_id(1));
        assert_ne!(a.drag_id(), b.drag_id());
        let ctx = ctx();
        let tabs = many(3);
        let out = frame(
            &ctx,
            |ui| {
                // Same tabs in two bars (egui forgives an id reused on the same rect).
                let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 36.0));
                show(ui, bar, &tabs, 0, &a);
                show(ui, bar.translate(vec2(0.0, 60.0)), &tabs, 0, &b);
            },
            Vec::new(),
        );
        let clash = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text().contains('\u{1f525}'),
            _ => false,
        });
        assert!(!clash, "egui reported an id clash");
    }
}
