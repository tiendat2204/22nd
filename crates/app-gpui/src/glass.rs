//! Interface style Glass: the sidebar and the title row translucent over the blurred desktop,
//! the main column, panes and status line opaque. The state machine is core's
//! ([`GlassSync`]: once per change, the effect one frame before the see-through fills, and
//! the other way round when it goes; a failure latches Glass off for the run and hides the
//! Settings row). The platform side is [`MacVibrancy`] (spike 3: our own
//! `NSVisualEffectView`, material Sidebar, under gpui's view, with gpui's `Transparent`
//! window background); the shell takes it, and the Dock icon and badge sinks, from [`Desktop`],
//! which tests replace with fakes.
//!
//! Under Glass the chrome is the theme's `bg` at [`glass_alpha`] (168 in 22nd Dark, 140 in
//! Light), the alpha at which every UI text colour still reads over every measured material
//! ([`contrast_pairs`]).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Global, Window, WindowBackgroundAppearance};
pub use twenty2nd_core::glass::{
    clear_color, failed, glass_dark, supported, ApplyError, GlassSync, Vibrancy,
};
use twenty2nd_core::prefs::app_icon::IconSink;
pub use twenty2nd_design::glass::{glass_alpha, glass_backdrop, glass_materials};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use crate::app_icon::{BadgeSink, DockBadge, DockIcon, NoBadge, NoIcon};

/// The platform pieces the shell drives: the blur under the window, the Dock icon and the
/// Dock badge.
#[derive(Clone)]
pub struct Desktop {
    /// Makes the window's blur (one per shell).
    pub vibrancy: Rc<dyn Fn() -> Box<dyn Vibrancy<Surface = Window>>>,
    pub icon: Rc<RefCell<dyn IconSink<Ctx = ()>>>,
    /// Rex adopt (G2, X1g): where the Dock badge's count goes; the shell attaches it to the
    /// pump's [`crate::app_icon::Badge`] when it starts.
    pub badge: Rc<RefCell<dyn BadgeSink>>,
}

impl Global for Desktop {}

impl Desktop {
    /// AppKit's: [`MacVibrancy`] and the Dock.
    pub fn production() -> Desktop {
        Desktop {
            vibrancy: Rc::new(|| Box::new(MacVibrancy)),
            icon: Rc::new(RefCell::new(DockIcon)),
            badge: Rc::new(RefCell::new(DockBadge)),
        }
    }

    /// Nothing reaches AppKit: the effect "applies" without a view, no icon or badge is set.
    pub fn inert() -> Desktop {
        Desktop {
            vibrancy: Rc::new(|| Box::new(InertVibrancy)),
            icon: Rc::new(RefCell::new(NoIcon)),
            badge: Rc::new(RefCell::new(NoBadge)),
        }
    }

    /// The installed one; else the production desktop in the app and the inert one under
    /// `test-support`, so no test window ever reaches AppKit.
    pub fn current(cx: &App) -> Desktop {
        cx.try_global::<Desktop>().cloned().unwrap_or_else(|| {
            if cfg!(feature = "test-support") {
                Desktop::inert()
            } else {
                Desktop::production()
            }
        })
    }
}

/// macOS: the Sidebar-material effect view under gpui's view, and gpui's window background
/// see-through (`Transparent`) while it is there.
pub struct MacVibrancy;

impl Vibrancy for MacVibrancy {
    type Surface = Window;

    fn apply(&mut self, window: &Window, dark: bool) -> Result<(), ApplyError> {
        if !add_effect_view(window, dark) {
            return Err(ApplyError::Unavailable);
        }
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        Ok(())
    }

    fn clear(&mut self, window: &Window) {
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        remove_effect_view(window);
    }
}

#[cfg(target_os = "macos")]
use crate::glass_mac::{add_effect_view, remove_effect_view};

#[cfg(not(target_os = "macos"))]
fn add_effect_view(_: &Window, _: bool) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn remove_effect_view(_: &Window) {}

/// A window closed: let go of the effect view kept for it (macOS; nothing elsewhere). The
/// view is not reachable from a fake [`Desktop`], so this is covered by reading, not a test.
pub fn window_closed(id: gpui::WindowId) {
    #[cfg(target_os = "macos")]
    crate::glass_mac::release(id.as_u64());
    #[cfg(not(target_os = "macos"))]
    let _ = id;
}

/// Applies without touching the platform (tests without their own fake).
struct InertVibrancy;

impl Vibrancy for InertVibrancy {
    type Surface = Window;
    fn apply(&mut self, _: &Window, _: bool) -> Result<(), ApplyError> {
        Ok(())
    }
    fn clear(&mut self, _: &Window) {}
}

/// A window's Glass: core's [`GlassSync`] over a platform blur.
pub struct Glass<V: Vibrancy + ?Sized> {
    sync: GlassSync,
    vibrancy: Box<V>,
}

impl<V: Vibrancy + ?Sized> Glass<V> {
    pub fn new(vibrancy: Box<V>) -> Glass<V> {
        Glass {
            sync: GlassSync::default(),
            vibrancy,
        }
    }

