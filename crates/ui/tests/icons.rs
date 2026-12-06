//! The Lucide subset: one typed `Icon` per glyph, registered as a fallback of every family.

use std::collections::BTreeSet;

use egui::{FontDefinitions, FontFamily, FontId};
use twenty2nd_ui::fonts::{self, with_ui_fonts, DOTO, LUCIDE, SEMIBOLD};
use twenty2nd_ui::icons::Icon;

fn ctx_with(defs: FontDefinitions) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(defs);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    ctx
}

/// The font in `family`'s chain that egui picks for `c` (the first one that has it).
fn resolving_font(
    ctx: &egui::Context,
    defs: &FontDefinitions,
    family: &FontFamily,
    c: char,
) -> Option<String> {
    let names = ctx.fonts_mut(|f| f.characters(family).get(&c).cloned())?;
    defs.families[family]
        .iter()
        .find(|font| names.contains(font))
        .cloned()
}

#[test]
fn subset_font_holds_exactly_the_icons() {
    let defs = with_ui_fonts(FontDefinitions::default());
    let ctx = ctx_with(defs);
    let family = FontFamily::Name(LUCIDE.into());
    let covered: BTreeSet<char> =
        ctx.fonts_mut(|f| f.characters(&family).keys().copied().collect());
    let mut expected: BTreeSet<char> = Icon::ALL.iter().map(|i| i.char()).collect();
    // `scripts/patch-lucide-m.py` maps "m" to glyph 1 (gpui skips fonts without "m"); Lucide is
    // only ever a fallback behind fonts with their own "m", so egui never draws it.
    expected.insert('m');
    assert_eq!(covered, expected);
}

#[test]
fn icons_resolve_to_lucide_in_every_family() {
    let defs = with_ui_fonts(plex_defs());
    let ctx = ctx_with(defs.clone());
    for family in [
        FontFamily::Monospace,
        FontFamily::Proportional,
        FontFamily::Name(DOTO.into()),
        FontFamily::Name(SEMIBOLD.into()),
        FontFamily::Name(LUCIDE.into()),
    ] {
        for icon in Icon::ALL {
            assert_eq!(
                resolving_font(&ctx, &defs, &family, icon.char()).as_deref(),
                Some(LUCIDE),
                "{icon:?} in {family:?} must be a Lucide glyph, not a replacement box"
            );
        }
    }
}

/// Plex Mono Regular as the only text font, like the app's Monospace chain.
fn plex_defs() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        "plex-mono".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../design/assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        defs.families.insert(family, vec!["plex-mono".to_owned()]);
    }
    defs
}

#[test]
fn empty_families_stay_empty() {
    let defs = with_ui_fonts(FontDefinitions::empty());
    assert!(defs
        .families
        .get(&FontFamily::Monospace)
        .is_none_or(|c| c.is_empty()));
    assert_eq!(
        defs.families[&FontFamily::Name(DOTO.into())],
        [DOTO, LUCIDE]
    );
}

#[test]
fn lucide_never_replaces_text_glyphs() {
    let defs = with_ui_fonts(plex_defs());
    let ctx = ctx_with(defs.clone());
    for c in "aZ0 ↵⌘…Δ".chars() {
        assert_ne!(
            resolving_font(&ctx, &defs, &FontFamily::Monospace, c).as_deref(),
            Some(LUCIDE),
            "{c:?}"
        );
    }
    // Monospace row height still comes from the primary font.
    assert_eq!(
        defs.families[&FontFamily::Monospace],
        ["plex-mono", LUCIDE],
        "Lucide is the first fallback"
    );
}

#[test]
fn icon_glyphs_are_one_em_wide() {
    let ctx = ctx_with(with_ui_fonts(plex_defs()));
    for icon in Icon::ALL {
        let w = ctx.fonts_mut(|f| f.glyph_width(&fonts::icon(13.0), icon.char()));
        assert!((w - 13.0).abs() < 0.01, "{icon:?} is {w} wide");
        let inline = ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(13.0), icon.char()));
        assert!(
            (inline - 13.0).abs() < 0.01,
            "{icon:?} inline is {inline} wide"
        );
    }
}
