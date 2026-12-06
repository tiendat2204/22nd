//! Wires the notification glue (`twenty2nd_core::notify`, kept by the workspace core) into the
//! workspace view: the core diffs the sessions once per frame ([`WorkspaceView::notify_tick`]);
//! the deadline it returns is scheduled with `request_repaint_after`, never a continuous
//! repaint.

use std::time::Instant;

use eframe::egui;
use twenty2nd_proto::SessionId;

use super::WorkspaceView;

pub use twenty2nd_core::notify::*;

impl WorkspaceView {
    pub fn set_notify(&mut self, glue: NotifyGlue) {
        self.core.set_notify(glue);
    }

    /// Feed `notify` from the sessions, the focused pane and the window focus.
    pub(super) fn notify_tick(&mut self, ctx: &egui::Context, now: Instant) {
        // Windowing on macOS always reports focus; when it is unknown (a headless run, a
        // platform without it) we count the window as focused. Silence beats spamming
        // notifications for a window we cannot judge.
        let window = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if let Some(d) = self.core.notify_tick(now, window) {
            ctx.request_repaint_after(d.saturating_duration_since(now));
        }
    }

    /// The session with keyboard focus in the selected worktree
    /// ([`twenty2nd_core::workspace::WorkspaceCore::focused_session_now`]).
    pub(crate) fn focused_session_now(&self) -> Option<SessionId> {
        self.core.focused_session_now()
    }

    /// The focused pane's session in the selected worktree, shown or not.
    #[cfg(test)]
    pub(crate) fn focused_pane_session(&self) -> Option<SessionId> {
        self.core.focused_pane_session()
    }
}
