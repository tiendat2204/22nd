//! The Shortcuts page: the platform's shortcut table, read-only, one card per group.

use eframe::egui;

use super::rows::{card, info_row, section};
use super::PageCx;
use crate::shortcuts::{hint, view_hint, Command, Platform, ViewKey};

/// What a row's keys are.
#[derive(Clone, Copy)]
enum Keys {
    Command(Command),
    View(ViewKey),
    /// The launcher's plain terminal: the launcher's chord, then Enter.
    NewTab,
    /// Tabs 1 to 9.
    SelectTab,
}

type Group = (&'static str, &'static [(&'static str, Keys)]);

/// The page, in order. A command the launcher lists keeps the launcher's label.
const GROUPS: &[Group] = &[
    (
        "Tabs and panes",
        &[
            ("New terminal tab", Keys::NewTab),
            ("Close tab", Keys::Command(Command::CloseTab)),
            ("Close pane", Keys::Command(Command::ClosePane)),
            ("Next tab", Keys::Command(Command::NextTab)),
            ("Previous tab", Keys::Command(Command::PrevTab)),
            ("Go to tab 1 to 9", Keys::SelectTab),
            ("Split pane right", Keys::Command(Command::SplitRight)),
            ("Split pane down", Keys::Command(Command::SplitDown)),
            ("Focus next pane", Keys::Command(Command::FocusNextPane)),
            ("Focus previous pane", Keys::Command(Command::FocusPrevPane)),
            ("Zoom pane", Keys::Command(Command::ZoomPane)),
            ("Split group right", Keys::Command(Command::SplitGroupRight)),
            ("Split group down", Keys::Command(Command::SplitGroupDown)),
            ("Focus next group", Keys::Command(Command::FocusNextGroup)),
            (
                "Focus previous group",
                Keys::Command(Command::FocusPrevGroup),
            ),
        ],
    ),
    (
        "Worktrees",
        &[
            ("Next worktree", Keys::Command(Command::NextWorktree)),
            ("Previous worktree", Keys::Command(Command::PrevWorktree)),
            ("New worktree", Keys::Command(Command::NewWorktree)),
            ("Add repo", Keys::Command(Command::AddRepo)),
            (
                "Show or hide changes",
                Keys::Command(Command::ToggleChanges),
            ),
            (
                "Show or hide sidebar",
                Keys::Command(Command::ToggleSidebar),
            ),
        ],
    ),
    (
        "Agents and tools",
        &[
            ("Open launcher", Keys::Command(Command::OpenLauncher)),
            ("New Claude tab", Keys::Command(Command::NewClaudeTab)),
            ("New Codex tab", Keys::Command(Command::NewCodexTab)),
            ("Open settings", Keys::Command(Command::OpenSettings)),
        ],
    ),
    (
        "Terminal",
        &[
            (
                "Bigger terminal text",
                Keys::Command(Command::TermFontBigger),
            ),
            (
                "Smaller terminal text",
                Keys::Command(Command::TermFontSmaller),
            ),
            ("Find", Keys::View(ViewKey::Find)),
            ("Find next", Keys::View(ViewKey::FindNext)),
            ("Find previous", Keys::View(ViewKey::FindPrev)),
            ("Copy selection", Keys::View(ViewKey::CopySelection)),
        ],
    ),
];

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
    "New terminal tab",
    "Close tab",
    "Close pane",
    "Next tab",
    "Previous tab",
    "Go to tab 1 to 9",
    "Split pane right",
    "Split pane down",
    "Focus next pane",
    "Focus previous pane",
    "Zoom pane",
    "Split group right",
    "Split group down",
    "Focus next group",
    "Focus previous group",
    "Next worktree",
    "Previous worktree",
    "New worktree",
    "Add repo",
    "Show or hide changes",
    "Show or hide sidebar",
    "Open launcher",
    "New Claude tab",
    "New Codex tab",
    "Open settings",
    "Bigger terminal text",
    "Smaller terminal text",
    "Find",
    "Find next",
    "Find previous",
    "Copy selection",
];

/// The keys shown for `keys` on `p`.
fn keys_text(p: Platform, keys: Keys) -> String {
    match keys {
        Keys::Command(c) => hint(p, c).to_owned(),
        Keys::View(v) => view_hint(p, v).to_owned(),
        Keys::NewTab => match p {
            Platform::Mac => format!("{} then ↩", hint(p, Command::OpenLauncher)),
            Platform::Windows => format!("{} then Enter", hint(p, Command::OpenLauncher)),
        },
        Keys::SelectTab => match p {
            Platform::Mac => "⌘1 to ⌘9".to_owned(),
            Platform::Windows => "Ctrl+Alt+1 to 9".to_owned(),
        },
    }
}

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
