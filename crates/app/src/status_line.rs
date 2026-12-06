//! tmux-style status line (`context-a` footer, owner's layout change: the agent info panel
//! lives here now).
//!
//! Left: the `[22nd]` session plate, the selected worktree (`repo:branch`) and the tab list.
//! Right, left to right: one usage-bar group per provider (logo, 5 h and weekly bars), the
//! focused pane's facts (agent, state, account, branch, diff, pid, uptime), the RUN/WAIT/DONE
//! counts, notices, `pty N` and the clock. When the window is narrow, segments are dropped lowest
//! priority first ([`keep_by_priority`]); the tab list on the left goes before any of them.

use std::borrow::Cow;
use std::time::SystemTime;

use eframe::egui::{self, pos2, Align, Color32, Layout, Painter, Rect, Sense, UiBuilder};
use twenty2nd_ui::badge::{badge, badge_width, AgentState, BadgeKind};
use twenty2nd_ui::color::c32;
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::hline;
use twenty2nd_ui::tokens::{BADGE_SPACING, COLOR_G3, LAYOUT_STATUS_PAD};

use crate::quota::{self, Bar, ProviderUsage};
use crate::theme::t;

/// Something the status line must say beside the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The daemon connection is being re-established (or its epoch is not known yet).
    Reconnecting,
    /// Gave up on the daemon; the reason.
    Lost(String),
    /// A degraded state or the last error worth showing (yellow).
    Warning(String),
}

/// What the app knows about the focused pane. Absent facts are not shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Focus {
    /// `claude` / `codex` when an agent runs in the focused pane.
    pub agent: Option<&'static str>,
    pub state: Option<AgentState>,
    /// `Some(None)`: the system login; `Some(Some(label))`: a 22nd account.
    pub account: Option<Option<String>>,
    /// The same account for the quota segment (`None`: unknown, no quota shown).
    pub account_ref: Option<twenty2nd_usage::AccountRef>,
    pub branch: Option<String>,
    /// `+48 −0 · 3 files`, or `3 changed` ([`changed_text`]) while there is no diffstat.
    pub diff: Option<String>,
    /// `Some((ahead, behind))` when the branch tracks an upstream; `None` shows nothing.
    pub sync: Option<(u32, u32)>,
    /// From the daemon's `Detail` (absent until it answers).
    pub pid: Option<i32>,
    pub uptime: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusModel {
    /// `repo:branch` of the selected worktree.
    pub location: Option<String>,
    pub tabs: Vec<String>,
    pub focus: Focus,
    /// Sessions per status ([`crate::pane_status::PaneStatus`], ruling R7).
    pub running: usize,
    pub waiting: usize,
    pub done: usize,
    pub ptys: usize,
    pub clock: String,
    pub notices: Vec<Notice>,
    /// One entry per provider with usage to show; a provider without one has no bars.
    pub quota: Vec<ProviderUsage>,
    /// Settings "Show quota in status bar": false draws no provider groups.
    pub show_quota: bool,
    /// The notification / keep-awake chip; `None` hides it.
    pub notify: Option<NotifyChip>,
}

/// State behind the chip and its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotifyChip {
    /// The power assertion is held right now.
    pub held: bool,
    pub keep_awake: bool,
    pub notifications: bool,
    pub claude: bool,
    pub codex: bool,
}

/// A click in the chip's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusAction {
    KeepAwake,
    Notifications,
    Claude,
    Codex,
}

