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

use crate::workspace::core::WorkspaceCore;
use crate::workspace::panes::PaneId;

impl WorkspaceCore {
    /// Move the tab holding `pane` (in whatever worktree) to row `at` of worktree `dest`'s
    /// list (rows counted before the move, every group in reading order; past the end
    /// appends), then select it. False, with nothing changed, for an unknown pane or
    /// worktree, a drop on the tab's own place, or while the epoch is unknown.
    pub fn move_tab_to(&mut self, pane: PaneId, dest: &Path, at: usize) -> bool {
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
            wt.move_tab(from, index, to, slot)
        } else {
            let known =
                self.snapshot.find(dest).is_some() || self.layout.worktrees.contains_key(dest);
            if !known {
                return false;
            }
            let src_wt = self
                .layout
                .worktrees
                .get_mut(&src)
                .expect("the pane was found there");
            let Some(tab) = src_wt.remove_tab(from, index) else {
                return false;
            };
            // As when its last tab closes: an emptied worktree keeps no entry (its header
            // stays, with no rows).
            if src_wt.is_empty() {
                self.layout.worktrees.remove(&src);
            }
            let wt = self.layout.worktrees.entry(dest.to_owned()).or_default();
            let (to, slot) = wt.flat_slot(at);
            wt.insert_tab(to, slot, tab)
        };
        if !moved {
            return false;
        }
        self.mark_changed();
        self.focus_tab(dest, pane);
        // Selecting attaches the worktree's sessions; when `dest` was already selected the
        // moved one is attached here (attach is idempotent).
        for id in self.sessions_of(dest) {
            self.attach(id);
        }
        self.reveal_selected = true;
        true
    }
}
