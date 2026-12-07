//! The Activity list (V1 rows, G7 mode): ⌘. swaps the sidebar list for the panes that need
//! you, blocked first. Off (`Features::activity`): the command does nothing.
//!
//! Scaffold (A0): the mode switch, a no-op; V1 / G7 fill it (acting only with the flag on).

use crate::workspace::core::WorkspaceCore;

/// What the Activity mode keeps (G7 fills it).
#[derive(Debug, Default)]
pub struct ActivityState {}

impl WorkspaceCore {
    /// ⌘.: enter or leave Activity mode.
    pub fn toggle_activity(&mut self) {}

    /// The sidebar shows the Activity list.
    pub fn activity_mode(&self) -> bool {
        false
    }
}
