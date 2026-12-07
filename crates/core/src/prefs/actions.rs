//! Settings as launcher actions (P1 rows, P2 wiring): "Toggle …" and "Set … to …" rows in the
//! full palette, applied through the core like the Settings window. Off
//! (`Features::full_palette`): the launcher lists no settings.
//!
//! Scaffold (A0): an empty [`SettingAction`]; P1 is its only writer.

use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;

/// One setting change the palette offers (P1 adds the variants).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingAction {}

impl WorkspaceCore {
    /// Apply a picked setting action (P2 fills it).
    pub fn apply_setting(&mut self, a: SettingAction) -> Effects {
        match a {}
    }
}
