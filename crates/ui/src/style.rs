//! Square egui style from a theme: no corner radius, no shadows, no widget outlines.

use egui::style::{Selection, WidgetVisuals};
use egui::{Color32, CornerRadius, Shadow, Stroke, TextStyle};

use crate::fonts;
use crate::theme::{contrast, Theme};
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

/// Glass: the least alpha of the theme's `bg` over the blurred desktop in the sidebar and title
/// row (mockup `rgba(11,11,14,.55)`). [`glass_alpha`] raises it per theme until text reads.
pub const GLASS_TINT_ALPHA: u8 = 140;

/// macOS's `NSVisualEffectView` (material Sidebar) as the tint sees it, measured live on
/// macOS 27.0 (Apple M4, 1x displays, 2026-12-05; Task 9 report "fix round 1"): 22nd with the
/// tint at alpha 0 / 140 over a full-screen white or black window, pixels read from a screen
/// capture. Values are the effective material that reproduces those pixels with
/// [`glass_backdrop`] (gamma-space "over", which fit all measurements within 3 levels).
/// Dark appearance: black desktop #282828 (effective #2a2a2a), window inactive #323232, white
/// desktop #5c5c5c (effective #646464). Light appearance: black #cfcfd0 (effective #d0d0d0),
/// white #e4e4e4, inactive #ebebeb. White and black bound every desktop's lightness.
const MATERIALS_DARK: [Color32; 3] = [
    Color32::from_rgb(0x2a, 0x2a, 0x2a),
    Color32::from_rgb(0x32, 0x32, 0x32),
    Color32::from_rgb(0x64, 0x64, 0x64),
];
const MATERIALS_LIGHT: [Color32; 3] = [
    Color32::from_rgb(0xd0, 0xd0, 0xd0),
    Color32::from_rgb(0xe4, 0xe4, 0xe4),
    Color32::from_rgb(0xeb, 0xeb, 0xeb),
];

/// The material colours the blur can take behind a `dark` or light app (darkest first).
pub fn glass_materials(dark: bool) -> &'static [Color32] {
    if dark {
        &MATERIALS_DARK
    } else {
        &MATERIALS_LIGHT
    }
}

/// What shows behind sidebar text: `theme.bg` at `alpha` over `material`, blended per sRGB
/// channel as the window server composites the window.
pub fn glass_backdrop(theme: &Theme, alpha: u8, material: Color32) -> Color32 {
    let k = f32::from(alpha) / 255.0;
    let mix = |t: u8, m: u8| (k * f32::from(t) + (1.0 - k) * f32::from(m)).round() as u8;
    Color32::from_rgb(
        mix(theme.bg.r(), material.r()),
        mix(theme.bg.g(), material.g()),
        mix(theme.bg.b(), material.b()),
    )
}

/// The contrast [`glass_alpha`] aims for: R6's 4.5:1 plus room for the model's error (live, 22nd
/// Dark at the alpha that modelled 4.54:1 read one level lighter: 4.48:1).
const GLASS_TARGET_CONTRAST: f32 = 4.65;

/// The Glass tint's alpha for `theme`: the least alpha, from [`GLASS_TINT_ALPHA`] up, at which
/// every UI text colour stays >= [`GLASS_TARGET_CONTRAST`] (R6 with a margin) over every
/// measured material. Built-in and imported themes alike. Text already reads on the opaque
/// `bg` (`themes::correct`), so 255 always ends the search.
pub fn glass_alpha(theme: &Theme) -> u8 {
    let texts = [
        theme.fg,
        theme.dim,
        theme.faint,
        theme.running,
        theme.waiting,
        theme.error,
        theme.accent_text,
    ];
    (GLASS_TINT_ALPHA..=u8::MAX)
        .find(|&a| {
            glass_materials(theme.dark).iter().all(|&m| {
                let behind = glass_backdrop(theme, a, m);
                texts
                    .iter()
                    .all(|&c| contrast(c, behind) >= GLASS_TARGET_CONTRAST)
            })
        })
        .unwrap_or(u8::MAX)
}

/// Glass fills for `theme`: with `on`, `panel_fill` (the sidebar and title row) is the
/// theme's `bg` at [`glass_alpha`]; off, it is `bg` again, as [`visuals`] has it. "Tint with
/// theme" off needs nothing here: the theme is then 22nd Dark's or Light's chrome
/// (`themes::untinted`), at its own safe alpha (never clear: text must read on any desktop).
///
/// `window_fill` stays opaque: egui draws menus, popups and windows with it, and they float
/// over the panes, which stay opaque in Glass.
///
/// Call once per frame after the theme is applied: it only restyles `ctx` when the theme or
/// `on` changed.
pub fn set_glass(ctx: &egui::Context, theme: &Theme, on: bool) {
    let id = egui::Id::unique("twenty2nd_ui::style::glass");
    let key = (std::ptr::from_ref(theme) as usize, on);
    let style_bg = ctx.global_style().visuals.panel_fill;
    if let Some((k, fill)) = ctx.data(|d| d.get_temp::<((usize, bool), Color32)>(id)) {
        if k == key && fill == style_bg {
            return;
        }
    }
    let alpha = if on { glass_alpha(theme) } else { u8::MAX };
    let fill = Color32::from_rgba_unmultiplied(theme.bg.r(), theme.bg.g(), theme.bg.b(), alpha);
    ctx.all_styles_mut(|s| s.visuals.panel_fill = fill);
    ctx.data_mut(|d| d.insert_temp(id, (key, fill)));
}
