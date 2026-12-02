//! Portfolio palette and fonts.

use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily};

pub const BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0b);
pub const FG: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
pub const DIM: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xaa);
pub const FAINT: Color32 = Color32::from_rgb(0x71, 0x71, 0x7a);
pub const SURFACE: Color32 = Color32::from_rgb(0x27, 0x27, 0x2a);
/// Agent running (terminal palette green).
pub const GREEN: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);
/// Agent waiting on the user (terminal palette yellow).
pub const YELLOW: Color32 = Color32::from_rgb(0xfa, 0xcc, 0x15);
/// 1 px rules between regions.
pub const HAIRLINE: Color32 = SURFACE;
/// Rules between rows inside a group.
pub const RULE2: Color32 = Color32::from_rgb(0x18, 0x18, 0x1b);
/// Selected sidebar row and active tab background.
pub const SEL: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
/// Diagonal hatch lines in empty areas.
pub const HATCH: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x22);

/// Font family name for IBM Plex Mono Bold (regular Plex Mono is `FontFamily::Monospace`).
pub const MONO_BOLD: &str = "plex-mono-bold";

/// macOS fonts read at startup for symbols Plex lacks: Menlo has the dingbat spinners
/// (✢ ✶ ✻ ✽ ✗), Apple Symbols has ⎿, braille spinners and ⧉. Large CJK collections are left
/// to eframe's on-demand system font lookup, which memory-maps them instead of copying.
const MENLO: &str = "/System/Library/Fonts/Menlo.ttc";
const APPLE_SYMBOLS: &str = "/System/Library/Fonts/Apple Symbols.ttf";

/// Named fonts appended, in order, to one family's fallback chain.
type Fallbacks = Vec<(String, FontData)>;

/// Fallback fonts read from disk for the regular and bold chains.
/// A file that cannot be read is skipped.
fn system_fallbacks() -> (Fallbacks, Fallbacks) {
    let read = |path: &str| -> Option<Arc<Vec<u8>>> { std::fs::read(path).ok().map(Arc::new) };
    let (mut regular, mut bold) = (Vec::new(), Vec::new());
    if let Some(menlo) = read(MENLO) {
        // Face 0 is Menlo Regular, face 1 Menlo Bold; both share one copy of the file.
        regular.push(("menlo".to_owned(), FontData::from_blob(menlo.clone(), 0)));
        bold.push(("menlo-bold".to_owned(), FontData::from_blob(menlo, 1)));
    }
    if let Some(symbols) = read(APPLE_SYMBOLS) {
        let data = FontData::from_blob(symbols, 0);
        regular.push(("apple-symbols".to_owned(), data.clone()));
        bold.push(("apple-symbols".to_owned(), data));
    }
    (regular, bold)
}

/// Register IBM Plex Mono Regular as the monospace family and Plex Mono Bold as [`MONO_BOLD`],
/// each followed by Menlo and Apple Symbols (when present) and then egui's default monospace
/// fonts for glyphs Plex lacks.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "plex-mono".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        MONO_BOLD.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/IBMPlexMono-Bold.ttf"
        ))),
    );
    let defaults = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let (regular, bold_fallbacks) = system_fallbacks();
    let mut mono = vec!["plex-mono".to_owned()];
    let mut bold = vec![MONO_BOLD.to_owned()];
    for (chain, extra) in [(&mut mono, regular), (&mut bold, bold_fallbacks)] {
        for (name, data) in extra {
            chain.push(name.clone());
            fonts.font_data.insert(name, Arc::new(data));
        }
        chain.extend(defaults.iter().cloned());
    }
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts
        .families
        .insert(FontFamily::Name(MONO_BOLD.into()), bold);
    ctx.set_fonts(fonts);
}

/// Dark, square, monospace egui style for dialogs and menus.
pub fn install_style(ctx: &egui::Context) {
    use egui::{CornerRadius, FontId, Shadow, Stroke, TextStyle};
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = BG;
        v.faint_bg_color = SEL;
        v.window_stroke = Stroke::new(1.0, SURFACE);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.selection.bg_fill = SURFACE;
        v.selection.stroke = Stroke::new(1.0, FG);
        v.warn_fg_color = YELLOW;
        v.error_fg_color = YELLOW;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::ZERO;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, SURFACE);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, DIM);
        v.widgets.inactive.bg_fill = BG;
        v.widgets.inactive.weak_bg_fill = BG;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, SURFACE);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, DIM);
        v.widgets.hovered.bg_fill = SEL;
        v.widgets.hovered.weak_bg_fill = SEL;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, FAINT);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, FG);
        v.widgets.active.bg_fill = SURFACE;
        v.widgets.active.weak_bg_fill = SURFACE;
        v.widgets.active.bg_stroke = Stroke::new(1.0, FG);
        v.widgets.active.fg_stroke = Stroke::new(1.0, FG);
        style.text_styles = [
            (TextStyle::Small, FontId::monospace(10.0)),
            (TextStyle::Body, FontId::monospace(12.5)),
            (TextStyle::Button, FontId::monospace(12.5)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
            (TextStyle::Heading, FontId::monospace(16.0)),
        ]
        .into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Characters Claude Code and other TUIs draw that IBM Plex Mono and egui's bundled fonts lack.
    const TUI_GLYPHS: &[char] = &['⎿', '✢', '✶', '✻', '✽', '✗', '⠋', '⧉', '中'];

    fn fonts_ctx(system: bool) -> egui::Context {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        if system {
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        }
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        ctx
    }

    fn missing(ctx: &egui::Context, family: FontFamily) -> Vec<char> {
        let font = egui::FontId::new(14.0, family);
        TUI_GLYPHS
            .iter()
            .copied()
            .filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&font, c)))
            .collect()
    }

    #[test]
    fn tui_glyphs_render_without_system_lookup() {
        let ctx = fonts_ctx(false);
        assert_eq!(missing(&ctx, FontFamily::Monospace), vec!['中']);
        assert_eq!(
            missing(&ctx, FontFamily::Name(MONO_BOLD.into())),
            vec!['中']
        );
    }

    /// eframe's default `system_fonts` feature finds the rest on demand (CJK via a memory-mapped
    /// system font), so nothing in the list is left without a glyph.
    #[test]
    fn system_provider_covers_cjk() {
        let ctx = fonts_ctx(true);
        assert!(missing(&ctx, FontFamily::Monospace).is_empty());
        assert!(missing(&ctx, FontFamily::Name(MONO_BOLD.into())).is_empty());
    }
}
