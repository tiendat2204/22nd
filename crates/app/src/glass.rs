//! Interface style Glass (spec §9, call 9): a translucent sidebar and title row over the
//! platform's blurred desktop, panes opaque on top. Shipped only where the Task 8 spike passed
//! (`spikes/glass/README.md`); elsewhere the Settings row is hidden and nothing changes.
//!
//! [`GlassSync`] puts the effect on and takes it off once per change (never once per frame),
//! in two frames so no frame ever shows the desktop unblurred: on = effect, then the
//! transparent clear colour; off = opaque clear colour, then the effect removed (the spike's
//! probe saw one unblurred frame per toggle when both happened in one frame).

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};

pub use twenty2nd_core::glass::{
    clear_color, glass_dark, supported, ApplyError, GlassSync, Vibrancy,
};

/// The least alpha of the Glass tint (the theme's `bg`); `twenty2nd_ui::style::glass_alpha`
/// raises it per theme so text stays >= 4.5:1 over any desktop (R6, ruling R10).
#[cfg_attr(not(test), allow(dead_code, reason = "the ui crate applies it"))]
pub const GLASS_TINT_ALPHA: u8 = twenty2nd_ui::style::GLASS_TINT_ALPHA;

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
    type Surface = eframe::Frame;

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
    type Surface = eframe::Frame;

    fn apply(&mut self, frame: &eframe::Frame, dark: bool) -> Result<(), ApplyError> {
        window_vibrancy::apply_mica(frame, Some(dark)).map_err(|_| ApplyError::Unavailable)
    }

    fn clear(&mut self, frame: &eframe::Frame) {
        let _ = window_vibrancy::clear_mica(frame);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
impl Vibrancy for PlatformVibrancy {
    type Surface = eframe::Frame;

    fn apply(&mut self, _frame: &eframe::Frame, _dark: bool) -> Result<(), ApplyError> {
        Err(ApplyError::Unavailable)
    }

    fn clear(&mut self, _frame: &eframe::Frame) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use twenty2nd_core::glass::{reset_failed, PASSED_MACOS, PASSED_WINDOWS};
    use twenty2nd_ui::theme::{dark, light, resolve_with, Scheme};
    use twenty2nd_ui::themes::ThemePair;

    /// Fails every apply.
    struct Failing(usize);

    impl Vibrancy for Failing {
        type Surface = eframe::Frame;
        fn apply(&mut self, _frame: &eframe::Frame, _dark: bool) -> Result<(), ApplyError> {
            self.0 += 1;
            Err(ApplyError::Unavailable)
        }
        fn clear(&mut self, _frame: &eframe::Frame) {}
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
    fn clear_color_matches_egui_normalisation() {
        for th in [dark(), light()] {
            assert_eq!(clear_color(false, th.src), th.bg.to_normalized_gamma_f32());
            assert_eq!(clear_color(true, th.src), [0.0; 4]);
        }
    }

    #[test]
    fn runtime_failure_hides_the_row() {
        use crate::settings_window::interface::tests::{texts, Fx};
        reset_failed();
        let frame = eframe::Frame::_new_kittest();
        let mut v = Failing(0);
        let mut sync = GlassSync::default();
        for _ in 0..5 {
            sync.sync(&frame, true, true, &mut v);
        }
        assert!(!supported(), "an Err turns Glass off for the run");
        assert!(!sync.see_through(), "never see-through without the effect");
        assert!(v.0 <= 1, "{}", v.0);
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
            assert_eq!(glass_dark(resolve_with(&ctx, scheme, pair).src), want_dark);
        }
        // The env override beats the saved scheme on its way to the theme.
        let saved = crate::settings::Settings {
            scheme: Scheme::Dark,
            ..Default::default()
        };
        let scheme = saved.prefs(Some(Scheme::Light)).scheme;
        let ctx = egui::Context::default();
        assert!(!glass_dark(resolve_with(&ctx, scheme, pair).src));
    }
}
