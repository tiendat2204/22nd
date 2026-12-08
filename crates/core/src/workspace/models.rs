//! What the frontend draws, built from the workspace: the sidebar and status-line models, a
//! tab's bar cell, the launcher's input, the focused pane's facts, notifications, and the pane
//! header's fit and texts.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::Tool;
use twenty2nd_client::{ConnectionState, RepoKind};
use twenty2nd_design::color::Rgba;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::{AgentState, MarkKind};
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{LAYOUT_PANE_PAD, LAYOUT_PANE_PAD_X};
use twenty2nd_notify::Phase;
use twenty2nd_proto::{AgentKind, ProgramState, SessionId};

use crate::accounts::quota;
use crate::accounts::session_accounts::Launched;
use crate::commands::{hint, Command, Platform};
use crate::jobs::REFRESH_INTERVAL;
use crate::launcher;
use crate::models::sidebar::{
    RepoRow, SideList, SideSection, SideTab, SidebarModel, StatusCounts, TabRow, WorktreeRow,
};
use crate::models::status::{self, Focus, Notice, StatusModel};
use crate::models::tabs::{self, TabInfo};
use crate::notify::{NotifyGlue, PhaseFact, SessionFacts, StatusAction};
use crate::prefs::settings::{PaneStyle, TabBarPosition, Visibility};
use crate::settings_nav::{DaemonRow, DaemonState};
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs;
use crate::workspace::frame_cache::PANE_HEAD_H;
use crate::workspace::pane_status::{self, PaneStatus};
use crate::workspace::panes::Tab;
use crate::workspace::snapshot::{common_parent, tag_of, tilde};
use crate::workspace::spawn::is_provisional;

/// The info column's diff stat is re-read after this long.
pub const DIFF_MAX_AGE: Duration = REFRESH_INTERVAL;

