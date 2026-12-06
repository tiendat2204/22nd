//! The runtime colour theme (read with [`t`], chosen each frame from a [`Scheme`]) and fonts.

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

pub use twenty2nd_ui::theme::{apply_with, t, Scheme};

/// The scheme named by `value` (`TWENTY2ND_SCHEME`): `light`, `dark` or `auto`, any case;
/// anything else, or nothing, names none.
pub fn scheme_override_from(value: Option<&str>) -> Option<Scheme> {
    match value.map(str::to_ascii_lowercase).as_deref() {
        Some("light") => Some(Scheme::Light),
        Some("dark") => Some(Scheme::Dark),
        Some("auto") => Some(Scheme::Auto),
        _ => None,
    }
}

/// `Some` only when `TWENTY2ND_SCHEME` is set to `light`, `dark` or `auto`: it then beats the
/// scheme saved in `settings.json` (tests and screenshots).
pub fn scheme_override() -> Option<Scheme> {
    scheme_override_from(std::env::var("TWENTY2ND_SCHEME").ok().as_deref())
}

/// Font family name for IBM Plex Mono Bold (regular Plex Mono is `FontFamily::Monospace`).
pub const MONO_BOLD: &str = "plex-mono-bold";

/// macOS fonts read at startup for symbols Plex lacks: Menlo has the dingbat spinners
/// (✢ ✶ ✻ ✽ ✗), Apple Symbols has ⎿, braille spinners and ⧉. Large CJK collections are left
/// to eframe's on-demand system font lookup, which memory-maps them instead of copying.
/// Text itself (Latin, Vietnamese included) never needs them: the bundled Plex faces cover it on
/// every platform.
#[cfg(not(windows))]
const MENLO: &str = "/System/Library/Fonts/Menlo.ttc";
#[cfg(not(windows))]
const APPLE_SYMBOLS: &str = "/System/Library/Fonts/Apple Symbols.ttf";
/// Windows' counterpart for the TUI symbols (dingbats, ⎿, braille, ⧉), under `%SystemRoot%`.
#[cfg(windows)]
const SEGOE_UI_SYMBOL: &str = "Fonts\\seguisym.ttf";

/// Named fonts appended, in order, to one family's fallback chain.
type Fallbacks = Vec<(String, FontData)>;

/// Fallback fonts read from disk for the regular and bold chains.
/// A file that cannot be read is skipped.
#[cfg(windows)]
fn system_fallbacks() -> (Fallbacks, Fallbacks) {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let path = std::path::Path::new(&root).join(SEGOE_UI_SYMBOL);
    let Ok(bytes) = std::fs::read(path) else {
        return (Vec::new(), Vec::new());
    };
    let data = FontData::from_blob(Arc::new(bytes), 0);
    (
        vec![("segoe-ui-symbol".to_owned(), data.clone())],
        vec![("segoe-ui-symbol".to_owned(), data)],
    )
}

/// Fallback fonts read from disk for the regular and bold chains.
/// A file that cannot be read is skipped.
#[cfg(not(windows))]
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
    ctx.set_fonts(font_definitions(system_fallbacks()));
}

/// The app's fonts: the bundled Plex faces first, then `fallbacks` (read from the system), then
/// egui's defaults, with the design system's families on top.
fn font_definitions((regular, bold_fallbacks): (Fallbacks, Fallbacks)) -> FontDefinitions {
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
    twenty2nd_ui::fonts::with_ui_fonts(fonts)
}

/// The design system's square, shadowless style in the current theme (both egui themes).
pub fn install_style(ctx: &egui::Context) {
    twenty2nd_ui::style::apply(ctx, t());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drift guard: 22nd Dark's terminal colours are the palette the daemon resolves cells to,
    /// and the theme's dim shade is the daemon's, slot by slot (the Light remap is keyed on them).
    #[test]
    fn dark_terminal_colours_match_the_daemon_palette() {
        use twenty2nd_term::palette;
        use twenty2nd_term::Rgb;
        use twenty2nd_ui::theme::{dark, dim_shade, light, Rgb8};
        let c = |r: Rgb| egui::Color32::from_rgb(r.0, r.1, r.2);
        let d = dark();
        assert_eq!(d.term_fg, c(palette::DEFAULT_FG));
        assert_eq!(d.term_bg, c(palette::DEFAULT_BG));
        for (i, &a) in palette::ANSI.iter().enumerate() {
            assert_eq!(d.ansi[i], c(a), "ansi {i}");
        }
        let slots = [palette::DEFAULT_FG, palette::DEFAULT_BG]
            .into_iter()
            .chain(palette::ANSI);
        let theirs = [light().term_fg, light().term_bg]
            .into_iter()
            .chain(light().ansi);
        for (i, (p, l)) in slots.zip(theirs).enumerate() {
            let dim = palette::dim(p);
            assert_eq!(dim_shade(c(p)), c(dim), "dim slot {i}");
            // The daemon's dim colour is in the remap: Light paints its own dim shade.
            assert_eq!(
                light().term_color(Rgb8(dim.0, dim.1, dim.2)),
                dim_shade(l),
                "dim slot {i} not remapped"
            );
        }
    }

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
    fn scheme_override_value() {
        assert_eq!(scheme_override_from(Some("light")), Some(Scheme::Light));
        assert_eq!(scheme_override_from(Some("LIGHT")), Some(Scheme::Light));
        assert_eq!(scheme_override_from(Some("Dark")), Some(Scheme::Dark));
        assert_eq!(scheme_override_from(Some("auto")), Some(Scheme::Auto));
        assert_eq!(scheme_override_from(Some("sepia")), None);
        assert_eq!(scheme_override_from(Some("")), None);
        assert_eq!(scheme_override_from(None), None);
    }

    /// Before any `apply` (and in every app test, which never picks another), the theme is
    /// 22nd Dark.
    #[test]
    fn default_theme_is_dark() {
        assert_eq!(t().name, "22nd Dark");
        assert_eq!(t().bg, egui::Color32::from_rgb(0x0b, 0x0b, 0x0e));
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

    /// Vietnamese (and the rest of the text) comes from the fonts bundled in the binary, in every
    /// family the app draws text with: no system fallback (Menlo on Mac, nothing comparable on
    /// Windows) is needed, so it renders the same on both platforms.
    #[test]
    fn vietnamese_renders_from_bundled_fonts_alone() {
        const VIETNAMESE: &str =
            "Tiếng Việt: ĂăÂâĐđÊêÔôƠơƯư ạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ \
                                  ẠẢẤẦẨẪẬẮẰẲẴẶẸẺẼẾỀỂỄỆỈỊỌỎỐỒỔỖỘỚỜỞỠỢỤỦỨỪỬỮỰỲỴỶỸ";
        let ctx = egui::Context::default();
        ctx.set_fonts(font_definitions((Vec::new(), Vec::new())));
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        // Every text style is one of these (`twenty2nd_ui::style`); Proportional is unused.
        let families = [
            FontFamily::Monospace,
            FontFamily::Name(MONO_BOLD.into()),
            FontFamily::Name(twenty2nd_ui::fonts::SEMIBOLD.into()),
            FontFamily::Name(twenty2nd_ui::fonts::DOTO.into()),
        ];
        for family in families {
            let font = egui::FontId::new(14.0, family.clone());
            let missing: String = VIETNAMESE
                .chars()
                .filter(|c| !c.is_whitespace())
                .filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&font, c)))
                .collect();
            assert!(missing.is_empty(), "{family:?} lacks {missing}");
        }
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
