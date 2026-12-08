//! Rex UI G7: a sidebar row dragged to another place in the list
//! ([`SidebarAction::MoveTab`](crate::models::sidebar::SidebarAction::MoveTab)). Within its
//! worktree the tab is reordered (as `drop_tab` reorders a bar); onto another worktree's header
//! or rows it moves to that worktree's list (Rex's "Move to Session"). Either way the moved tab
//! becomes the selected one (as Rex selects a dragged tab) and the layout is saved.
//!
//! **The session keeps its daemon tag.** A session is tagged with the worktree it was spawned
//! in (`SpawnSpec::tag`), and the daemon has no message to change a tag: the move is a layout
//! change only, the shell keeps its cwd (Rex's move is cwd-agnostic too) and the tab survives
//! restarts (`layout::reconcile` keeps a pane wherever the layout puts it; only a session no
//! pane shows is adopted under its tag). What still follows the old tag:
//! - **Deleting the old worktree stops the moved session too** (`dialogs::with_tagged_sessions`
//!   stops every session tagged with it, so no terminal outlives its directory); its delete
//!   band counts it among the worktree's terminals (`terminals_in`).
//! - The old worktree's aggregate status (`status_of`) and notification labels name the old
//!   worktree.
//!
//! Retagging would need a new daemon request (a wire format change); until then this is the
//! documented behaviour.

use std::path::Path;

use twenty2nd_proto::SessionId;

use crate::workspace::core::WorkspaceCore;
use crate::workspace::panes::PaneId;
use crate::workspace::rex_menus::restore_active;

impl WorkspaceCore {
    /// A dragged sidebar row of the tab holding `pane` (in whatever worktree) dropped at row
    /// `at` of worktree `dest`'s list (rows counted before the move, every group in reading
    /// order; past the end appends): reordered within its worktree, else moved across
    /// ([`Self::move_tab_across`]); then it is selected. False, with nothing changed, for an
    /// unknown pane or worktree, a drop on the tab's own place, or while the epoch is unknown.
    pub fn drop_tab_row(&mut self, pane: PaneId, dest: &Path, at: usize) -> bool {
        if self.epoch_pending {
            return false;
        }
        let Some((src, from, index)) = self
            .layout
            .worktrees
            .iter()
            .find_map(|(p, w)| w.locate_pane(pane).map(|(g, i)| (p.clone(), g, i)))
        else {
            return false;
        };
        let moved = if src == dest {
            let wt = self
                .layout
                .worktrees
                .get_mut(dest)
                .expect("the pane was found there");
            let (to, slot) = wt.flat_slot(at);
            let moved = wt.move_tab(from, index, to, slot);
            if moved {
                self.mark_changed();
            }
            moved
        } else {
            self.move_tab_across(pane, dest, Some(at))
        };
        if !moved {
            return false;
        }
        self.focus_tab(dest, pane);
        self.reveal_selected = true;
        true
    }

    /// The one move of a tab to another worktree (the row drag and the menu's "Move to
    /// Worktree ›"): the tab holding `pane` leaves its worktree (which keeps no entry once
    /// empty, as when its last tab closes; its header stays) for row `at` of `dest`'s list,
    /// as its active tab, or (`None`) for the end of it, `dest`'s active tab staying. Its
    /// sessions take its mute and are attached while `dest` is selected
    /// ([`Self::moved_into`]); the selection is the caller's. False when the pane, or
    /// `dest`, is unknown, or `dest` is the tab's own worktree.
    pub(crate) fn move_tab_across(&mut self, pane: PaneId, dest: &Path, at: Option<usize>) -> bool {
        let Some(src) = self
            .layout
            .worktrees
            .iter()
            .find(|(_, w)| w.locate_pane(pane).is_some())
            .map(|(p, _)| p.clone())
        else {
            return false;
        };
        let known = self.snapshot.find(dest).is_some() || self.layout.worktrees.contains_key(dest);
        if src == dest || !known {
            return false;
        }
        let src_wt = self
            .layout
            .worktrees
            .get_mut(&src)
            .expect("the pane was found there");
        let Some(tab) = src_wt.remove_tab(pane) else {
            return false;
        };
        if src_wt.is_empty() {
            self.layout.worktrees.remove(&src);
        }
        let ids: Vec<SessionId> = tab.leaves().into_iter().map(|(_, s)| s).collect();
        let panes: Vec<PaneId> = tab.leaves().into_iter().map(|(p, _)| p).collect();
        self.focus_track.tabs.rehome(&panes, dest);
        let wt = self.layout.worktrees.entry(dest.to_owned()).or_default();
        match at {
            Some(at) => {
                let (to, slot) = wt.flat_slot(at);
                wt.insert_tab(to, slot, tab);
            }
            None => {
                let focused = wt.focused;
                let active = wt
                    .active_tab()
                    .and_then(|t| t.leaves().first().map(|l| l.0));
                wt.push_tab(tab);
                restore_active(wt, focused, active);
            }
        }
        self.moved_into(dest, &ids);
        true
    }
}
