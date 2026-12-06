//! The Shortcuts page: the platform's shortcut table, read-only, one card per group.

use eframe::egui;

use super::rows::{card, info_row, section};
use super::PageCx;
#[cfg(test)]
use crate::shortcuts::{Command, Platform, ViewKey};
// Moved to core (both frontends draw this table).
#[cfg(test)]
use twenty2nd_core::settings_nav::ShortcutKeys as Keys;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::LISTED;

    #[test]
    fn labels_are_the_groups_rows() {
        let rows: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, e)| e.iter().map(|(l, _)| *l))
            .collect();
        assert_eq!(rows, LABELS);
    }

    #[test]
    fn every_row_has_keys_on_both_platforms() {
        for p in [Platform::Mac, Platform::Windows] {
            for (_, entries) in GROUPS {
                for (label, keys) in *entries {
                    assert!(!keys_text(p, *keys).is_empty(), "{p:?} {label}");
                }
            }
        }
        assert_eq!(keys_text(Platform::Mac, Keys::NewTab), "⌘T then ↩");
        assert_eq!(
            keys_text(Platform::Windows, Keys::View(ViewKey::Find)),
            "Ctrl+Shift+F"
        );
    }

    /// A command the launcher lists has the launcher's label here.
    #[test]
    fn listed_commands_keep_their_labels() {
        for &(c, label) in LISTED {
            let here = GROUPS.iter().flat_map(|(_, e)| e.iter()).find(|(_, k)| {
                matches!((k, c), (Keys::Command(x), _) if *x == c)
                    || matches!((k, c), (Keys::NewTab, Command::NewTab))
            });
            let (l, _) = here.unwrap_or_else(|| panic!("{c:?} is not on the page"));
            assert_eq!(*l, label, "{c:?}");
        }
    }
}
