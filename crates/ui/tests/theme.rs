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

/// Every colour the daemon can resolve to from the terminal palette: default fg/bg, the 16
/// ANSI colours and the dim shade of each, as 22nd Dark defines them.
fn dark_slots() -> Vec<(theme::Rgb8, Color32)> {
    let d = theme::dark();
    let mut base = vec![d.term_fg, d.term_bg];
    base.extend(d.ansi);
    let dim = |c: Color32| {
        let f = |v: u8| (v as u16 * 2 / 3) as u8;
        Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
    };
    let all: Vec<Color32> = base
        .iter()
        .copied()
        .chain(base.iter().map(|&c| dim(c)))
        .collect();
    all.into_iter()
        .map(|c| (theme::Rgb8(c.r(), c.g(), c.b()), c))
        .collect()
}

#[test]
fn dark_theme_maps_colours_to_themselves() {
    for (rgb, c) in dark_slots() {
        assert_eq!(theme::dark().term_color(rgb), c, "{rgb:?}");
    }
}

#[test]
fn light_theme_remaps_default_bg_and_ansi() {
    let (d, l) = (theme::dark(), theme::light());
    let rgb = |c: Color32| theme::Rgb8(c.r(), c.g(), c.b());
    assert_eq!(l.term_color(rgb(d.term_bg)), l.term_bg);
    assert_eq!(l.term_color(rgb(d.term_fg)), l.term_fg);
    assert_eq!(l.term_color(rgb(d.ansi[3])), l.ansi[3]);
    // Dim shades follow the slot too: two thirds of light's colour.
    let dim = |c: Color32| {
        Color32::from_rgb(
            (c.r() as u16 * 2 / 3) as u8,
            (c.g() as u16 * 2 / 3) as u8,
            (c.b() as u16 * 2 / 3) as u8,
        )
    };
    let d3 = dim(d.ansi[3]);
    assert_eq!(l.term_color(rgb(d3)), dim(l.ansi[3]));
}

#[test]
fn truecolor_passes_through() {
    assert_eq!(
        theme::light().term_color(theme::Rgb8(1, 2, 3)),
        Color32::from_rgb(1, 2, 3)
    );
}

#[test]
fn light_ansi_readable_on_light_pane() {
    let l = theme::light();
    // The grid paints on `term_bg`. Slots 0, 7, 8 and 15 (black/white/greys) are exempt: they
    // are meant as backgrounds and neutrals, and the cell painter swaps in a readable ink
    // wherever text would vanish on its own background.
    for i in (1..=6).chain(9..=14) {
        let r = theme::contrast(l.ansi[i], l.term_bg);
        assert!(r >= 3.0, "ansi[{i}] on term_bg: {r:.2}");
    }
}

/// Terminal text and the selection fill it sits on, in both themes.
#[test]
fn terminal_text_reads_on_term_bg_and_selection() {
    for t in [theme::dark(), theme::light()] {
        for bg in [t.term_bg, t.selection] {
            let r = theme::contrast(t.term_fg, bg);
            assert!(r >= 7.0, "{} term_fg: {r:.2}", t.name);
        }
        assert!(theme::contrast(t.ink_on(t.waiting), t.waiting) >= 4.5);
    }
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
    assert_eq!((d.disabled_text, d.key_rule), (COLOR_G3, COLOR_KEY_RULE));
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
