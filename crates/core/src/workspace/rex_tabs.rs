//! Rex tabs (Rex UI batch 2: §4 close, G18, G20, §11.3), all of it behind
//! `Features::rex_tabs` (gpui only; the egui app never turns it on).
//!
//! - **One tab list in the sidebar layout.** With the tabs Left or Right a worktree has one
//!   group, as a Rex session has one tab list: [`WorkspaceCore::tick`] flattens saved
//!   multi-group layouts (`WorktreeTabs::flatten`: reading order, the active tab and every
//!   tab's pane splits kept; idempotent; saved like any layout change), the split-group
//!   commands split the pane instead (`split_group`), and a tab dropped on a group's edge
//!   makes no group (`drop_tab`). Above and Below keep their groups: their bars show them.
//! - **The last tab.** ⌘W closes the focused pane, a tab goes with its last pane (as before).
//!   When the selected worktree's last tab goes, the selection jumps back to the tab viewed
//!   before it, as Rex jumps to the previously viewed session: the most recently used open
//!   tab (`TabMru` in the R7 focus history, which counts Navigate Back / Forward as visits
//!   and follows a tab while any of its panes is left), on its focused pane. The worktree
//!   stays (it is a git checkout): its sidebar header keeps zero rows. ⇧⌘T (Undo Close)
//!   brings the tab back and selects it again (`finish_unpark` → `focus_tab`).
//! - **Close a worktree's tabs** (Rex's "Close" on a session header):
//!   [`WorkspaceCore::request_close_worktree_tabs`] closes them all (asking first when agents
//!   run, each tab parked for ⇧⌘T), and never deletes the worktree.
//! - **Selection fallback.** Whenever the selected tab disappears (a close, its worktree
//!   deleted, a rebuild after a daemon restart that drops it), the selection goes to the tab
//!   viewed before: in the same worktree while it still has tabs, else anywhere; without
//!   any such history, the nearest worktree above (else below) in sidebar order that has
//!   tabs. The sweep runs in `tick` before the focus history records the new spot.

use std::path::{Path, PathBuf};

use crate::prefs::settings::TabBarPosition;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::focus_history::FocusSpot;
use crate::workspace::layout::LayoutFile;
use crate::workspace::panes::PaneId;

/// The selected tab as the last `tick` saw it: its worktree and its panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub worktree: PathBuf,
    pub panes: Vec<PaneId>,
}

/// Flatten every worktree's groups into one (G20); true when any had more than one.
pub fn flatten_layout(layout: &mut LayoutFile) -> bool {
    let mut changed = false;
    for wt in layout.worktrees.values_mut() {
        changed |= wt.flatten();
    }
    changed
}

/// Whether the tab bar position is the sidebar layout (Rex's Left: the tabs are sidebar rows).
pub fn sidebar_position(position: TabBarPosition) -> bool {
    matches!(position, TabBarPosition::Left | TabBarPosition::Right)
}

impl WorkspaceCore {
    /// One tab list per worktree: Rex tabs on and the tabs in the sidebar (Left / Right).
    pub fn rex_flat(&self) -> bool {
        self.features.rex_tabs && sidebar_position(self.prefs.tab_bar_position)
    }

    /// The `tick` step: flatten in the sidebar layout, follow a selected tab that went, and
    /// note the selected tab for the next tick. Nothing while the epoch is pending.
    pub(crate) fn tick_rex_tabs(&mut self) {
        if !self.features.rex_tabs {
            return;
        }
        if self.rex_flat() && flatten_layout(&mut self.layout) {
            self.mark_changed();
        }
        if self.epoch_pending {
            return;
        }
        self.follow_lost_tab();
        self.rex_watch = self.watched_now();
    }

    /// The selection changed (`select_with`): watch its tab from now on, not the last tick's.
    /// A tab selected and closed before the next tick (one pump turn) still falls back.
    pub(crate) fn rex_watch_selection(&mut self) {
        if self.features.rex_tabs && !self.epoch_pending {
            self.rex_watch = self.watched_now();
        }
    }

    fn watched_now(&self) -> Option<Watched> {
        let sel = self.layout.selected.as_ref()?;
        let tab = self.layout.worktrees.get(sel)?.active_tab()?;
        Some(Watched {
            worktree: sel.clone(),
            panes: tab.leaves().into_iter().map(|(p, _)| p).collect(),
        })
    }

