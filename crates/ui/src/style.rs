//! Square egui style from a theme: no corner radius, no shadows, no widget outlines.

use egui::style::{Selection, WidgetVisuals};
use egui::{Color32, CornerRadius, Shadow, Stroke, TextStyle};

use crate::fonts;
use crate::theme::Theme;
use crate::tokens::FONT_BODY_SIZE;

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

/// Square visuals in `theme`'s palette (light or dark per the theme).
pub fn visuals(theme: &Theme) -> egui::Visuals {
    let mut v = if theme.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = theme.bg;
    v.window_fill = theme.bg;
    v.extreme_bg_color = theme.bg;
    v.faint_bg_color = theme.bg;
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.window_stroke = Stroke::new(1.0, theme.rule);
    v.widgets.noninteractive = widget(theme.bg, theme.dim);
    v.widgets.inactive = widget(theme.bg, theme.dim);
    v.widgets.hovered = widget(theme.surface, theme.fg);
    v.widgets.active = widget(theme.surface, theme.fg);
    v.widgets.open = widget(theme.surface, theme.fg);
    v.selection = Selection {
        bg_fill: Color32::from_rgba_unmultiplied(
            theme.fg.r(),
            theme.fg.g(),
            theme.fg.b(),
            51, // 20 %
        ),
        stroke: Stroke::new(1.0, theme.fg),
    };
    v.hyperlink_color = theme.fg;
    v.text_cursor.stroke = Stroke::new(2.0, theme.fg);
    v.text_cursor.blink = false;
    v
}

/// `base` with [`visuals`] of `theme`, token text styles, tight spacing and no animation.
pub fn style(mut base: egui::Style, theme: &Theme) -> egui::Style {
    base.visuals = visuals(theme);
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

/// Install `theme`'s style for both egui themes, so a system theme switch keeps it.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    ctx.all_styles_mut(|s| *s = style(s.clone(), theme));
}

/// Glass: the alpha of the theme's `bg` over the blurred desktop in the sidebar and title row
/// (mockup `rgba(11,11,14,.55)`).
pub const GLASS_TINT_ALPHA: u8 = 140;

/// [`set_glass_tint`] with "Tint with theme" on.
pub fn set_glass(ctx: &egui::Context, theme: &Theme, on: bool) {
    set_glass_tint(ctx, theme, on, true);
}

/// Glass fills for `theme`: with `on`, `panel_fill` (the sidebar and title row) is the
/// theme's `bg` at [`GLASS_TINT_ALPHA`], or fully clear when `tint` is off ("Tint with theme",
/// the system material alone); off, it is `bg` again, as [`visuals`] has it.
///
/// `window_fill` stays opaque: egui draws menus, popups and windows with it, and they float
/// over the panes, which stay opaque in Glass.
///
/// Call once per frame after the theme is applied: it only restyles `ctx` when the theme, `on`
/// or `tint` changed.
pub fn set_glass_tint(ctx: &egui::Context, theme: &Theme, on: bool, tint: bool) {
    let alpha = match (on, tint) {
        (false, _) => 255,
        (true, true) => GLASS_TINT_ALPHA,
        (true, false) => 0,
    };
    let fill = Color32::from_rgba_unmultiplied(theme.bg.r(), theme.bg.g(), theme.bg.b(), alpha);
    let id = egui::Id::unique("twenty2nd_ui::style::glass");
    let key = (std::ptr::from_ref(theme) as usize, fill);
    if ctx.data(|d| d.get_temp::<(usize, Color32)>(id)) == Some(key)
        && ctx.global_style().visuals.panel_fill == fill
    {
        return;
    }
    ctx.all_styles_mut(|s| s.visuals.panel_fill = fill);
    ctx.data_mut(|d| d.insert_temp(id, key));
}
