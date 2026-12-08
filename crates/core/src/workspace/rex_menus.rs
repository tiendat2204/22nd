//! The Rex sidebar's menus and row gestures (Rex UI batch 2, Task M: spec §3.2, G6, G8, G5;
//! Codex #1 and #2), gpui only: egui never sends these [`SidebarAction`]s.
//!
//! - **Header click** ([`SidebarAction::SelectWorktree`]): selects the worktree, even one with
//!   no tab, without opening a shell (G18: the empty state shows; the title row's `+` opens a
//!   tab there).
//! - **Header menu**: New Tab in Worktree, Rename Worktree… (a display label in
//!   `LayoutFile::worktree_labels`; the branch is never touched), Collapse / Expand (saved in
//!   `LayoutFile::collapsed_worktrees`), Close All Tabs (`request_close_worktree_tabs`).
//! - **Tab row menu** ([`TabOp`]): Rename Tab…, Mute Tab, Mark as Unread, Move Tab Up / Down,
//!   Move into Current Tab, Move to Worktree ›, Close Tab. Each acts on the row's own tab, so
//!   the selection stays where it was (a moved selected tab takes the selection with it).
//! - **Close** (the menu's and the row's hover ×) goes through the usual flow: it asks while
//!   an agent runs, and each pane parks for ⇧⌘T Undo Close.

use std::path::{Path, PathBuf};

use crate::launcher::{Confirm, Launcher, Prompt};
use crate::models::sidebar::TabOp;
use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::groups::WorktreeTabs;
use crate::workspace::panes::{Dir, Node, PaneId, Tab};
use twenty2nd_proto::SessionId;

impl WorkspaceCore {
    /// A click on worktree `path`'s header: select it, without a new shell when it has no
    /// tab (with `Features::rex_tabs`; otherwise as a worktree row's click).
    pub fn select_worktree(&mut self, path: &Path) {
        self.select_with(path, !self.features.rex_tabs);
    }

    /// "New Tab in Worktree": select `path` and open a tab there (its cwd as ⌘T's).
    pub fn new_tab_in(&mut self, path: &Path) {
        if self.refuse_while_pending() {
            return;
        }
        self.close_changes();
        self.select_with(path, false);
        self.new_tab();
    }

