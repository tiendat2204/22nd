//! [`WorkspaceCore`]'s kills: a session is stopped off the UI thread and its pane goes only
//! once the kill is confirmed.

use std::sync::Arc;

use twenty2nd_proto::SessionId;

use crate::jobs::{JobHandle, JobPoll};
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs;
use crate::workspace::spawn::is_provisional;

/// A session being killed off the UI thread (a daemon kill waits for its acknowledgement);
/// its pane stays until the kill is confirmed.
pub struct Closing {
    pub id: SessionId,
    pub epoch: Option<u64>,
    pub job: JobHandle<anyhow::Result<()>>,
}

impl WorkspaceCore {
    /// Remove the pane showing `session` from the layout (no backend call). With Autobalance
    /// Splits on (G8) the tab it leaves is evened, dragged dividers kept.
    pub fn forget_pane(&mut self, session: SessionId) {
        let auto = self.autobalance_on();
        for wt in self.layout.worktrees.values_mut() {
            wt.retain_tabs(|tab| {
                let pane = tab.leaves().into_iter().find(|(_, s)| *s == session);
                match pane.and_then(|(pane, _)| tab.close(pane)) {
                    Some(c) if c.tab_now_empty => false,
                    Some(_) => {
                        if auto {
                            tab.autobalance();
                        }
                        true
                    }
                    None => true,
                }
            });
        }
        self.layout.worktrees.retain(|_, w| !w.is_empty());
        self.mark_changed();
    }

    /// Close the pane showing `id` and stop its session. Callers check `epoch_pending` first:
    /// with the epoch unknown an id may name another daemon's session. A shell still starting
    /// is cancelled and its pane goes at once; a running session is killed off the UI thread
    /// and its pane goes only once the kill is confirmed (`poll_closing`). With Undo Close on
    /// (gpui only) a live session is parked instead, when it can be (`try_park`).
    pub fn kill(&mut self, id: SessionId) {
        if is_provisional(id) {
            for p in self
                .pending_spawns
                .iter_mut()
                .filter(|p| p.placeholder == id)
            {
                p.cancelled = true;
            }
            self.forget_pane(id);
            self.sessions_gen += 1;
        } else if self.features.undo_close && self.try_park(id) {
            // Parked on `kill_jobs`; the pane goes once the park is confirmed (`poll_undo`).
        } else {
            self.stop_session(id);
        }
    }

    /// Kill `id` on `kill_jobs` (once, however often it is asked).
    pub fn stop_session(&mut self, id: SessionId) {
        if self.closing.iter().any(|c| c.id == id) {
            return;
        }
        let backend = Arc::clone(&self.scoped);
        let job = self.kill_jobs.spawn(move || backend.kill(id));
        self.closing.push(Closing {
            id,
            epoch: self.epoch,
            job,
        });
        self.sessions_gen += 1;
        self.typing.retain(|t| t.id != id);
    }

    /// Finish kills: a confirmed one drops the session's pane; a refused or unanswered one
    /// keeps it (the program may still be running) and says so.
    pub fn poll_closing(&mut self) {
        if self.features.undo_close {
            self.poll_undo();
        }
        let mut done = Vec::new();
        self.closing.retain_mut(|c| match c.job.poll() {
            JobPoll::Pending => true,
            JobPoll::Ready(r) => {
                done.push((c.id, c.epoch, r));
                false
            }
            JobPoll::Gone => {
                done.push((
                    c.id,
                    c.epoch,
                    Err(anyhow::anyhow!("the kill did not finish")),
                ));
                false
            }
        });
        for (id, epoch, result) in done {
            if epoch != self.epoch {
                continue;
            }
            self.sessions_gen += 1;
            self.infos_at = None;
            match result {
                Err(e) if !dialogs::already_gone(&e, id) => {
                    self.message = Some(format!(
                        "could not stop session {id}; it may still be running: {e:#}"
                    ));
                }
                _ => {
                    self.forget_pane(id);
                    self.attached.remove(&id);
                    self.terminals.remove(&id);
                    self.infos.remove(&id);
                    self.fresh_spawns.remove(&id);
                    self.quick_killed(id);
                }
            }
        }
    }

    /// How many of `sessions` run an agent that closing would stop (asks first).
    pub fn agents_in(&self, sessions: impl Iterator<Item = SessionId>) -> usize {
        sessions
            .filter_map(|id| self.infos.get(&id))
            .filter(|i| dialogs::close_needs_confirm(std::slice::from_ref(&i.status)))
            .count()
    }
}
