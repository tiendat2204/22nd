//! Undo Close (R1 pure part, R5 flow): a closed pane or tab whose session the daemon parked
//! can be reopened with ⇧⌘T until its deadline (`Settings::undo_close_secs`). Off
//! (`Features::undo_close`): closing kills as today.
//!
//! Scaffold (A0): the entry points, no-ops; R1 / R5 fill them (acting only with the flag on).

use std::time::{Duration, Instant};

use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;

/// What Undo Close keeps between closes (R1 / R5 fill it).
#[derive(Debug, Default)]
pub struct UndoState {}

impl WorkspaceCore {
    /// ⇧⌘T: reopen the newest closed pane or tab still parked.
    pub fn undo_close(&mut self) -> Effects {
        Effects::default()
    }

    /// A new daemon epoch (called from `on_new_epoch` with `Features::undo_close` on): the
    /// old lineage's parked sessions cannot be reopened, so R5 clears the stack here.
    pub(crate) fn undo_on_new_epoch(&mut self) {}

    /// Forget closed items past their deadline (called from `tick`); returns when to look
    /// again.
    pub(crate) fn expire_undo(&mut self, _now: Instant) -> Option<Duration> {
        None
    }
}
