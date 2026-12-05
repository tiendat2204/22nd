//! Usage-quota glue for the UI: starts the one `UsageService`, and turns its reports into
//! what the Accounts page shows (cells, reset texts) and the usage bars (levels, [`Bar`]s,
//! [`draw_bar`]) the status line and popover draw. Pure functions here; nothing in
//! this file reads credentials (the Keychain read lives in `twenty2nd-usage`).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, Painter, Rect};
use twenty2nd_accounts::{AccountsHome, Tool};
use twenty2nd_ui::theme::t;
use twenty2nd_usage::{
    FetchControl, Fetcher, LiveFetcher, ServiceConfig, UsageEntry, UsageReport, UsageService,
    UsageStatus, UsageTarget, Window, LABEL_5H, LABEL_WEEK,
};

use crate::accounts_panel::PathProbe;
use crate::wiring::ShellEnvSource;

/// A window at or above this percent is drawn in the warning (yellow) colour.
pub const WARN_PCT: u8 = 60;
/// Above this percent (86 and up) the bar is red; 60 to 85 is yellow.
pub const DANGER_PCT: u8 = 85;
/// Any window of the active accounts at or above `warn_pct` (the Settings "Quota warning
/// level"): the ⚙ attention dot.
pub fn needs_attention(usage: &[ProviderUsage], warn_pct: u8) -> bool {
    usage
        .iter()
        .flat_map(|u| u.all.iter().chain(&u.five_h).chain(&u.week))
        .any(|b| b.pct.is_some_and(|p| p >= warn_pct))
}

/// The live fetcher, built the first time the service asks (on the service thread, which may
/// block): it needs the owner's login-shell `PATH`. Kept once that `PATH` was read; until then
/// each fetch probes again (a failed probe must not break Codex quota for the whole run).
struct LazyFetcher {
    home: Arc<AccountsHome>,
    source: ShellEnvSource,
    probe: PathProbe,
    live: OnceLock<LiveFetcher>,
}

impl Fetcher for LazyFetcher {
    fn fetch(&self, target: &UsageTarget, ctl: &FetchControl) -> UsageReport {
        let layout = || self.home.layout().clone();
        if let Some(live) = self.live.get() {
            return live.fetch(target, ctl);
        }
        match self.source.probe_user_path(|| (self.probe)()) {
            Some(path) => self
                .live
                .get_or_init(|| LiveFetcher::new(layout(), path.to_os_string()))
                .fetch(target, ctl),
            None => LiveFetcher::new(layout(), Default::default()).fetch(target, ctl),
        }
    }
}

/// Starts the usage service once: it polls nothing until targets are set, and repaints the
/// UI only when a report arrives.
pub fn start_service(
    ctx: &egui::Context,
    data_root: PathBuf,
    home: Arc<AccountsHome>,
    source: ShellEnvSource,
    probe: PathProbe,
) -> Arc<UsageService> {
    let fetcher = Arc::new(LazyFetcher {
        home,
        source,
        probe,
        live: OnceLock::new(),
    });
    let service = Arc::new(UsageService::start(
        data_root,
        fetcher,
        ServiceConfig::default(),
    ));
    let repaint = ctx.clone();
    service.set_on_update(move || repaint.request_repaint());
    service
}

/// The window closest to its limit.
pub fn tightest(report: &UsageReport) -> Option<&Window> {
    report.windows.iter().max_by_key(|w| w.used_pct)
}

/// Bar and percent colour by how full the window is: under [`WARN_PCT`] running (green),
/// up to [`DANGER_PCT`] waiting (yellow), above it error (red).
pub fn level_color(pct: u8) -> Color32 {
    if pct > DANGER_PCT {
        t().error
    } else if pct >= WARN_PCT {
        t().waiting
    } else {
        t().running
    }
}

/// One usage window as a bar. `pct: None` is unknown: an empty grey bar and "—".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    pub label: String,
    pub pct: Option<u8>,
    pub resets_at: Option<SystemTime>,
}

impl Bar {
    fn known(w: &Window) -> Bar {
        Bar {
            label: w.label.clone(),
            pct: Some(w.used_pct),
            resets_at: w.resets_at,
        }
    }

