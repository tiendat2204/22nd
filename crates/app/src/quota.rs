//! Usage-quota glue for egui: the quota logic lives in `twenty2nd_core::accounts::quota`;
//! this file paints the usage bars ([`draw_bar`]) the status line and popover draw, converts
//! the level colour, and keeps the Accounts page's quota cell (it needs the local clock).
//! Nothing in this file reads credentials.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, Painter, Rect};
use twenty2nd_ui::color::c32;
use twenty2nd_ui::theme::t;
use twenty2nd_usage::{UsageEntry, UsageStatus};

pub use twenty2nd_core::accounts::quota::*;

/// Bar and percent colour by how full the window is (see the core `level_color`).
pub fn level_color(pct: u8) -> Color32 {
    c32(twenty2nd_core::accounts::quota::level_color(pct))
}

/// Tallest quota bar drawn (status line and popover).
#[cfg(test)]
pub const BAR_MAX_H: f32 = 6.0;

/// A bar: `surface` track, `level_color` fill, radius [`BAR_RADIUS`]. `None` is an empty track.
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

/// `hh:mm` in local time.
pub fn clock_of(t: SystemTime) -> String {
    let unix = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    crate::status_line::clock_of(unix)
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

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_accounts::Tool;
    use twenty2nd_usage::{AccountRef, UsageReport, UsageTarget, Window, LABEL_5H, LABEL_WEEK};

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
