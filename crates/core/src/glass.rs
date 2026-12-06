//! Interface style Glass (spec §9, call 9): a translucent sidebar and title row over the
//! platform's blurred desktop, panes opaque on top. Shipped only where the Task 8 spike passed
//! (`spikes/glass/README.md`); elsewhere the Settings row is hidden and nothing changes.
//!
//! [`GlassSync`] puts the effect on and takes it off once per change (never once per frame),
//! in two frames so no frame ever shows the desktop unblurred: on = effect, then the
//! transparent clear colour; off = opaque clear colour, then the effect removed (the spike's
//! probe saw one unblurred frame per toggle when both happened in one frame). The platform's
//! effect sits behind [`Vibrancy`]; each frontend implements it for its window type.

#[cfg(any(test, feature = "test-util"))]
use std::cell::Cell;
#[cfg(not(any(test, feature = "test-util")))]
use std::sync::atomic::{AtomicBool, Ordering};

use twenty2nd_design::theme::Theme;

/// `spikes/glass/README.md`, "Result": macOS PASS (macOS 27.0, Apple M4, 2026-12-05).
pub const PASSED_MACOS: bool = true;
/// `spikes/glass/README.md`, "Result": Windows not run, which counts as FAIL until the owner
/// runs the spike there and records the row.
pub const PASSED_WINDOWS: bool = false;

/// Set once applying the effect failed (a Windows 10 machine, no Metal layer to raise): Glass
/// is then unavailable for the rest of the run (fail closed).
#[cfg(not(any(test, feature = "test-util")))]
static FAILED: AtomicBool = AtomicBool::new(false);

// Tests run in parallel: each test thread gets its own flag, so one test's failure does not
// hide the row in another (also under `test-util`, for the frontends' tests).
#[cfg(any(test, feature = "test-util"))]
thread_local! {
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

/// Applying failed this run.
#[cfg(not(any(test, feature = "test-util")))]
pub fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

/// Latch the failure: Glass stays unavailable for the rest of the run.
#[cfg(not(any(test, feature = "test-util")))]
pub fn mark_failed() {
    FAILED.store(true, Ordering::Relaxed);
}

#[cfg(any(test, feature = "test-util"))]
pub fn failed() -> bool {
    FAILED.with(Cell::get)
}

#[cfg(any(test, feature = "test-util"))]
pub fn mark_failed() {
    FAILED.with(|f| f.set(true));
}

/// Forget a failure (tests only).
#[cfg(any(test, feature = "test-util"))]
pub fn reset_failed() {
    FAILED.with(|f| f.set(false));
}

/// This platform passed the spike and applying has not failed this run.
pub fn supported() -> bool {
    let passed = if cfg!(target_os = "macos") {
        PASSED_MACOS
    } else if cfg!(windows) {
        PASSED_WINDOWS
    } else {
        false
    };
    passed && !failed()
}

/// The window's clear colour: see-through while Glass shows, else the theme's opaque `bg`.
pub fn clear_color(glass_on: bool, theme: &Theme) -> [f32; 4] {
    if glass_on {
        [0.0; 4]
    } else {
        theme.bg.to_array().map(|c| f32::from(c) / 255.0)
    }
}

/// Whether the effect takes the dark look: the app's resolved theme (the saved scheme,
/// `TWENTY2ND_SCHEME`, Auto's system theme), never the system appearance alone.
pub fn glass_dark(theme: &Theme) -> bool {
    theme.dark
}

/// Why the effect could not be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyError {
    /// Glass cannot be shown on this machine.
    Unavailable,
    /// The effect is there but the window's new surface is not yet (macOS: no Metal layer to
    /// raise right after a surface was recreated): try again next frame.
    NotYet,
}

/// How many frames a re-apply waits for a recreated surface before Glass gives up.
pub const RETRY_FRAMES: u8 = 30;

/// The platform's blur under the window.
pub trait Vibrancy {
    /// The frontend's window (egui: `eframe::Frame`).
    type Surface: ?Sized;
    /// Put the effect under the window in the `dark` or light look, or update the look when it
    /// is already there.
    fn apply(&mut self, s: &Self::Surface, dark: bool) -> Result<(), ApplyError>;
    /// Take the effect off.
    fn clear(&mut self, s: &Self::Surface);
    /// The window's drawing surface was replaced since the last check (a new window, a
    /// recreated wgpu surface): the effect has to be applied again. Cheap: called each frame
    /// while Glass is on, it reads two numbers.
    fn surface_changed(&mut self, _s: &Self::Surface) -> bool {
        false
    }
}

