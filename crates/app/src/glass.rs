//! Interface style Glass (spec §9, call 9): a translucent sidebar and title row over the
//! platform's blurred desktop, panes opaque on top. Shipped only where the Task 8 spike passed
//! (`spikes/glass/README.md`); elsewhere the Settings row is hidden and nothing changes.
//!
//! [`GlassSync`] puts the effect on and takes it off once per change (never once per frame),
//! in two frames so no frame ever shows the desktop unblurred: on = effect, then the
//! transparent clear colour; off = opaque clear colour, then the effect removed (the spike's
//! probe saw one unblurred frame per toggle when both happened in one frame).

#[cfg(test)]
use std::cell::Cell;
#[cfg(not(test))]
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicU64;
#[cfg(any(not(test), target_os = "macos"))]
use std::sync::atomic::Ordering;

use twenty2nd_ui::theme::Theme;

/// `spikes/glass/README.md`, "Result": macOS PASS (macOS 27.0, Apple M4, 2026-12-05).
pub const PASSED_MACOS: bool = true;
/// `spikes/glass/README.md`, "Result": Windows not run, which counts as FAIL until the owner
/// runs the spike there and records the row.
pub const PASSED_WINDOWS: bool = false;

/// The least alpha of the Glass tint (the theme's `bg`); `twenty2nd_ui::style::glass_alpha`
/// raises it per theme so text stays >= 4.5:1 over any desktop (R6, ruling R10).
#[cfg_attr(not(test), allow(dead_code, reason = "the ui crate applies it"))]
pub const GLASS_TINT_ALPHA: u8 = twenty2nd_ui::style::GLASS_TINT_ALPHA;

/// Set once applying the effect failed (a Windows 10 machine, no Metal layer to raise): Glass
/// is then unavailable for the rest of the run (fail closed).
#[cfg(not(test))]
static FAILED: AtomicBool = AtomicBool::new(false);

// Tests run in parallel: each test thread gets its own flag, so one test's failure does not
// hide the row in another.
#[cfg(test)]
thread_local! {
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(not(test))]
fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

#[cfg(not(test))]
fn mark_failed() {
    FAILED.store(true, Ordering::Relaxed);
}

#[cfg(test)]
fn failed() -> bool {
    FAILED.with(Cell::get)
}

#[cfg(test)]
fn mark_failed() {
    FAILED.with(|f| f.set(true));
}

#[cfg(test)]
fn reset_failed() {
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
        theme.bg.to_normalized_gamma_f32()
    }
}

/// Whether the effect takes the dark look: the app's resolved theme (the saved scheme,
/// `TWENTY2ND_SCHEME`, Auto's system theme), never the system appearance alone.
pub fn glass_dark(theme: &Theme) -> bool {
    theme.dark
}

/// The AppKit appearance given to the effect view, so the material matches the app's scheme
/// (a Light scheme over a dark system, or the reverse) instead of the system's.
#[cfg_attr(
    not(any(test, target_os = "macos")),
    allow(dead_code, reason = "the effect view's appearance is macOS only")
)]
fn appearance_name(dark: bool) -> &'static str {
    if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    }
}

/// Why the effect could not be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyError {
    /// Glass cannot be shown on this machine.
    Unavailable,
    /// The effect is there but the window's new surface is not yet (macOS: no Metal layer to
    /// raise right after a surface was recreated): try again next frame.
    #[cfg_attr(
        not(any(test, target_os = "macos")),
        allow(dead_code, reason = "only the macOS Metal layer can be late")
    )]
    NotYet,
}

/// How many frames a re-apply waits for a recreated surface before Glass gives up.
const RETRY_FRAMES: u8 = 30;

