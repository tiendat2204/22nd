//! System sounds for program status (G3): one coalescing slot, played on the main thread.
//!
//! Scaffold (A2): the pump calls [`play_pending`] once per turn; it plays nothing until G3.

use crate::shell::SharedCore;

/// The sound player (G3: the coalescing slot).
#[derive(Default)]
pub struct Player {}

/// Play what the core queued since the last turn (read out of the core first, then played).
pub fn play_pending(_player: &mut Player, _core: &SharedCore) {}