/// Applies Glass once per change, never once per frame.
#[derive(Debug, Default)]
pub struct GlassSync {
    /// What the platform was last given: (effect on, dark look).
    applied: Option<(bool, bool)>,
    /// Whether frames clear to transparent. Changes one frame apart from the effect.
    see_through: bool,
    /// Frames a re-apply has waited for a recreated surface (review C2); 0 when none waits.
    retries: u8,
}

impl GlassSync {
    /// One step towards `want` (already `&& supported()`) in the `dark` look. Returns whether
    /// another frame is needed to finish (the caller asks for a repaint).
    pub fn sync<V: Vibrancy + ?Sized>(
        &mut self,
        surface: &V::Surface,
        want: bool,
        dark: bool,
        v: &mut V,
    ) -> bool {
        // After a failure this run stays Classic, whatever the caller asks.
        let want = want && !failed();
        let on = self.applied.is_some_and(|(on, _)| on);
        if want {
            let stale = on && (self.retries > 0 || v.surface_changed(surface));
            if self.applied != Some((true, dark)) || stale {
                match v.apply(surface, dark) {
                    Ok(()) => {
                        self.applied = Some((true, dark));
                        self.retries = 0;
                    }
                    // A re-apply while the recreated surface is not there yet: Glass stays
                    // on and tries again next frame, for a bounded number of frames.
                    Err(ApplyError::NotYet) if on && self.retries < RETRY_FRAMES => {
                        self.retries += 1;
                    }
                    Err(_) => {
                        self.retries = 0;
                        // Fail closed: opaque at once, the effect (if any) taken off, the
                        // Settings row hidden from now on.
                        mark_failed();
                        self.see_through = false;
                        v.clear(surface);
                        self.applied = Some((false, dark));
                    }
                }
                return true;
            }
            if !self.see_through {
                self.see_through = true;
                return true;
            }
            false
        } else if self.see_through {
            self.see_through = false;
            self.retries = 0;
            true
        } else if on {
            v.clear(surface);
            self.applied = Some((false, dark));
            true
        } else {
            false
        }
    }

    /// Nothing left to do for `want` in the `dark` look.
    pub fn settled(&self, want: bool, dark: bool) -> bool {
        if want {
            self.applied == Some((true, dark)) && self.see_through
        } else {
            !self.see_through && !self.applied.is_some_and(|(on, _)| on)
        }
    }