    /// One frame's step: `wanted` is the owner's choice (gated here on [`supported`]), in
    /// `theme`'s look. Returns whether another frame is needed to finish (the caller asks for
    /// one); false once settled, so idle frames ask nothing of the platform.
    pub fn frame(&mut self, surface: &V::Surface, wanted: bool, theme: &Theme) -> bool {
        let dark = glass_dark(theme);
        let more = self
            .sync
            .sync(surface, wanted && supported(), dark, &mut *self.vibrancy);
        // A failure in this step turns `supported` off: settle against what is wanted now.
        more || !self.sync.settled(wanted && supported(), dark)
    }

    /// The chrome is translucent this frame (the effect is under it).
    pub fn see_through(&self) -> bool {
        self.sync.see_through()
    }
}

/// The sidebar's and title row's fill: the theme's `bg`, at [`glass_alpha`] while Glass shows.
pub fn chrome_fill(theme: &Theme, see_through: bool) -> Rgba {
    let bg = theme.bg;
    if see_through {
        Rgba::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), glass_alpha(theme))
    } else {
        bg
    }
}

/// Every text colour the sidebar and title row draw, over every backdrop Glass can give them
/// (the tint at [`glass_alpha`] over each measured material): (where, text, background).
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let alpha = glass_alpha(theme);
    let texts = [
        ("glass chrome fg", theme.fg),
        ("glass chrome dim", theme.dim),
        ("glass chrome faint", theme.faint),
        ("glass chrome running", theme.running),
        ("glass chrome waiting", theme.waiting),
        ("glass chrome error", theme.error),
        ("glass chrome accent text", theme.accent_text),
    ];
    let mut pairs = Vec::new();
    for &m in glass_materials(theme.dark) {
        let behind = glass_backdrop(theme, alpha, m);
        pairs.extend(texts.iter().map(|&(name, c)| (name, c, behind)));
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::glass::reset_failed;
    use twenty2nd_design::theme::{contrast, dark, light};

    /// Records what the sync asked for (`Surface = ()`, as in core).
    #[derive(Default)]
    struct Fake {
        applies: Vec<bool>,
        clears: usize,
        fail: bool,
    }

    impl Vibrancy for Fake {
        type Surface = ();
        fn apply(&mut self, _: &(), dark: bool) -> Result<(), ApplyError> {
            self.applies.push(dark);
            if self.fail {
                Err(ApplyError::Unavailable)
            } else {
                Ok(())
            }
        }
        fn clear(&mut self, _: &()) {
            self.clears += 1;
        }
    }

    #[test]
    fn sync_applies_once_per_change() {
        reset_failed();
        let mut g = Glass::new(Box::new(Fake::default()));
        // On: the effect, then see-through a frame later, then nothing more.
        assert!(g.frame(&(), true, dark()));
        assert!(!g.see_through(), "never see-through before the effect");
        assert!(g.frame(&(), true, dark()));
        assert!(g.see_through());
        for _ in 0..100 {
            assert!(!g.frame(&(), true, dark()), "settled: no frame asked");
        }
        assert_eq!(g.vibrancy.applies, [true]);
        // Scheme flip: once more, in the light look.
        while g.frame(&(), true, light()) {}
        for _ in 0..10 {
            g.frame(&(), true, light());
        }
        assert_eq!(g.vibrancy.applies, [true, false]);
        // Off: opaque first, then the effect off, once.
        assert!(g.frame(&(), false, light()));
        assert!(!g.see_through());
        assert_eq!(g.vibrancy.clears, 0, "the opaque frame comes first");
        while g.frame(&(), false, light()) {}
        for _ in 0..10 {
            assert!(!g.frame(&(), false, light()));
        }
        assert_eq!(g.vibrancy.clears, 1);
        assert_eq!(g.vibrancy.applies.len(), 2);
    }

    #[test]
    fn a_failure_latches_classic_and_settles() {
        reset_failed();
        let mut g = Glass::new(Box::new(Fake {
            fail: true,
            ..Fake::default()
        }));
        let mut frames = 0;
        while g.frame(&(), true, dark()) {
            frames += 1;
            assert!(frames < 10, "a failure settles");
        }
        assert!(failed() && !supported());
        assert!(!g.see_through());
        for _ in 0..10 {
            assert!(!g.frame(&(), true, dark()));
        }
        assert_eq!(g.vibrancy.applies.len(), 1, "tried once");
        reset_failed();
    }

    /// Spike 3 kept 22nd's alpha with the Sidebar material: 168 in Dark, 140 in Light.
    #[test]
    fn chrome_fill_is_bg_at_glass_alpha() {
        assert_eq!(glass_alpha(dark()), 168);
        assert_eq!(glass_alpha(light()), 140);
        for theme in [dark(), light()] {
            assert_eq!(chrome_fill(theme, false), theme.bg);
            let f = chrome_fill(theme, true);
            assert_eq!(f.a(), glass_alpha(theme));
            let bg = theme.bg;
            let want = Rgba::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), f.a());
            assert_eq!(f, want);
        }
    }

    #[test]
    fn glass_text_meets_4_5_over_alpha() {
        for theme in [dark(), light()] {
            let pairs = contrast_pairs(theme);
            assert_eq!(pairs.len(), 7 * glass_materials(theme.dark).len());
            for (name, text, bg) in pairs {
                let ratio = contrast(text, bg);
                assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
            }
        }
    }
}