/// A path's last component (the whole path when it has none).
pub fn dir_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The agent badge for a pane or worktree, from its [`PaneStatus`] (ruling R7, the same
/// vocabulary as the sidebar marks): needs you → WAIT, running → RUN, finished unwatched →
/// DONE, quiet → IDLE, a reported error → ERR (gpui only), no agent → no badge.
pub fn agent_badge(status: PaneStatus) -> Option<AgentState> {
    match status {
        PaneStatus::None => None,
        PaneStatus::Running => Some(AgentState::Run),
        PaneStatus::Waiting => Some(AgentState::Wait),
        PaneStatus::Done => Some(AgentState::Done),
        PaneStatus::Idle => Some(AgentState::Idle),
        PaneStatus::Error => Some(AgentState::Error),
    }
}

impl WorkspaceCore {
    /// `(repo name, branch, dirty)` for a worktree's pane headers.
    pub fn header_parts(&self, wt: &Path) -> (String, Option<String>, bool) {
        match self.snapshot.find(wt) {
            Some((r, w)) => (
                r.repo.name.clone(),
                w.worktree.branch.clone(),
                w.status.as_ref().is_some_and(|s| s.dirty_files > 0),
            ),
            None => (dir_name(wt), None, false),
        }
    }

    /// The worktree's mark: the most urgent of its sessions'.
    pub fn mark_of(&self, wt: &Path) -> Option<MarkKind> {
        self.status_of(wt).into()
    }

    /// The agent badge of session `id`'s pane (pane header, status-line fact, launcher), from
    /// the same tracked status as the sidebar marks; `None` without an agent.
    pub fn pane_badge(&self, id: SessionId) -> Option<AgentState> {
        self.pane_statuses.get(&id).copied().and_then(agent_badge)
    }

    pub fn status_counts(&self) -> StatusCounts {
        let mut c = StatusCounts::default();
        for s in self.pane_statuses.values() {
            match s {
                PaneStatus::Running => c.running += 1,
                PaneStatus::Waiting => c.waiting += 1,
                PaneStatus::Done => c.done += 1,
                // Error is counted by `phase_counts` (S8).
                PaneStatus::Error | PaneStatus::Idle | PaneStatus::None => {}
            }
        }
        c
    }

    pub fn sidebar_model(&self) -> SidebarModel {
        let selected = self.layout.selected.as_deref();
        let row = |path: &Path, label: String, dirty: Option<u32>, deletable: bool| WorktreeRow {
            path: path.to_owned(),
            label,
            dirty,
            mark: self.mark_of(path),
            selected: selected == Some(path),
            unread: self.notify.has_unread(&tag_of(path)),
            deletable,
        };
        let repos = self
            .snapshot
            .repos
            .iter()
            .map(|r| RepoRow {
                name: r.repo.name.clone(),
                root: r.repo.root.clone(),
                collapsed: self.layout.collapsed.contains(&r.repo.root),
                can_branch: r.repo.kind == RepoKind::Git,
                error: r.error.clone(),
                lang: r.lang,
                worktrees: r
                    .worktrees
                    .iter()
                    .map(|w| {
                        let label = w
                            .worktree
                            .branch
                            .clone()
                            .unwrap_or_else(|| dir_name(&w.worktree.path));
                        row(
                            &w.worktree.path,
                            label,
                            w.status.as_ref().map(|s| s.dirty_files),
                            r.repo.kind == RepoKind::Git && !w.worktree.is_main,
                        )
                    })
                    .collect(),
            })
            .collect();
        let other = self
            .other_keys()
            .iter()
            .map(|p| row(p, tilde(p, self.home.as_deref()), None, false))
            .collect();
        let quota = self.accounts.active_usage();
        let root_label = common_parent(self.snapshot.repos.iter().map(|r| r.repo.root.as_path()))
            .map(|p| tilde(&p, self.home.as_deref()));
        SidebarModel {
            repos,
            other,
            root_label,
            reveal_selected: self.reveal_selected,
            counts: self.status_counts(),
            footer_accounts: self.accounts.footer_accounts(),
            gear_badge: quota::needs_attention(&quota, self.prefs.quota_warning_level)
                || self.accounts.needs_attention()
                || self.updates.update_available(),
            quota,
            tabs: self.sidebar_tabs(),
        }
    }

    /// The selected worktree's tabs as sidebar rows (F2), group by group: each with the
    /// capsule's title and status mark; the focused group's active tab is the selected one.
    /// Empty unless `Features::sidebar_tabs` and the `sidebar_tabs` setting are both on.
    pub fn sidebar_tabs(&self) -> Vec<TabRow> {
        if !(self.features.sidebar_tabs && self.prefs.sidebar_tabs) {
            return Vec::new();
        }
        let Some(wt) = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
        else {
            return Vec::new();
        };
        let active = wt
            .active_tab()
            .and_then(|t| t.leaves().first().map(|l| l.0));
        wt.tabs()
            .filter_map(|tab| {
                let pane = tab.leaves().first()?.0;
                let info = self.tab_info(tab);
                Some(TabRow {
                    pane,
                    icon: tabs::tab_icon(&info),
                    mark: tabs::capsule_mark(info.status, self.prefs.status_on_tabs),
                    selected: active == Some(pane),
                    label: info.title,
                })
            })
            .collect()
    }

    /// The Rex-style sidebar's list (gpui, G3–G5): a header per worktree of every repo (in
    /// the snapshot's order), then one per loose folder, each with a row per tab, its tab
    /// groups flattened in reading order. The header is the branch, with the repo's name
    /// only when there are several repos. A read model only: egui never calls it.
    pub fn side_list(&self) -> SideList {
        let selected = self.layout.selected.as_deref();
        let several = self.snapshot.repos.len() > 1;
        let mut sections: Vec<SideSection> = Vec::new();
        for r in &self.snapshot.repos {
            for w in &r.worktrees {
                let path = &w.worktree.path;
                sections.push(SideSection {
                    path: path.clone(),
                    label: self.section_label(path),
                    repo: several.then(|| r.repo.name.clone()),
                    dirty: w.status.as_ref().is_some_and(|s| s.dirty_files > 0),
                    repo_root: Some(r.repo.root.clone()),
                    can_branch: r.repo.kind == RepoKind::Git,
                    deletable: r.repo.kind == RepoKind::Git && !w.worktree.is_main,
                    collapsed: self.layout.collapsed_worktrees.contains(path),
                    rows: self.side_tabs(path, selected == Some(path.as_path())),
                });
            }
        }
        for p in self.other_keys() {
            let rows = self.side_tabs(&p, selected == Some(p.as_path()));
            sections.push(SideSection {
                label: self.section_label(&p),
                collapsed: self.layout.collapsed_worktrees.contains(&p),
                path: p,
                repo: None,
                dirty: false,
                repo_root: None,
                can_branch: false,
                deletable: false,
                rows,
            });
        }
        let git = |s: &&SideSection| s.can_branch;
        let new_worktree = sections
            .iter()
            .filter(|s| Some(s.path.as_path()) == selected)
            .find(git)
            .or_else(|| sections.iter().find(git))
            .and_then(|s| s.repo_root.clone());
        SideList {
            sections,
            reveal_selected: self.reveal_selected,
            new_worktree,
        }
    }

    /// A sidebar header's text: the user's label (Rename Worktree…), else
    /// [`default_section_label`](Self::default_section_label).
    pub fn section_label(&self, path: &Path) -> String {
        match self.layout.worktree_labels.get(path) {
            Some(l) => l.clone(),
            None => self.default_section_label(path),
        }
    }

    /// A sidebar header's text without a user label: the branch (the directory name when
    /// detached or not git) for a worktree, `~/path` for a loose folder.
    pub fn default_section_label(&self, path: &Path) -> String {
        self.snapshot
            .repos
            .iter()
            .flat_map(|r| &r.worktrees)
            .find(|w| w.worktree.path == path)
            .map_or_else(
                || tilde(path, self.home.as_deref()),
                |w| w.worktree.branch.clone().unwrap_or_else(|| dir_name(path)),
            )
    }

    /// Worktree `wt`'s tabs as sidebar rows; with `selected` (the shown worktree) its focused
    /// group's active tab is the selected row.
    fn side_tabs(&self, wt: &Path, selected: bool) -> Vec<SideTab> {
        let Some(w) = self.layout.worktrees.get(wt) else {
            return Vec::new();
        };
        let active = w
            .active_tab()
            .filter(|_| selected)
            .and_then(|t| t.leaves().first().map(|l| l.0));
        w.tabs()
            .filter_map(|tab| {
                let leaves = tab.leaves();
                let pane = leaves.first()?.0;
                let info = self.tab_info(tab);
                let focused = tab.focused_session();
                let agent = focused
                    .and_then(|s| self.infos.get(&s))
                    .is_some_and(|i| i.status.agent.is_some());
                // A plain program (no label, no program or agent title) reads `program cwd`.
                let plain = self.tab_label(tab).is_none()
                    && !agent
                    && focused.is_some_and(|s| self.pane_title(s) == self.name_of(s));
                let cwd = plain.then(|| {
                    let dir = self.layout.pane_cwd.get(&tab.focused.0);
                    tilde(dir.map_or(wt, |d| d.as_path()), self.home.as_deref())
                });
                Some(SideTab {
                    pane,
                    title: info.title.clone(),
                    cwd,
                    agent,
                    panes: leaves.len(),
                    mark: tabs::capsule_mark(info.status, self.prefs.status_on_tabs),
                    selected: active == Some(pane),
                })
            })
            .collect()
    }

    pub fn name_of(&self, id: SessionId) -> String {
        tabs::session_name(self.infos.get(&id), &self.shell)
    }

    /// The label of `id`'s pane header and of its tab (when focused): [`tabs::display_title`]
    /// with the pane's user label ([`pane_label`](Self::pane_label)) and its program's reported
    /// title ([`program_title`](Self::program_title)), if any.
    pub fn pane_title(&self, id: SessionId) -> String {
        tabs::display_title(
            self.pane_label(id),
            self.infos.get(&id),
            self.program_title(id),
            &self.shell,
        )
    }

    /// The user label (Rename Pane, G6) of the pane showing `id`. `None` unless
    /// `Features::full_palette` (which runs the rename commands): the egui app keeps labels
    /// in `layout.json` but never shows them.
    pub fn pane_label(&self, id: SessionId) -> Option<&str> {
        if !self.features.full_palette {
            return None;
        }
        self.layout
            .worktrees
            .values()
            .flat_map(|w| w.tabs())
            .find_map(|t| t.session_label(id))
    }

    /// Tab `t`'s user label (Rename Tab, G6), cleaned; `None` without
    /// `Features::full_palette`, as [`pane_label`](Self::pane_label).
    pub fn tab_label(&self, t: &Tab) -> Option<String> {
        if !self.features.full_palette {
            return None;
        }
        t.label.as_deref().and_then(tabs::clean_label)
    }

    /// What a tab's bar cell shows; its key is its first pane (pane ids are unique).
    /// Its title and program follow the focused session; its status is the most urgent of its
    /// sessions'.
    pub fn tab_info(&self, t: &Tab) -> TabInfo {
        let focused = t.focused_session();
        let name = focused.map_or_else(String::new, |s| self.name_of(s));
        let focused_info = focused.and_then(|s| self.infos.get(&s));
        // G6: the tab's own label first, then its focused pane's title (the pane's label, the
        // program's title, the OSC title, the name).
        let title = self
            .tab_label(t)
            .unwrap_or_else(|| focused.map_or_else(String::new, |s| self.pane_title(s)));
        let leaves = t.leaves();
        let statuses: Vec<_> = leaves
            .iter()
            .filter_map(|(_, s)| self.infos.get(s))
            .map(|i| i.status)
            .collect();
        TabInfo {
            key: leaves.first().map_or(0, |(p, _)| p.0),
            name,
            title,
            program: tabs::Program::of(focused_info.and_then(|i| i.status.agent)),
            status: pane_status::most_urgent(
                leaves
                    .iter()
                    .filter_map(|(_, s)| self.pane_statuses.get(s).copied()),
            ),
            agent_running: dialogs::close_needs_confirm(&statuses),
        }
    }

    /// Whether the top groups' tab bars are the title row (tab bar Above, shown).
    pub fn bars_in_title_row(&self) -> bool {
        self.prefs.tab_bar_position == TabBarPosition::Above
            && self.prefs.tab_bar_behaviour != Visibility::Hidden
    }

    /// The selected worktree has uncommitted changes (the eye's dot).
    pub fn changes_dot(&self) -> bool {
        self.layout
            .selected
            .as_deref()
            .is_some_and(|wt| self.header_parts(wt).2)
    }

    /// The message of a blocked program in `session` (full palette only), from its
    /// [`Attention`](crate::workspace::program::Attention) while it is `Waiting`. The palette
    /// draws a tab row with this as a second line.
    pub fn blocked_msg(&self, session: SessionId) -> Option<String> {
        if !self.features.full_palette {
            return None;
        }
        self.attention(session)
            .filter(|a| a.status == PaneStatus::Waiting)
            .and_then(|a| a.msg)
            .filter(|m| !m.is_empty())
    }

    /// What the launcher searches: every worktree's tabs, the worktrees, the tools. The
    /// worktree picker (⌘K, G15) keeps the sidebar order; the launcher puts the selected
    /// worktree first.
    pub fn launcher_input(&self) -> launcher::Input {
        let mut order = self.worktree_order();
        let picker = self.launcher.as_ref().is_some_and(|l| l.is_picker());
        // The selected worktree's tabs first, then the rest in sidebar order.
        if let Some(sel) = self.layout.selected.as_ref().filter(|_| !picker) {
            order.retain(|p| p != sel);
            order.insert(0, sel.clone());
        }
        let mut tabs = Vec::new();
        let mut worktrees = Vec::new();
        for path in &order {
            let (repo, branch, _) = self.header_parts(path);
            let place = match &branch {
                Some(b) => format!("{repo}:{b}"),
                None => repo.clone(),
            };
            if let Some(wt) = self.layout.worktrees.get(path) {
                for tab in wt.tabs() {
                    let info = self.tab_info(tab);
                    let Some(&(pane, session)) = tab.leaves().first() else {
                        continue;
                    };
                    let state = self.pane_badge(session);
                    let label = self.tab_label(tab);
                    // The full palette shows what a blocked agent asks, in place of the place.
                    let detail = self.blocked_msg(session).unwrap_or_else(|| place.clone());
                    tabs.push(launcher::Entry {
                        target: launcher::Target::Tab {
                            worktree: path.clone(),
                            pane,
                        },
                        icon: tabs::tab_icon(&info),
                        // A renamed tab shows its label (G6) and is found by its name too.
                        label: label.clone().unwrap_or_else(|| info.name.clone()),
                        detail,
                        hint: String::new(),
                        state,
                        alias: if label.is_some() {
                            info.name
                        } else {
                            String::new()
                        },
                    });
                }
            }
            let state = agent_badge(self.status_of(path));
            worktrees.push(launcher::Entry {
                target: launcher::Target::Worktree(path.clone()),
                icon: Icon::FolderGit2,
                label: branch.unwrap_or_else(|| dir_name(path)),
                detail: repo,
                hint: String::new(),
                state,
                alias: String::new(),
            });
        }
        launcher::Input {
            tabs,
            worktrees,
            tools: self.accounts.states(),
            current: self.layout.selected.clone(),
        }
    }

    /// Read `wt`'s diff stat on the job thread when the cached one is missing or older than
    /// `REFRESH_INTERVAL`, only while the window is focused.
    pub fn want_diff(&mut self, wt: &Path, window_focused: bool) {
        if let Some(h) = &mut self.diff_job {
            if let Some((path, d)) = h.try_take() {
                self.diff = Some((path, Instant::now(), d));
                self.diff_job = None;
            }
        }
        let fresh = self
            .diff
            .as_ref()
            .is_some_and(|(p, at, _)| p == wt && at.elapsed() < DIFF_MAX_AGE);
        if fresh || self.diff_job.is_some() || !window_focused {
            return;
        }
        let ws = Arc::clone(&self.ws);
        let path = wt.to_owned();
        self.diff_job = Some(self.jobs.spawn(move || {
            let d = ws.diffstat(&path).ok();
            (path, d)
        }));
    }

    /// Facts about the focused pane of the selected worktree for the status line.
    pub fn focus_facts(&self, now_unix: u64) -> Focus {
        let mut f = Focus::default();
        let Some(sel) = self.layout.selected.as_deref() else {
            return f;
        };
        let wt = self.snapshot.find(sel).and_then(|(_, w)| w.status.as_ref());
        f.branch = wt.and_then(|w| w.branch.clone());
        f.diff = self
            .diff
            .as_ref()
            .filter(|(p, _, _)| p == sel)
            .and_then(|(_, _, d)| *d)
            .filter(|d| d.files > 0)
            .map(|d| status::diff_text(d.insertions, d.deletions, d.files));
        if f.diff.is_none() {
            // No diffstat yet (or it failed): the dirty-file count stands in.
            f.diff = wt
                .filter(|w| w.dirty_files > 0)
                .map(|w| status::changed_text(w.dirty_files));
        }
        f.sync = wt.filter(|w| w.has_upstream).map(|w| (w.ahead, w.behind));
        // The focused group's active tab's focused pane.
        let Some(id) = self.focused_pane_session() else {
            return f;
        };
        if let Some(info) = self.infos.get(&id) {
            f.state = self.pane_badge(id);
            if let Some(agent) = info.status.agent {
                let (name, tool) = match agent {
                    AgentKind::Claude => ("claude", Tool::Claude),
                    AgentKind::Codex => ("codex", Tool::Codex),
                };
                f.agent = Some(name);
                // The account the agent was launched with, not the picker's current one.
                (f.account, f.account_ref) = self.launched_account(tool, id);
            }
        }
        // pid and uptime belong to the agent (an uptime ticks every second, so a plain shell
        // does not get one: idle stays idle).
        if let (Some(d), Some(_)) = (self.session_detail(id), f.agent) {
            f.pid = Some(d.fg_pid);
            f.uptime = Some(status::uptime(d.fg_started_unix, now_unix));
        }
        f
    }

    /// The status-line account fact and the quota account of the agent running in session
    /// `id`: what it was launched with, or `—` when that cannot be established.
    pub fn launched_account(
        &self,
        tool: Tool,
        id: SessionId,
    ) -> (Option<Option<String>>, Option<twenty2nd_usage::AccountRef>) {
        match self.agent_accounts.get(id) {
            // Not recorded: the accounts are off, or not loaded yet. No badge.
            None => (None, None),
            Some(Launched::Unknown) => (Some(Some("—".to_owned())), None),
            Some(Launched::System) => (Some(None), Some(twenty2nd_usage::AccountRef::System)),
            Some(Launched::Account(a)) => {
                let label = self
                    .accounts
                    .states()
                    .into_iter()
                    .find(|s| s.tool == tool)
                    .and_then(|s| s.accounts.into_iter().find(|x| &x.id == a))
                    .map_or_else(|| a.to_string(), |x| x.label);
                (
                    Some(Some(label)),
                    Some(twenty2nd_usage::AccountRef::Account(a.clone())),
                )
            }
        }
    }

    pub fn status_model(&self, model: &SidebarModel) -> StatusModel {
        let mut m = StatusModel {
            running: model.counts.running,
            waiting: model.counts.waiting,
            done: model.counts.done,
            ptys: self.infos.len(),
            ..StatusModel::default()
        };
        if let Some(sel) = &self.layout.selected {
            let (repo, branch, _) = self.header_parts(sel);
            m.location = Some(match branch {
                Some(b) => format!("{repo}:{b}"),
                None => repo,
            });
            if let Some(wt) = self.layout.worktrees.get(sel) {
                // The focused group's tabs.
                let wt = wt.focused_group();
                m.tabs = wt
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let name = t
                            .focused_session()
                            .map_or_else(String::new, |s| self.name_of(s));
                        tabs::tab_label(i, &name, i == wt.active)
                    })
                    .collect();
            }
        }
        if self.epoch_pending || matches!(self.backend.connection(), ConnectionState::Reconnecting)
        {
            m.notices.push(Notice::Reconnecting);
        }
        if let ConnectionState::Lost(why) = self.backend.connection() {
            m.notices.push(Notice::Lost(why));
        }
        if let Some(text) = &self.message {
            m.notices.push(if self.info_message.as_ref() == Some(text) {
                Notice::Info(text.clone())
            } else {
                Notice::Warning(text.clone())
            });
        }
        for text in [self.banner.as_deref(), self.accounts.banner()]
            .into_iter()
            .flatten()
        {
            m.notices.push(Notice::Warning(text.to_owned()));
        }
        // F4: what was wrong with `keybindings.json` (empty unless the gpui app loaded one).
        if let Some(text) = self.keymap.warning() {
            m.notices.push(Notice::Warning(text));
        }
        m
    }

    /// The whole status line: [`Self::status_model`] plus the notifications chip, the focused
    /// pane's facts (as of `now_unix`), the quota and the clock (`hour`, `minute`).
    pub fn status_line_model(
        &self,
        model: &SidebarModel,
        now_unix: u64,
        (hour, minute): (u32, u32),
    ) -> StatusModel {
        let mut m = self.status_model(model);
        m.notify = Some(self.notify.chip());
        m.focus = self.focus_facts(now_unix);
        m.quota = model.quota.clone();
        m.show_quota = self.prefs.show_quota_in_status_bar;
        m.clock = status::clock_text(hour, minute);
        m
    }

    /// The Settings window's daemon row.
    pub fn daemon_row(&self) -> DaemonRow {
        let state = if self.epoch_pending {
            DaemonState::Reconnecting
        } else if self.in_process {
            DaemonState::InProcess
        } else {
            DaemonState::Running
        };
        DaemonRow {
            state,
            terminals: self.terminal_count(),
        }
    }

    /// The status a pane header shows for `session` (none while its shell starts).
    pub fn pane_header_status(&self, session: SessionId) -> PaneStatus {
        if is_provisional(session) {
            PaneStatus::None
        } else {
            self.pane_statuses
                .get(&session)
                .copied()
                .unwrap_or(PaneStatus::None)
        }
    }

    /// The TCP ports `session`'s processes listen on, sorted (the header's ports chip). Empty
    /// without `Features::ports_chip`, while the shell starts, or when the backend reports
    /// none (the in-process backend never does).
    pub fn pane_ports(&self, session: SessionId) -> Vec<u16> {
        if !self.features.ports_chip || is_provisional(session) {
            return Vec::new();
        }
        self.scoped.ports(session)
    }

    /// Notifications and keep-awake from now on (inert until set).
    pub fn set_notify(&mut self, glue: NotifyGlue) {
        self.notify = glue;
        // The new glue learns the features (set before or after it is installed).
        self.notify.set_features(&self.features);
    }

    /// Feed `notify` from the sessions, the focused pane and the window focus. Returns when
    /// it must run again (a notification hold expiring).
    pub fn notify_tick(&mut self, now: Instant, window_focused: bool) -> Option<Instant> {
        // Labels depend on the snapshot, so a changed snapshot also rebuilds the facts.
        let key = (self.snapshot.loaded as u64) << 40
            ^ (self.snapshot.repos.len() as u64) << 20
            ^ self
                .snapshot
                .repos
                .iter()
                .map(|r| r.worktrees.len() as u64)
                .sum::<u64>();
        if !self.notify.facts_current(
            key,
            self.infos
                .values()
                .map(|i| (i.id, i.tag.as_str(), &i.status)),
        ) {
            let facts = self
                .infos
                .values()
                .map(|i| SessionFacts {
                    id: i.id,
                    worktree: i.tag.clone(),
                    label: self.worktree_label(&i.tag),
                    status: i.status,
                })
                .collect();
            self.notify.set_facts(key, facts);
        }
        // Muted tabs (E2): their sessions are silenced from this tick on.
        self.sync_muted();
        let focused = self.focused_session_now();
        let selected = self.layout.selected.as_deref().map(tag_of);
        // Program phases are read first: a report that changed drops the phase the debounce
        // held before `tick` polls it out (G10).
        let facts = self.features.program_status.then(|| self.phase_facts());
        if let Some(facts) = &facts {
            self.notify.settle_phases(facts);
        }
        let deadline = self
            .notify
            .tick_cached(now, focused, selected.as_deref(), window_focused);
        let Some(facts) = facts else {
            return deadline;
        };
        // Program phases: notifications by the matrix, and the sound queue.
        let phases = self
            .notify
            .tick_phases(now, &facts, focused, window_focused);
        [deadline, phases].into_iter().flatten().min()
    }

    /// The program phase of every session with a program report (OSC 7501 / 9;4,
    /// `Backend::report`; the daemon broadcasts reports to every subscriber, attached or
    /// not), for the notify glue. Raw reports, not the pane status: a phase change is what
    /// notifies, and the pane's Done latch is not one. Empty without
    /// `Features::program_status`.
    pub fn phase_facts(&self) -> Vec<PhaseFact> {
        if !self.features.program_status {
            return Vec::new();
        }
        self.infos
            .values()
            .filter_map(|info| {
                let view = self.scoped.report(info.id)?.program?;
                let phase = match view.state {
                    ProgramState::Idle => None,
                    ProgramState::Working => Some(Phase::Working),
                    ProgramState::Blocked => Some(Phase::Blocked),
                    ProgramState::Error => Some(Phase::Error),
                    ProgramState::Done => Some(Phase::Done),
                };
                let kind = info.status.agent.or(match view.app.as_deref() {
                    Some(a) if a.eq_ignore_ascii_case("claude") => Some(AgentKind::Claude),
                    Some(a) if a.eq_ignore_ascii_case("codex") => Some(AgentKind::Codex),
                    _ => None,
                });
                Some(PhaseFact {
                    id: info.id,
                    worktree: info.tag.clone(),
                    label: self.worktree_label(&info.tag),
                    kind,
                    phase,
                    msg: view.msg,
                })
            })
            .collect()
    }

    /// The session with keyboard focus in the selected worktree (the one place that knows
    /// how a focused session is found): `None` while CHANGES covers the terminals, else the
    /// focused group's focused pane. (Settings is its own window: while it has the focus the
    /// main window's does not, which the callers already check.)
    pub fn focused_session_now(&self) -> Option<SessionId> {
        // A terminal hidden behind CHANGES is not being watched.
        if self.changes.is_some() {
            return None;
        }
        self.focused_pane_session()
    }

    /// The focused pane's session in the selected worktree: the focused group's active tab,
    /// its focused pane (shown or not; the status line still describes it).
    pub fn focused_pane_session(&self) -> Option<SessionId> {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())
            .and_then(|t| t.focused_session())
            .filter(|s| !is_provisional(*s))
    }

    /// The worktree's branch, or its directory name.
    pub fn worktree_label(&self, tag: &str) -> String {
        let path = Path::new(tag);
        self.snapshot
            .find(path)
            .and_then(|(_, w)| w.worktree.branch.clone())
            .unwrap_or_else(|| dir_name(path))
    }

    /// The status line's toggles (keep awake, notifications, per agent).
    pub fn notify_status_actions(&mut self, actions: &[StatusAction]) {
        for a in actions {
            self.notify.update_config(|c| match a {
                StatusAction::KeepAwake => c.keep_awake = !c.keep_awake,
                StatusAction::Notifications => c.notifications_enabled = !c.notifications_enabled,
                StatusAction::Claude => c.notify_claude = !c.notify_claude,
                StatusAction::Codex => c.notify_codex = !c.notify_codex,
            });
        }
    }
}

