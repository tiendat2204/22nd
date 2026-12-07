//! Native notifications (G3): an `UNUserNotificationCenter` notifier for a bundled build (an
//! unbundled one keeps the `osascript` notifier), whose clicks open the pane that raised them.
//!
//! Scaffold (A2): the pump calls [`deliver_clicks`] once per turn; it does nothing until G3.

use gpui::{App, Window};

use crate::shell::SharedCore;

/// The clicks waiting for the pump (G3: the delegate's channel and the epoch it stamps).
#[derive(Default)]
pub struct Clicks {}

/// Route the notification clicks that came in since the last turn: the core first (one
/// `with_mut` step), then the window. Returns whether anything changed (the pump redraws).
pub fn deliver_clicks(
    _clicks: &mut Clicks,
    _core: &SharedCore,
    _window: &mut Window,
    _cx: &mut App,
) -> bool {
    false
}
