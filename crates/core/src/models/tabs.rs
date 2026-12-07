//! The tab bar's model (mockup v5 `.capx`): what a tab shows, the capsule layout, the bar's
//! plan (strip, new-tab plate, buttons; horizontal or vertical), its scrolling, and the
//! drop-slot maths a dragged tab uses. Geometry only: frontends paint it, keep each bar's
//! [`TabBarRects`] from the frame they drew, and report clicks as [`TabAction`]s.

use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::{LAYOUT_TITLE_HEIGHT, PLATE_ICON_ONLY, PLATE_SM_ICON_ONLY};
use twenty2nd_design::Rgba;
use twenty2nd_proto::{AgentKind, SessionInfo};

use crate::geom::{pos2, vec2, Pos2, Rect};
use crate::models::frame::{TOGGLE_RADIUS, TOGGLE_SIZE};
use crate::models::measure::ellipsize;
use crate::workspace::pane_status::PaneStatus;

/// Gap between a capsule's icon square and its title.
const GAP: f32 = 8.0;
/// Padding either side of the new-tab plate and the tool plates.
pub const CELL_PAD: f32 = 5.0;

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
    ellipsize(last, 18)
}

/// The longest program title shown, in chars (the 7501 parser's own bound on `title`).
pub const MAX_PROGRAM_TITLE: usize = 192;

/// A program's 7501 `title` made fit for a label: run through the report sanitizer again (the
/// daemon's word is not trusted), trimmed and cut to [`MAX_PROGRAM_TITLE`]; `None` when that
/// leaves nothing or the sanitizer refuses it.
pub fn program_label(title: &str) -> Option<String> {
    let clean = twenty2nd_term::program::sanitize(title)?;
    let clean = clean.trim();
    (!clean.is_empty()).then(|| ellipsize(clean, MAX_PROGRAM_TITLE))
}

/// The longest user label (Rename Tab / Rename Pane, G6), in chars.
pub const MAX_LABEL: usize = 64;