/// Pane sizes that follow the pane style (spec §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneMetrics {
    /// The header row's height.
    pub header_h: f32,
    /// The terminal grid's inset inside the pane body.
    pub pad: f32,
}

/// Comfortable 36 / 16, Compact 26 / 8.
pub fn pane_metrics(style: PaneStyle) -> PaneMetrics {
    match style {
        PaneStyle::Comfortable => PaneMetrics {
            header_h: PANE_HEAD_H,
            pad: LAYOUT_PANE_PAD,
        },
        PaneStyle::Compact => PaneMetrics {
            header_h: 26.0,
            pad: 8.0,
        },
    }
}

/// Pane header button: 26 x 26, radius 6, `surface` plate on hover.
pub const HEADER_BTN: f32 = 26.0;
pub const HEADER_BTN_RADIUS: u8 = 6;
/// Space between two header buttons.
pub const HEADER_BTN_GAP: f32 = 2.0;
/// Space between the status mark (or text) and the first button.
pub const HEADER_BTN_LEAD: f32 = 8.0;
/// The buttons' Lucide glyph size.
pub const HEADER_ICON_GLYPH: f32 = 15.0;
/// From the last button's plate to the pane's right edge.
pub const HEADER_RIGHT_INSET: f32 = 10.0;
/// The program icon (16 px logo or terminal glyph) and the space after it.
pub const HEADER_ICON: f32 = 16.0;
pub const HEADER_ICON_GAP: f32 = 8.0;
/// The status mark's box (the spinner's diameter) and the space before it.
pub const HEADER_MARK: f32 = 11.0;
pub const HEADER_MARK_GAP: f32 = 6.0;
/// Space between the title and whatever is right of it (status text, mark or a button).
pub const HEADER_STATUS_GAP: f32 = 12.0;
pub const HEADER_TITLE_SIZE: f32 = 14.0;
pub const HEADER_STATUS_SIZE: f32 = 11.0;
/// A title is cut only below this width (or its own, when shorter); buttons go first.
pub const HEADER_TITLE_MIN: f32 = 96.0;
/// Close stays on a pane at least this wide.
pub const HEADER_CLOSE_MIN_W: f32 = 120.0;