    fn unknown(label: &str) -> Bar {
        Bar {
            label: label.to_owned(),
            pct: None,
            resets_at: None,
        }
    }
}

/// What one provider's selected account has: the 5 h and weekly bars the status line draws,
/// and every window for the popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderUsage {
    pub tool: Tool,
    pub five_h: Option<Bar>,
    pub week: Option<Bar>,
    pub all: Vec<Bar>,
}

/// The bars for `entry`. `None` when quota is off or nothing was fetched yet. A failed fetch
/// (`Unknown`) makes the 5 h and weekly bars unknown (`pct: None`), even after an earlier
/// success: stale percentages are never shown as current.
pub fn provider_usage(entry: &UsageEntry) -> Option<ProviderUsage> {
    let latest = entry.latest.as_ref()?;
    let tool = entry.target.tool;
    let windows = match &latest.status {
        UsageStatus::Disabled => return None,
        UsageStatus::Ok if !latest.windows.is_empty() => Some(&latest.windows),
        UsageStatus::Ok => None,
        UsageStatus::Unknown(_) => None,
    };
    let Some(windows) = windows else {
        let (five, week) = (Bar::unknown(LABEL_5H), Bar::unknown(LABEL_WEEK));
        return Some(ProviderUsage {
            tool,
            five_h: Some(five.clone()),
            week: Some(week.clone()),
            all: vec![five, week],
        });
    };
    let by_label = |label: &str| windows.iter().find(|w| w.label == label).map(Bar::known);
    Some(ProviderUsage {
        tool,
        five_h: by_label(LABEL_5H),
        week: by_label(LABEL_WEEK),
        all: windows.iter().map(Bar::known).collect(),
    })
}

/// A bar: `surface` track, `level_color` fill, radius 3. `None` is an empty track.
/// Corner radius of a quota bar and its fill (an approved exception to square corners).
pub const BAR_RADIUS: u8 = 3;
/// Tallest quota bar drawn (status line and popover).
#[cfg(test)]
pub const BAR_MAX_H: f32 = 6.0;

pub fn draw_bar(painter: &Painter, rect: Rect, pct: Option<u8>) {
    painter.rect_filled(rect, BAR_RADIUS, t().surface);
    if let Some(pct) = pct {
        let w = rect.width() * f32::from(pct.min(100)) / 100.0;
        if w > 0.0 {
            // At least a rounded dot wide, so a low percent still shows.
            let w = w.max(rect.height());
            let fill = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
            painter.rect_filled(fill, BAR_RADIUS, level_color(pct));
        }
    }
}

/// `3d 4h`, `2h 10m` or `12m` (`sep` between the units); minutes round up.
fn span(left: Duration, sep: &str) -> String {
    let mins = left.as_secs().div_ceil(60);
    let (d, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    if d > 0 {
        format!("{d}d{sep}{h}h")
    } else if h > 0 {
        format!("{h}h{sep}{m}m")
    } else {
        format!("{m}m")
    }
}

/// `resets in 2h 10m`, `resets in 3d 4h`, `resets in 12m`; empty when unknown.
pub fn reset_text(resets_at: Option<SystemTime>, now: SystemTime) -> String {
    let Some(at) = resets_at else {
        return String::new();
    };
    let Ok(left) = at.duration_since(now) else {
        return "resetting".to_owned();
    };
    format!("resets in {}", span(left, " "))
}

/// `3h35m`, `2d7h`, `12m` for the status line; empty when unknown or already past.
pub fn reset_compact(resets_at: Option<SystemTime>, now: SystemTime) -> String {
    resets_at
        .and_then(|at| at.duration_since(now).ok())
        .map_or_else(String::new, |left| span(left, ""))
}

/// `refreshed just now`, `refreshed 2m ago`, `refreshed 3h ago`, `refreshed 2d ago` for the
/// ⚙ popover; `not refreshed yet` when nothing arrived.
pub fn refreshed_text(at: Option<SystemTime>, now: SystemTime) -> String {
    let Some(at) = at else {
        return "not refreshed yet".to_owned();
    };
    let mins = now.duration_since(at).map_or(0, |d| d.as_secs() / 60);
    match mins {
        0 => "refreshed just now".to_owned(),
        1..=59 => format!("refreshed {mins}m ago"),
        60..=1439 => format!("refreshed {}h ago", mins / 60),
        _ => format!("refreshed {}d ago", mins / 1440),
    }
}

/// `hh:mm` in local time.
pub fn clock_of(t: SystemTime) -> String {
    let unix = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    crate::status_line::clock_of(unix)
}

/// A reason from the service in words for the tooltip.
pub fn reason_text(reason: &str) -> String {
    match reason {
        "keychain timeout" => "keychain timeout: approval needed or denied".to_owned(),
        "no credentials" => "no credentials: this account is not signed in".to_owned(),
        "keychain access denied" => "keychain access denied: Refresh to ask again".to_owned(),
        other => other.to_owned(),
    }
}

/// What the quota column of one account shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuotaCell {
    /// Windows from the last good fetch (`stale`: the newest attempt failed).
    Bars {
        windows: Vec<Window>,
        updated: SystemTime,
    },
    /// `—`, and why.
    Dash { reason: String },
}

