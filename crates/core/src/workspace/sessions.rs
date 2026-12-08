//! [`WorkspaceCore`]'s sessions: the sessions poll and its reconcile, the details poll, the
//! selected worktree and which sessions are attached.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::Tool;
use twenty2nd_proto::{AgentKind, SessionDetail, SessionId, SessionInfo};

use crate::jobs::JobPoll;
use crate::workspace::core::{WorkspaceCore, AGENT_POLL, SESSIONS_POLL};
use crate::workspace::layout;
use crate::workspace::spawn::is_provisional;

impl WorkspaceCore {
    /// Ask the backend for its sessions on `session_jobs` (at most every 500 ms, on frames
    /// that happen anyway) and reconcile with the answer, unless the epoch or this view's
    /// own sessions changed while it was on its way. Returns when to poll again while an
    /// agent runs.
    pub fn poll_sessions(&mut self, now: Instant) -> Option<Duration> {
        let mut repaint = None;
        if let Some((tag, h)) = &mut self.sessions_poll {
            let tag = *tag;
            if let Some(result) = h.try_take() {
                self.sessions_poll = None;
                let current = (self.epoch, self.sessions_gen);
                if let (Ok(sessions), false) = (result, self.epoch_pending || tag != current) {
                    repaint = self.apply_sessions(sessions);
                }
            }
        }
        if self.epoch_pending || self.sessions_poll.is_some() {
            return repaint;
        }
        if self.infos_at.is_some_and(|t| now - t < SESSIONS_POLL) {
            return repaint;
        }
        self.infos_at = Some(now);
        let backend = Arc::clone(&self.scoped);
        let tag = (self.epoch, self.sessions_gen);
        self.sessions_poll = Some((tag, self.session_jobs.spawn(move || backend.sessions())));
        repaint
    }

    /// The session's foreground program (basename), pid and start time, as of the last
    /// refresh (at most about a second old); `None` while unknown, after the program or
    /// session is gone, or for a session this view does not fetch (not in the selected
    /// worktree).
    pub fn session_detail(&self, id: SessionId) -> Option<&SessionDetail> {
        self.details.get(&id)
    }

    /// Ask the (epoch-scoped) backend for the selected worktree's sessions' details on
    /// `session_jobs`, once per `DETAIL_POLL`, and keep the answer unless the epoch or this
    /// view's own sessions changed while it was on its way.
    pub fn poll_details(&mut self, now: Instant) {
        if let Some((tag, h)) = &mut self.details_poll {
            let tag = *tag;
            match h.poll() {
                JobPoll::Pending => return,
                JobPoll::Gone => self.details_poll = None,
                JobPoll::Ready(list) => {
                    self.details_poll = None;
                    if !self.epoch_pending && tag == (self.epoch, self.sessions_gen) {
                        for (id, d) in list {
                            match d {
                                Some(d) => self.details.insert(id, d),
                                None => self.details.remove(&id),
                            };
                        }
                    }
                }
            }
        }
        if self.epoch_pending || self.details_at.is_some_and(|t| now - t < self.detail_every) {
            return;
        }
        let ids: Vec<SessionId> = self
            .layout
            .selected
            .as_deref()
            .map(|wt| self.sessions_of(wt))
            .unwrap_or_default()
            .into_iter()
            .filter(|id| self.infos.contains_key(id))
            .collect();
        self.details.retain(|id, _| ids.contains(id));
        if ids.is_empty() {
            return;
        }
        self.details_at = Some(now);
        let backend = Arc::clone(&self.scoped);
        let tag = (self.epoch, self.sessions_gen);
        self.details_poll = Some((
            tag,
            self.session_jobs
                .spawn(move || ids.into_iter().map(|id| (id, backend.detail(id))).collect()),
        ));
    }

