//! The Shortcuts page: the platform's shortcut table (core's `SHORTCUT_GROUPS`), read-only,
//! one card per group.

use gpui::Context;
use twenty2nd_core::settings_nav::{shortcut_keys_text, SHORTCUT_GROUPS};

use super::PageCx;
use crate::settings_window::rows::{card, info_row, section};
use crate::settings_window::SettingsView;

pub fn show(p: &mut PageCx, _: &mut Context<SettingsView>) {
    let platform = p.platform;
    for (title, entries) in SHORTCUT_GROUPS {
        section(p.rows, title);
        card(p.rows, |rows, c| {
            for (label, keys) in *entries {
                let text = shortcut_keys_text(platform, *keys);
                c.push(info_row(rows, label, None, &text, None));
            }
        });
    }
}
