//! Focus history and prompt jumps (R3 pure part, R7 flow): ⌥⌘[ / ⌥⌘] walk the panes focused
//! before, ⌘↑ / ⌘↓ scroll the focused terminal to the previous / next shell prompt. Off
//! (`Features::focus_history`, `Features::prompt_jumps`): the commands do nothing.
//!
//! Scaffold (A0): the entry points, no-ops; R3 / R7 fill them (acting only with the flags on).

use crate::workspace::core::WorkspaceCore;

/// What the focus history keeps between ticks (R3 / R7 fill it).
#[derive(Debug, Default)]
pub struct FocusTrack {}

impl WorkspaceCore {
    /// Record the focused spot (called from `tick`).
    pub(crate) fn track_focus(&mut self) {}

    /// Walk the focus history: `-1` back, `1` forward.
    pub fn navigate(&mut self, _dir: i8) {}

    /// Scroll the focused terminal to the previous (`-1`) or next (`1`) prompt.
    pub fn prompt_jump(&mut self, _dir: i8) {}
}