    fn pane_in_layout(&self, pane: PaneId) -> bool {
        self.layout
            .worktrees
            .values()
            .any(|w| w.locate_pane(pane).is_some())
    }

    /// The tab selected at the last tick is gone (none of its panes is anywhere): fall back.
    fn follow_lost_tab(&mut self) {
        let Some(w) = self.rex_watch.take() else {
            return;
        };
        if w.panes.iter().any(|p| self.pane_in_layout(*p)) {
            return;
        }
        self.fall_back(Some(&w.worktree));
    }

    fn has_tabs(&self, wt: &Path) -> bool {
        self.layout.worktrees.get(wt).is_some_and(|w| !w.is_empty())
    }

    /// The selected tab of `lost` (a worktree; `None`: unknown) went: select the one viewed
    /// before. True when a selection was made.
    pub(crate) fn fall_back(&mut self, lost: Option<&Path>) -> bool {
        let sel = self.layout.selected.clone();
        if let Some(sel) = sel.filter(|s| self.has_tabs(s)) {
            // Its worktree still has tabs (or the selection moved on meanwhile): stay there,
            // on the tab viewed before in it, else on the neighbour the close left active.
            return lost == Some(sel.as_path()) && self.jump_back(|w| w == sel);
        }
        if self.jump_back(|_| true) {
            return true;
        }
        let order = self.worktree_order();
        let at = lost.and_then(|l| order.iter().position(|p| p == l));
        let pick = match at {
            Some(i) => order[..i]
                .iter()
                .rev()
                .chain(&order[i + 1..])
                .find(|p| self.has_tabs(p)),
            None => order.iter().find(|p| self.has_tabs(p)),
        }
        .cloned();
        match pick {
            Some(path) => {
                self.select(&path);
                self.reveal_selected = true;
                self.mark_changed();
                true
            }
            None => false,
        }
    }

    /// Land on the most recently used tab (the focus history's MRU list, not its back /
    /// forward cursor) whose worktree `want` accepts and that is still open, on its focused
    /// pane. The lost tab is closed, so it never matches. False (nothing moved) when none.
    fn jump_back(&mut self, want: impl Fn(&Path) -> bool) -> bool {
        let target = self.focus_track.tabs.iter().find_map(|v| {
            if !want(&v.worktree) {
                return None;
            }
            let wt = self.layout.worktrees.get(&v.worktree)?;
            let (group, i) = v.panes.iter().find_map(|p| wt.locate_pane(*p))?;
            let pane = wt.group(group)?.tabs.get(i)?.focused;
            Some(FocusSpot {
                worktree: v.worktree.clone(),
                pane,
            })
        });
        match target {
            Some(spot) => {
                // A spot already in the history: move the cursor there first, so landing is a
                // repeat (no new branch) and the live forward entries stay reachable.
                self.focus_track.history.seek(&spot);
                self.land_on(&spot);
                self.reveal_selected = true;
                true
            }
            None => false,
        }
    }

    /// Rex's "Close" on a session header, as "Close All Tabs" on a worktree's: every tab of
    /// `wt` closes (asking first when agents run in them; with Undo Close each tab parks for
    /// ⇧⌘T). The worktree itself stays, with no tabs. Rex tabs only.
    pub fn request_close_worktree_tabs(&mut self, wt: &Path) {
        if !self.features.rex_tabs || self.refuse_while_pending() {
            return;
        }
        let leaves: Vec<_> = self
            .layout
            .worktrees
            .get(wt)
            .map(|w| w.tabs().flat_map(|t| t.leaves()).collect())
            .unwrap_or_default();
        if leaves.is_empty() {
            return;
        }
        let agents = self.agents_in(leaves.iter().map(|(_, s)| *s));
        if agents > 0 {
            self.dialog = Some(Dialog::Close {
                panes: leaves.into_iter().map(|(p, _)| p).collect(),
                tab: true,
                epoch: self.epoch,
                agents,
                undo_secs: self.undo_window_secs(),
            });
            return;
        }
        for (_, id) in leaves {
            self.kill(id);
        }
    }
}