/// A user's tab or pane label made fit to keep and show: control characters and line or
/// paragraph separators become spaces, bidi overrides and invisible format characters go (as
/// in a 7501 title, [`twenty2nd_term::program::sanitize`]), and the rest is trimmed and cut to
/// [`MAX_LABEL`] chars. `None` when nothing is left: an empty answer clears the label.
pub fn clean_label(text: &str) -> Option<String> {
    let spaced: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = twenty2nd_term::program::sanitize(&spaced)?;
    let mut chars = clean.trim().chars();
    let mut cut: Vec<char> = chars.by_ref().take(MAX_LABEL).collect();
    // A cut inside a cluster (before a combining mark, a joiner, a variation selector or a
    // skin tone) drops that cluster's start too; a joiner is never left at the end (it would
    // be removed on the next load, so the label would not survive a save unchanged).
    if chars.next().is_some_and(extends_cluster) {
        while cut.last().is_some_and(|&c| extends_cluster(c)) {
            cut.pop();
        }
        cut.pop();
    }
    while cut.last() == Some(&'\u{200D}') {
        cut.pop();
    }
    let cut: String = cut.into_iter().collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

/// A char that belongs to the cluster before it: a combining mark, ZWJ, a variation selector
/// or an emoji skin tone.
fn extends_cluster(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
        || c == '\u{200D}'
        || ('\u{FE00}'..='\u{FE0F}').contains(&c)
        || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// Title to show for a session (tab capsule and pane header): the user's label (`label`, see
/// [`clean_label`]), else the title its program reported through OSC 7501 (`program`, see
/// [`program_label`]), else an agent's own (OSC) title with leading spinner/status glyphs
/// stripped, else [`session_name`].
pub fn display_title(
    label: Option<&str>,
    info: Option<&SessionInfo>,
    program: Option<&str>,
    shell: &str,
) -> String {
    if let Some(label) = label.and_then(clean_label) {
        return label;
    }
    if let Some(label) = program.and_then(program_label) {
        return label;
    }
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

/// The status mark a tab shows for its (most urgent) `status`: Running, Waiting, Error or
/// Done, while "Status on tabs" (`show_status`) is on. The capsule and the sidebar's tab rows
/// (F2) read it here, so they never disagree.
pub fn capsule_mark(status: PaneStatus, show_status: bool) -> Option<MarkKind> {
    Option::<MarkKind>::from(status).filter(|_| show_status && status.shows_mark())
}

/// The tab's icon (launcher rows): a bot for an agent, a terminal otherwise.
pub fn tab_icon(info: &TabInfo) -> Icon {
    if info.program == Program::Shell {
        Icon::SquareTerminal
    } else {
        Icon::Bot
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

/// Width of everything in a tab slot but its title.
fn fixed_w(mark: bool) -> f32 {
    let mark = if mark { MARK_GAP + MARK_W } else { 0.0 };
    CAP_GAP + CAP_PAD_L + ICON_BOX + GAP + mark + CLOSE_GAP + CLOSE_W + CLOSE_PAD_R
}

/// A tab slot's natural width for a title `title_w` wide (with its status mark when `mark`),
/// capped at the capsule's maximum.
pub fn natural_w(title_w: f32, mark: bool) -> f32 {
    let w = fixed_w(mark) + title_w;
    w.min(CAP_GAP + MAX_CAP_W)
}

/// Where a capsule's parts sit in its tab slot (the slot also holds the gap before it), in
/// core [`Rect`]s or (through [`CapsuleLayout::map`]) the frontend's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapsuleLayout<R = Rect> {
    pub capsule: R,
    pub icon: R,
    /// The room the (cut) title is drawn in.
    pub title: R,
    /// The status mark's box, when the status shows one.
    pub mark: Option<R>,
    /// The close plate (shown on hover); right of the mark, else where the mark would be.
    pub close: R,
}

impl<R> CapsuleLayout<R> {
    /// Every rect through `f`.
    pub fn map<S>(self, f: impl Fn(R) -> S) -> CapsuleLayout<S> {
        CapsuleLayout {
            capsule: f(self.capsule),
            icon: f(self.icon),
            title: f(self.title),
            mark: self.mark.map(&f),
            close: f(self.close),
        }
    }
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

/// `program`'s solid icon plate in `theme` and the ink of its one-colour glyph on it (Rex):
/// Claude its orange, a shell the running green, Codex the theme's pale neutral (`dim`).
pub fn program_plate(theme: &Theme, program: Program) -> (Rgba, Rgba) {
    let fill = match program {
        Program::Claude => theme.claude,
        Program::Codex => theme.dim,
        Program::Shell => theme.running,
    };
    (fill, theme.ink_on(fill))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Select(usize),
    Close(usize),
    New,
    /// The bar's close-group button (its group goes).
    CloseGroup,
    /// The eye: show or hide the selected worktree's changes.
    Changes,
    /// The ⌘ button: open the launcher.
    Launcher,
}

/// The title row's top-right buttons (Rex): the changes eye and the ⌘ launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleButtons {
    /// The selected worktree has uncommitted changes: a dot on the eye.
    pub changes_dot: bool,
}

/// The drag-and-drop payload of a tab being dragged: which bar it left (the bar's drag
/// source), its index and key there, and its label for the ghost.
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

/// A bar button: a square plate (radius [`TOOL_RADIUS`]), `surface` on hover.
pub const TOOL: f32 = TOGGLE_SIZE;
pub const TOOL_RADIUS: u8 = TOGGLE_RADIUS;
/// Space between two bar buttons, and either side of the row of them.
pub const TOOL_GAP: f32 = 4.0;
pub const TOOL_PAD: f32 = 6.0;
/// The widest row of bar buttons (close group, eye, ⌘).
pub const TOOLS_MAX_W: f32 = 2.0 * TOOL_PAD + 3.0 * TOOL + 2.0 * TOOL_GAP;
/// The eye's changes dot: diameter, and its centre's inset from the button's top-right.
pub const DOT_D: f32 = 6.0;
pub const DOT_INSET: f32 = 7.0;

/// Width of a row of `n` bar buttons with its padding.
pub fn tools_w(n: usize) -> f32 {
    let n = n as f32;
    2.0 * TOOL_PAD + n * TOOL + (n - 1.0).max(0.0) * TOOL_GAP
}

/// The `…` plate that holds the bar's buttons on a narrow bar.
pub const OVERFLOW_W: f32 = 2.0 * 10.0 + PLATE_ICON_ONLY + 4.0;

/// The rects one tab bar drew in its last frame: the explicit state drop targeting and the
/// launcher's anchor read (a frontend fills it as it draws the bar).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabBarRects {
    /// The tabs shown: (index, visible rect).
    pub visible: Vec<(usize, Rect)>,
    /// The `+` plate, when one was drawn (what the launcher hangs under).
    pub new_plate: Option<Rect>,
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

/// [`drop_slot`] along the bar's axis: `pos.y` in a vertical bar, `pos.x` otherwise.
pub fn drop_slot_at(visible: &[(usize, Rect)], count: usize, pos: Pos2, vertical: bool) -> usize {
    if !vertical {
        return drop_slot(visible, count, pos.x);
    }
    visible
        .iter()
        .find(|(_, r)| pos.y < r.center().y)
        .map(|(i, _)| *i)
        .or_else(|| visible.last().map(|(i, _)| i + 1))
        .unwrap_or(count)
}

/// [`slot_x`] along the bar's axis: the slot's top edge in a vertical bar.
pub fn slot_pos(visible: &[(usize, Rect)], slot: usize, bar: Rect, vertical: bool) -> f32 {
    if !vertical {
        return slot_x(visible, slot, bar);
    }
    visible
        .iter()
        .find(|(i, _)| *i == slot)
        .map(|(_, r)| r.min.y)
        .or_else(|| {
            visible
                .iter()
                .find(|(i, _)| i + 1 == slot)
                .map(|(_, r)| r.max.y)
        })
        .unwrap_or(bar.min.y)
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

/// How the bar's buttons (close group, eye, ⌘) are laid out in the room a bar has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsMode {
    /// Icon buttons, no text.
    Icons,
    /// One `…` plate that opens them as a menu.
    Overflow,
}

/// The layout of `count` bar buttons that still leaves a tab its minimum width next to the
/// new-tab plate in a bar `bar_w` wide, with its width; `None` when there are none, or not
/// even the `…` plate fits (a tiny bar).
pub fn tools_mode(bar_w: f32, new_w: f32, count: usize) -> Option<(ToolsMode, f32)> {
    if count == 0 {
        return None;
    }
    let icons = tools_w(count);
    if icons <= bar_w - new_w - MIN_TAB_W {
        return Some((ToolsMode::Icons, icons));
    }
    // The `…` plate holds the buttons: it is reserved before the tab strip gets its width,
    // so a narrow bar's strip shrinks (and scrolls) instead of losing it.
    (OVERFLOW_W + new_w <= bar_w).then_some((ToolsMode::Overflow, OVERFLOW_W))
}

/// `rect` without the `leading` width kept free at its left end.
pub fn after_leading(rect: Rect, leading: f32) -> Rect {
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
    /// Lay out `widths` (already fitted) inside `rect`, right of the `leading` width kept
    /// free at its left, with the new-tab plate when `new_tab_plate`. `tools_w` is the bar
    /// buttons' width (0 for none); they are dropped when they would leave no room for a tab.
    pub fn new(
        rect: Rect,
        natural: &[f32],
        tools_w: f32,
        leading: f32,
        new_tab_plate: bool,
    ) -> Self {
        let rect = after_leading(rect, leading);
        let new_w = if new_tab_plate {
            PLATE_ICON_ONLY + 2.0 * CELL_PAD
        } else {
            0.0
        };
        let tools_w = if tools_w > 0.0 && tools_w + new_w <= rect.width() {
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
        let new = new_tab_plate.then(|| {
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

/// Height of one tab's slot in a vertical bar: a capsule and the gap after it.
const V_SLOT: f32 = CAP_H + CAP_GAP;

/// Where everything sits in a vertical bar (tab bar position Left / Right): the tabs stacked
/// top to bottom in a scrolling strip, the `+` and the bar's buttons in a footer row.
#[derive(Debug, Clone, PartialEq)]
pub struct VPlan {
    pub viewport: Rect,
    /// Tab slots at scroll offset 0 (may run past `viewport`); each holds a capsule centred in
    /// it, `CAP_GAP` in from the column's sides.
    pub tabs: Vec<Rect>,
    pub content_h: f32,
    pub footer: Option<Rect>,
}

impl VPlan {
    pub fn new(rect: Rect, count: usize, footer: bool) -> Self {
        let footer_h = if footer {
            LAYOUT_TITLE_HEIGHT.min(rect.height().max(0.0))
        } else {
            0.0
        };
        let split = rect.max.y - footer_h;
        let viewport = Rect::from_min_max(rect.min, pos2(rect.max.x, split.max(rect.min.y)));
        let right = (rect.max.x - CAP_GAP).max(rect.min.x);
        let tabs = (0..count)
            .map(|i| {
                let y = viewport.min.y + i as f32 * V_SLOT;
                Rect::from_min_max(pos2(rect.min.x, y), pos2(right, y + V_SLOT))
            })
            .collect();
        Self {
            viewport,
            tabs,
            content_h: count as f32 * V_SLOT,
            footer: footer.then(|| Rect::from_min_max(pos2(rect.min.x, split), rect.max)),
        }
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_h - self.viewport.height()).max(0.0)
    }

    /// The offset that brings tab `i` fully into view from `offset`.
    pub fn reveal(&self, i: usize, offset: f32) -> f32 {
        let Some(t) = self.tabs.get(i) else {
            return offset;
        };
        let (a, b) = (t.min.y - self.viewport.min.y, t.max.y - self.viewport.min.y);
        let vh = self.viewport.height();
        let o = if a < offset {
            a
        } else if b > offset + vh {
            b - vh
        } else {
            offset
        };
        o.clamp(0.0, self.max_offset())
    }

    /// The part of tab `i` that is visible and so clickable at `offset`.
    pub fn visible_tab(&self, i: usize, offset: f32) -> Option<(Rect, Rect)> {
        let t = self.tabs[i].translate(vec2(0.0, -offset));
        let vis = t.intersect(self.viewport);
        (vis.height() > 0.0 && vis.width() > 0.0).then_some((t, vis))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentStatus;
    use twenty2nd_term::Size;

    #[test]
    fn capsule_mark_is_the_status_while_status_on_tabs() {
        use PaneStatus as P;
        let cases = [
            (P::None, None),
            (P::Idle, None),
            (P::Running, Some(MarkKind::Running)),
            (P::Waiting, Some(MarkKind::Waiting)),
            (P::Done, Some(MarkKind::Done)),
            (P::Error, Some(MarkKind::Error)),
        ];
        for (status, want) in cases {
            assert_eq!(capsule_mark(status, true), want, "{status:?}");
            assert_eq!(capsule_mark(status, false), None, "{status:?} off");
        }
    }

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
    fn bar_buttons_degrade_to_a_menu_but_never_vanish() {
        let new_w = PLATE_ICON_ONLY + 2.0 * CELL_PAD;
        let mode = |w: f32| tools_mode(w, new_w, 3).map(|(m, _)| m);
        assert_eq!(mode(1000.0), Some(ToolsMode::Icons));
        assert_eq!(mode(250.0), Some(ToolsMode::Overflow));
        assert_eq!(
            tools_mode(1000.0, new_w, 3),
            Some((ToolsMode::Icons, TOOLS_MAX_W))
        );
        // Narrower never gets icons back once it fell to the menu.
        let mut menu = false;
        for w in (150..=1000).rev() {
            match mode(w as f32) {
                Some(ToolsMode::Overflow) => menu = true,
                Some(ToolsMode::Icons) => assert!(!menu, "{w}"),
                None => {}
            }
        }
        // Icons keep a tab's minimum width next to them; the `…` plate is reserved first, at
        // any width that holds it and the new-tab plate.
        for w in 150..1000 {
            if let Some((m, tw)) = tools_mode(w as f32, new_w, 3) {
                assert!(tw + new_w <= w as f32);
                assert!(m == ToolsMode::Overflow || tw + new_w + MIN_TAB_W <= w as f32);
            }
        }
        for w in [120.0, 190.0] {
            assert_eq!(mode(w), Some(ToolsMode::Overflow), "{w}");
        }
        assert_eq!(tools_mode(1000.0, new_w, 0), None);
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
        assert_eq!(display_title(None, Some(&i), None, "zsh"), "Fix quota bars");
    }

    #[test]
    fn shell_keeps_last_path_component() {
        let i = info(Some("user@host:~/src/22nd"), None);
        assert_eq!(display_title(None, Some(&i), None, "zsh"), "22nd");
    }

    #[test]
    fn empty_agent_title_falls_back_to_session_name() {
        for t in [None, Some(""), Some("  "), Some("⠋")] {
            let i = info(t, Some(AgentKind::Codex));
            assert_eq!(display_title(None, Some(&i), None, "zsh"), "codex", "{t:?}");
        }
        assert_eq!(display_title(None, None, None, "zsh"), "zsh");
    }

    #[test]
    fn program_title_beats_the_osc_title_and_the_fallback() {
        let agent = info(Some("⠋ Fix quota bars"), Some(AgentKind::Claude));
        let shell = info(Some("user@host:~/src/22nd"), None);
        let prog = Some(" Refactor the tab bar ");
        assert_eq!(
            display_title(None, Some(&agent), prog, "zsh"),
            "Refactor the tab bar"
        );
        assert_eq!(
            display_title(None, Some(&shell), prog, "zsh"),
            "Refactor the tab bar"
        );
        assert_eq!(
            display_title(None, None, prog, "zsh"),
            "Refactor the tab bar"
        );
    }

    #[test]
    fn unusable_program_title_falls_through() {
        let agent = info(Some("Fix quota bars"), Some(AgentKind::Claude));
        // Blank, or refused by the 7501 sanitizer (controls, line separators): the OSC title.
        for t in ["", "   ", "a\u{1b}[31mb", "one\ntwo", "fake\u{2028}line"] {
            assert_eq!(
                display_title(None, Some(&agent), Some(t), "zsh"),
                "Fix quota bars",
                "{t:?}"
            );
        }
        assert_eq!(display_title(None, None, Some(" "), "zsh"), "zsh");
    }

    #[test]
    fn program_title_is_cleaned_and_bounded() {
        // Bidi overrides and invisible characters go, as in a 7501 report.
        assert_eq!(
            program_label("\u{202E}evil\u{200B} name").as_deref(),
            Some("evil name")
        );
        let long = "x".repeat(1000);
        let label = program_label(&long).unwrap();
        assert_eq!(label.chars().count(), MAX_PROGRAM_TITLE);
        assert!(label.ends_with('…'));
        assert_eq!(program_label(" \u{200B} "), None);
    }

    /// G6: the user's label comes first: label > program title (E1) > OSC title > name.
    #[test]
    fn user_label_beats_every_automatic_title() {
        let agent = info(Some("⠋ Fix quota bars"), Some(AgentKind::Claude));
        let prog = Some("Refactor the tab bar");
        for i in [Some(&agent), None] {
            assert_eq!(display_title(Some("auth"), i, prog, "zsh"), "auth");
            assert_eq!(display_title(Some("auth"), i, None, "zsh"), "auth");
        }
        // A blank or unusable label falls through to the next source.
        for l in ["", "  ", "\u{1b}\u{7}"] {
            assert_eq!(
                display_title(Some(l), Some(&agent), prog, "zsh"),
                "Refactor the tab bar",
                "{l:?}"
            );
            assert_eq!(
                display_title(Some(l), Some(&agent), None, "zsh"),
                "Fix quota bars"
            );
            assert_eq!(display_title(Some(l), None, None, "zsh"), "zsh");
        }
    }

    #[test]
    fn labels_are_cleaned_and_capped() {
        // Controls and line breaks become spaces; bidi and invisible characters go.
        assert_eq!(
            clean_label(" a\u{1b}[31mb\u{202E}c\nd\u{2028}e\u{200B}f\u{7} ").as_deref(),
            Some("a [31mbc d ef")
        );
        assert_eq!(clean_label("  auth  ").as_deref(), Some("auth"));
        assert_eq!(clean_label("👩‍💻 dev").as_deref(), Some("👩‍💻 dev"));
        for blank in ["", "   ", "\u{1b}", "\n\t", "\u{200B}"] {
            assert_eq!(clean_label(blank), None, "{blank:?}");
        }
        let long = clean_label(&"é".repeat(300)).unwrap();
        assert_eq!(long.chars().count(), MAX_LABEL);
        // The cut never leaves a trailing space.
        let spaced = format!("{} b", "a".repeat(MAX_LABEL - 1));
        assert_eq!(clean_label(&spaced).unwrap(), "a".repeat(MAX_LABEL - 1));
        // Idempotent.
        let once = clean_label(" x\u{202E}y\nz ").unwrap();
        assert_eq!(clean_label(&once).as_deref(), Some(once.as_str()));
        // Fix round 1 (M4): the cut never ends in a joiner or splits a base from its mark.
        let a = |n: usize| "a".repeat(n);
        for (text, want) in [
            // 62 a + 👩 ZWJ | 💻: the dangling ZWJ goes.
            (format!("{}👩\u{200D}💻", a(62)), format!("{}👩", a(62))),
            // 63 a + e | U+0301: the e goes with its accent.
            (format!("{}e\u{301}x", a(63)), a(63)),
            // 63 a + 👍 | skin tone: the thumb goes too.
            (format!("{}👍\u{1F3FD}", a(63)), a(63)),
            // A whole cluster inside the cap is kept.
            (format!("{}e\u{301}", a(62)), format!("{}e\u{301}", a(62))),
        ] {
            let got = clean_label(&text).unwrap();
            assert_eq!(got, want, "{text:?}");
            assert!(!got.ends_with('\u{200D}'));
            assert_eq!(clean_label(&got).as_deref(), Some(got.as_str()), "{text:?}");
        }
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
        // A bar's defaults: no leading slot, the new-tab plate on.
        let natural = vec![220.0; 30];
        let plan = Plan::new(bar, &natural, 120.0, 0.0, true);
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
        let plan = Plan::new(bar, &[100.0], 0.0, 0.0, false);
        assert!(plan.new.is_none() && plan.tools.is_none());
        assert_eq!(plan.viewport, bar);
        let tiny = Rect::from_min_max(pos2(0.0, 0.0), pos2(150.0, 36.0));
        let plan = Plan::new(tiny, &[100.0], 120.0, 0.0, true);
        assert!(plan.tools.is_none() && plan.new.is_some());
    }

    #[test]
    fn tab_bar_rects_feed_drop_slot() {
        let r0 = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 36.0));
        let r1 = Rect::from_min_max(pos2(100.0, 0.0), pos2(200.0, 36.0));
        let rects = TabBarRects {
            visible: vec![(0, r0), (1, r1)],
            new_plate: None,
        };
        // Left of the first centre, between the centres, right of the last: 0, 1, 2.
        assert_eq!(drop_slot(&rects.visible, 2, 10.0), 0);
        assert_eq!(drop_slot(&rects.visible, 2, 100.0), 1);
        assert_eq!(drop_slot(&rects.visible, 2, 190.0), 2);
        // Along the bar's axis, the same.
        let at = |x: f32| drop_slot_at(&rects.visible, 2, pos2(x, 18.0), false);
        assert_eq!((at(10.0), at(100.0), at(190.0)), (0, 1, 2));
        // No tab shown: the end.
        assert_eq!(drop_slot(&TabBarRects::default().visible, 2, 50.0), 2);
    }
}
