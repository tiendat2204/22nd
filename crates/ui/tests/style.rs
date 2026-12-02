//! The square egui style built from tokens.

use egui::{CornerRadius, Shadow, Stroke, TextStyle};
use twenty2nd_ui::fonts;
use twenty2nd_ui::style::{apply, style, visuals};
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
    let v = visuals();
    for w in all_widgets(&v) {
        assert_eq!(w.corner_radius, CornerRadius::ZERO);
        assert_eq!(w.expansion, 0.0);
    }
    assert_eq!(v.window_corner_radius, CornerRadius::ZERO);
    assert_eq!(v.menu_corner_radius, CornerRadius::ZERO);
}

#[test]
fn no_shadows() {
    let v = visuals();
    assert_eq!(v.window_shadow, Shadow::NONE);
    assert_eq!(v.popup_shadow, Shadow::NONE);
}

#[test]
fn no_widget_outlines() {
    let v = visuals();
    for w in all_widgets(&v) {
        assert_eq!(w.bg_stroke.width, 0.0);
    }
    assert_eq!(v.window_stroke, Stroke::new(1.0, COLOR_RULE));
}

#[test]
fn fills_match_tokens() {
    let v = visuals();
    assert!(v.dark_mode);
    for fill in [
        v.panel_fill,
        v.window_fill,
        v.extreme_bg_color,
        v.faint_bg_color,
    ] {
        assert_eq!(fill, COLOR_BG);
    }
    let w = &v.widgets;
    for (state, fill, fg) in [
        (&w.noninteractive, COLOR_BG, COLOR_DIM),
        (&w.inactive, COLOR_BG, COLOR_DIM),
        (&w.hovered, COLOR_SURFACE, COLOR_FG),
        (&w.active, COLOR_SURFACE, COLOR_FG),
        (&w.open, COLOR_SURFACE, COLOR_FG),
    ] {
        assert_eq!(state.bg_fill, fill);
        assert_eq!(state.weak_bg_fill, fill);
        assert_eq!(state.fg_stroke.color, fg);
    }
    assert_eq!(
        v.selection.bg_fill,
        egui::Color32::from_rgba_unmultiplied(0xfa, 0xfa, 0xfa, 51)
    );
    assert_eq!(v.selection.stroke.color, COLOR_FG);
    assert_eq!(v.hyperlink_color, COLOR_FG);
    assert_eq!(v.text_cursor.stroke, Stroke::new(2.0, COLOR_FG));
    assert!(!v.text_cursor.blink);
}

#[test]
fn text_styles_use_tokens() {
    let s = style(egui::Style::default());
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
    assert_eq!(s.visuals, visuals());
}

#[test]
fn apply_sets_context_style() {
    let ctx = egui::Context::default();
    apply(&ctx);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let s = ctx.style_of(theme);
        assert_eq!(s.visuals, visuals(), "{theme:?}");
        assert_eq!(s.text_styles[&TextStyle::Body], fonts::body());
    }
    assert_eq!(ctx.global_style().visuals, visuals());
}