    /// Collapse worktree `path`'s rows in the sidebar, or expand them (saved).
    pub fn toggle_worktree_collapse(&mut self, path: &Path) {
        let list = &mut self.layout.collapsed_worktrees;
        match list.iter().position(|p| p == path) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(path.to_owned()),
        }
        self.mark_changed();
    }

    /// "Rename Worktree…": the prompt, prefilled with the header's text. True when it opened.
    pub(crate) fn open_rename_worktree(&mut self, path: &Path) -> bool {
        if self.epoch_pending {
            return false;
        }
        let prompt = Prompt {
            title: "Rename worktree".to_owned(),
            value: self.section_label(path),
            placeholder: self.default_section_label(path),
            confirm: Confirm::RenameWorktree {
                worktree: path.to_owned(),
            },
        };
        self.open_prompt(prompt);
        true
    }

    /// Enter in the Rename Worktree prompt: `label` (cleaned) becomes the header's text; empty
    /// or the default text clears the user label.
    pub(crate) fn rename_worktree(&mut self, path: &Path, label: Option<String>) -> Effects {
        let label = label.filter(|l| *l != self.default_section_label(path));
        let old = self.layout.worktree_labels.get(path).cloned();
        if old != label {
            match label {
                Some(l) => self.layout.worktree_labels.insert(path.to_owned(), l),
                None => self.layout.worktree_labels.remove(path),
            };
            self.mark_changed();
        }
        Effects {
            repaint: true,
            ..Effects::default()
        }
    }

    /// The launcher as `prompt`, under the focused group (the frontend places a prompt at the
    /// top centre of the panes, as Rex does).
    fn open_prompt(&mut self, prompt: Prompt) {
        let (group, anchor) = self.launcher_anchor(None);
        self.launcher_group = group;
        self.launcher = Some(Launcher::with_prompt(anchor, prompt));
    }

    /// The tab holding `pane` in worktree `wt`.
    pub fn tab_at(&self, wt: &Path, pane: PaneId) -> Option<&Tab> {
        let w = self.layout.worktrees.get(wt)?;
        let (g, i) = w.locate_pane(pane)?;
        w.group(g)?.tabs.get(i)
    }

    /// The selected tab: (its worktree, its first pane).
    fn current_tab(&self) -> Option<(PathBuf, PaneId)> {
        let sel = self.layout.selected.clone()?;
        let pane = self
            .layout
            .worktrees
            .get(&sel)?
            .active_tab()?
            .leaves()
            .first()?
            .0;
        Some((sel, pane))
    }

    /// A tab row's menu entry (or its hover ×): `op` on the tab holding `pane` of `wt`.
    pub fn tab_op(&mut self, wt: &Path, pane: PaneId, op: TabOp) -> Effects {
        let mut fx = Effects::default();
        let Some(tab) = self.tab_at(wt, pane).cloned() else {
            return fx;
        };
        match op {
            TabOp::Rename => {
                if !self.epoch_pending {
                    if let Some(p) = self.tab_rename_prompt(wt.to_owned(), &tab) {
                        self.open_prompt(p);
                        fx.open_launcher = true;
                    }
                }
            }
            TabOp::Mute => self.toggle_mute_of(&tab),
            TabOp::MarkUnread => self.mark_unread_of(&tab),
            TabOp::MoveUp => self.step_tab_at(wt, pane, -1),
            TabOp::MoveDown => self.step_tab_at(wt, pane, 1),
            TabOp::MoveIntoCurrent => self.move_into_current(wt, pane),
            TabOp::MoveTo(dest) => self.move_tab_to(wt, pane, &dest),
            TabOp::Close => self.request_close_tab_at(&tab),
        }
        fx.repaint = true;
        fx
    }

    /// Whether `op` would do anything to the tab holding `pane` of `wt` (the menu greys the
    /// entries that would not: Move Up on the first tab, Move into Current Tab on the
    /// current tab, Move to Worktree to its own).
    pub fn tab_op_enabled(&self, wt: &Path, pane: PaneId, op: &TabOp) -> bool {
        let Some(w) = self.layout.worktrees.get(wt) else {
            return false;
        };
        let Some((g, i)) = w.locate_pane(pane) else {
            return false;
        };
        let len = w.group(g).map_or(0, |g| g.tabs.len());
        match op {
            TabOp::MoveUp => i > 0,
            TabOp::MoveDown => i + 1 < len,
            TabOp::MoveIntoCurrent => self
                .current_tab()
                .is_some_and(|(cw, cp)| self.tab_at(&cw, cp) != self.tab_at(wt, pane)),
            TabOp::MoveTo(dest) => dest != wt,
            TabOp::Rename | TabOp::Mute | TabOp::MarkUnread | TabOp::Close => true,
        }
    }

    /// Move the tab holding `pane` one place up (`-1`) or down (`1`) in its list; the active
    /// tab stays the active one.
    fn step_tab_at(&mut self, wt: &Path, pane: PaneId, by: isize) {
        let Some(w) = self.layout.worktrees.get_mut(wt) else {
            return;
        };
        let Some((g, i)) = w.locate_pane(pane) else {
            return;
        };
        let active = w.active_tab().and_then(|t| t.leaves().first().map(|l| l.0));
        let focused = w.focused;
        let at = if by < 0 {
            match i.checked_sub(1) {
                Some(at) => at,
                None => return,
            }
        } else {
            i + 2
        };
        if !w.move_tab(g, i, g, at) {
            return;
        }
        restore_active(w, focused, active);
        self.mark_changed();
    }

    /// "Move into Current Tab": the tab's panes join the selected tab, split to the right of
    /// all its panes (the moved tab's focused pane takes the focus).
    fn move_into_current(&mut self, wt: &Path, pane: PaneId) {
        let Some((cur_wt, cur_pane)) = self.current_tab() else {
            return;
        };
        if !self.tab_op_enabled(wt, pane, &TabOp::MoveIntoCurrent) {
            return;
        }
        let Some(moved) = self
            .layout
            .worktrees
            .get_mut(wt)
            .and_then(|w| w.remove_tab(pane))
        else {
            return;
        };
        let ids: Vec<SessionId> = moved.leaves().into_iter().map(|(_, s)| s).collect();
        let Some(cur) = self.layout.worktrees.get_mut(&cur_wt).and_then(|w| {
            let (g, i) = w.locate_pane(cur_pane)?;
            w.group_mut(g)?.tabs.get_mut(i)
        }) else {
            return;
        };
        let left = std::mem::replace(&mut cur.root, Node::leaf(cur_pane, 0));
        cur.root = Node::Split {
            dir: Dir::Right,
            ratio: 0.5,
            user_sized: false,
            a: Box::new(left),
            b: Box::new(moved.root),
        };
        cur.focused = moved.focused;
        cur.zoomed = None;
        self.moved_into(&cur_wt, &ids);
    }

    /// "Move to Worktree ›": the tab goes to the end of `dest`'s list. The selected tab takes
    /// the selection along; any other tab leaves the selection where it is.
    fn move_tab_to(&mut self, wt: &Path, pane: PaneId, dest: &Path) {
        if wt == dest || self.refuse_while_pending() {
            return;
        }
        let was_current = self
            .current_tab()
            .is_some_and(|(cw, cp)| cw == wt && self.tab_at(&cw, cp) == self.tab_at(wt, pane));
        let Some(tab) = self
            .layout
            .worktrees
            .get_mut(wt)
            .and_then(|w| w.remove_tab(pane))
        else {
            return;
        };
        let ids: Vec<SessionId> = tab.leaves().into_iter().map(|(_, s)| s).collect();
        let target = self.layout.worktrees.entry(dest.to_owned()).or_default();
        let focused = target.focused;
        let active = target
            .active_tab()
            .and_then(|t| t.leaves().first().map(|l| l.0));
        target.push_tab(tab);
        restore_active(target, focused, active);
        self.moved_into(dest, &ids);
        if was_current {
            self.focus_tab(dest, pane);
        }
    }

    /// Sessions `ids` now live in worktree `wt`: they take their tab's mute, and they are
    /// attached exactly while `wt` is the selected worktree.
    fn moved_into(&mut self, wt: &Path, ids: &[SessionId]) {
        self.mute_takes_tab(ids);
        let shown = self.layout.selected.as_deref() == Some(wt);
        for &id in ids {
            if shown {
                self.attach(id);
            } else if self.attached.remove(&id) && !self.epoch_pending {
                self.scoped.detach(id);
            }
        }
        self.sessions_gen += 1;
        self.mark_changed();
    }

    /// Close `tab` (any worktree's, the selection stays): ask first while agents run in it;
    /// each pane parks for ⇧⌘T Undo Close.
    pub fn request_close_tab_at(&mut self, tab: &Tab) {
        if self.refuse_while_pending() {
            return;
        }
        let leaves = tab.leaves();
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

/// After a move: `focused` stays the focused group and the tab holding `active` (if any)
/// its active tab, as before the move.
fn restore_active(
    w: &mut WorktreeTabs,
    focused: crate::workspace::groups::GroupId,
    active: Option<PaneId>,
) {
    if w.group(focused).is_some() {
        w.focused = focused;
    }
    let Some((g, i)) = active.and_then(|p| w.locate_pane(p)) else {
        return;
    };
    if let Some(g) = w.group_mut(g) {
        g.active = i;
    }
}