/// A pane header button, in the order they sit left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderButton {
    SplitRight,
    SplitDown,
    Zoom,
    Close,
}

impl HeaderButton {
    /// Glyph, tooltip (with the command's shortcut on `platform`) and command; the zoom
    /// button restores a `zoomed` pane.
    pub fn spec(self, zoomed: bool, platform: Platform) -> (Icon, String, Command) {
        let (icon, tip, cmd) = match self {
            HeaderButton::SplitRight => (Icon::Columns2, "Split right", Command::SplitRight),
            HeaderButton::SplitDown => (Icon::Rows2, "Split down", Command::SplitDown),
            HeaderButton::Zoom if zoomed => (Icon::Minimize2, "Restore", Command::ZoomPane),
            HeaderButton::Zoom => (Icon::Maximize2, "Maximize", Command::ZoomPane),
            HeaderButton::Close => (Icon::X, "Close pane", Command::ClosePane),
        };
        let key = hint(platform, cmd);
        let tip = if key.is_empty() {
            tip.to_owned()
        } else {
            format!("{tip} {key}")
        };
        (icon, tip, cmd)
    }
}

/// What a pane header of a given width shows besides its icon and (possibly cut) title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFit {
    pub buttons: Vec<HeaderButton>,
    /// The status text (the mark always stays).
    pub status: bool,
}

