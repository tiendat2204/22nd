//! The egui side of the themes: applying one to a context, and the `Color32` mirror of the
//! design themes.

use std::sync::Mutex;

use egui::Color32;
use twenty2nd_ui::color::c32;
use twenty2nd_ui::theme::{self, Scheme};
use twenty2nd_ui::themes::{self, ThemePair};

/// Serialises the tests in this file that change the process-wide theme.
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn apply_dark_and_light_switch_t() {
    let ctx = egui::Context::default();
    assert_eq!(theme::resolve(&ctx, Scheme::Light).name, "22nd Light");
    assert_eq!(theme::resolve(&ctx, Scheme::Dark).name, "22nd Dark");

    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    theme::apply(&ctx, Scheme::Light);
    assert_eq!(theme::t().name, "22nd Light");
    assert!(!ctx.global_style().visuals.dark_mode);
    assert_eq!(ctx.global_style().visuals.panel_fill, theme::light().bg);
    theme::apply(&ctx, Scheme::Dark);
    assert_eq!(theme::t().name, "22nd Dark");
    assert!(ctx.global_style().visuals.dark_mode);
    assert_eq!(ctx.global_style().visuals.panel_fill, theme::dark().bg);
}

#[test]
fn auto_follows_system_theme() {
    let ctx = egui::Context::default();
    assert!(theme::resolve(&ctx, Scheme::Auto).dark, "dark when unknown");
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    assert!(!theme::resolve(&ctx, Scheme::Auto).dark);
}

/// `tint` (premultiplied) painted over the opaque `under`.
fn over(tint: Color32, under: Color32) -> Color32 {
    let keep = 255 - tint.a() as u16;
    let mix = |t: u8, u: u8| (t as u16 + (u as u16 * keep + 127) / 255).min(255) as u8;
    Color32::from_rgb(
        mix(tint.r(), under.r()),
        mix(tint.g(), under.g()),
        mix(tint.b(), under.b()),
    )
}

/// Disabled text is its own colour, never `dim`; in Light it is lighter than `dim` and still
/// >= 3:1 on the backgrounds (disabled text is exempt from 4.5). Dark keeps sheet-a's g3.
#[test]
fn disabled_text_differs_from_dim() {
    use twenty2nd_ui::plate::{plate_look_in, PlateState, Variant};
    use twenty2nd_ui::tokens::{COLOR_G3, COLOR_KEY_RULE};
    for t in [theme::dark(), theme::light()] {
        assert_ne!(t.disabled_text, t.dim, "{}", t.name);
        let ghost = plate_look_in(t, Variant::Ghost, PlateState::Disabled);
        assert_eq!(ghost.text, t.disabled_text, "{}", t.name);
        let primary = plate_look_in(t, Variant::Primary, PlateState::Default);
        assert_eq!(primary.key_rule, t.key_rule, "{}", t.name);
    }
    let d = theme::dark();
    assert_eq!(
        (d.disabled_text, d.key_rule),
        (c32(COLOR_G3), c32(COLOR_KEY_RULE))
    );
    let l = theme::light();
    assert!(theme::contrast(l.disabled_text, l.bg) < theme::contrast(l.dim, l.bg));
    for bg in [l.bg, l.pane, l.card] {
        let ratio = theme::contrast(l.disabled_text, bg);
        assert!(ratio >= 3.0, "light disabled: {ratio:.2}");
    }
    // The key rule shows on Light's filled plates (primary, success, warning).
    for fill in [l.fg, l.running, l.waiting] {
        let ratio = theme::contrast(over(l.key_rule, fill), fill);
        assert!(ratio >= 1.5, "light key rule on {fill:?}: {ratio:.2}");
    }
}

#[test]
fn apply_with_switches_theme() {
    let ctx = egui::Context::default();
    let moss = themes::find("moss").unwrap();
    let mint = themes::find("mint").unwrap();
    let pair = ThemePair {
        dark: moss,
        light: mint,
    };
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    theme::apply_with(&ctx, Scheme::Dark, pair);
    assert_eq!(theme::t().name, "Moss");
    assert_eq!(ctx.global_style().visuals.panel_fill, c32(moss.bg));
    theme::apply_with(&ctx, Scheme::Light, pair);
    assert_eq!(theme::t().name, "Mint");
    assert_eq!(ctx.global_style().visuals.panel_fill, c32(mint.bg));
    assert!(std::ptr::eq(
        theme::resolve_with(&ctx, Scheme::Dark, pair),
        theme::egui_of(moss)
    ));
    // Back to the defaults for the other tests.
    theme::apply(&ctx, Scheme::Dark);
}

/// Review Focus 2: the mirror of design's current theme is a stable `&'static`, the same
/// pointer as [`theme::dark`]/[`theme::light`]; a theme registered after start shows up in the
/// next `t()`; switching back returns the pointers of the first time.
#[test]
fn egui_mirror_is_stable_and_follows_switch() {
    use twenty2nd_design::theme as design;
    let ctx = egui::Context::default();
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    design::set_current(design::dark());
    assert!(std::ptr::eq(theme::t(), theme::dark()));
    assert!(std::ptr::eq(theme::t().src, design::dark()));
    assert!(std::ptr::eq(theme::t(), theme::t()), "no rebuild per call");

    let seed = themes::builtin_seeds()[1].1.clone();
    let imported = themes::register_imported("mirror-test", themes::derive(&seed));
    design::set_current(imported);
    let mirror = theme::t();
    assert!(std::ptr::eq(mirror.src, imported));
    assert_eq!(mirror.name, imported.name);
    assert_eq!(mirror.bg, c32(imported.bg));
    assert!(std::ptr::eq(theme::egui_of(imported), mirror));
    // Re-imported under the same id: a new design theme, so a new mirror.
    let again = themes::register_imported("mirror-test", themes::derive(&seed));
    design::set_current(again);
    assert!(!std::ptr::eq(theme::t(), mirror));
    assert!(std::ptr::eq(theme::t().src, again));

    theme::apply(&ctx, Scheme::Light);
    let light1 = theme::t();
    theme::apply(&ctx, Scheme::Dark);
    let dark1 = theme::t();
    theme::apply(&ctx, Scheme::Light);
    let light2 = theme::t();
    assert!(std::ptr::eq(light1, light2));
    assert!(std::ptr::eq(light1, theme::light()));
    assert!(std::ptr::eq(dark1, theme::dark()));
    // Back to the defaults for the other tests.
    theme::apply(&ctx, Scheme::Dark);
}