    /// Take `sessions` as the live list. Returns `AGENT_POLL` while any agent runs (agent
    /// state can change without output, running → waiting).
    pub fn apply_sessions(&mut self, sessions: Vec<SessionInfo>) -> Option<Duration> {
        // F5: the Quick Terminal's session is never a tab, nor in `infos`.
        let sessions = self.take_quick(sessions);
        let before = self.layout.clone();
        let starting: BTreeSet<SessionId> =
            self.pending_spawns.iter().map(|p| p.placeholder).collect();
        layout::reconcile_keeping(&mut self.layout, &sessions, &starting);
        if self.layout != before {
            // A session gone elsewhere (another client, the daemon) took its pane: Autobalance
            // Splits evens that tab as for a close (review M3).
            self.autobalance_shrunk(&before);
            self.mark_changed();
        }
        self.infos = sessions.into_iter().map(|s| (s.id, s)).collect();
        // The list postdates every spawn counted so far (a refresh from before one is dropped).
        self.fresh_spawns.clear();
        let accounts = &self.accounts;
        self.agent_accounts.observe(
            self.infos.values().map(|i| {
                let tool = i.status.agent.map(|a| match a {
                    AgentKind::Claude => Tool::Claude,
                    AgentKind::Codex => Tool::Codex,
                });
                (i.id, tool)
            }),
            |tool| accounts.selection_of(tool),
            Instant::now(),
        );
        let infos = &self.infos;
        let quick = self.quick.session;
        self.terminals
            .retain(|id, _| infos.contains_key(id) || quick == Some(*id));
        self.details.retain(|id, _| infos.contains_key(id));
        self.attached
            .retain(|id| infos.contains_key(id) || quick == Some(*id));
        // Agent state can change without output (running → waiting), so poll while any runs.
        if self.infos.values().any(|i| i.status.agent.is_some()) {
            return Some(AGENT_POLL);
        }
        None
    }

    /// Worktree paths in sidebar order (collapsed repos skipped), then `other` entries.
    pub fn worktree_order(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .snapshot
            .repos
            .iter()
            .filter(|r| !self.layout.collapsed.contains(&r.repo.root))
            .flat_map(|r| r.worktrees.iter().map(|w| w.worktree.path.clone()))
            .collect();
        out.extend(self.other_keys());
        out
    }

    /// Layout entries for worktrees the snapshot does not know.
    pub fn other_keys(&self) -> Vec<PathBuf> {
        self.layout
            .worktrees
            .keys()
            .filter(|k| self.snapshot.find(k).is_none())
            .cloned()
            .collect()
    }

    pub fn initial_selection(&mut self) {
        let selected =
            self.layout.selected.clone().filter(|p| {
                self.snapshot.find(p).is_some() || self.layout.worktrees.contains_key(p)
            });
        let target = selected.or_else(|| self.worktree_order().into_iter().next());
        self.layout.selected = None;
        if let Some(path) = target {
            self.select(&path);
        }
    }

    pub fn sessions_of(&self, wt: &Path) -> Vec<SessionId> {
        self.layout
            .worktrees
            .get(wt)
            .map(|w| {
                w.tabs()
                    .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Make `path` the selected worktree: detach the old one's sessions, attach the new one's,
    /// and open a shell if it has no tabs.
    pub fn select(&mut self, path: &Path) {
        self.select_with(path, true);
    }

    /// Select `path`; with `open_shell` a worktree without tabs gets a fresh one (as
    /// [`select`](Self::select)), without it the worktree shows its empty state (the Rex
    /// sidebar's header click, G18).
    pub(crate) fn select_with(&mut self, path: &Path, open_shell: bool) {
        if self.layout.selected.as_deref() == Some(path) {
            return;
        }
        if let Some(old) = self.layout.selected.clone() {
            for id in self.sessions_of(&old) {
                if self.attached.remove(&id) && !self.epoch_pending {
                    self.scoped.detach(id);
                }
            }
        }
        self.layout.selected = Some(path.to_owned());
        for id in self.sessions_of(path) {
            self.attach(id);
        }
        self.mark_changed();
        let has_tabs = self
            .layout
            .worktrees
            .get(path)
            .is_some_and(|w| !w.is_empty());
        if open_shell && !has_tabs && self.snapshot.find(path).is_some() {
            self.new_tab();
        }
        self.rex_watch_selection();
    }

    /// Attach is send-only on the daemon client: at worst one write timeout per frame (a
    /// failed write drops the connection, and later sends fail at once).
    pub fn attach(&mut self, id: SessionId) {
        if self.attached.contains(&id) || self.epoch_pending || is_provisional(id) {
            return;
        }
        match self.scoped.attach(id) {
            Ok(()) => {
                self.attached.insert(id);
            }
            Err(e) => self.message = Some(format!("attach failed: {e:#}")),
        }
    }
}
