//! Rename Tab and Rename Pane (G6, Rex's "Rename Tab" / "Rename Pane"): the palette opens as a
//! one-line prompt (`launcher::Prompt`, Rex's `rex.ui.input` pattern) prefilled with the
//! current label; Enter sets the label (an empty answer clears it), Esc cancels. Labels live in
//! the layout (`Tab::label`, a leaf's `label`) and are saved with it. Both commands are
//! palette-only and need `Features::full_palette`, as do labels being shown.

use std::path::PathBuf;

use crate::launcher::{Confirm, Launcher, Prompt};
use crate::models::tabs::{clean_label, display_title};
use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::panes::{PaneId, Tab};

impl WorkspaceCore {
    /// Open the rename prompt for the focused tab, or (`pane`) its focused pane, under the
    /// focused group. True when it opened (a tab is focused and the epoch is known).
    pub(crate) fn open_rename(&mut self, pane: bool) -> bool {
        if self.epoch_pending {
            return false;
        }
        let Some(prompt) = self.rename_prompt(pane) else {
            return false;
        };
        let (group, anchor) = self.launcher_anchor(None);
        self.launcher_group = group;
        self.launcher = Some(Launcher::with_prompt(anchor, prompt));
        true
    }

    fn rename_prompt(&self, pane: bool) -> Option<Prompt> {
        let worktree: PathBuf = self.layout.selected.clone()?;
        let tab = self.layout.worktrees.get(&worktree)?.active_tab()?;
        let focused = tab.focused;
        let session = tab.focused_session()?;
        Some(if pane {
            Prompt {
                title: "Rename pane".to_owned(),
                value: tab.pane_label(focused).unwrap_or_default().to_owned(),
                // What the header says without a label.
                placeholder: display_title(
                    None,
                    self.infos.get(&session),
                    self.program_title(session),
                    &self.shell,
                ),
                confirm: Confirm::RenamePane {
                    worktree,
                    pane: focused,
                },
            }
        } else {
            self.tab_rename_prompt(worktree, tab)?
        })
    }

    /// The Rename Tab prompt for `tab` of `worktree` (the palette's, for the focused tab, and
    /// the sidebar row menu's, for any tab).
    pub(crate) fn tab_rename_prompt(&self, worktree: PathBuf, tab: &Tab) -> Option<Prompt> {
        let session = tab.focused_session()?;
        Some(Prompt {
            title: "Rename tab".to_owned(),
            value: tab.label.clone().unwrap_or_default(),
            // What the capsule says without a tab label: its focused pane's title.
            placeholder: self.pane_title(session),
            confirm: Confirm::RenameTab {
                worktree,
                panes: tab.leaves().into_iter().map(|(p, _)| p).collect(),
            },
        })
    }

    /// Enter in a rename prompt: label the tab or pane with `text`, cleaned (`clean_label`;
    /// blank clears it). A tab or pane closed meanwhile is left alone.
    pub(crate) fn rename(&mut self, confirm: Confirm, text: &str) -> Effects {
        let label = clean_label(text);
        let (worktree, panes, pane): (PathBuf, Vec<PaneId>, Option<PaneId>) = match confirm {
            Confirm::RenameTab { worktree, panes } => (worktree, panes, None),
            Confirm::RenamePane { worktree, pane } => (worktree, vec![pane], Some(pane)),
            Confirm::RenameWorktree { worktree } => return self.rename_worktree(&worktree, label),
        };
        let tab = self.layout.worktrees.get_mut(&worktree).and_then(|wt| {
            let (gid, i) = panes.iter().find_map(|p| wt.locate_pane(*p))?;
            wt.group_mut(gid)?.tabs.get_mut(i)
        });
        let Some(tab) = tab else {
            return Effects::default();
        };
        let changed = if let Some(pane) = pane {
            tab.pane_label(pane) != label.as_deref() && tab.set_pane_label(pane, label)
        } else if tab.label != label {
            tab.label = label;
            true
        } else {
            false
        };
        if changed {
            self.mark_changed();
        }
        Effects {
            repaint: true,
            ..Effects::default()
        }
    }
}
