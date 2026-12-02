//! Square egui style from tokens: no corner radius, no shadows, no widget outlines.

use egui::style::{Selection, WidgetVisuals};
use egui::{Color32, CornerRadius, Shadow, Stroke, TextStyle};

use crate::fonts;
use crate::tokens::{COLOR_BG, COLOR_DIM, COLOR_FG, COLOR_RULE, COLOR_SURFACE, FONT_BODY_SIZE};

/// A widget state: `fill` behind it, text and icons in `fg`, never a frame stroke.
fn widget(fill: Color32, fg: Color32) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::NONE,
        corner_radius: CornerRadius::ZERO,
        fg_stroke: Stroke::new(1.0, fg),
        expansion: 0.0,
    }
}

/// Dark, square visuals in the portfolio palette.
pub fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = COLOR_BG;
    v.window_fill = COLOR_BG;
    v.extreme_bg_color = COLOR_BG;
    v.faint_bg_color = COLOR_BG;
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.window_stroke = Stroke::new(1.0, COLOR_RULE);
    v.widgets.noninteractive = widget(COLOR_BG, COLOR_DIM);
    v.widgets.inactive = widget(COLOR_BG, COLOR_DIM);
    v.widgets.hovered = widget(COLOR_SURFACE, COLOR_FG);
    v.widgets.active = widget(COLOR_SURFACE, COLOR_FG);
    v.widgets.open = widget(COLOR_SURFACE, COLOR_FG);
    v.selection = Selection {
        bg_fill: Color32::from_rgba_unmultiplied(
            COLOR_FG.r(),
            COLOR_FG.g(),
            COLOR_FG.b(),
            51, // 20 %
        ),
        stroke: Stroke::new(1.0, COLOR_FG),
    };
    v.hyperlink_color = COLOR_FG;
    v.text_cursor.stroke = Stroke::new(2.0, COLOR_FG);
    v.text_cursor.blink = false;
    v
}

/// `base` with [`visuals`], token text styles, tight spacing and no animation.
pub fn style(mut base: egui::Style) -> egui::Style {
    base.visuals = visuals();
    for text_style in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace] {
        base.text_styles.insert(text_style, fonts::body());
    }
    base.text_styles
        .insert(TextStyle::Heading, fonts::strong(FONT_BODY_SIZE));
    base.text_styles.insert(TextStyle::Small, fonts::cap());
    base.spacing.item_spacing = egui::vec2(8.0, 6.0);
    base.spacing.button_padding = egui::vec2(8.0, 4.0);
    base.animation_time = 0.0;
    base
}

/// Install the style for both themes, so a system theme switch keeps it.
pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| *s = style(s.clone()));
}
