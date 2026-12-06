//! Wires the notification glue (`twenty2nd_core::notify`) into the workspace view: session
//! status in, notifications out.
//!
//! This is a child of `workspace_view` so it can read the view's state. Sessions are
//! diffed once per frame ([`WorkspaceView::notify_tick`]); the deadline `tick` returns is
//! scheduled with `request_repaint_after`, never a continuous repaint.

use std::path::Path;
use std::time::Instant;

use eframe::egui;
use twenty2nd_proto::SessionId;

use super::{dir_name, is_provisional, tag_of, WorkspaceView};
use crate::status_line::StatusAction;

pub use twenty2nd_core::notify::*;

impl WorkspaceView {
    pub fn set_notify(&mut self, glue: NotifyGlue) {
        self.notify = glue;
    }

    /// Feed `notify` from the sessions, the focused pane and the window focus.
    pub(super) fn notify_tick(&mut self, ctx: &egui::Context, now: Instant) {
        // Windowing on macOS always reports focus; when it is unknown (a headless run, a
        // platform without it) we count the window as focused. Silence beats spamming
        // notifications for a window we cannot judge.
        let window = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        // Labels depend on the snapshot, so a changed snapshot also rebuilds the facts.
        let key = (self.core.snapshot.loaded as u64) << 40
            ^ (self.core.snapshot.repos.len() as u64) << 20
            ^ self
                .core
                .snapshot
                .repos
                .iter()
                .map(|r| r.worktrees.len() as u64)
                .sum::<u64>();
        if !self.notify.facts_current(
            key,
            self.core
                .infos
                .values()
                .map(|i| (i.id, i.tag.as_str(), &i.status)),
        ) {
            let facts = self
                .core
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
        let focused = self.focused_session_now();
        let selected = self.core.layout.selected.as_deref().map(tag_of);
        if let Some(d) = self
            .notify
            .tick_cached(now, focused, selected.as_deref(), window)
        {
            ctx.request_repaint_after(d.saturating_duration_since(now));
        }
    }

    /// The session with keyboard focus in the selected worktree (the one place that knows
    /// how a focused session is found): `None` while CHANGES covers the terminals, else the
    /// focused group's focused pane. (Settings is its own window: while it has the focus the
    /// main window's does not, which the callers already check.)
    pub(crate) fn focused_session_now(&self) -> Option<SessionId> {
        // A terminal hidden behind CHANGES is not being watched.
        if self.changes.is_some() {
            return None;
        }
        self.focused_pane_session()
    }

    /// The focused pane's session in the selected worktree: the focused group's active tab,
    /// its focused pane (shown or not; the status line still describes it).
    pub(crate) fn focused_pane_session(&self) -> Option<SessionId> {
        self.core
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.core.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())
            .and_then(|t| t.focused_session())
            .filter(|s| !is_provisional(*s))
    }

    /// The worktree's branch, or its directory name.
    fn worktree_label(&self, tag: &str) -> String {
        let path = Path::new(tag);
        self.core
            .snapshot
            .find(path)
            .and_then(|(_, w)| w.worktree.branch.clone())
            .unwrap_or_else(|| dir_name(path))
    }

    pub(super) fn notify_status_actions(&mut self, actions: &[StatusAction]) {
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