/// One item of a segment, left to right.
#[derive(Debug, Clone, PartialEq)]
pub enum Part<'a> {
    Badge(BadgeKind<'a>),
    Text(Cow<'a, str>, Color32),
    Icon(Icon, Color32),
    /// A clickable chip that opens the notification menu.
    Chip(Cow<'a, str>, Color32),
    /// One provider's logo and usage bars ([`usage_items`]).
    Usage(ProviderUsage),
}

/// A unit the right-hand group keeps or drops as a whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment<'a> {
    /// Higher stays longer when the window is narrow.
    pub priority: u8,
    /// A `│` goes before it when anything is kept to its left (it starts a group).
    pub sep_before: bool,
    pub parts: Vec<Part<'a>>,
}

/// Priorities, highest kept longest.
pub mod prio {
    /// An error or reconnecting notice is the last thing dropped: it outranks everything.
    pub const NOTICE: u8 = 110;
    pub const CLOCK: u8 = 100;
    pub const COUNTS: u8 = 90;
    pub const STATE: u8 = 80;
    pub const AGENT: u8 = 75;
    pub const PTY: u8 = 60;
    pub const BRANCH: u8 = 55;
    pub const DIFF: u8 = 50;
    pub const QUOTA: u8 = 47;
    pub const NOTIFY: u8 = 46;
    pub const ACCOUNT: u8 = 45;
    pub const UPTIME: u8 = 40;
    pub const SYNC: u8 = 38;
    pub const PID: u8 = 35;
}

/// Longest notice text shown (characters); the rest is cut with `…`.
const NOTICE_MAX: usize = 60;

fn seg(priority: u8, sep_before: bool, parts: Vec<Part<'_>>) -> Segment<'_> {
    Segment {
        priority,
        sep_before,
        parts,
    }
}

/// The right-hand group's segments, left to right.
pub fn segments(m: &StatusModel) -> Vec<Segment<'_>> {
    let f = &m.focus;
    let mut out = Vec::new();
    let quota = if m.show_quota {
        m.quota.as_slice()
    } else {
        &[]
    };
    for u in quota.iter().filter(|u| has_bars(u)) {
        // A `│` between providers; the first one has nothing to its left.
        let sep_before = out.iter().any(|s: &Segment| s.priority == prio::QUOTA);
        out.push(seg(prio::QUOTA, sep_before, vec![Part::Usage(u.clone())]));
    }
    if let Some(n) = &m.notify {
        let (label, color) = if n.held {
            ("AWAKE", t().running)
        } else {
            ("NOTIFY", t().dim)
        };
        out.push(seg(
            prio::NOTIFY,
            false,
            vec![Part::Chip(Cow::Borrowed(label), color)],
        ));
    }
    if let Some(agent) = f.agent {
        out.push(seg(
            prio::AGENT,
            false,
            vec![Part::Badge(BadgeKind::AgentName(agent))],
        ));
    }
    if let Some(state) = f.state {
        out.push(seg(
            prio::STATE,
            false,
            vec![Part::Badge(BadgeKind::Agent(state))],
        ));
    }
    if let Some(account) = &f.account {
        let kind = match account {
            Some(label) => BadgeKind::AccountSelected(label),
            None => BadgeKind::System,
        };
        out.push(seg(prio::ACCOUNT, false, vec![Part::Badge(kind)]));
    }
    if let Some(branch) = &f.branch {
        out.push(seg(
            prio::BRANCH,
            false,
            vec![Part::Badge(BadgeKind::Branch(branch))],
        ));
    }
    if let Some(diff) = &f.diff {
        out.push(seg(
            prio::DIFF,
            false,
            vec![Part::Text(Cow::Borrowed(diff), t().dim)],
        ));
    }
    if let Some((ahead, behind)) = f.sync {
        out.push(seg(
            prio::SYNC,
            false,
            crate::controls::sync_badges(true, ahead, behind)
                .into_iter()
                .map(Part::Badge)
                .collect(),
        ));
    }
    if let Some(pid) = f.pid {
        out.push(seg(
            prio::PID,
            false,
            vec![
                Part::Text("pid".into(), t().dim),
                Part::Text(pid.to_string().into(), t().dim),
            ],
        ));
    }
    if let Some(up) = &f.uptime {
        out.push(seg(
            prio::UPTIME,
            false,
            vec![Part::Text(Cow::Borrowed(up), t().dim)],
        ));
    }
    let count = |s, n: usize| Part::Badge(BadgeKind::AgentCount(s, n as u32));
    out.push(seg(
        prio::COUNTS,
        true,
        vec![
            count(AgentState::Run, m.running),
            count(AgentState::Wait, m.waiting),
            count(AgentState::Done, m.done),
        ],
    ));
    for notice in &m.notices {
        let parts = match notice {
            Notice::Reconnecting => vec![Part::Badge(BadgeKind::Reconnecting)],
            Notice::Lost(why) => vec![
                Part::Badge(BadgeKind::Error("daemon lost")),
                Part::Text(crate::draw::ellipsize(why, NOTICE_MAX).into(), t().dim),
            ],
            Notice::Warning(text) => vec![
                Part::Icon(Icon::TriangleAlert, t().waiting),
                Part::Text(crate::draw::ellipsize(text, NOTICE_MAX).into(), t().waiting),
            ],
        };
        out.push(seg(prio::NOTICE, true, parts));
    }
    out.push(seg(
        prio::PTY,
        true,
        vec![Part::Text(format!("pty {}", m.ptys).into(), t().dim)],
    ));
    out.push(seg(
        prio::CLOCK,
        true,
        vec![Part::Text(Cow::Borrowed(&m.clock), t().dim)],
    ));
    out
}

/// Which items to keep so their widths fit `available`: the lowest priority goes first (the
/// rightmost of equal priorities first). Items after a kept one are `gap` apart, or `sep`
/// when they start a group (`starts_group`).
pub fn keep_by_priority(
    widths: &[f32],
    priorities: &[u8],
    starts_group: &[bool],
    gap: f32,
    sep: f32,
    available: f32,
) -> Vec<bool> {
    let total = |keep: &[bool]| {
        let mut sum = 0.0;
        let mut any = false;
        for i in 0..widths.len() {
            if !keep[i] {
                continue;
            }
            if any {
                sum += if starts_group[i] { sep } else { gap };
            }
            sum += widths[i];
            any = true;
        }
        sum
    };
    let mut keep = vec![true; widths.len()];
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by_key(|&i| (priorities[i], std::cmp::Reverse(i)));
    for i in order {
        if total(&keep) <= available {
            break;
        }
        keep[i] = false;
    }
    keep
}

/// `HH:MM`, zero-padded.
pub fn clock_text(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

/// `HH:MM:SS` since `started`; hours may pass 99; a start in the future reads `00:00:00`.
pub fn uptime(started_unix: u64, now_unix: u64) -> String {
    let s = now_unix.saturating_sub(started_unix);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `+48 −0 · 3 files`.
pub fn diff_text(insertions: u32, deletions: u32, files: u32) -> String {
    format!(
        "+{insertions} −{deletions} · {files} file{}",
        if files == 1 { "" } else { "s" }
    )
}

/// `3 changed`: the dirty-file count standing in while there is no diffstat.
pub fn changed_text(files: u32) -> String {
    format!("{files} changed")
}

/// `s` cut with `…` so it is at most `max_w` wide in the status font.
pub fn fit_text(painter: &Painter, s: &str, max_w: f32) -> String {
    crate::draw::fit_width(painter, s, fonts::status(), max_w)
}

/// Share of the width the location (`repo:branch`) may take.
const LOCATION_SHARE: f32 = 0.30;
/// Share of the right group's room one notice may take, so state facts keep a place.
const NOTICE_SHARE: f32 = 0.3;

/// Local wall-clock `(hour, minute, second)`.
pub fn local_time() -> (u32, u32, u32) {
    local::hms(now_unix() as i64)
}

/// `HH:MM` local time of a Unix time.
pub fn clock_of(unix: u64) -> String {
    let (h, m, _) = local::hms(unix as i64);
    clock_text(h, m)
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(unix)]
mod local {
    //! `localtime_r` from the system C library (always linked on macOS); std has no time zones.
    use std::os::raw::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *mut c_char,
    }

    extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }

    pub fn hms(unix: i64) -> (u32, u32, u32) {
        let mut tm = Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null_mut(),
        };
        // SAFETY: both pointers are valid for the call; `Tm` matches Darwin's `struct tm`.
        let ok = unsafe { !localtime_r(&unix, &mut tm).is_null() };
        if !ok {
            let s = unix.rem_euclid(86_400) as u32;
            return (s / 3600, s / 60 % 60, s % 60);
        }
        (tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
    }
}

#[cfg(windows)]
mod local {
    //! Windows: UTC `SYSTEMTIME` from the unix time, then the system's current time zone.
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    pub fn hms(unix: i64) -> (u32, u32, u32) {
        let fallback = || {
            let s = unix.rem_euclid(86_400) as u32;
            (s / 3600, s / 60 % 60, s % 60)
        };
        // 100 ns ticks since 1601-01-01.
        let Some(ticks) = unix
            .checked_add(11_644_473_600)
            .and_then(|s| u64::try_from(s).ok())
            .and_then(|s| s.checked_mul(10_000_000))
        else {
            return fallback();
        };
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        // SAFETY: plain out-parameters on the stack; a null zone means the current one.
        unsafe {
            let mut utc: SYSTEMTIME = std::mem::zeroed();
            let mut local: SYSTEMTIME = std::mem::zeroed();
            if FileTimeToSystemTime(&ft, &mut utc) == 0
                || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
            {
                return fallback();
            }
            (
                u32::from(local.wHour),
                u32::from(local.wMinute),
                u32::from(local.wSecond),
            )
        }
    }
}

/// Bar logo size (points) and the texture rasterised for it.
const LOGO_PT: f32 = 13.0;
const BAR_W: f32 = 46.0;
const BAR_H: f32 = 6.0;
/// Space between a bar, its percent and its reset text.
const USAGE_GAP: f32 = 4.0;
/// Space between the 5 h group and the weekly group.
const USAGE_GROUP_GAP: f32 = 8.0;

/// How much of a usage group fits: dropped in this order as the window narrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Bars, percents and reset texts.
    Full,
    /// No reset texts.
    NoReset,
    /// One bar only (the 5 h one).
    FiveHOnly,
}