/// The platform's blur under the window.
pub trait Vibrancy {
    /// Put the effect under the window in the `dark` or light look, or update the look when it
    /// is already there.
    fn apply(&mut self, frame: &eframe::Frame, dark: bool) -> Result<(), ApplyError>;
    /// Take the effect off.
    fn clear(&mut self, frame: &eframe::Frame);
    /// The window's drawing surface was replaced since the last check (a new window, a
    /// recreated wgpu surface): the effect has to be applied again. Cheap: called each frame
    /// while Glass is on, it reads two numbers.
    fn surface_changed(&mut self, _frame: &eframe::Frame) -> bool {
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
    pub fn sync(
        &mut self,
        frame: &eframe::Frame,
        want: bool,
        dark: bool,
        v: &mut dyn Vibrancy,
    ) -> bool {
        // After a failure this run stays Classic, whatever the caller asks.
        let want = want && !failed();
        let on = self.applied.is_some_and(|(on, _)| on);
        if want {
            let stale = on && (self.retries > 0 || v.surface_changed(frame));
            if self.applied != Some((true, dark)) || stale {
                match v.apply(frame, dark) {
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
                        v.clear(frame);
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
            v.clear(frame);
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

/// Counts wgpu surfaces dropped and created anew (`RecreateSurface`): each new surface brings a
/// new `CAMetalLayer`, which lands under the blur again.
#[cfg(target_os = "macos")]
static SURFACES_RECREATED: AtomicU64 = AtomicU64::new(0);

/// `options`' surface-status handler, also counting recreated surfaces for Glass.
pub fn watch_surfaces(options: &mut eframe::NativeOptions) {
    #[cfg(target_os = "macos")]
    {
        use eframe::egui_wgpu::SurfaceErrorAction;
        let inner = options.wgpu_options.on_surface_status.clone();
        options.wgpu_options.on_surface_status = std::sync::Arc::new(move |status| {
            let action = inner(status);
            if matches!(action, SurfaceErrorAction::RecreateSurface) {
                SURFACES_RECREATED.fetch_add(1, Ordering::Relaxed);
            }
            action
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = options;
}

/// The running platform's effect: macOS vibrancy (`NSVisualEffectView`), Windows 11 Mica.
#[derive(Debug, Default)]
pub struct PlatformVibrancy {
    /// The content view the effect was put in (a new one means a new window).
    #[cfg(target_os = "macos")]
    view: usize,
    /// `SURFACES_RECREATED` when last checked.
    #[cfg(target_os = "macos")]
    surfaces: u64,
    /// Checks left that report a change: the new surface is created in the paint after the
    /// frame that noticed it, so the layer is raised on that frame and the next.
    #[cfg(target_os = "macos")]
    again: u8,
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// window-vibrancy 0.8.1's tag on its effect view (`NS_VIEW_TAG_BLUR_VIEW`, private in
    /// `src/macos/vibrancy.rs`): how `clear_vibrancy` finds it, and how we do.
    const BLUR_VIEW_TAG: isize = 91376254;

    /// winit's content view.
    pub fn content_view(frame: &eframe::Frame) -> Option<*mut AnyObject> {
        let handle = frame.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr().cast()),
            _ => None,
        }
    }

    /// The effect view window-vibrancy put under `view`, if any.
    ///
    /// # Safety
    /// `view` is winit's live content view, on the main thread.
    pub unsafe fn effect_view(view: *mut AnyObject) -> *mut AnyObject {
        unsafe { objc2::msg_send![view, viewWithTag: BLUR_VIEW_TAG] }
    }

    /// Give the effect view the app's look (`NSAppearanceNameDarkAqua` / `…Aqua`): the
    /// material otherwise follows the system appearance.
    ///
    /// # Safety
    /// `effect` is the live effect view, on the main thread.
    pub unsafe fn set_appearance(effect: *mut AnyObject, dark: bool) -> bool {
        let Some(class) = AnyClass::get(c"NSAppearance") else {
            return false;
        };
        let name = objc2_foundation::NSString::from_str(super::appearance_name(dark));
        unsafe {
            let appearance: *mut AnyObject = objc2::msg_send![class, appearanceNamed: &*name];
            if appearance.is_null() {
                return false;
            }
            let () = objc2::msg_send![effect, setAppearance: appearance];
        }
        true
    }

    /// Put wgpu's Metal layer(s) above the effect view (spike finding: window-vibrancy adds
    /// its view to winit's content view, whose layer also holds wgpu's `CAMetalLayer` as a
    /// sublayer, so the effect lands on top and hides everything egui draws). AppKit does not
    /// manage that layer, so a raised `zPosition` holds through resize and full screen; a new
    /// surface's layer needs raising again. Returns how many layers were raised.
    ///
    /// # Safety
    /// `view` is winit's live content view, on the main thread.
    pub unsafe fn raise_metal_layers(view: *mut AnyObject) -> usize {
        let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
            return 0;
        };
        let mut raised = 0;
        unsafe {
            let layer: *mut AnyObject = objc2::msg_send![view, layer];
            if layer.is_null() {
                return 0;
            }
            let sublayers: *mut AnyObject = objc2::msg_send![layer, sublayers];
            if sublayers.is_null() {
                return 0;
            }
            let count: usize = objc2::msg_send![sublayers, count];
            for i in 0..count {
                let sub: *mut AnyObject = objc2::msg_send![sublayers, objectAtIndex: i];
                let is_metal: Bool = objc2::msg_send![sub, isKindOfClass: metal];
                if is_metal.as_bool() {
                    let () = objc2::msg_send![sub, setZPosition: 1.0f64];
                    raised += 1;
                }
            }
        }
        raised
    }
}

#[cfg(target_os = "macos")]
impl Vibrancy for PlatformVibrancy {
    fn apply(&mut self, frame: &eframe::Frame, dark: bool) -> Result<(), ApplyError> {
        use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial, NSVisualEffectState};
        let view = mac::content_view(frame).ok_or(ApplyError::Unavailable)?;
        // This apply covers the current window and surfaces: no re-apply for them later
        // (`again`, the follow-up for a surface being recreated, is left to run).
        self.view = view as usize;
        self.surfaces = SURFACES_RECREATED.load(Ordering::Relaxed);
        // SAFETY: `view` is winit's live content view and this runs on the main thread (from
        // `App::ui`); every message is an AppKit / Core Animation getter or setter.
        unsafe {
            let mut effect = mac::effect_view(view);
            let existed = !effect.is_null();
            if !existed {
                apply_vibrancy(
                    frame,
                    NSVisualEffectMaterial::Sidebar,
                    Some(NSVisualEffectState::FollowsWindowActiveState),
                    None,
                )
                .map_err(|_| ApplyError::Unavailable)?;
                effect = mac::effect_view(view);
            }
            if effect.is_null() || !mac::set_appearance(effect, dark) {
                let _ = window_vibrancy::clear_vibrancy(frame);
                return Err(ApplyError::Unavailable);
            }
            if mac::raise_metal_layers(view) == 0 {
                if existed {
                    // A recreated surface whose Metal layer is not attached yet: keep the
                    // effect and raise it on a later frame (review C2).
                    return Err(ApplyError::NotYet);
                }
                // Without the raise the blur hides everything: take it off again.
                let _ = window_vibrancy::clear_vibrancy(frame);
                return Err(ApplyError::Unavailable);
            }
        }
        Ok(())
    }

    fn clear(&mut self, frame: &eframe::Frame) {
        let _ = window_vibrancy::clear_vibrancy(frame);
    }

    fn surface_changed(&mut self, frame: &eframe::Frame) -> bool {
        let view = mac::content_view(frame).map_or(0, |v| v as usize);
        let surfaces = SURFACES_RECREATED.load(Ordering::Relaxed);
        if view != self.view || surfaces != self.surfaces {
            self.surfaces = surfaces;
            self.again = 1;
            return true;
        }
        if self.again > 0 {
            self.again -= 1;
            return true;
        }
        false
    }
}

/// Windows 11 Mica in the app's look. Windows 10 has no Mica: `apply_mica` fails and the app
/// stays Classic (spec P6, ruling R9: not Acrylic). Gated off while `PASSED_WINDOWS` is false;
/// when the spike passes there, the DX12 swapchain also needs an alpha mode (README "Windows").
#[cfg(windows)]
impl Vibrancy for PlatformVibrancy {
    fn apply(&mut self, frame: &eframe::Frame, dark: bool) -> Result<(), ApplyError> {
        window_vibrancy::apply_mica(frame, Some(dark)).map_err(|_| ApplyError::Unavailable)
    }

    fn clear(&mut self, frame: &eframe::Frame) {
        let _ = window_vibrancy::clear_mica(frame);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
impl Vibrancy for PlatformVibrancy {
    fn apply(&mut self, _frame: &eframe::Frame, _dark: bool) -> Result<(), ApplyError> {
        Err(ApplyError::Unavailable)
    }

    fn clear(&mut self, _frame: &eframe::Frame) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use twenty2nd_ui::theme::{dark, light, resolve_with, Scheme};
    use twenty2nd_ui::themes::ThemePair;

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
        fn apply(&mut self, _frame: &eframe::Frame, dark: bool) -> Result<(), ApplyError> {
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
        fn clear(&mut self, _frame: &eframe::Frame) {
            self.clears += 1;
        }
        fn surface_changed(&mut self, _frame: &eframe::Frame) -> bool {
            if self.surface_changes > 0 {
                self.surface_changes -= 1;
                true
            } else {
                false
            }
        }
    }

    #[test]
    fn glass_supported_matches_the_spike() {
        const {
            assert!(PASSED_MACOS, "spikes/glass/README.md: macOS PASS");
            assert!(!PASSED_WINDOWS, "spikes/glass/README.md: Windows not run");
        }
        assert_eq!(GLASS_TINT_ALPHA, 140);
        reset_failed();
        #[cfg(target_os = "macos")]
        assert!(supported());
        #[cfg(not(target_os = "macos"))]
        assert!(!supported());
    }

    #[test]
    fn clear_color_opaque_in_classic() {
        for th in [dark(), light()] {
            let classic = clear_color(false, th);
            assert_eq!(classic, th.bg.to_normalized_gamma_f32());
            assert_eq!(classic[3], 1.0);
            assert_eq!(clear_color(true, th), [0.0; 4]);
        }
    }

    #[test]
    fn sync_applies_once_per_change() {
        let frame = eframe::Frame::_new_kittest();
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
        let frame = eframe::Frame::_new_kittest();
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
        let frame = eframe::Frame::_new_kittest();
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
    fn runtime_failure_hides_the_row() {
        use crate::settings_window::interface::tests::{texts, Fx};
        reset_failed();
        let frame = eframe::Frame::_new_kittest();
        let mut v = Fake {
            fail: true,
            ..Fake::default()
        };
        let mut sync = GlassSync::default();
        for _ in 0..5 {
            sync.sync(&frame, true, true, &mut v);
        }
        assert!(!supported(), "an Err turns Glass off for the run");
        assert!(!sync.see_through(), "never see-through without the effect");
        assert!(v.applies.len() <= 1, "{:?}", v.applies);
        let mut fx = Fx::new(crate::settings_window::interface::show);
        let out = fx.run(vec![]);
        assert!(!texts(&out).iter().any(|(t, _)| t == "Interface style"));
        reset_failed();
    }

    /// The effect view takes the app's resolved scheme (TWENTY2ND_SCHEME, the saved scheme,
    /// Auto's system theme), not the system's appearance.
    #[test]
    fn effect_appearance_follows_app_scheme() {
        assert_eq!(appearance_name(true), "NSAppearanceNameDarkAqua");
        assert_eq!(appearance_name(false), "NSAppearanceNameAqua");
        let pair = ThemePair::default();
        for (system, scheme, want_dark) in [
            (egui::Theme::Dark, Scheme::Light, false),
            (egui::Theme::Light, Scheme::Dark, true),
            (egui::Theme::Dark, Scheme::Auto, true),
            (egui::Theme::Light, Scheme::Auto, false),
        ] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            ctx.run_ui(input, |_| {}).textures_delta.clear();
            assert_eq!(glass_dark(resolve_with(&ctx, scheme, pair)), want_dark);
        }
        // The env override beats the saved scheme on its way to the theme.
        let saved = crate::settings::Settings {
            scheme: Scheme::Dark,
            ..Default::default()
        };
        let scheme = saved.prefs(Some(Scheme::Light)).scheme;
        let ctx = egui::Context::default();
        assert!(!glass_dark(resolve_with(&ctx, scheme, pair)));
    }
}