/// Fit a header `width` wide whose title is `title_w` and status text `status_w` wide
/// (0: none), with a status mark or not, and a maximize button when `zoom` (a tab of one
/// pane has none). While the title would be cut below
/// [`HEADER_TITLE_MIN`] (or its own width), split right, split down and maximize go in that
/// order, then the status text; close stays on a pane at least [`HEADER_CLOSE_MIN_W`] wide.
pub fn header_fit(width: f32, title_w: f32, status_w: f32, mark: bool, zoom: bool) -> HeaderFit {
    use HeaderButton as B;
    let fixed = LAYOUT_PANE_PAD_X + HEADER_ICON + HEADER_ICON_GAP + HEADER_RIGHT_INSET;
    let mark_w = if mark {
        HEADER_MARK + HEADER_MARK_GAP
    } else {
        0.0
    };
    let want = title_w.min(HEADER_TITLE_MIN);
    let close = width >= HEADER_CLOSE_MIN_W;
    let all: &[HeaderButton] = if zoom {
        &[B::SplitRight, B::SplitDown, B::Zoom, B::Close]
    } else {
        &[B::SplitRight, B::SplitDown, B::Close]
    };
    let has_status = status_w > 0.0;
    let mut tries: Vec<HeaderFit> = (0..all.len())
        .map(|drop| HeaderFit {
            buttons: all[drop..].to_vec(),
            status: has_status,
        })
        .collect();
    if has_status {
        tries.push(HeaderFit {
            buttons: vec![B::Close],
            status: false,
        });
    }
    let right = |f: &HeaderFit| {
        let n = f.buttons.len() as f32;
        let buttons = if n > 0.0 {
            n * HEADER_BTN + (n - 1.0) * HEADER_BTN_GAP + HEADER_BTN_LEAD
        } else {
            0.0
        };
        let status = if f.status {
            status_w + HEADER_STATUS_GAP
        } else {
            HEADER_STATUS_GAP
        };
        buttons + mark_w + status
    };
    let mut fit = tries
        .iter()
        .find(|f| width - fixed - right(f) >= want)
        .unwrap_or_else(|| tries.last().expect("at least one try"))
        .clone();
    if !close {
        fit.buttons.retain(|b| *b != B::Close);
    }
    fit
}

