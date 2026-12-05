use std::sync::Mutex;

use egui::Color32;
use twenty2nd_ui::theme::{self, Scheme, Theme};
use twenty2nd_ui::themes::{self, ThemePair};

fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Every built-in theme, 22nd Dark first.
fn all() -> impl Iterator<Item = &'static Theme> {
    themes::builtins().iter().map(|d| d.theme)
}

#[test]
fn every_builtin_meets_contrast() {
    for t in all() {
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
    for t in all() {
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
    for t in all() {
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
    for l in all().filter(|t| !t.dark) {
        light_ansi_readable(l);
    }
}

fn light_ansi_readable(l: &Theme) {
    // The grid paints on `term_bg`. Slots 0, 7, 8 and 15 (black/white/greys) are exempt: they
    // are meant as backgrounds and neutrals, and the cell painter swaps in a readable ink
    // wherever text would vanish on its own background.
    for i in (1..=6).chain(9..=14) {
        let r = theme::contrast(l.ansi[i], l.term_bg);
        assert!(r >= 3.0, "{} ansi[{i}] on term_bg: {r:.2}", l.name);
    }
}

/// Terminal text and the selection fill it sits on, in both themes.
#[test]
fn terminal_text_reads_on_term_bg_and_selection() {
    for t in all() {
        for bg in [t.term_bg, t.selection] {
            let r = theme::contrast(t.term_fg, bg);
            assert!(r >= 7.0, "{} term_fg: {r:.2}", t.name);
        }
        assert!(
            theme::contrast(t.ink_on(t.waiting), t.waiting) >= 4.5,
            "{} ink on waiting",
            t.name
        );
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

#[test]
fn builtin_ids_and_lists() {
    let b = themes::builtins();
    let ids: Vec<&str> = b.iter().map(|d| d.id).collect();
    assert_eq!(
        ids,
        [
            "22nd-dark",
            "high-contrast",
            "saigon-night",
            "moss",
            "amber",
            "22nd-light",
            "paper",
            "mint",
            "mist"
        ]
    );
    let names: Vec<&str> = b.iter().map(|d| d.theme.name).collect();
    assert_eq!(
        names,
        [
            "22nd Dark",
            "High Contrast",
            "Saigon Night",
            "Moss",
            "Amber",
            "22nd Light",
            "Paper",
            "Mint",
            "Mist"
        ]
    );
    for (i, d) in b.iter().enumerate() {
        assert_eq!(d.theme.dark, i < 5, "{}", d.id);
    }
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len());
    assert!(std::ptr::eq(b[0].theme, theme::dark()));
    assert!(std::ptr::eq(b[5].theme, theme::light()));
}

#[test]
fn builtins_need_no_correction() {
    for t in all() {
        let mut c = t.clone();
        themes::correct(&mut c);
        assert_eq!(&c, t, "{}", t.name);
    }
    // Ruling R6 (review C7): `derive` corrects, so the check above passes for any derived
    // theme. Compare each derived built-in's text colours with their uncorrected derivation
    // instead. The mockup cards do lean on the correction (faint and the status colours mostly
    // fail 4.5:1 on `surface` / `selection` as mixed), so the moved colours are pinned here:
    // a seed or mix change that moves another colour, or stops needing a move, fails.
    const MOVED: &[(&str, &[&str])] = &[
        ("high-contrast", &["faint", "error"]),
        ("saigon-night", &["faint", "error", "accent_text"]),
        ("moss", &["faint", "error"]),
        ("amber", &["faint", "error"]),
        (
            "paper",
            &["dim", "faint", "running", "waiting", "error", "accent_text"],
        ),
        (
            "mint",
            &["dim", "faint", "running", "waiting", "error", "accent_text"],
        ),
        (
            "mist",
            &["faint", "running", "waiting", "error", "accent_text"],
        ),
    ];
    let seeds = themes::builtin_seeds();
    assert_eq!(seeds.len(), MOVED.len());
    for ((id, seed), (moved_id, moved)) in seeds.into_iter().zip(MOVED) {
        assert_eq!(id, *moved_id);
        let built = themes::find(id).expect(id);
        let raw = themes::derive_uncorrected(&seed);
        let text = |t: &Theme| {
            [
                ("fg", t.fg),
                ("dim", t.dim),
                ("faint", t.faint),
                ("running", t.running),
                ("waiting", t.waiting),
                ("error", t.error),
                ("accent_text", t.accent_text),
            ]
        };
        for ((what, got), (_, want)) in text(built).into_iter().zip(text(&raw)) {
            if moved.contains(&what) {
                assert_ne!(got, want, "{id}: {what} no longer needs the correction");
            } else {
                assert_eq!(got, want, "{id}: {what} was corrected");
            }
        }
    }
}

#[test]
fn readable_moves_toward_white_on_dark() {
    assert_eq!(
        themes::readable(hex(0x555555), &[hex(0x1e1e1e)], 4.5),
        hex(0x888888)
    );
    assert_eq!(
        themes::readable(hex(0xffffff), &[hex(0x1e1e1e)], 7.0),
        hex(0xffffff)
    );
}

#[test]
fn readable_moves_toward_black_on_light() {
    assert_eq!(
        themes::readable(hex(0x999999), &[hex(0xffffff)], 4.5),
        hex(0x737373)
    );
}

#[test]
fn readable_stops_at_the_extreme() {
    assert_eq!(
        themes::readable(hex(0x808080), &[hex(0x777777)], 7.0),
        hex(0x000000)
    );
}

/// An imported theme with unreadable UI text: `derive` corrects it (exact values) and keeps
/// the terminal colours as given.
#[test]
fn derive_corrects_low_contrast_text() {
    let normal = [
        hex(0x333333),
        hex(0x993333),
        hex(0x339933),
        hex(0x999933),
        hex(0x333399),
        hex(0x993399),
        hex(0x339999),
        hex(0x999999),
    ];
    let seed = themes::ThemeSeed {
        name: "Murky",
        dark: None,
        bg: hex(0x1e1e1e),
        fg: hex(0x555555),
        accent: None,
        selection: None,
        ansi: themes::ansi16(normal, hex(0x555555), true),
    };
    let t = themes::derive(&seed);
    assert!(t.dark);
    // Terminal colours are never corrected.
    assert_eq!((t.term_fg, t.term_bg), (hex(0x555555), hex(0x1e1e1e)));
    assert_eq!(t.ansi, seed.ansi);
    // fg 0x555555 needs >= 7 on bg, pane and card: white mixed in until it does.
    assert_eq!(
        t.fg,
        themes::readable(hex(0x555555), &[t.bg, t.pane, t.card], 7.0)
    );
    assert_ne!(t.fg, hex(0x555555));
    for text in [t.fg, t.dim] {
        for bg in [t.bg, t.pane, t.card] {
            assert!(theme::contrast(text, bg) >= 7.0);
        }
    }
    for text in [
        t.fg,
        t.dim,
        t.faint,
        t.running,
        t.waiting,
        t.error,
        t.accent_text,
    ] {
        for bg in [t.bg, t.pane, t.card, t.surface, t.selection] {
            assert!(theme::contrast(text, bg) >= 4.5, "{text:?} on {bg:?}");
        }
    }
    // Chrome comes from the seed: 0x1e + (0x55 - 0x1e) * 0.03 = 31.65 -> 0x20; * 0.07 -> 0x22.
    assert_eq!(t.window, hex(0x202020));
    assert_eq!(t.pane, hex(0x222222));
}

#[test]
fn ansi16_brightens_on_dark_and_darkens_on_light() {
    let normal = [
        hex(0x000000),
        hex(0xc00000),
        hex(0x00c000),
        hex(0xc0c000),
        hex(0x0000c0),
        hex(0xc000c0),
        hex(0x00c0c0),
        hex(0xc0c0c0),
    ];
    let fg = hex(0xffffff);
    let a = themes::ansi16(normal, fg, true);
    assert_eq!(&a[..8], &normal);
    assert_eq!(a[15], fg);
    // 0xc0 + (0xff - 0xc0) * 0.25 = 207.75 -> 208; 0xff * 0.25 = 63.75 -> 64.
    assert_eq!(a[9], Color32::from_rgb(208, 64, 64));
    // 0x00 + 0xff * 0.35 = 89.25 -> 89.
    assert_eq!(a[8], Color32::from_rgb(89, 89, 89));
    let l = themes::ansi16(normal, hex(0x000000), false);
    // 0xc0 * 0.8 = 153.6 -> 154.
    assert_eq!(l[9], Color32::from_rgb(154, 0, 0));
}

#[test]
fn dark_or_light_by_background() {
    assert!(themes::is_dark_bg(hex(0x002b36)));
    assert!(!themes::is_dark_bg(hex(0xfdf6e3)));
}

#[test]
fn pair_falls_back_on_unknown_or_wrong_list_ids() {
    assert_eq!(
        themes::pair("nope", "22nd-dark", true),
        ThemePair::default()
    );
    let d = ThemePair::default();
    assert!(std::ptr::eq(d.dark, theme::dark()) && std::ptr::eq(d.light, theme::light()));
    let p = themes::pair("moss", "mint", true);
    assert!(std::ptr::eq(p.dark, themes::find("moss").unwrap()));
    assert!(std::ptr::eq(p.light, themes::find("mint").unwrap()));
    let u = themes::pair("moss", "22nd-light", false);
    assert!(std::ptr::eq(
        u.dark,
        themes::untinted(themes::find("moss").unwrap())
    ));
    assert!(std::ptr::eq(u.light, theme::light()));
}

#[test]
fn untinted_keeps_terminal_colours_and_base_chrome() {
    let moss = themes::find("moss").unwrap();
    let u = themes::untinted(moss);
    assert_eq!(u.window, theme::dark().window);
    assert_eq!(u.pane, theme::dark().pane);
    assert_eq!(
        (u.ansi, u.term_bg, u.term_fg),
        (moss.ansi, moss.term_bg, moss.term_fg)
    );
    assert_eq!(u.accent, moss.accent);
    assert!(std::ptr::eq(themes::untinted(moss), u), "cached");
    assert!(std::ptr::eq(themes::untinted(theme::dark()), theme::dark()));
    assert!(std::ptr::eq(
        themes::untinted(theme::light()),
        theme::light()
    ));
}

#[test]
fn register_imported_replaces_same_id() {
    let mut a = theme::dark().clone();
    a.name = "Imported";
    a.bg = hex(0x101010);
    let mut b = a.clone();
    b.bg = hex(0x202020);
    themes::register_imported("imported-test", a);
    let second = themes::register_imported("imported-test", b);
    let found = themes::find("imported-test").unwrap();
    assert!(std::ptr::eq(found, second));
    assert_eq!(found.bg, hex(0x202020));
    assert_eq!(themes::imported().len(), 1);
    assert_eq!(themes::imported()[0].id, "imported-test");
}

#[test]
fn inactive_dim_default_reads() {
    assert_eq!(theme::dark().inactive_dim, 0.55);
    assert_eq!(theme::light().inactive_dim, 0.62);
    for t in all() {
        let dimmed = theme::dim_toward(t.term_fg, t.pane_inactive, t.inactive_dim);
        let r = theme::contrast(dimmed, t.pane_inactive);
        assert!(
            r >= 4.5,
            "{} inactive_dim {}: {r:.2}",
            t.name,
            t.inactive_dim
        );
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
    assert_eq!(ctx.global_style().visuals.panel_fill, moss.bg);
    theme::apply_with(&ctx, Scheme::Light, pair);
    assert_eq!(theme::t().name, "Mint");
    assert_eq!(ctx.global_style().visuals.panel_fill, mint.bg);
    assert!(std::ptr::eq(
        theme::resolve_with(&ctx, Scheme::Dark, pair),
        moss
    ));
    // Back to the defaults for the other tests.
    theme::apply(&ctx, Scheme::Dark);
}
