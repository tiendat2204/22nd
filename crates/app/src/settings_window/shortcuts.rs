//! The Shortcuts page: the platform's shortcut table, read-only, one card per group.

use eframe::egui;

use super::rows::{card, info_row, section};
use super::PageCx;
// Moved to core (both frontends draw this table).
use twenty2nd_core::settings_nav::{shortcut_keys_text as keys_text, SHORTCUT_GROUPS as GROUPS};

/// Every row label this page draws (the search index).
#[cfg(test)]
pub const LABELS: &[&str] = twenty2nd_core::settings_nav::SHORTCUTS_LABELS;

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let platform = cx.platform;
    for (title, entries) in GROUPS {
        section(ui, cx.rows, title);
        card(ui, cx.rows, |ui, rows| {
            for (label, keys) in *entries {
                info_row(ui, rows, label, None, &keys_text(platform, *keys));
            }
        });
    }
}