/// A drawn piece of a usage group, left to right.
#[derive(Debug, Clone, PartialEq)]
pub enum UItem {
    Logo(twenty2nd_ui::logos::Logo),
    Bar(u8),
    Text(String, Color32),
    Gap(f32),
}

/// A bar that has a value to draw. Unknown bars are not drawn here: the status line shows no
/// bar rather than an empty one.
fn drawable(b: &Option<Bar>) -> Option<(&Bar, u8)> {
    let b = b.as_ref()?;
    b.pct.map(|p| (b, p))
}

fn has_bars(u: &ProviderUsage) -> bool {
    drawable(&u.five_h).is_some() || drawable(&u.week).is_some()
}

/// What a provider's group draws at `detail`.
pub fn usage_items(u: &ProviderUsage, detail: Detail, now: SystemTime) -> Vec<UItem> {
    use twenty2nd_accounts::Tool;
    use twenty2nd_ui::logos::Logo;
    let mut out = vec![UItem::Logo(match u.tool {
        Tool::Claude => Logo::Claude,
        Tool::Codex => Logo::OpenAi,
    })];
    let bars: Vec<(&Bar, u8)> = [&u.five_h, &u.week]
        .into_iter()
        .filter_map(drawable)
        .take(if detail == Detail::FiveHOnly { 1 } else { 2 })
        .collect();
    for (i, (bar, pct)) in bars.into_iter().enumerate() {
        out.push(UItem::Gap(if i == 0 { USAGE_GAP } else { USAGE_GROUP_GAP }));
        out.push(UItem::Bar(pct));
        out.push(UItem::Gap(USAGE_GAP));
        out.push(UItem::Text(format!("{pct}%"), quota::level_color(pct)));
        let reset = quota::reset_compact(bar.resets_at, now);
        if detail == Detail::Full && !reset.is_empty() {
            out.push(UItem::Gap(USAGE_GAP));
            out.push(UItem::Text(reset, t().dim));
        }
    }
    out
}

/// The fullest detail at which every usage group is kept (`kept(detail)`), trying reset
/// texts, then no reset texts, then the weekly bar dropped; `None` when none keeps them.
fn choose_usage_detail(mut kept: impl FnMut(Detail) -> bool) -> Option<Detail> {
    [Detail::Full, Detail::NoReset, Detail::FiveHOnly]
        .into_iter()
        .find(|d| kept(*d))
}

