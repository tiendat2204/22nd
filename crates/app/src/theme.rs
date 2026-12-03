//! Palette (aliases of the design tokens) and fonts.

use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily};

pub use twenty2nd_ui::tokens::{
    COLOR_BG as BG, COLOR_DIM as DIM, COLOR_FAINT as FAINT, COLOR_FG as FG, COLOR_HATCH as HATCH,
    COLOR_RULE as HAIRLINE, COLOR_RULE_SOFT as RULE2, COLOR_RUNNING as GREEN,
    COLOR_SELECTED as SEL, COLOR_SURFACE as SURFACE, COLOR_WAITING as YELLOW,
};

/// Docked dialog bands and the open account picker sit on this, a step above `BG`
/// (context-a `.band`, `.pick`).
pub const PANEL: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0e);
/// A hovered sidebar row (context-a `.row.hov`).
pub const ROW_HOVER: Color32 = twenty2nd_ui::tokens::COLOR_HATCH_BASE;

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
    ctx.set_fonts(twenty2nd_ui::fonts::with_ui_fonts(fonts));
}

/// The design system's square, shadowless dark style (both themes).
pub fn install_style(ctx: &egui::Context) {
    twenty2nd_ui::style::apply(ctx);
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
    fn theme_aliases_tokens() {
        use twenty2nd_ui::tokens as t;
        assert_eq!(
            [BG, FG, DIM, FAINT, SURFACE, HAIRLINE, GREEN, YELLOW],
            [
                t::COLOR_BG,
                t::COLOR_FG,
                t::COLOR_DIM,
                t::COLOR_FAINT,
                t::COLOR_SURFACE,
                t::COLOR_RULE,
                t::COLOR_RUNNING,
                t::COLOR_WAITING
            ]
        );
        assert_eq!(BG, Color32::from_rgb(0x09, 0x09, 0x0b));
        assert_eq!(HAIRLINE, Color32::from_rgb(0x27, 0x27, 0x2a));
    }

    /// The design system's families (Doto, Plex SemiBold, Lucide) sit on top of the app's
    /// Plex chain, so icons never fall back to a box.
    #[test]
    fn ui_fonts_are_installed() {
        let ctx = fonts_ctx(false);
        let icon = twenty2nd_ui::fonts::icon(14.0);
        let trash = twenty2nd_ui::icons::Icon::Trash2.char();
        assert!(ctx.fonts_mut(|f| f.has_glyph(&icon, trash)));
        assert!(ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::monospace(12.5), trash)));
        assert!(ctx.fonts_mut(|f| f.has_glyph(&twenty2nd_ui::fonts::title(), '2')));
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
