//! The Accounts page (spec section 7): the accounts screen's flows (log in, Use / In use,
//! manage, remove, re-share, quota switches) drawn with the Settings rows by
//! [`accounts_panel::page_ui`](crate::accounts_panel::page_ui), plus the quota
//! options kept in `settings.json`.

use eframe::egui;

use super::PageCx;
use crate::accounts_screen::QuotaOptions;
use crate::shortcuts::Platform;

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = crate::accounts_screen::LABELS;

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let mut options = QuotaOptions {
        show_in_status_bar: cx.settings.show_quota_in_status_bar,
        warning_level: cx.settings.quota_warning_level,
        // The Keychain holds Claude's token on macOS only.
        keychain_row: cx.platform == Platform::Mac,
    };
    crate::accounts_panel::page_ui(cx.accounts, ui, cx.rows, &mut options);
    cx.settings.show_quota_in_status_bar = options.show_in_status_bar;
    cx.settings.quota_warning_level = options.warning_level;
}