/// The cell for `entry` (`None`: the service does not know the account).
pub fn cell(entry: Option<&UsageEntry>) -> QuotaCell {
    let Some(entry) = entry else {
        return QuotaCell::Dash {
            reason: "not tracked".to_owned(),
        };
    };
    match &entry.latest {
        None => QuotaCell::Dash {
            reason: "not fetched yet".to_owned(),
        },
        Some(r) => match &r.status {
            UsageStatus::Ok => QuotaCell::Bars {
                windows: r.windows.clone(),
                updated: r.fetched_at,
            },
            UsageStatus::Disabled => QuotaCell::Dash {
                reason: "usage quota is off in the settings below".to_owned(),
            },
            UsageStatus::Unknown(why) => {
                let mut reason = reason_text(why);
                if let Some(ok) = &entry.last_ok {
                    if let Some(w) = tightest(ok) {
                        reason.push_str(&format!(
                            " (last known {} {}% at {})",
                            w.label,
                            w.used_pct,
                            clock_of(ok.fetched_at)
                        ));
                    }
                }
                QuotaCell::Dash { reason }
            }
        },
    }
}

/// When the last successful report arrived (any entry): the popover's "refreshed …". A
/// later failure does not move it.
pub fn last_success(entries: &[UsageEntry]) -> Option<SystemTime> {
    entries
        .iter()
        .flat_map(|e| {
            e.last_ok
                .iter()
                .chain(e.latest.iter().filter(|r| r.status == UsageStatus::Ok))
        })
        .map(|r| r.fetched_at)
        .max()
}