fn item_width(painter: &Painter, i: &UItem) -> f32 {
    match i {
        UItem::Logo(_) => LOGO_PT,
        UItem::Bar(_) => BAR_W,
        UItem::Text(s, _) => text_width(painter, s),
        UItem::Gap(w) => *w,
    }
}

/// `Claude 5h 42% · resets in 3h 35m` lines for the hover text.
fn usage_tooltip(u: &ProviderUsage, now: SystemTime) -> String {
    let line = |b: &Bar| match b.pct {
        Some(p) => {
            let reset = quota::reset_text(b.resets_at, now);
            if reset.is_empty() {
                format!("{} {p}%", b.label)
            } else {
                format!("{} {p}% · {reset}", b.label)
            }
        }
        None => format!("{} —", b.label),
    };
    let mut lines = vec![u.tool.name().to_owned()];
    lines.extend([&u.five_h, &u.week].into_iter().flatten().map(line));
    lines.join("\n")
}

/// A logo texture for 13 pt: 32 px on a 2x display, 16 px otherwise (the sizes the logo
/// module rasterises), so it is never scaled up.
fn logo_texture(ctx: &egui::Context, logo: twenty2nd_ui::logos::Logo) -> egui::TextureHandle {
    let px = if ctx.pixels_per_point() >= 1.5 {
        32
    } else {
        16
    };
    twenty2nd_ui::logos::texture(ctx, logo, px, t().dark)
}

/// How the parts are drawn right now.
#[derive(Clone, Copy)]
struct Paint {
    detail: Detail,
    now: SystemTime,
}

fn text_width(painter: &Painter, s: &str) -> f32 {
    painter
        .layout_no_wrap(s.to_owned(), fonts::status(), Color32::WHITE)
        .size()
        .x
}

/// Width of a notice icon.
const ICON_W: f32 = 13.0;

fn part_width(painter: &Painter, p: &Part, paint: Paint) -> f32 {
    match p {
        Part::Usage(u) => usage_items(u, paint.detail, paint.now)
            .iter()
            .map(|i| item_width(painter, i))
            .sum(),
        Part::Badge(kind) => badge_width(painter, kind),
        Part::Text(s, _) | Part::Chip(s, _) => text_width(painter, s),
        Part::Icon(..) => ICON_W,
    }
}

fn segment_width(painter: &Painter, s: &Segment, paint: Paint) -> f32 {
    let n = s.parts.len() as f32;
    s.parts
        .iter()
        .map(|p| part_width(painter, p, paint))
        .sum::<f32>()
        + BADGE_SPACING * (n - 1.0)
}

/// Width of a `│` with its padding.
fn sep_width(painter: &Painter) -> f32 {
    text_width(painter, "│") + 2.0 * LAYOUT_STATUS_PAD
}

/// Text in the status font, vertically centred in the row.
fn text(ui: &mut egui::Ui, s: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(s.to_owned(), fonts::status(), color);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

fn part(ui: &mut egui::Ui, p: &Part, paint: Paint) -> Option<egui::Response> {
    match p {
        Part::Usage(u) => usage_part(ui, u, paint),
        Part::Badge(kind) => {
            badge(ui, *kind);
        }
        Part::Text(s, c) => text(ui, s, *c),
        Part::Chip(s, c) => {
            let galley = ui
                .painter()
                .layout_no_wrap(s.to_string(), fonts::status(), *c);
            let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
            ui.painter().galley(rect.min, galley, *c);
            return Some(resp.on_hover_cursor(egui::CursorIcon::PointingHand));
        }
        Part::Icon(icon, c) => {
            let galley = ui
                .painter()
                .layout_no_wrap(icon.to_string(), fonts::icon(ICON_W), *c);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ICON_W, galley.size().y), Sense::hover());
            ui.painter().galley(rect.min, galley, *c);
        }
    }
    None
}

fn usage_part(ui: &mut egui::Ui, u: &ProviderUsage, paint: Paint) {
    let items = usage_items(u, paint.detail, paint.now);
    let width: f32 = items.iter().map(|i| item_width(ui.painter(), i)).sum();
    let height = fonts::status().size.max(LOGO_PT);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.min.x;
    for item in &items {
        let w = item_width(&painter, item);
        let cell = Rect::from_min_size(pos2(x, rect.min.y), egui::vec2(w, height));
        match item {
            UItem::Logo(logo) => {
                let tex = logo_texture(ui.ctx(), *logo);
                let r = Rect::from_center_size(cell.center(), egui::vec2(LOGO_PT, LOGO_PT));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(tex.id(), r, uv, Color32::WHITE);
            }
            UItem::Bar(pct) => {
                let r = Rect::from_center_size(cell.center(), egui::vec2(BAR_W, BAR_H));
                quota::draw_bar(&painter, r, Some(*pct));
            }
            UItem::Text(s, c) => {
                let g = painter.layout_no_wrap(s.clone(), fonts::status(), *c);
                painter.galley(pos2(x, cell.center().y - g.size().y / 2.0), g, *c);
            }
            UItem::Gap(_) => {}
        }
        x += w;
    }
    resp.on_hover_text(usage_tooltip(u, paint.now));
}

fn sep(ui: &mut egui::Ui) {
    ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
    text(ui, "│", c32(COLOR_G3));
    ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
}

