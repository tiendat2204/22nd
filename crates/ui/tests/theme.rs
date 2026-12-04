use std::sync::Mutex;

use egui::Color32;
use twenty2nd_ui::theme::{self, Scheme};

#[test]
fn every_builtin_meets_contrast() {
    for t in [theme::dark(), theme::light()] {
        for bg in [t.bg, t.pane, t.card] {
            assert!(theme::contrast(t.fg, bg) >= 7.0, "{} fg", t.name);
            assert!(theme::contrast(t.dim, bg) >= 7.0, "{} dim", t.name);
            assert!(theme::contrast(t.faint, bg) >= 4.5, "{} faint", t.name);
        }
    }
}

/// Hatched (unknown, absent) badges carry `faint` or `dim` text on `hatch_base`; secondary and
/// ghost plates carry `fg`/`dim` on their hover and pressed shades.
#[test]
fn derived_backgrounds_keep_text_readable() {
    for t in [theme::dark(), theme::light()] {
        for (text, bg, what) in [
            (t.faint, t.hatch_base, "faint on hatch_base"),
            (t.dim, t.hatch_base, "dim on hatch_base"),
            (t.fg, t.secondary_hover, "fg on secondary_hover"),
            (t.dim, t.secondary_pressed, "dim on secondary_pressed"),
            (t.fg, t.surface, "fg on surface"),
            (t.fg, t.selection, "fg on selection"),
        ] {
            let ratio = theme::contrast(text, bg);
            assert!(ratio >= 4.5, "{} {what}: {ratio:.2}", t.name);
        }
        for fill in [
            t.primary_hover,
            t.primary_pressed,
            t.running,
            t.running_hover,
            t.running_pressed,
            t.waiting,
            t.waiting_hover,
            t.waiting_pressed,
        ] {
            let ratio = theme::contrast(t.ink_on(fill), fill);
            assert!(ratio >= 4.5, "{} ink on {fill:?}: {ratio:.2}", t.name);
        }
    }
}

/// R6: every text colour reads (>= 4.5:1) on every background it is drawn on, in both themes.
#[test]
fn every_text_colour_reads_on_every_background() {
    for t in [theme::dark(), theme::light()] {
        let texts = [
            ("fg", t.fg),
            ("dim", t.dim),
            ("faint", t.faint),
            ("running", t.running),
            ("waiting", t.waiting),
            ("error", t.error),
            ("accent_text", t.accent_text),
        ];
        let backgrounds = [
            ("bg", t.bg),
            ("pane", t.pane),
            ("card", t.card),
            ("surface", t.surface),
            ("selection", t.selection),
        ];
        for (text_name, text) in texts {
            for (bg_name, bg) in backgrounds {
                let ratio = theme::contrast(text, bg);
                assert!(
                    ratio >= 4.5,
                    "{} {text_name} on {bg_name}: {ratio:.2}",
                    t.name
                );
            }
        }
    }
}

#[test]
fn dark_matches_spec_values() {
    let t = theme::dark();
    assert_eq!(t.bg, Color32::from_rgb(0x0b, 0x0b, 0x0e));
    assert_eq!(t.accent, Color32::from_rgb(0x3b, 0x82, 0xf6));
    assert_eq!(t.waiting, Color32::from_rgb(0xfa, 0xcc, 0x15));
}

#[test]
fn contrast_of_black_on_white_is_21() {
    assert!((theme::contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
}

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

#[test]
fn scheme_defaults_to_auto() {
    assert_eq!(Scheme::default(), Scheme::Auto);
}
