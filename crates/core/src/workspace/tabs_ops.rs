//! Tab, group and pane operations on the selected worktree: focus, split, close (asking first
//! when agents run), step, drag-and-drop and divider drags.

use std::collections::BTreeMap;
use std::path::Path;

use twenty2nd_accounts::{AccountId, Selection, Tool};
use twenty2nd_proto::SessionId;

use crate::accounts::session_accounts::Launched;
use crate::commands::Command;
use crate::daemon::wiring::deferred_launch_line;
use crate::geom::Rect;
use crate::models::group_geom::Drop;
use crate::models::tabs::{TabAction, TabDrag};
use crate::workspace::commands::{lock_settings, Effects};
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::frame_cache::{min_extent_ratio, min_group, min_group_w, MIN_PANE};
use crate::workspace::groups::WorktreeTabs;
use crate::workspace::groups::{GroupId, Side};
use crate::workspace::layout::LayoutFile;
use crate::workspace::panes::{Dir, PaneId, Tab, DIVIDER};
use crate::workspace::spawn::is_provisional;

/// The launcher's command for `tool` with account `name` (an `AccountId` or `system`) through
/// the shim at `shim` (both already checked to hold no quote, CR or LF): `env` takes the
/// override as an argument, so csh-family and fish shells work as well as POSIX ones.
pub fn account_command(tool: Tool, name: &str, shim: &str) -> String {
    format!("/usr/bin/env {}='{}' '{}'", tool.override_env(), name, shim)
}

impl WorkspaceCore {
    pub fn selected_tabs_mut(&mut self) -> Option<&mut WorktreeTabs> {
        let sel = self.layout.selected.clone()?;
        self.layout.worktrees.get_mut(&sel)
    }

