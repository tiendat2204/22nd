//! Usage-quota glue for the UI: starts the one `UsageService`, and turns its reports into
//! the texts the Accounts screen and the status line show. Pure functions here; nothing in
//! this file reads credentials (the Keychain read lives in `twenty2nd-usage`).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use twenty2nd_accounts::{AccountsHome, Tool};
use twenty2nd_usage::{
    FetchControl, Fetcher, LiveFetcher, ServiceConfig, UsageEntry, UsageReport, UsageService,
    UsageStatus, UsageTarget, Window,
};

use crate::accounts_panel::PathProbe;
use crate::wiring::ShellEnvSource;

/// A window at or above this percent is drawn in the warning colour.
pub const WARN_PCT: u8 = 80;
/// At or above this percent the bar is red.
pub const DANGER_PCT: u8 = 95;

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

/// What the status line says: the tool in CAPS, the window and its percent
/// (`CLAUDE 5h 42%`).
pub fn status_text(tool: Tool, window: &Window) -> String {
    format!(
        "{} {} {}%",
        tool.name().to_uppercase(),
        window.label,
        window.used_pct
    )
}

/// The status-line segment for `report`, when it has a window.
pub fn status_quota(report: &UsageReport) -> Option<StatusQuota> {
    let w = tightest(report)?;
    Some(StatusQuota {
        text: status_text(report.tool, w),
        pct: w.used_pct,
    })
}

/// A status-line quota segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusQuota {
    pub text: String,
    pub pct: u8,
}

/// `resets in 2h 10m`, `resets in 3d 4h`, `resets in 12m`; empty when unknown.
pub fn reset_text(resets_at: Option<SystemTime>, now: SystemTime) -> String {
    let Some(at) = resets_at else {
        return String::new();
    };
    let Ok(left) = at.duration_since(now) else {
        return "resetting".to_owned();
    };
    let mins = left.as_secs().div_ceil(60);
    let (d, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    let span = if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    };
    format!("resets in {span}")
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
    use std::time::Duration;
    use twenty2nd_usage::AccountRef;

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
    fn status_text_is_tool_window_percent() {
        assert_eq!(status_text(Tool::Claude, &w("5h", 42)), "CLAUDE 5h 42%");
        assert_eq!(status_text(Tool::Codex, &w("week", 7)), "CODEX week 7%");
    }

    #[test]
    fn tightest_window_wins() {
        let r = UsageReport::ok(&target(), vec![w("5h", 42), w("week", 61), w("Fable", 3)]);
        assert_eq!(status_quota(&r).unwrap().text, "CLAUDE week 61%");
        assert_eq!(
            status_quota(&UsageReport::ok(&target(), vec![])),
            None,
            "no window, no segment"
        );
        assert_eq!(status_quota(&UsageReport::unknown(&target(), "x")), None);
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
