//! Native notifications (G3): an `UNUserNotificationCenter` notifier for a bundled build (an
//! unbundled one keeps the `osascript` notifier), whose clicks open the pane that raised them.
//!
//! Scaffold (A2): the pump calls [`deliver_clicks`] once per turn; it does nothing until G3.

use gpui::{App, Window};
use twenty2nd_core::waker::Waker;

use crate::shell::SharedCore;

/// The clicks waiting for the pump (G3: the delegate's channel and the epoch it stamps), and
/// the pump's waker: the delegate (any thread) wakes it after queueing a click, so a click
/// while the app is idle runs [`deliver_clicks`] on the next turn.
#[derive(Default)]
pub struct Clicks {
    waker: Option<Waker>,
}

impl Clicks {
    /// Clicks that wake the pump through `waker` (the shell's core waker).
    pub fn new(waker: Waker) -> Clicks {
        Clicks { waker: Some(waker) }
    }

    /// The pump's waker, for the delegate to call after queueing a click (`None` only in a
    /// `Default` pump that no shell made).
    pub fn waker(&self) -> Option<&Waker> {
        self.waker.as_ref()
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// The handle G3's delegate calls wakes the pump's waker.
    #[test]
    fn clicks_wake_the_pump() {
        let n = Arc::new(AtomicUsize::new(0));
        let m = Arc::clone(&n);
        let clicks = Clicks::new(Waker::new(move || {
            m.fetch_add(1, Ordering::SeqCst);
        }));
        clicks
            .waker()
            .expect("a shell's clicks have a waker")
            .wake();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(Clicks::default().waker().is_none());
    }
}