/// The newest fetch time over `entries`.
pub fn last_updated(entries: &[UsageEntry]) -> Option<SystemTime> {
    entries
        .iter()
        .filter_map(|e| e.latest.as_ref())
        .filter(|r| r.status == UsageStatus::Ok)
        .map(|r| r.fetched_at)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::t;
    use std::time::Duration;
    use twenty2nd_usage::{AccountRef, LABEL_5H, LABEL_WEEK};

    fn target() -> UsageTarget {
        UsageTarget {
            tool: Tool::Claude,
            account: AccountRef::System,
        }
    }

    fn w(label: &str, pct: u8) -> Window {
        Window {
            label: label.to_owned(),
            used_pct: pct,
            resets_at: None,
        }
    }

    fn entry(latest: Option<UsageReport>, last_ok: Option<UsageReport>) -> UsageEntry {
        UsageEntry {
            target: target(),
            latest,
            last_ok,
        }
    }

    #[test]
    fn gear_badge_at_the_warning_level() {
        let usage = |pct: Option<u8>| ProviderUsage {
            tool: Tool::Claude,
            five_h: Some(Bar {
                label: "5h".into(),
                pct,
                resets_at: None,
            }),
            week: None,
            all: Vec::new(),
        };
        assert!(!needs_attention(&[], 80));
        assert!(!needs_attention(&[usage(Some(79))], 80));
        assert!(!needs_attention(&[usage(None)], 80));
        assert!(needs_attention(&[usage(Some(79)), usage(Some(80))], 80));
        // The level moves the dot.
        assert!(needs_attention(&[usage(Some(70))], 70));
        assert!(!needs_attention(&[usage(Some(89))], 90));
    }

    /// The last refresh is the last successful report: a later failure does not move it.
    #[test]
    fn last_success_survives_a_later_failure() {
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut ok = UsageReport::ok(&target(), Vec::new());
        ok.fetched_at = t0;
        let mut failed = UsageReport::unknown(&target(), "network error");
        failed.fetched_at = t0 + Duration::from_secs(600);
        assert_eq!(
            last_success(&[entry(Some(failed.clone()), Some(ok.clone()))]),
            Some(t0)
        );
        assert_eq!(last_success(&[entry(Some(ok.clone()), None)]), Some(t0));
        assert_eq!(last_success(&[entry(Some(failed), None)]), None);
        assert_eq!(last_success(&[]), None);
    }

    #[test]
    fn refreshed_text_cases() {
        let now = UNIX_EPOCH + Duration::from_secs(10_000_000);
        let ago = |s: u64| Some(now - Duration::from_secs(s));
        assert_eq!(refreshed_text(None, now), "not refreshed yet");
        assert_eq!(refreshed_text(ago(30), now), "refreshed just now");
        assert_eq!(refreshed_text(ago(120), now), "refreshed 2m ago");
        assert_eq!(refreshed_text(ago(3 * 3600 + 5), now), "refreshed 3h ago");
        assert_eq!(refreshed_text(ago(2 * 86_400), now), "refreshed 2d ago");
        // A clock that went back: just now, never a negative age.
        assert_eq!(
            refreshed_text(Some(now + Duration::from_secs(60)), now),
            "refreshed just now"
        );
    }

    #[test]
    fn level_colors_at_59_60_85_86() {
        assert_eq!(level_color(0), t().running);
        assert_eq!(level_color(59), t().running);
        assert_eq!(level_color(60), t().waiting);
        assert_eq!(level_color(85), t().waiting);
        assert_eq!(level_color(86), t().error);
        assert_eq!(level_color(100), t().error);
    }

    #[test]
    fn picks_5h_and_week_by_label() {
        let at = UNIX_EPOCH + Duration::from_secs(5);
        let mut week = w(LABEL_WEEK, 61);
        week.resets_at = Some(at);
        let r = UsageReport::ok(&target(), vec![w("Fable", 3), week, w(LABEL_5H, 42)]);
        let u = provider_usage(&entry(Some(r), None)).unwrap();
        assert_eq!(u.tool, Tool::Claude);
        let five = u.five_h.unwrap();
        assert_eq!((five.label.as_str(), five.pct), ("5h", Some(42)));
        let wk = u.week.unwrap();
        assert_eq!((wk.pct, wk.resets_at), (Some(61), Some(at)));
        assert_eq!(u.all.len(), 3, "every window, for the popover");
        // A report with only a weekly window has no 5h bar.
        let r = UsageReport::ok(&target(), vec![w(LABEL_WEEK, 9)]);
        let u = provider_usage(&entry(Some(r), None)).unwrap();
        assert!(u.five_h.is_none() && u.week.is_some());
    }

    #[test]
    fn disabled_or_no_report_gives_no_usage() {
        assert_eq!(provider_usage(&entry(None, None)), None);
        let off = UsageReport::disabled(&target());
        assert_eq!(provider_usage(&entry(Some(off), None)), None);
    }

    #[test]
    fn unknown_without_last_ok_is_dash() {
        let unknown = UsageReport::unknown(&target(), "network error");
        let u = provider_usage(&entry(Some(unknown.clone()), None)).unwrap();
        assert_eq!(u.five_h.as_ref().unwrap().pct, None);
        assert_eq!(u.week.as_ref().unwrap().pct, None);
        assert!(u.all.iter().all(|b| b.pct.is_none()));
        // An Ok report without windows is a dash too, not an empty group.
        let empty = UsageReport::ok(&target(), vec![]);
        let u = provider_usage(&entry(Some(empty), None)).unwrap();
        assert_eq!(u.five_h.unwrap().pct, None);
        assert_eq!(u.week.unwrap().pct, None);
        assert_eq!(u.all.len(), 2);
    }

    #[test]
    fn unknown_after_success_is_dash() {
        let unknown = UsageReport::unknown(&target(), "network error");
        let ok = UsageReport::ok(&target(), vec![w(LABEL_5H, 42), w(LABEL_WEEK, 9)]);
        let u = provider_usage(&entry(Some(unknown), Some(ok))).unwrap();
        assert_eq!(u.five_h.as_ref().unwrap().pct, None);
        assert_eq!(u.week.as_ref().unwrap().pct, None);
        assert!(u.all.iter().all(|b| b.pct.is_none()));
        // The status line then has no bar for that provider.
        assert!(
            !crate::status_line::usage_items(&u, crate::status_line::Detail::Full, UNIX_EPOCH)
                .iter()
                .any(|i| matches!(i, crate::status_line::UItem::Bar(_)))
        );
    }

    #[test]
    fn compact_reset_spans() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let at = |s| Some(now + Duration::from_secs(s));
        assert_eq!(reset_compact(None, now), "");
        assert_eq!(reset_compact(at(12 * 60), now), "12m");
        assert_eq!(reset_compact(at(3 * 3600 + 35 * 60), now), "3h35m");
        assert_eq!(reset_compact(at(2 * 86400 + 7 * 3600), now), "2d7h");
        assert_eq!(reset_compact(Some(now - Duration::from_secs(5)), now), "");
    }

    #[test]
    fn reset_text_spans() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let at = |s| Some(now + Duration::from_secs(s));
        assert_eq!(reset_text(None, now), "");
        assert_eq!(reset_text(at(12 * 60), now), "resets in 12m");
        assert_eq!(reset_text(at(2 * 3600 + 10 * 60), now), "resets in 2h 10m");
        assert_eq!(reset_text(at(3 * 86400 + 4 * 3600), now), "resets in 3d 4h");
        assert_eq!(
            reset_text(Some(now - Duration::from_secs(5)), now),
            "resetting"
        );
    }

    #[test]
    fn cells_for_every_state() {
        assert!(matches!(cell(None), QuotaCell::Dash { .. }));
        assert_eq!(
            cell(Some(&entry(None, None))),
            QuotaCell::Dash {
                reason: "not fetched yet".into()
            }
        );
        let off = UsageReport::disabled(&target());
        assert!(matches!(
            cell(Some(&entry(Some(off), None))),
            QuotaCell::Dash { reason } if reason.contains("off")
        ));
        let unknown = UsageReport::unknown(&target(), "keychain timeout");
        assert!(matches!(
            cell(Some(&entry(Some(unknown), None))),
            QuotaCell::Dash { reason } if reason.contains("approval needed or denied")
        ));
        let ok = UsageReport::ok(&target(), vec![w("5h", 10)]);
        assert!(matches!(
            cell(Some(&entry(Some(ok), None))),
            QuotaCell::Bars { windows, .. } if windows.len() == 1
        ));
    }

    #[test]
    fn quota_cell_shows_dash_for_unavailable() {
        let pending = UsageReport::unknown(&target(), twenty2nd_usage::WINDOWS_PENDING);
        assert_eq!(
            cell(Some(&entry(Some(pending), None))),
            QuotaCell::Dash {
                reason: "not on Windows yet".into()
            }
        );
    }

    #[test]
    fn unknown_keeps_the_last_good_value_in_the_reason() {
        let ok = UsageReport::ok(&target(), vec![w("5h", 42)]);
        let unknown = UsageReport::unknown(&target(), "network error");
        let QuotaCell::Dash { reason } = cell(Some(&entry(Some(unknown), Some(ok)))) else {
            panic!("an unknown report is a dash");
        };
        assert!(
            reason.starts_with("network error (last known 5h 42% at "),
            "{reason}"
        );
    }
}