    /// The focused group's active tab.
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.selected_tabs_mut()?.active_tab_mut()
    }

    /// Group `group`'s active tab.
    pub fn group_tab_mut(&mut self, group: GroupId) -> Option<&mut Tab> {
        let g = self.selected_tabs_mut()?.group_mut(group)?;
        let i = g.active;
        g.tabs.get_mut(i)
    }

    /// Focus group `group` and, in its active tab, `pane`.
    pub fn focus_pane(&mut self, group: GroupId, pane: PaneId) {
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.group(group).is_some() {
                wt.focused = group;
            }
        }
        if let Some(t) = self.group_tab_mut(group) {
            if t.focused != pane {
                t.zoomed = None;
            }
            t.focused = pane;
        }
    }

    /// Bring session `id`'s pane forward (a notification click, Activity, navigation): select
    /// its worktree, then its group, tab and pane; CHANGES closes so the pane shows. False,
    /// with nothing changed, when no pane shows `id`: an unknown id, a placeholder before its
    /// shell exists, a closed or parked pane's session.
    pub fn focus_session(&mut self, id: SessionId) -> bool {
        if is_provisional(id) {
            return false;
        }
        let found = self.layout.worktrees.iter().find_map(|(path, wt)| {
            wt.groups().into_iter().find_map(|g| {
                g.tabs.iter().enumerate().find_map(|(i, t)| {
                    t.leaves()
                        .into_iter()
                        .find(|(_, s)| *s == id)
                        .map(|(pane, _)| (path.clone(), g.id, i, pane))
                })
            })
        });
        let Some((path, group, tab, pane)) = found else {
            return false;
        };
        if self.changes.is_some() {
            self.close_changes();
        }
        self.select(&path);
        if let Some(wt) = self.layout.worktrees.get_mut(&path) {
            wt.focused = group;
            if let Some(g) = wt.group_mut(group) {
                g.active = tab;
            }
        }
        self.focus_pane(group, pane);
        self.mark_changed();
        true
    }

    /// A click on pane `pane` of group `group`: a header button runs `command` on that pane
    /// (focused first), a click elsewhere in an unfocused pane focuses it.
    pub fn pane_clicked(
        &mut self,
        _planned_group: GroupId,
        pane: PaneId,
        command: Option<Command>,
    ) -> Effects {
        // The click was planned against an older layout (a menu stays open across a tick):
        // act on the pane where it is now, and on nothing when it is gone, never on the
        // focused pane of whatever group took the old id's place.
        // Its tab may no longer be the active one there (the groups merged): bring it front.
        let Some(sel) = self.layout.selected.clone() else {
            return Effects::default();
        };
        let Some(wt) = self.layout.worktrees.get_mut(&sel) else {
            return Effects::default();
        };
        let Some((group, tab)) = wt.locate_pane(pane) else {
            return Effects::default();
        };
        if let Some(g) = wt.group_mut(group) {
            g.active = tab;
        }
        self.focus_pane(group, pane);
        self.mark_changed();
        match command {
            Some(c) => self.run(c),
            None => Effects::default(),
        }
    }

    /// A new tab group with a fresh shell on `side` of the focused group (⌘\, ⌘⇧\, the
    /// bar's split plates).
    pub fn split_group(&mut self, side: Side) {
        // Rex tabs in the sidebar layout (G20): one tab list per worktree, so the group
        // splits split the focused pane instead.
        if self.rex_flat() {
            let (dir, _) = side.split();
            return self.split(dir);
        }
        let area = self.cache.groups_area;
        let position = self.prefs.tab_bar_position;
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        // No layout yet (as for ⌘T): start with one empty group, which the split fills and
        // which then collapses into the new one.
        let wt = self.layout.worktrees.entry(sel.clone()).or_default();
        let target = wt.focused;
        let mut trial = wt.clone();
        let probe = Tab::new(PaneId(u64::MAX), 0);
        if trial
            .split_group(target, side, probe, area, min_group(position))
            .is_none()
        {
            self.message = Some("group too small to split".to_owned());
            return;
        }
        let Some(id) = self.spawn_shell(&sel) else {
            return;
        };
        let pane = self.layout.alloc_pane();
        if let Some(wt) = self.layout.worktrees.get_mut(&sel) {
            wt.split_group(target, side, Tab::new(pane, id), area, min_group(position));
            wt.collapse_empty();
        }
        self.mark_changed();
    }

    /// Close group `group`: its tabs join the group beside it; no session stops.
    pub fn close_group(&mut self, group: GroupId) {
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.close_group(group) {
                self.mark_changed();
            }
        }
    }

    pub fn step_group(&mut self, by: isize) {
        if let Some(wt) = self.selected_tabs_mut() {
            wt.focus_step(by);
            self.mark_changed();
        }
    }

    /// Autobalance Splits (G8) acts: its feature (gpui) and its setting are both on.
    pub(crate) fn autobalance_on(&self) -> bool {
        self.features.autobalance_splits && lock_settings(&self.settings).autobalance_splits
    }

    /// The body a tab of `group` in `worktree` is laid out in: that group's pane area from
    /// the last frame when `worktree` is the selected one, else the whole pane area (the
    /// window has the same size whichever worktree shows).
    pub(crate) fn tab_area(&self, worktree: &Path, group: GroupId) -> Rect {
        let selected = self.layout.selected.as_deref() == Some(worktree);
        self.cache
            .pane_areas
            .iter()
            .find(|(g, _)| selected && *g == group)
            .map_or(self.cache.panes_area, |(_, r)| *r)
    }

    /// Autobalance Splits (G8) for every tab with fewer panes than it had in `before` (a pane
    /// left it: a close, or a session gone from the sessions poll), dragged dividers kept where
    /// they were in `before`. Tabs are matched by a pane id they still hold. Nothing when
    /// Autobalance Splits is off.
    pub(crate) fn autobalance_shrunk(&mut self, before: &LayoutFile) {
        if !self.autobalance_on() {
            return;
        }
        let mut had: BTreeMap<PaneId, &Tab> = BTreeMap::new();
        for tab in before.worktrees.values().flat_map(|w| w.tabs()) {
            had.extend(tab.leaves().into_iter().map(|(p, _)| (p, tab)));
        }
        let mut shrunk = Vec::new();
        for (path, wt) in &self.layout.worktrees {
            for g in wt.groups() {
                for (i, tab) in g.tabs.iter().enumerate() {
                    let leaves = tab.leaves();
                    let old = leaves.first().and_then(|(p, _)| had.get(p));
                    if let Some(old) = old.filter(|t| t.leaves().len() > leaves.len()) {
                        shrunk.push((path.clone(), g.id, i, *old));
                    }
                }
            }
        }
        for (path, group, i, old) in shrunk {
            let area = self.tab_area(&path, group);
            let tab = self
                .layout
                .worktrees
                .get_mut(&path)
                .and_then(|w| w.group_mut(group))
                .and_then(|g| g.tabs.get_mut(i));
            if let Some(tab) = tab {
                tab.autobalance_from(old, area);
            }
        }
    }

    pub fn split(&mut self, dir: Dir) {
        let area = self.focused_body();
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        // A split while zoomed is a split of the restored layout, refused or not.
        tab.zoomed = None;
        let mut trial = tab.clone();
        if !trial.split(dir, PaneId(u64::MAX), 0, area, MIN_PANE) {
            self.message = Some("pane too small to split".to_owned());
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(id) = self.spawn_shell(&sel) else {
            return;
        };
        let pane = self.layout.alloc_pane();
        let auto = self.autobalance_on();
        if let Some(tab) = self.active_tab_mut() {
            if tab.split(dir, pane, id, area, MIN_PANE) && auto {
                tab.autobalance(area);
            }
        }
        self.mark_changed();
    }

    /// Close the focused pane, asking first when an agent runs in it.
    pub fn request_close_pane(&mut self) {
        let Some(tab) = self.active_tab_mut().map(|t| t.clone()) else {
            return;
        };
        let agents = self.agents_in(tab.focused_session().into_iter());
        if agents > 0 {
            self.dialog = Some(Dialog::Close {
                panes: vec![tab.focused],
                tab: false,
                epoch: self.epoch,
                agents,
                undo_secs: self.undo_window_secs(),
            });
        } else {
            self.close_pane();
        }
    }

    /// Close tab `index` (default: active), asking first when agents run in it.
    pub fn request_close_tab(&mut self, index: Option<usize>) {
        let Some(wt) = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
        else {
            return;
        };
        let g = wt.focused_group();
        let i = index.unwrap_or(g.active);
        let Some(tab) = g.tabs.get(i) else {
            return;
        };
        let agents = self.agents_in(tab.leaves().into_iter().map(|(_, s)| s));
        if agents > 0 {
            self.dialog = Some(Dialog::Close {
                panes: tab.leaves().into_iter().map(|(p, _)| p).collect(),
                tab: true,
                epoch: self.epoch,
                agents,
                undo_secs: self.undo_window_secs(),
            });
        } else {
            self.close_tab(Some(i));
        }
    }

    /// The sessions the panes `panes` show now (a starting pane's placeholder may have become
    /// a real session), in any worktree and group; panes that are gone give nothing.
    pub fn sessions_of_panes(&self, panes: &[PaneId]) -> Vec<SessionId> {
        self.layout
            .worktrees
            .values()
            .flat_map(|w| w.tabs())
            .flat_map(|t| t.leaves())
            .filter(|(p, _)| panes.contains(p))
            .map(|(_, s)| s)
            .collect()
    }

    /// Enter on the Close band: stop the sessions it was opened for, those still in the
    /// layout, under the same epoch. A target that is gone (or an unknown or new epoch) does
    /// nothing; more agents than were confirmed asks again.
    pub fn close_confirmed(
        &mut self,
        panes: Vec<PaneId>,
        tab: bool,
        epoch: Option<u64>,
        agents: usize,
    ) {
        if self.refuse_while_pending() {
            return;
        }
        if self.epoch != epoch {
            self.message = Some("the daemon restarted: nothing was closed".to_owned());
            return;
        }
        let live = self.sessions_of_panes(&panes);
        if live.is_empty() {
            return;
        }
        let now = self.agents_in(live.iter().copied());
        if now > agents {
            self.dialog = Some(Dialog::Close {
                panes,
                tab,
                epoch,
                agents: now,
                undo_secs: self.undo_window_secs(),
            });
            return;
        }
        for id in live {
            self.kill(id);
        }
    }

    /// Closing needs a known epoch; otherwise the pane would be forgotten while its session
    /// lives on (and is adopted again by the next poll).
    pub fn refuse_while_pending(&mut self) -> bool {
        if self.epoch_pending {
            self.message = Some("waiting for the daemon".to_owned());
        }
        self.epoch_pending
    }

    pub fn close_pane(&mut self) {
        if self.refuse_while_pending() {
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(wt) = self.layout.worktrees.get_mut(&sel) else {
            return;
        };
        let Some(tab) = wt.active_tab() else {
            return;
        };
        let Some(session) = tab.focused_session() else {
            return;
        };
        self.kill(session);
    }

    pub fn close_tab(&mut self, index: Option<usize>) {
        if self.refuse_while_pending() {
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(wt) = self.layout.worktrees.get_mut(&sel) else {
            return;
        };
        let g = wt.focused_group();
        let i = index.unwrap_or(g.active);
        let Some(tab) = g.tabs.get(i) else {
            return;
        };
        // Each pane goes once its session is stopped; the tab goes with its last pane.
        for (_, id) in tab.leaves() {
            self.kill(id);
        }
    }

    pub fn step_tab(&mut self, by: isize) {
        if let Some(wt) = self.selected_tabs_mut() {
            let g = wt.focused_group_mut();
            let n = g.tabs.len() as isize;
            if n > 0 {
                g.active = (g.active as isize + by).rem_euclid(n) as usize;
                self.mark_changed();
            }
        }
    }

    pub fn step_worktree(&mut self, by: isize) {
        let order = self.worktree_order();
        if order.is_empty() {
            return;
        }
        let i = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| order.iter().position(|p| p == s))
            .map_or(0, |i| {
                (i as isize + by).rem_euclid(order.len() as isize) as usize
            });
        let path = order[i].clone();
        self.select(&path);
        self.reveal_selected = true;
    }

    /// Switch to worktree `worktree` and focus the tab holding `pane`, in whatever group.
    pub fn focus_tab(&mut self, worktree: &Path, pane: PaneId) {
        self.select(worktree);
        let Some(wt) = self.layout.worktrees.get_mut(worktree) else {
            return;
        };
        let Some((group, index)) = wt.locate_pane(pane) else {
            return;
        };
        wt.focused = group;
        if let Some(g) = wt.group_mut(group) {
            g.active = index;
        }
        self.mark_changed();
    }

    /// A new tab in the focused group of the selected worktree that runs `tool`: with
    /// `account` when given (the one-shot override the shim reads), else with whatever the
    /// sidebar has selected. Either way the launch is recorded, so the status line shows the
    /// account this agent started with.
    pub fn launch_agent(&mut self, tool: Tool, account: Option<Selection>) {
        self.close_changes();
        let installed = self
            .accounts
            .states()
            .iter()
            .any(|s| s.tool == tool && s.installed);
        if !installed {
            self.message = Some(format!("{} is not installed", tool.name()));
            return;
        }
        // No accounts on this platform yet (Windows before W3): the bare command, which runs
        // with the system login.
        if self.accounts.deferred() {
            let line = deferred_launch_line(tool, self.accounts.tool_exe(tool));
            self.open_shell_tab(Some((line.into_bytes(), tool, Selection::System.into())));
            return;
        }
        // One Selection decides both what is typed and what is recorded: the picker may move
        // before the shim runs, so the line always names the account explicitly.
        let chosen = account.or_else(|| self.accounts.selection_of(tool));
        let Some((command, launched)) = self.agent_command(tool, chosen) else {
            return;
        };
        let line = format!("{command}\r");
        self.open_shell_tab(Some((line.into_bytes(), tool, launched)));
    }

    /// The command (no `\r`) that starts `tool` with `chosen` in a shell, and the account it
    /// is recorded as: the shim by its absolute path with the account override, or the bare
    /// name while accounts are not loaded (`None`). `None` (and a status message) when it
    /// cannot be typed safely: an invalid account id, no shim, or a shim path with a quote.
    /// Shared by the launcher and program resume (F1).
    pub(crate) fn agent_command(
        &mut self,
        tool: Tool,
        chosen: Option<Selection>,
    ) -> Option<(String, Launched)> {
        // The id reaches a shell line: only a valid one (lowercase letters, digits, `-`), and
        // quoted anyway.
        if let Some(Selection::Account(id)) = &chosen {
            if AccountId::parse(id.as_str()).is_err() {
                self.message = Some("invalid account id".to_owned());
                return None;
            }
        }
        Some(match &chosen {
            Some(sel) => {
                let name = match sel {
                    Selection::Account(id) => id.as_str(),
                    Selection::System => "system",
                };
                // The shim, by its absolute path: whatever PATH a shell's rc files leave, the
                // account override reaches the shim and not a stray `claude`. `env` takes the
                // assignment as an argument, so csh-family and fish shells work as well as
                // POSIX ones. A missing shim cancels the launch: nothing is typed or recorded.
                let shim = match self.accounts.source().installed_home() {
                    Some(home) => home.layout().shim(tool),
                    None => {
                        self.message = Some("accounts are not ready: nothing was launched".into());
                        return None;
                    }
                };
                let shown = shim.to_string_lossy().into_owned();
                if !shim.is_file() {
                    self.message = Some(format!(
                        "the {} shim is missing ({shown}): nothing was launched",
                        tool.name()
                    ));
                    return None;
                }
                if shown.contains(['\'', '\n', '\r']) {
                    self.message = Some("the shim path cannot be typed safely".into());
                    return None;
                }
                (account_command(tool, name, &shown), sel.clone().into())
            }
            // Accounts not loaded yet: the shim reads the selection; the account is unknown.
            None => (tool.name().to_owned(), Launched::Unknown),
        })
    }

    /// How many tabs group `group` of the selected worktree holds.
    pub fn group_tab_count(&self, group: GroupId) -> usize {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.group(group))
            .map_or(0, |g| g.tabs.len())
    }

    /// A click on group `group`'s bar: it takes the focus, then the action runs there.
    pub fn group_action(&mut self, group: GroupId, action: TabAction) -> Effects {
        if self.epoch_pending {
            return Effects::default();
        }
        // The eye and ⌘ are window-wide: the keyboard stays with the group that had it.
        match action {
            TabAction::Changes => return self.run(Command::ToggleChanges),
            TabAction::Launcher => {
                if self.launcher.is_none() {
                    return self.run(Command::OpenLauncher);
                }
                return Effects::default();
            }
            _ => {}
        }
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.group(group).is_some() && wt.focused != group {
                wt.focused = group;
                self.mark_changed();
            }
        }
        let mut fx = Effects::default();
        match action {
            TabAction::Select(i) => fx = self.run(Command::SelectTab(i)),
            TabAction::Close(i) => self.request_close_tab(Some(i)),
            TabAction::New => {
                // The `+` toggles the launcher under its own group; from another group's `+`
                // it moves there.
                let same = self.launcher.is_some() && self.launcher_group == Some(group);
                self.launcher = None;
                if !same {
                    self.open_launcher(Some(group));
                    fx.open_launcher = self.launcher.is_some();
                }
            }
            TabAction::CloseGroup => self.close_group(group),
            // Window-wide; run above without moving the focus.
            TabAction::Changes | TabAction::Launcher => {}
        }
        fx
    }

    /// A drag of the divider between groups at `path` (a `dir` split of `area`) asks for
    /// `ratio`: a group never shrinks below a usable size (its bar keeps `…` and a tab).
    pub fn drag_group_divider(&mut self, path: &[bool], dir: Dir, area: Option<Rect>, ratio: f32) {
        let position = self.prefs.tab_bar_position;
        let ratio = match (dir, area) {
            // The ratio shares out the extent less the gap.
            (Dir::Right, Some(a)) => {
                min_extent_ratio(ratio, a.width() - DIVIDER, min_group_w(position))
            }
            (Dir::Down, Some(a)) => {
                min_extent_ratio(ratio, a.height() - DIVIDER, min_group(position).y)
            }
            _ => ratio,
        };
        if let Some(w) = self.selected_tabs_mut() {
            w.set_ratio(path, ratio);
        }
        self.mark_changed();
    }

    /// A drag of the divider at `path` in group `group`'s active tab asks for `ratio`. With
    /// `Features::autobalance_splits` (gpui) the split is marked as dragged, whether the
    /// setting is on or not, so Autobalance Splits keeps it once turned on.
    pub fn drag_pane_divider(&mut self, group: GroupId, path: &[bool], ratio: f32) {
        let mark = self.features.autobalance_splits;
        if let Some(t) = self.group_tab_mut(group) {
            if mark {
                t.drag_ratio(path, ratio);
            } else {
                t.set_ratio(path, ratio);
            }
        }
        self.mark_changed();
    }

    /// Move the dragged tab to `target`. The tab is found by its key (a pane id), since
    /// indexes may have shifted while it was dragged.
    pub fn drop_tab(&mut self, drag: &TabDrag, target: Drop) {
        let area = self.cache.groups_area;
        let position = self.prefs.tab_bar_position;
        // Rex tabs in the sidebar layout (G20): a drop never makes a group.
        let flat = self.rex_flat();
        let Some(wt) = self.selected_tabs_mut() else {
            return;
        };
        let Some((from, index)) = wt.locate_pane(PaneId(drag.key)) else {
            return;
        };
        let moved = match target {
            Drop::Insert { group, slot } => wt.move_tab(from, index, group, slot),
            Drop::Join { group } if group == from => false,
            Drop::Join { group } => wt.move_tab(from, index, group, usize::MAX),
            Drop::Split { .. } if flat => false,
            Drop::Split { group, side } => wt
                .move_tab_to_new_group(from, index, group, side, area, min_group(position))
                .is_some(),
        };
        if moved {
            self.mark_changed();
        }
    }

    /// The group the dragged tab comes from, in the selected worktree.
    pub fn drag_source_group(&self, drag: &TabDrag) -> Option<GroupId> {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.locate_pane(PaneId(drag.key)))
            .map(|(g, _)| g)
    }
}