/// Draw the status line into `rect`; true when the diff fact was clicked, and the chip
/// menu's clicks.
pub fn status_line(ui: &mut egui::Ui, rect: Rect, m: &StatusModel) -> (bool, Vec<StatusAction>) {
    let mut actions = Vec::new();
    let mut diff_clicked = false;
    let now = SystemTime::now();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t().bg);
    hline(&painter, rect.min.y + 0.5, rect.x_range(), t().rule);
    let inner = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 1.0), rect.max);

    // The left part's must-haves: the session plate and the location.
    let session = BadgeKind::Session("[22nd]");
    let mut left_min = badge_width(&painter, &session) + LAYOUT_STATUS_PAD;
    let location = m
        .location
        .as_deref()
        .map(|loc| fit_text(&painter, loc, inner.width() * LOCATION_SHARE));
    if let Some(loc) = &location {
        left_min += text_width(&painter, loc) + LAYOUT_STATUS_PAD;
    }
    let available = (inner.width() - left_min - 2.0 * LAYOUT_STATUS_PAD).max(0.0);
    let mut segs = segments(m);
    for s in segs.iter_mut().filter(|s| s.priority == prio::NOTICE) {
        let fixed: f32 = s
            .parts
            .iter()
            .filter(|p| !matches!(p, Part::Text(..)))
            .map(|p| {
                part_width(
                    &painter,
                    p,
                    Paint {
                        detail: Detail::Full,
                        now,
                    },
                ) + BADGE_SPACING
            })
            .sum();
        let room = (available * NOTICE_SHARE - fixed).max(0.0);
        for p in &mut s.parts {
            if let Part::Text(t, _) = p {
                *t = fit_text(&painter, t, room).into();
            }
        }
    }
    let prios: Vec<u8> = segs.iter().map(|s| s.priority).collect();
    let starts: Vec<bool> = segs.iter().map(|s| s.sep_before).collect();
    // The usage groups give up detail (reset texts, then the weekly bar) before a group
    // would be dropped whole.
    let attempt = |detail| {
        let paint = Paint { detail, now };
        let widths: Vec<f32> = segs
            .iter()
            .map(|s| segment_width(&painter, s, paint))
            .collect();
        let keep = keep_by_priority(
            &widths,
            &prios,
            &starts,
            BADGE_SPACING,
            sep_width(&painter),
            available,
        );
        (paint, keep)
    };
    let usage_kept = |keep: &[bool]| prios.iter().zip(keep).all(|(p, k)| *p != prio::QUOTA || *k);
    // Even one bar per group may not fit: then the usual priority dropping decides.
    let detail = choose_usage_detail(|d| usage_kept(&attempt(d).1)).unwrap_or(Detail::FiveHOnly);
    let (paint, keep) = attempt(detail);

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(inner.shrink2(egui::vec2(LAYOUT_STATUS_PAD, 0.0)))
            .layout(Layout::right_to_left(Align::Center))
            .id_salt("22nd-status-right"),
    );
    right.spacing_mut().item_spacing.x = BADGE_SPACING;
    let kept: Vec<&Segment> = segs
        .iter()
        .zip(&keep)
        .filter_map(|(s, k)| k.then_some(s))
        .collect();
    for (i, s) in kept.iter().enumerate().rev() {
        let drawn = right.scope(|right| {
            for p in s.parts.iter().rev() {
                if let (Some(resp), Some(n)) = (part(right, p, paint), &m.notify) {
                    chip_menu(&resp, n, &mut actions);
                }
            }
        });
        if s.priority == prio::DIFF {
            let r = right.interact(
                drawn.response.rect,
                right.scope_id().with("diff"),
                Sense::click(),
            );
            diff_clicked = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Show changes")
                .clicked();
        }
        if s.sep_before && i > 0 {
            sep(&mut right);
        }
    }
    let right_min = right.min_rect().min.x;

    let left_rect = Rect::from_min_max(
        inner.min,
        pos2(
            (right_min - LAYOUT_STATUS_PAD).max(inner.min.x),
            inner.max.y,
        ),
    );
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center))
            .id_salt("22nd-status-left"),
    );
    left.set_clip_rect(left_rect.intersect(ui.clip_rect()));
    left.spacing_mut().item_spacing.x = LAYOUT_STATUS_PAD;
    badge(&mut left, session);
    if let Some(loc) = &location {
        text(&mut left, loc, t().fg);
    }
    if !m.tabs.is_empty() {
        let list = m.tabs.join("  ");
        if text_width(&painter, &list) <= left.available_width() {
            text(&mut left, &list, t().dim);
        }
    }
    (diff_clicked, actions)
}

