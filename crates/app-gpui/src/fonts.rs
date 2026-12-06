//! The bundled fonts, registered with gpui's text system from `design`'s bytes.

use std::borrow::Cow;

use gpui::App;
use twenty2nd_design::fonts::{
    DOTO_TTF, LUCIDE_TTF, PLEX_MONO_BOLD_TTF, PLEX_MONO_TTF, SEMIBOLD_TTF,
};

/// IBM Plex Mono: Regular, Bold and SemiBold register under this one family.
pub const MONO: &str = "IBM Plex Mono";
/// The Lucide icon subset (patched with an "m" glyph, which gpui requires; see
/// `scripts/patch-lucide-m.py`).
pub const ICON: &str = twenty2nd_design::fonts::LUCIDE;
/// Doto Black (titles), by its typographic family name.
pub const DOTO: &str = "Doto";

/// Register Doto, Plex Mono Regular, Bold and SemiBold, and Lucide.
pub fn register(cx: &mut App) -> anyhow::Result<()> {
    cx.text_system().add_fonts(
        [
            DOTO_TTF,
            PLEX_MONO_TTF,
            PLEX_MONO_BOLD_TTF,
            SEMIBOLD_TTF,
            LUCIDE_TTF,
        ]
        .into_iter()
        .map(Cow::Borrowed)
        .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over the real macOS text system (CoreText), not the test platform's no-op one.
    #[test]
    fn bundled_fonts_load() {
        let text = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
        let cx =
            gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, text);
        cx.update(|cx| register(cx).expect("fonts register"));
        let names = cx.read(|cx| cx.text_system().all_font_names());
        for family in [ICON, MONO, DOTO] {
            assert!(
                names.iter().any(|n| n == family),
                "{family} missing from {} families",
                names.len()
            );
            // Resolving the family loads it: gpui skips fonts without an "m" glyph here and
            // falls back to another font.
            let (id, fallback) = cx.read(|cx| {
                let ts = cx.text_system();
                (
                    ts.resolve_font(&gpui::font(family)),
                    ts.resolve_font(&gpui::font("No Such Family 22nd")),
                )
            });
            assert_ne!(id, fallback, "{family} does not load");
        }
        cx.quit();
    }
}
