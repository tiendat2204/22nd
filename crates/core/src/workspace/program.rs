//! Program status (S8): each attached session's program report (OSC 7501 / 9;4, read through
//! `Backend::report`) becomes its pane status and attention, and its OSC 7 directory is kept in
//! `LayoutFile::pane_cwd`. Off (`Features::program_status`): the detector's status as today.
//!
//! Scaffold (A0): the per-tick hook, a no-op; S8 fills it (acting only with the flag on).

use std::time::Instant;

use crate::workspace::core::WorkspaceCore;

/// What program tracking keeps between ticks (S8 fills it).
#[derive(Debug, Default)]
pub struct ProgramTrack {}

impl WorkspaceCore {
    /// Read the attached sessions' program reports (called from `tick`).
    pub(crate) fn poll_program(&mut self, _now: Instant) {}

    /// Panes per program phase for the Dock badge and Activity, in the order of the notify
    /// matrix rows: `[blocked, error, done-unseen, working]`. S8 fills it (zeros until then).
    /// Not `status_counts`: that one is the status line's `StatusCounts`, unchanged for egui.
    pub fn phase_counts(&self) -> [u32; 4] {
        [0; 4]
    }
}