/// The header's status text and its colour (ruling R7 via [`PaneStatus`]): `running`, with
/// the run's age when known (`running · 4m`); `needs you`; `done`; nothing when quiet or
/// without an agent.
pub fn pane_header_right(status: PaneStatus, age_secs: Option<f64>) -> Option<(String, Rgba)> {
    match status {
        PaneStatus::Running => Some((
            match age_secs {
                Some(a) => format!("running · {}", short_age(a)),
                None => "running".to_owned(),
            },
            t().running,
        )),
        PaneStatus::Waiting => Some(("needs you".to_owned(), t().waiting)),
        PaneStatus::Done => Some(("done".to_owned(), t().running)),
        PaneStatus::Error => Some(("error".to_owned(), t().error)),
        PaneStatus::Idle | PaneStatus::None => None,
    }
}

/// The ports chip: its height, its text's inset, and the space between it and the title.
pub const HEADER_CHIP_H: f32 = 18.0;
pub const HEADER_CHIP_PAD_X: f32 = 6.0;
pub const HEADER_CHIP_GAP: f32 = 8.0;

/// The ports chip's text: the first (lowest) port, and how many more (`:5173`, `:3000 +1`);
/// `None` without ports.
pub fn ports_chip_text(ports: &[u16]) -> Option<String> {
    let (first, rest) = ports.split_first()?;
    Some(if rest.is_empty() {
        format!(":{first}")
    } else {
        format!(":{first} +{}", rest.len())
    })
}

