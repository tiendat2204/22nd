//! The tmux-style status line's model: what it says ([`StatusModel`]), the right-hand group's
//! segments with their priorities ([`segments`]), which of them fit ([`keep_by_priority`]) and the
//! usage groups' pieces ([`usage_items`]). Frontends measure and paint.

use std::borrow::Cow;
use std::time::SystemTime;

use twenty2nd_design::icons::Icon;
use twenty2nd_design::logos::Logo;
use twenty2nd_design::status::{AgentState, BadgeKind};
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::BADGE_SPACING;
use twenty2nd_design::Rgba;

use super::measure::{ellipsize, Measure, TextStyle};
use crate::accounts::quota::{self, Bar, ProviderUsage};
pub use crate::notify::{NotifyChip, StatusAction};

/// Something the status line must say beside the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The daemon connection is being re-established (or its epoch is not known yet).
    Reconnecting,
    /// Gave up on the daemon; the reason.
    Lost(String),
    /// A degraded state or the last error worth showing (yellow).
    Warning(String),
    /// Neutral information, such as an Undo Close notice (dim text, no icon).
    Info(String),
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
    /// Sessions per status (`PaneStatus`, ruling R7).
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

/// One item of a segment, left to right.
#[derive(Debug, Clone, PartialEq)]
pub enum Part<'a> {
    Badge(BadgeKind<'a>),
    Text(Cow<'a, str>, Rgba),
    Icon(Icon, Rgba),
    /// A clickable chip that opens the notification menu.
    Chip(Cow<'a, str>, Rgba),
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

/// Share of the width the location (`repo:branch`) may take.
pub const LOCATION_SHARE: f32 = 0.30;
/// Share of the right group's room one notice may take, so state facts keep a place.
pub const NOTICE_SHARE: f32 = 0.3;

/// Sync badges: ahead always when tracking an upstream, behind only when non-zero.
pub fn sync_badges(has_upstream: bool, ahead: u32, behind: u32) -> Vec<BadgeKind<'static>> {
    if !has_upstream {
        return Vec::new();
    }
    let mut out = vec![BadgeKind::Ahead(ahead)];
    if behind > 0 {
        out.push(BadgeKind::Behind(behind));
    }
    out
}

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
            sync_badges(true, ahead, behind)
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
                Part::Text(ellipsize(why, NOTICE_MAX).into(), t().dim),
            ],
            Notice::Warning(text) => vec![
                Part::Icon(Icon::TriangleAlert, t().waiting),
                Part::Text(ellipsize(text, NOTICE_MAX).into(), t().waiting),
            ],
            Notice::Info(text) => vec![Part::Text(ellipsize(text, NOTICE_MAX).into(), t().dim)],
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

/// Bar logo size (points); frontends rasterise the logo for it.
pub const LOGO_PT: f32 = 13.0;
pub const BAR_W: f32 = 46.0;
pub const BAR_H: f32 = 6.0;
/// Space between a bar, its percent and its reset text.
pub const USAGE_GAP: f32 = 4.0;
/// Space between the 5 h group and the weekly group.
pub const USAGE_GROUP_GAP: f32 = 8.0;
/// Width of a notice icon.
pub const ICON_W: f32 = 13.0;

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
    Logo(Logo),
    Bar(u8),
    Text(String, Rgba),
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

/// Width of `s` in the status font.
pub fn text_width(m: &dyn Measure, s: &str) -> f32 {
    m.width(s, TextStyle::Status)
}

/// Width of one usage-group piece.
pub fn item_width(m: &dyn Measure, i: &UItem) -> f32 {
    match i {
        UItem::Logo(_) => LOGO_PT,
        UItem::Bar(_) => BAR_W,
        UItem::Text(s, _) => text_width(m, s),
        UItem::Gap(w) => *w,
    }
}

/// Width of one part at `detail`; `badge` says how wide a badge is (frontends draw them in their
/// own font).
pub fn part_width(
    m: &dyn Measure,
    badge: &dyn Fn(&BadgeKind) -> f32,
    p: &Part,
    detail: Detail,
    now: SystemTime,
) -> f32 {
    match p {
        Part::Usage(u) => usage_items(u, detail, now)
            .iter()
            .map(|i| item_width(m, i))
            .sum(),
        Part::Badge(kind) => badge(kind),
        Part::Text(s, _) | Part::Chip(s, _) => text_width(m, s),
        Part::Icon(..) => ICON_W,
    }
}

/// Width of a segment: its parts and the [`BADGE_SPACING`] between them.
pub fn segment_width(
    m: &dyn Measure,
    badge: &dyn Fn(&BadgeKind) -> f32,
    s: &Segment,
    detail: Detail,
    now: SystemTime,
) -> f32 {
    let n = s.parts.len() as f32;
    s.parts
        .iter()
        .map(|p| part_width(m, badge, p, detail, now))
        .sum::<f32>()
        + BADGE_SPACING * (n - 1.0).max(0.0)
}

/// What a provider's group draws at `detail`.
pub fn usage_items(u: &ProviderUsage, detail: Detail, now: SystemTime) -> Vec<UItem> {
    use twenty2nd_accounts::Tool;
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
pub fn choose_usage_detail(mut kept: impl FnMut(Detail) -> bool) -> Option<Detail> {
    [Detail::Full, Detail::NoReset, Detail::FiveHOnly]
        .into_iter()
        .find(|d| kept(*d))
}

/// `Claude 5h 42% · resets in 3h 35m` lines for the hover text.
pub fn usage_tooltip(u: &ProviderUsage, now: SystemTime) -> String {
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

#[cfg(test)]
mod tests {
    use super::super::clock::local_time;
    use super::*;
    use twenty2nd_design::status::badge_text;

    fn flat(segs: &[Segment]) -> String {
        segs.iter()
            .map(|s| {
                let body = s
                    .parts
                    .iter()
                    .map(|p| match p {
                        Part::Badge(k) => format!("[{}]", badge_text(k)),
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

    /// X1c: an Info notice (Undo Close) is plain dim text; a Warning keeps the triangle and
    /// the warning colour.
    #[test]
    fn info_notice_is_dim_text_without_icon() {
        let mut m = mockup();
        m.notices = vec![
            Notice::Info("Nothing to undo".into()),
            Notice::Warning("attach failed".into()),
        ];
        let segs = segments(&m);
        let notices: Vec<_> = segs.iter().filter(|s| s.priority == prio::NOTICE).collect();
        assert_eq!(notices.len(), 2);
        assert_eq!(
            notices[0].parts,
            vec![Part::Text("Nothing to undo".into(), t().dim)]
        );
        assert!(notices[0].sep_before);
        assert_eq!(
            notices[1].parts,
            vec![
                Part::Icon(Icon::TriangleAlert, t().waiting),
                Part::Text("attach failed".into(), t().waiting),
            ]
        );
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

    /// Every char 7 points wide; a badge 20.
    struct Seven;

    impl Measure for Seven {
        fn width(&self, text: &str, _: TextStyle) -> f32 {
            7.0 * text.chars().count() as f32
        }
    }

    fn badge20(_: &BadgeKind) -> f32 {
        20.0
    }

    #[test]
    fn item_widths_by_kind() {
        let c = Rgba::default();
        assert_eq!(item_width(&Seven, &UItem::Logo(Logo::OpenAi)), LOGO_PT);
        assert_eq!(item_width(&Seven, &UItem::Bar(50)), BAR_W);
        assert_eq!(item_width(&Seven, &UItem::Gap(5.0)), 5.0);
        assert_eq!(item_width(&Seven, &UItem::Text("42%".into(), c)), 21.0);
        assert_eq!(item_width(&Seven, &UItem::Text("đây".into(), c)), 21.0);
    }

    #[test]
    fn part_widths_by_kind() {
        use twenty2nd_accounts::Tool;
        let now = SystemTime::UNIX_EPOCH;
        let c = Rgba::default();
        let w = |p: &Part| part_width(&Seven, &badge20, p, Detail::Full, now);
        assert_eq!(w(&Part::Badge(BadgeKind::Dirty(2))), 20.0);
        assert_eq!(w(&Part::Text("abc".into(), c)), 21.0);
        assert_eq!(w(&Part::Chip("日本".into(), c)), 14.0);
        assert_eq!(w(&Part::Icon(Icon::BellDot, c)), ICON_W);
        let u = usage(Tool::Claude, Some(42), None);
        let want: f32 = usage_items(&u, Detail::Full, now)
            .iter()
            .map(|i| item_width(&Seven, i))
            .sum();
        assert!(want > 0.0);
        assert_eq!(w(&Part::Usage(u)), want);
    }

    #[test]
    fn segment_width_adds_spacing_between_parts() {
        let now = SystemTime::UNIX_EPOCH;
        let c = Rgba::default();
        let seg = |parts| Segment {
            priority: 0,
            sep_before: false,
            parts,
        };
        let w = |s: &Segment| segment_width(&Seven, &badge20, s, Detail::Full, now);
        assert_eq!(w(&seg(vec![])), 0.0, "no parts, no spacing");
        assert_eq!(w(&seg(vec![Part::Text("ab".into(), c)])), 14.0);
        let two = seg(vec![
            Part::Badge(BadgeKind::Ahead(1)),
            Part::Text("ab".into(), c),
        ]);
        assert_eq!(w(&two), 20.0 + 14.0 + BADGE_SPACING);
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
    fn sync_badges_follow_the_upstream() {
        assert!(sync_badges(false, 2, 1).is_empty());
        assert_eq!(sync_badges(true, 2, 0), vec![BadgeKind::Ahead(2)]);
        assert_eq!(
            sync_badges(true, 0, 4),
            vec![BadgeKind::Ahead(0), BadgeKind::Behind(4)]
        );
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
}
