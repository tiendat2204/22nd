//! The square egui style built from a theme.

use egui::{CornerRadius, Shadow, Stroke, TextStyle};
use twenty2nd_ui::fonts;
use twenty2nd_ui::style::{apply, style, visuals};
use twenty2nd_ui::theme::{dark, light};
use twenty2nd_ui::tokens::*;

fn all_widgets(v: &egui::Visuals) -> [&egui::style::WidgetVisuals; 5] {
    let w = &v.widgets;
    [
        &w.noninteractive,
        &w.inactive,
        &w.hovered,
        &w.active,
        &w.open,
    ]
}

#[test]
fn every_radius_is_zero() {
    for theme in [dark(), light()] {
        let v = visuals(theme);
        for w in all_widgets(&v) {
            assert_eq!(w.corner_radius, CornerRadius::ZERO);
            assert_eq!(w.expansion, 0.0);
        }
        assert_eq!(v.window_corner_radius, CornerRadius::ZERO);
        assert_eq!(v.menu_corner_radius, CornerRadius::ZERO);
    }
}

#[test]
fn no_shadows() {
    let v = visuals(dark());
    assert_eq!(v.window_shadow, Shadow::NONE);
    assert_eq!(v.popup_shadow, Shadow::NONE);
}

#[test]
fn no_widget_outlines() {
    for theme in [dark(), light()] {
        let v = visuals(theme);
        for w in all_widgets(&v) {
            assert_eq!(w.bg_stroke.width, 0.0);
        }
        assert_eq!(v.window_stroke, Stroke::new(1.0, theme.rule));
    }
}

#[test]
fn fills_match_theme() {
    for theme in [dark(), light()] {
        let v = visuals(theme);
        assert_eq!(v.dark_mode, theme.dark, "{}", theme.name);
        for fill in [
            v.panel_fill,
            v.window_fill,
            v.extreme_bg_color,
            v.faint_bg_color,
        ] {
            assert_eq!(fill, theme.bg);
        }
        let w = &v.widgets;
        for (state, fill, fg) in [
            (&w.noninteractive, theme.bg, theme.dim),
            (&w.inactive, theme.bg, theme.dim),
            (&w.hovered, theme.surface, theme.fg),
            (&w.active, theme.surface, theme.fg),
            (&w.open, theme.surface, theme.fg),
        ] {
            assert_eq!(state.bg_fill, fill);
            assert_eq!(state.weak_bg_fill, fill);
            assert_eq!(state.fg_stroke.color, fg);
        }
        let [r, g, b, _] = theme.fg.to_array();
        assert_eq!(
            v.selection.bg_fill,
            egui::Color32::from_rgba_unmultiplied(r, g, b, 51)
        );
        assert_eq!(v.selection.stroke.color, theme.fg);
        assert_eq!(v.hyperlink_color, theme.fg);
        assert_eq!(v.text_cursor.stroke, Stroke::new(2.0, theme.fg));
        assert!(!v.text_cursor.blink);
    }
}

#[test]
fn text_styles_use_tokens() {
    let s = style(egui::Style::default(), dark());
    for text_style in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace] {
        assert_eq!(s.text_styles[&text_style], fonts::body());
    }
    assert_eq!(
        s.text_styles[&TextStyle::Heading],
        fonts::strong(FONT_BODY_SIZE)
    );
    assert_eq!(s.text_styles[&TextStyle::Small], fonts::cap());
    assert_eq!(s.spacing.item_spacing, egui::vec2(8.0, 6.0));
    assert_eq!(s.spacing.button_padding, egui::vec2(8.0, 4.0));
    assert_eq!(s.animation_time, 0.0);
    assert_eq!(s.visuals, visuals(dark()));
}

#[test]
fn apply_sets_context_style() {
    let ctx = egui::Context::default();
    apply(&ctx, light());
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let s = ctx.style_of(theme);
        assert_eq!(s.visuals, visuals(light()), "{theme:?}");
        assert_eq!(s.text_styles[&TextStyle::Body], fonts::body());
    }
    assert_eq!(ctx.global_style().visuals, visuals(light()));
}

