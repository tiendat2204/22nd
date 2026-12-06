//! The Running mark's spinner clock. It animates only while a Running mark is painted in an
//! active window (global constraint "nothing repaints continuously while idle"), at 50 ms
//! frames, like egui's.
//!
//! Each painted Running mark calls [`painted`]: it registers with [`Spinner::register_visible`]
//! and, in an active window, asks for one more frame in [`FRAME`]. The root view calls [`drive`]
//! at the start of each render, which starts a new frame for [`Spinner::wants_frame`]. A window
//! that turns inactive repaints once (gpui refreshes on activation changes) and then stops.

use std::time::{Duration, Instant};

use gpui::{App, Global, Window};

/// Seconds per spinner turn.
pub const TURN_SECS: f32 = 0.9;
/// [`TURN_SECS`] in f64 (`f64::from(0.9_f32)` is 0.8999999762, which drifts over days).
const TURN_SECS_F64: f64 = 0.9;
/// The spinner's frame interval (about 20 fps keeps the CPU low).
pub const FRAME: Duration = Duration::from_millis(50);

pub struct Spinner {
    epoch: Instant,
    /// A Running mark was painted in an active window since the last [`Spinner::begin_frame`].
    painted_active: bool,
    /// When the pending frame timer fires (one at a time).
    tick_due: Option<Instant>,
}

impl Default for Spinner {
    fn default() -> Spinner {
        Spinner {
            epoch: Instant::now(),
            painted_active: false,
            tick_due: None,
        }
    }
}

impl Global for Spinner {}

impl Spinner {
    /// A Running mark was painted; `window_active` is its window's.
    pub fn register_visible(&mut self, window_active: bool) {
        self.painted_active |= window_active;
    }

    /// The spinner's start angle in turns (0..1) at `now`.
    pub fn phase(&self, now: Instant) -> f32 {
        // f64 modulo first: f32 seconds lose the sub-frame precision after days of uptime.
        let secs = now.saturating_duration_since(self.epoch).as_secs_f64();
        ((secs % TURN_SECS_F64) / TURN_SECS_F64) as f32
    }

    /// `Some(FRAME)` only if a Running mark was painted in an active window in the last frame.
    pub fn wants_frame(&self) -> Option<Duration> {
        self.painted_active.then_some(FRAME)
    }

    /// Close the last frame: its answer to [`Spinner::wants_frame`], then a fresh frame.
    pub fn begin_frame(&mut self) -> Option<Duration> {
        let wants = self.wants_frame();
        self.painted_active = false;
        wants
    }
}

/// The frame boundary: the root view calls this at the start of each render, so
/// [`Spinner::wants_frame`] answers for the frame being drawn.
pub fn drive(cx: &mut App) {
    cx.default_global::<Spinner>().begin_frame();
}

/// A Running mark was painted in `window`: register it and, if the window is active, refresh it
/// after [`FRAME`] (one timer at a time). The status mark calls this from its paint.
pub fn painted(window: &mut Window, cx: &mut App) {
    let active = window.is_window_active();
    let spinner = cx.default_global::<Spinner>();
    spinner.register_visible(active);
    let Some(after) = spinner.wants_frame() else {
        return;
    };
    let now = Instant::now();
    // A timer whose window went away counts as fired once overdue.
    if spinner.tick_due.is_some_and(|due| now < due + FRAME) {
        return;
    }
    spinner.tick_due = Some(now + after);
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            cx.update(|window, cx| {
                cx.global_mut::<Spinner>().tick_due = None;
                window.refresh();
            })
            .ok();
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_only_after_an_active_mark() {
        let mut s = Spinner::default();
        assert_eq!(s.wants_frame(), None);
        s.register_visible(false);
        assert_eq!(s.wants_frame(), None, "inactive window");
        s.register_visible(true);
        assert_eq!(s.wants_frame(), Some(FRAME));
        assert_eq!(s.begin_frame(), Some(FRAME));
        assert_eq!(s.wants_frame(), None, "a new frame starts empty");
        assert_eq!(s.begin_frame(), None);
    }

    #[test]
    fn phase_turns_every_0_9_s() {
        let s = Spinner::default();
        let at = |secs: f32| s.phase(s.epoch + Duration::from_secs_f32(secs));
        assert!(at(0.0).abs() < 1e-6);
        assert!((at(0.45) - 0.5).abs() < 1e-4);
        assert!((at(0.9 + 0.225) - 0.25).abs() < 1e-3);
        // 30 days is a whole number of 0.9 s turns: phase 0.5 at +0.45 s.
        let late = s.epoch + Duration::from_secs(30 * 86_400) + Duration::from_millis(450);
        assert!((s.phase(late) - 0.5).abs() < 1e-3, "{}", s.phase(late));
        assert_eq!(TURN_SECS_F64 as f32, TURN_SECS);
        let before = s
            .epoch
            .checked_sub(Duration::from_secs(1))
            .unwrap_or(s.epoch);
        assert_eq!(s.phase(before), 0.0);
    }
}