    /// Frames clear to transparent (the effect is under them).
    pub fn see_through(&self) -> bool {
        self.see_through
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{dark, light};

    /// Records what the sync asked for.
    #[derive(Default)]
    struct Fake {
        applies: Vec<bool>,
        clears: usize,
        fail: bool,
        /// The next this many applies find nothing to raise yet.
        not_yet: usize,
        surface_changes: usize,
    }

    impl Vibrancy for Fake {
        type Surface = ();
        fn apply(&mut self, _s: &(), dark: bool) -> Result<(), ApplyError> {
            self.applies.push(dark);
            if self.fail {
                Err(ApplyError::Unavailable)
            } else if self.not_yet > 0 {
                self.not_yet -= 1;
                Err(ApplyError::NotYet)
            } else {
                Ok(())
            }
        }
        fn clear(&mut self, _s: &()) {
            self.clears += 1;
        }
        fn surface_changed(&mut self, _s: &()) -> bool {
            if self.surface_changes > 0 {
                self.surface_changes -= 1;
                true
            } else {
                false
            }
        }
    }

    #[test]
    fn glass_spike_result() {
        const {
            assert!(PASSED_MACOS, "spikes/glass/README.md: macOS PASS");
            assert!(!PASSED_WINDOWS, "spikes/glass/README.md: Windows not run");
        }
        reset_failed();
        assert_eq!(supported(), cfg!(target_os = "macos"));
    }

    #[test]
    fn clear_color_opaque_in_classic() {
        for th in [dark(), light()] {
            let classic = clear_color(false, th);
            assert_eq!(classic, th.bg.to_array().map(|c| f32::from(c) / 255.0));
            assert_eq!(classic[3], 1.0);
            assert_eq!(clear_color(true, th), [0.0; 4]);
        }
    }

    #[test]
    fn sync_applies_once_per_change() {
        let frame = ();
        let mut v = Fake::default();
        let mut sync = GlassSync::default();
        // On: the effect first, the see-through clear one frame later.
        assert!(sync.sync(&frame, true, true, &mut v));
        assert_eq!(v.applies, [true]);
        assert!(
            !sync.see_through(),
            "never see-through before the effect is up"
        );
        assert!(sync.sync(&frame, true, true, &mut v));
        assert!(sync.see_through());
        for _ in 0..100 {
            assert!(!sync.sync(&frame, true, true, &mut v), "settled");
        }
        assert_eq!(v.applies, [true], "applied once in 100 frames");
        // The scheme flips (Auto): applied again in the new look, once.
        for _ in 0..100 {
            sync.sync(&frame, true, false, &mut v);
        }
        assert_eq!(v.applies, [true, false]);
        assert!(sync.see_through());
        // Classic: opaque first, the effect off one frame later, once.
        assert!(sync.sync(&frame, false, false, &mut v));
        assert!(!sync.see_through());
        assert_eq!(v.clears, 0, "the opaque frame comes before the effect goes");
        assert!(sync.sync(&frame, false, false, &mut v));
        for _ in 0..100 {
            assert!(!sync.sync(&frame, false, false, &mut v));
        }
        assert_eq!(v.clears, 1);
        assert_eq!(v.applies.len(), 2);
        // Classic from the start clears nothing.
        let mut v = Fake::default();
        let mut sync = GlassSync::default();
        for _ in 0..10 {
            assert!(!sync.sync(&frame, false, true, &mut v));
        }
        assert_eq!((v.applies.len(), v.clears), (0, 0));
        assert!(sync.settled(false, true));
        assert!(!sync.settled(true, true));
    }

    /// Review C2: a re-apply after a surface was recreated that finds no Metal layer yet is
    /// retried on the next frames; Glass stays on. Only a first apply that fails turns it off.
    #[test]
    fn reapply_not_ready_retries_and_keeps_glass() {
        reset_failed();
        let frame = ();
        let mut v = Fake::default();
        let mut sync = GlassSync::default();
        for _ in 0..3 {
            sync.sync(&frame, true, true, &mut v);
        }
        v.surface_changes = 1;
        v.not_yet = 2;
        assert!(
            sync.sync(&frame, true, true, &mut v),
            "not yet: another frame"
        );
        assert!(
            sync.sync(&frame, true, true, &mut v),
            "still not: another frame"
        );
        assert!(sync.sync(&frame, true, true, &mut v), "applied");
        assert!(!sync.sync(&frame, true, true, &mut v), "settled");
        assert_eq!(v.applies.len(), 4);
        assert!(!failed(), "Glass stays available");
        assert!(sync.see_through());
        assert_eq!(v.clears, 0);
        // A layer that never comes back gives up after a bounded number of frames (no
        // endless repaint) and fails closed.
        v.surface_changes = 1;
        v.not_yet = usize::MAX;
        let mut frames = 0;
        while sync.sync(&frame, true, true, &mut v) {
            frames += 1;
            assert!(frames < 1000, "retries forever");
        }
        assert!(failed());
        assert!(!sync.see_through());
        // A first apply that is not ready fails as before.
        reset_failed();
        let mut v = Fake {
            not_yet: 1,
            ..Default::default()
        };
        let mut sync = GlassSync::default();
        sync.sync(&frame, true, true, &mut v);
        assert!(failed());
        reset_failed();
    }

    /// A recreated surface (a new Metal layer under the blur) gets the effect again, and
    /// only then.
    #[test]
    fn surface_change_reapplies() {
        let frame = ();
        let mut v = Fake::default();
        let mut sync = GlassSync::default();
        for _ in 0..3 {
            sync.sync(&frame, true, true, &mut v);
        }
        assert_eq!(v.applies.len(), 1);
        v.surface_changes = 2;
        assert!(sync.sync(&frame, true, true, &mut v));
        assert!(sync.sync(&frame, true, true, &mut v));
        assert!(!sync.sync(&frame, true, true, &mut v));
        assert_eq!(v.applies.len(), 3);
        assert!(sync.see_through(), "the clear colour never flips back");
        // In Classic the surface does not matter.
        for _ in 0..3 {
            sync.sync(&frame, false, true, &mut v);
        }
        v.surface_changes = 1;
        assert!(!sync.sync(&frame, false, true, &mut v));
        assert_eq!(v.applies.len(), 3);
    }

    #[test]
    fn runtime_failure_latches() {
        reset_failed();
        let mut v = Fake {
            fail: true,
            ..Fake::default()
        };
        let mut sync = GlassSync::default();
        for _ in 0..5 {
            sync.sync(&(), true, true, &mut v);
        }
        assert!(!supported(), "an Err turns Glass off for the run");
        assert!(!sync.see_through(), "never see-through without the effect");
        assert!(v.applies.len() <= 1, "{:?}", v.applies);
        reset_failed();
    }

    #[test]
    fn glass_dark_is_the_themes() {
        assert!(glass_dark(dark()));
        assert!(!glass_dark(light()));
    }
}