/// What a click on the ports chip opens.
pub fn port_url(port: u16) -> String {
    format!("http://localhost:{port}")
}

/// Whether a chip `chip_w` wide fits in `room` (from the title's start to the status text,
/// mark or buttons) beside a title `title_w` wide: the title keeps its own width, or
/// [`HEADER_TITLE_MIN`] when longer, as in [`header_fit`]. The chip goes before the title is
/// cut further, and before any button.
pub fn ports_chip_fits(room: f32, chip_w: f32, title_w: f32) -> bool {
    room - chip_w - HEADER_CHIP_GAP >= title_w.min(HEADER_TITLE_MIN)
}

/// The widest running text the header's fit reserves room for while the age ticks (monospace,
/// so the character count is the width).
pub const RUNNING_TEMPLATE: &str = "running · 59m";

/// What the header's fit measures for status `text`: a running text no wider than
/// [`RUNNING_TEMPLATE`] counts as the template, so the buttons do not come and go as the age
/// ticks (only past an hour can the text grow).
pub fn reserved_status(text: &str) -> &str {
    if text.starts_with("running") && text.chars().count() <= RUNNING_TEMPLATE.chars().count() {
        RUNNING_TEMPLATE
    } else {
        text
    }
}

/// `42s`, `4m`, `1h 2m`: two units for hours; unlike `clock::age_short` (one unit, `now`, days).
pub fn short_age(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h {}m", s / 3600, s / 60 % 60),
    }
}