/// The chip's menu: one checkbox per setting, opened by a click.
fn chip_menu(resp: &egui::Response, n: &NotifyChip, actions: &mut Vec<StatusAction>) {
    egui::Popup::menu(resp).show(|ui| {
        let items = [
            (
                "Keep awake while agents run",
                n.keep_awake,
                StatusAction::KeepAwake,
            ),
            (
                "Notifications",
                n.notifications,
                StatusAction::Notifications,
            ),
            ("Claude", n.claude, StatusAction::Claude),
            ("Codex", n.codex, StatusAction::Codex),
        ];
        for (label, on, action) in items {
            let mut v = on;
            if ui.checkbox(&mut v, label).changed() {
                actions.push(action);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(segs: &[Segment]) -> String {
        segs.iter()
            .map(|s| {
                let body = s
                    .parts
                    .iter()
                    .map(|p| match p {
                        Part::Badge(k) => format!("[{}]", twenty2nd_ui::badge::badge_text(k)),
                        Part::Text(s, _) => s.to_string(),
                        Part::Icon(..) => "!".to_owned(),
                        Part::Chip(s, _) => format!("<{s}>"),
                        Part::Usage(_) => "usage".to_owned(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                if s.sep_before {
                    format!("│ {body}")
                } else {
                    body
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn mockup() -> StatusModel {
        StatusModel {
            location: Some("api-server:feat/rate-limit".into()),
            tabs: vec!["1:claude*".into(), "2:cargo".into(), "3:zsh".into()],
            focus: Focus::default(),
            running: 3,
            waiting: 3,
            done: 6,
            ptys: 14,
            clock: clock_text(9, 44),
            notices: Vec::new(),
            quota: Vec::new(),
            show_quota: true,
            notify: None,
        }
    }

    #[test]
    fn notify_chip_shows_awake_only_while_held() {
        let mut m = mockup();
        assert!(!flat(&segments(&m)).contains('<'));
        m.notify = Some(NotifyChip::default());
        assert!(flat(&segments(&m)).contains("<NOTIFY>"));
        m.notify = Some(NotifyChip {
            held: true,
            ..NotifyChip::default()
        });
        assert!(flat(&segments(&m)).contains("<AWAKE>"));
    }

    fn focused() -> Focus {
        Focus {
            agent: Some("claude"),
            state: Some(AgentState::Run),
            account: Some(Some("work".into())),
            account_ref: None,
            branch: Some("feat/rate-limit".into()),
            diff: Some(diff_text(48, 0, 3)),
            sync: None,
            pid: Some(48213),
            uptime: Some(uptime(1000, 1761)),
        }
    }

    #[test]
    fn status_right_text_mockup() {
        let m = mockup();
        assert_eq!(flat(&segments(&m)), "│ [3] [3] [6] │ pty 14 │ 09:44");
    }

    #[test]
    fn focused_pane_facts_come_first() {
        let mut m = mockup();
        m.focus = focused();
        assert_eq!(
            flat(&segments(&m)),
            "[claude] [RUN] [work] [feat/rate-limit] +48 −0 · 3 files pid 48213 00:12:41 \
             │ [3] [3] [6] │ pty 14 │ 09:44"
        );
        // System login, no Detail yet: no pid / uptime.
        m.focus.account = Some(None);
        m.focus.pid = None;
        m.focus.uptime = None;
        assert_eq!(
            flat(&segments(&m)),
            "[claude] [RUN] [SYSTEM] [feat/rate-limit] +48 −0 · 3 files │ [3] [3] [6] │ pty 14 \
             │ 09:44"
        );
    }

    #[test]
    fn agentless_focus_omits_agent_facts() {
        let mut m = mockup();
        m.focus = Focus {
            branch: Some("main".into()),
            ..Focus::default()
        };
        let flat = flat(&segments(&m));
        assert_eq!(flat, "[main] │ [3] [3] [6] │ pty 14 │ 09:44");
        assert!(!flat.contains("pid") && !flat.contains("RUN"));
    }

    #[test]
    fn no_data_no_segment() {
        let m = mockup();
        let segs = segments(&m);
        for p in [
            prio::SYNC,
            prio::DIFF,
            prio::PID,
            prio::UPTIME,
            prio::ACCOUNT,
        ] {
            assert!(segs.iter().all(|s| s.priority != p), "{p}");
        }
    }

    fn usage(tool: twenty2nd_accounts::Tool, five: Option<u8>, week: Option<u8>) -> ProviderUsage {
        let bar = |label: &str, pct| Bar {
            label: label.to_owned(),
            pct,
            resets_at: None,
        };
        ProviderUsage {
            tool,
            five_h: five.map(|p| bar("5h", Some(p))),
            week: week.map(|p| bar("week", Some(p))),
            all: Vec::new(),
        }
    }

    #[test]
    fn status_line_has_one_usage_part_per_provider() {
        use twenty2nd_accounts::Tool;
        let mut m = mockup();
        assert!(segments(&m).iter().all(|s| s.priority != prio::QUOTA));
        m.quota = vec![
            usage(Tool::Claude, Some(42), Some(84)),
            usage(Tool::Codex, Some(10), None),
        ];
        let segs = segments(&m);
        let q: Vec<_> = segs.iter().filter(|s| s.priority == prio::QUOTA).collect();
        assert_eq!(q.len(), 2);
        assert!(q
            .iter()
            .all(|s| matches!(s.parts.as_slice(), [Part::Usage(_)])));
        assert_eq!(segs[0].priority, prio::QUOTA);
        // A provider with nothing to draw (unknown, no last good value) gets no part.
        m.quota = vec![usage(Tool::Claude, None, None)];
        assert!(segments(&m).iter().all(|s| s.priority != prio::QUOTA));
    }

    /// Settings "Show quota in status bar" off: no provider groups, the rest unchanged.
    #[test]
    fn quota_hidden_from_status_bar_when_off() {
        use twenty2nd_accounts::Tool;
        let mut m = mockup();
        m.quota = vec![usage(Tool::Claude, Some(42), Some(84))];
        assert!(segments(&m).iter().any(|s| s.priority == prio::QUOTA));
        let with = flat(&segments(&m));
        m.show_quota = false;
        assert!(segments(&m).iter().all(|s| s.priority != prio::QUOTA));
        assert_eq!(flat(&segments(&m)), "│ [3] [3] [6] │ pty 14 │ 09:44");
        assert_ne!(with, flat(&segments(&m)));
    }

    #[test]
    fn usage_percent_text_has_the_bar_level_colour() {
        use twenty2nd_accounts::Tool;
        for pct in [59u8, 60, 85, 86] {
            let u = usage(Tool::Claude, Some(pct), None);
            let items = usage_items(&u, Detail::Full, SystemTime::UNIX_EPOCH);
            let text = items.iter().find_map(|i| match i {
                UItem::Text(s, c) if *s == format!("{pct}%") => Some(*c),
                _ => None,
            });
            assert_eq!(text, Some(quota::level_color(pct)), "{pct}");
        }
    }

    #[test]
    fn narrow_windows_drop_reset_texts_then_the_weekly_bar() {
        use std::time::Duration;
        use twenty2nd_accounts::Tool;
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut u = usage(Tool::Claude, Some(42), Some(84));
        u.five_h.as_mut().unwrap().resets_at = Some(now + Duration::from_secs(3 * 3600 + 35 * 60));
        u.week.as_mut().unwrap().resets_at = Some(now + Duration::from_secs(2 * 86400 + 7 * 3600));
        let texts = |d| -> Vec<String> {
            usage_items(&u, d, now)
                .into_iter()
                .filter_map(|i| match i {
                    UItem::Text(s, _) => Some(s),
                    _ => None,
                })
                .collect()
        };
        let bars = |d| {
            usage_items(&u, d, now)
                .iter()
                .filter(|i| matches!(i, UItem::Bar(_)))
                .count()
        };
        assert_eq!(texts(Detail::Full), ["42%", "3h35m", "84%", "2d7h"]);
        assert_eq!(bars(Detail::Full), 2);
        assert_eq!(texts(Detail::NoReset), ["42%", "84%"]);
        assert_eq!(bars(Detail::NoReset), 2);
        assert_eq!(texts(Detail::FiveHOnly), ["42%"]);
        assert_eq!(bars(Detail::FiveHOnly), 1);
    }

    #[test]
    fn usage_detail_is_chosen_by_what_fits() {
        // One usage segment (widths by detail), then the clock; room is the only variable.
        let widths = |d| {
            let usage = match d {
                Detail::Full => 120.0,
                Detail::NoReset => 90.0,
                Detail::FiveHOnly => 50.0,
            };
            [usage, 30.0]
        };
        let choose = |available: f32| {
            choose_usage_detail(|d| {
                let keep = keep_by_priority(
                    &widths(d),
                    &[prio::QUOTA, prio::CLOCK],
                    &[false, true],
                    4.0,
                    10.0,
                    available,
                );
                keep[0]
            })
        };
        assert_eq!(choose(200.0), Some(Detail::Full));
        assert_eq!(choose(130.0), Some(Detail::NoReset), "reset texts go first");
        assert_eq!(choose(90.0), Some(Detail::FiveHOnly), "then the weekly bar");
        assert_eq!(choose(40.0), None, "then the group");
    }

    #[test]
    fn sync_and_changed_fallback() {
        let mut m = mockup();
        m.focus.diff = Some(changed_text(2));
        m.focus.sync = Some((2, 0));
        assert_eq!(
            flat(&segments(&m)),
            "2 changed [2] │ [3] [3] [6] │ pty 14 │ 09:44"
        );
        m.focus.sync = Some((0, 3));
        assert!(flat(&segments(&m)).contains("[0] [3]"));
    }

    #[test]
    fn notice_outranks_everything() {
        const { assert!(prio::NOTICE > prio::CLOCK && prio::CLOCK > prio::COUNTS) };
        let mut m = mockup();
        m.focus = focused();
        m.notices = vec![Notice::Reconnecting];
        let segs = segments(&m);
        let prios: Vec<u8> = segs.iter().map(|s| s.priority).collect();
        let starts: Vec<bool> = segs.iter().map(|s| s.sep_before).collect();
        let keep = keep_by_priority(&vec![10.0; segs.len()], &prios, &starts, 0.0, 0.0, 10.0);
        let kept: Vec<u8> = segs
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .map(|(s, _)| s.priority)
            .collect();
        assert_eq!(kept, [prio::NOTICE]);
    }

    #[test]
    fn notices_sit_between_counts_and_pty() {
        let mut m = mockup();
        m.notices = vec![
            Notice::Reconnecting,
            Notice::Lost("socket closed".into()),
            Notice::Warning("daemon unavailable".into()),
        ];
        assert_eq!(
            flat(&segments(&m)),
            "│ [3] [3] [6] │ [reconnecting…] │ [DAEMON LOST] socket closed │ ! daemon \
             unavailable │ pty 14 │ 09:44"
        );
    }

    /// Narrow windows drop pid, uptime, account, diff, branch, pty, agent, state, notices,
    /// counts, clock: in that order.
    #[test]
    fn narrow_drops_lowest_priority_first() {
        let mut m = mockup();
        m.focus = focused();
        let segs = segments(&m);
        let widths = vec![10.0; segs.len()];
        let prios: Vec<u8> = segs.iter().map(|s| s.priority).collect();
        let starts: Vec<bool> = segs.iter().map(|s| s.sep_before).collect();
        let kept = |keep: &[bool]| {
            segs.iter()
                .zip(keep)
                .filter(|(_, k)| **k)
                .map(|(s, _)| s.priority)
                .collect::<Vec<_>>()
        };
        let all = keep_by_priority(&widths, &prios, &starts, 0.0, 0.0, 1000.0);
        assert!(all.iter().all(|k| *k));
        let three = keep_by_priority(&widths, &prios, &starts, 0.0, 0.0, 30.0);
        assert_eq!(kept(&three), [prio::STATE, prio::COUNTS, prio::CLOCK]);
        let five = keep_by_priority(&widths, &prios, &starts, 0.0, 0.0, 50.0);
        assert_eq!(
            kept(&five),
            [
                prio::AGENT,
                prio::STATE,
                prio::COUNTS,
                prio::PTY,
                prio::CLOCK
            ]
        );
        assert!(keep_by_priority(&widths, &prios, &starts, 0.0, 0.0, 0.0)
            .iter()
            .all(|k| !*k));
        // Separators and gaps count.
        let k = keep_by_priority(&[10.0, 10.0], &[1, 2], &[false, true], 2.0, 5.0, 24.0);
        assert_eq!(k, [false, true]);
        let k = keep_by_priority(&[10.0, 10.0], &[1, 2], &[false, true], 2.0, 5.0, 25.0);
        assert_eq!(k, [true, true]);
    }

    #[test]
    fn clock_uptime_and_diff_text() {
        assert_eq!(clock_text(9, 4), "09:04");
        assert_eq!(clock_text(23, 59), "23:59");
        let (h, m, s) = local_time();
        assert!(h < 24 && m < 60 && s < 61);
        assert_eq!(uptime(0, 0), "00:00:00");
        assert_eq!(uptime(1000, 1761), "00:12:41");
        assert_eq!(uptime(0, 3600 * 100 + 1), "100:00:01");
        assert_eq!(uptime(50, 10), "00:00:00");
        assert_eq!(diff_text(48, 0, 3), "+48 −0 · 3 files");
        assert_eq!(diff_text(1, 2, 1), "+1 −2 · 1 file");
    }

    fn render(m: &StatusModel, width: f32, ppp: f32) -> egui::FullOutput {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        ctx.set_pixels_per_point(ppp);
        let mut last = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    egui::vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let r = Rect::from_min_size(pos2(0.0, 576.0), egui::vec2(width, 24.0));
                status_line(ui, r, m);
            });
            out.textures_delta.clear();
            last = Some(out);
        }
        last.unwrap()
    }

    fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    /// Text shapes of a render with the colour of their first section.
    fn text_colors(out: &egui::FullOutput) -> Vec<(String, Color32)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.galley
                        .job
                        .sections
                        .first()
                        .map_or(t.fallback_color, |sec| sec.format.color),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn status_labels_use_dim() {
        // Status line: the `pid` label and the tab list are labels, so `dim`, never `faint`.
        let mut m = mockup();
        m.focus = focused();
        let cols = text_colors(&render(&m, 1400.0, 1.0));
        let of = |s: &str| {
            cols.iter()
                .find(|(t, _)| t.contains(s))
                .unwrap_or_else(|| panic!("no text containing {s:?}: {cols:?}"))
                .1
        };
        assert_eq!(of("pid"), t().dim);
        assert_eq!(of("1:claude*"), t().dim);
    }

    #[test]
    fn long_notice_and_location_keep_state_visible() {
        let mut m = mockup();
        m.location = Some(format!("api-server:feat/{}", "very-long-branch-".repeat(4)));
        m.focus = focused();
        m.notices = vec![Notice::Lost("x".repeat(60))];
        let out = render(&m, 800.0, 1.0);
        let t = texts(&out);
        assert!(t.iter().all(|(_, r)| r.min.x >= -0.5 && r.max.x <= 800.5));
        assert!(t.iter().any(|(s, _)| s == "DAEMON LOST"), "{t:?}");
        assert!(t.iter().any(|(s, _)| s == "RUN"), "{t:?}");
        let loc = t
            .iter()
            .find(|(s, _)| s.starts_with("api-server:"))
            .unwrap();
        assert!(loc.0.ends_with('…'));
        assert!(loc.1.width() <= 800.0 * LOCATION_SHARE + 0.5);
        for (s, r) in &t {
            if !s.starts_with("api-server:") && !s.contains("[22nd]") {
                assert!(r.min.x >= loc.1.max.x || r.max.x <= loc.1.min.x, "{s}");
            }
        }
    }

    #[test]
    fn status_line_passes_audit_and_never_overlaps() {
        let mut m = mockup();
        m.focus = focused();
        m.notices = vec![Notice::Reconnecting, Notice::Warning("x".into())];
        for (width, ppp) in [(1440.0, 1.0), (1440.0, 2.0), (800.0, 1.5), (500.0, 1.0)] {
            let out = render(&m, width, ppp);
            twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
            let t = texts(&out);
            assert!(t.iter().any(|(s, _)| s == "09:44"), "{width}");
            assert!(t.iter().all(|(_, r)| r.max.x <= width + 0.5), "{width}");
            let loc = t
                .iter()
                .find(|(s, _)| s.starts_with("api-server:"))
                .unwrap()
                .1;
            assert!(t
                .iter()
                .filter(|(s, _)| !s.starts_with("api-server:") && !s.contains("[22nd]"))
                .all(|(_, r)| r.min.x >= loc.max.x || r.max.x <= loc.min.x));
        }
        let wide = texts(&render(&m, 1440.0, 1.0));
        assert!(wide.iter().any(|(s, _)| s == "48213"));
        let narrow = texts(&render(&m, 800.0, 1.0));
        assert!(!narrow.iter().any(|(s, _)| s == "48213"));
    }
}
