//! The wall clock the views read for text that ages ("resets in 2h 5m", the minute the
//! Settings Accounts page last drew): `SystemTime::now()` unless a [`WallClock`] global is set
//! (tests set one so a real minute change cannot draw a frame, or to move time on).

use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{App, Global};

/// Replaces `SystemTime::now()` for the views that read [`now`].
#[derive(Clone)]
pub struct WallClock(pub Rc<dyn Fn() -> SystemTime>);

impl Global for WallClock {}

/// The wall clock's time.
pub fn now(cx: &App) -> SystemTime {
    cx.try_global::<WallClock>()
        .map_or_else(SystemTime::now, |w| (w.0)())
}

/// Whole minutes since the Unix epoch.
pub fn minute(cx: &App) -> u64 {
    now(cx)
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 60)
}