/// Glass: the sidebar/title fill is `bg` at the theme's safe alpha (never clear, also with
/// "Tint with theme" off), menus and windows stay opaque, and turning Glass off restores
/// Classic's fill.
#[test]
fn glass_fills() {
    use twenty2nd_ui::style::{glass_alpha, set_glass, GLASS_TINT_ALPHA};
    assert_eq!(GLASS_TINT_ALPHA, 140);
    let ctx = egui::Context::default();
    for theme in [dark(), light()] {
        apply(&ctx, theme);
        set_glass(&ctx, theme, true);
        let v = ctx.global_style().visuals.clone();
        let a = glass_alpha(theme);
        assert!(a >= GLASS_TINT_ALPHA, "{}: {a}", theme.name);
        assert_eq!(
            v.panel_fill,
            egui::Color32::from_rgba_unmultiplied(theme.bg.r(), theme.bg.g(), theme.bg.b(), a)
        );
        assert_eq!(v.window_fill, theme.bg, "menus and popups stay opaque");
        set_glass(&ctx, theme, false);
        assert_eq!(
            ctx.global_style().visuals,
            visuals(theme),
            "Classic unchanged"
        );
    }
}

/// R6 under Glass: every UI text colour of every built-in theme (and its untinted variant,
/// "Tint with theme" off) stays >= 4.5:1 on its tint at the chosen alpha, composited over the
/// measured material behind a white and a black desktop, active and inactive window.
#[test]
fn glass_text_readable_over_any_desktop() {
    use twenty2nd_ui::style::{glass_alpha, glass_backdrop, glass_materials};
    use twenty2nd_ui::theme::contrast;
    use twenty2nd_ui::themes::{builtins, untinted};
    for def in builtins() {
        for theme in [def.theme, untinted(def.theme)] {
            let a = glass_alpha(theme);
            for m in glass_materials(theme.dark) {
                let behind = glass_backdrop(theme, a, *m);
                for (name, c) in [
                    ("fg", theme.fg),
                    ("dim", theme.dim),
                    ("faint", theme.faint),
                    ("running", theme.running),
                    ("waiting", theme.waiting),
                    ("error", theme.error),
                    ("accent_text", theme.accent_text),
                ] {
                    let k = contrast(c, behind);
                    assert!(
                        k >= 4.5,
                        "{} {name} {k:.2} on {behind:?} (alpha {a}, material {m:?})",
                        theme.name
                    );
                }
            }
        }
    }
}

/// The material model reproduces the live measurements (macOS 27, see `glass_materials`):
/// 22nd Dark at alpha 140 over the white desktop read #333334, over black #19191a; 22nd Light
/// #f0f0f0 / #e7e7e7.
#[test]
fn glass_model_matches_measurements() {
    use twenty2nd_ui::style::{glass_backdrop, glass_materials};
    let near = |a: egui::Color32, b: egui::Color32| {
        (a.r() as i32 - b.r() as i32).abs() <= 2
            && (a.g() as i32 - b.g() as i32).abs() <= 2
            && (a.b() as i32 - b.b() as i32).abs() <= 2
    };
    let rgb = egui::Color32::from_rgb;
    let [black, white] = [glass_materials(true)[0], glass_materials(true)[2]];
    assert!(near(
        glass_backdrop(dark(), 140, white),
        rgb(0x33, 0x33, 0x34)
    ));
    assert!(near(
        glass_backdrop(dark(), 140, black),
        rgb(0x19, 0x19, 0x1a)
    ));
    let [lblack, lwhite] = [glass_materials(false)[0], glass_materials(false)[1]];
    assert!(near(
        glass_backdrop(light(), 140, lwhite),
        rgb(0xf0, 0xf0, 0xf0)
    ));
    assert!(near(
        glass_backdrop(light(), 140, lblack),
        rgb(0xe7, 0xe7, 0xe7)
    ));
}
