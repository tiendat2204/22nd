//! Doto Black and Plex Mono SemiBold registration.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};
use twenty2nd_ui::fonts::{
    self, cap_text, side_title, state, strong, title, tracked, with_ui_fonts, DOTO, SEMIBOLD,
};
use twenty2nd_ui::tokens::COLOR_FG;

/// Built once per context: font atlases are created on the first pass.
fn ctx_with(defs: FontDefinitions) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(defs);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    ctx
}

fn has(ctx: &egui::Context, font: &FontId, c: char) -> bool {
    ctx.fonts_mut(|f| f.has_glyph(font, c))
}

/// The app's base Monospace chain: Plex Regular, Menlo (symbols Plex lacks), egui's defaults.
fn app_like_defs() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        "plex-mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../app/assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    let mut chain = vec!["plex-mono".to_owned()];
    if let Ok(menlo) = std::fs::read("/System/Library/Fonts/Menlo.ttc") {
        defs.font_data
            .insert("menlo".into(), Arc::new(FontData::from_owned(menlo)));
        chain.push("menlo".into());
    }
    chain.extend(defs.families[&FontFamily::Monospace].iter().cloned());
    defs.families.insert(FontFamily::Monospace, chain);
    defs
}

#[test]
fn families_registered() {
    let ctx = ctx_with(with_ui_fonts(FontDefinitions::default()));
    assert!(has(&ctx, &title(), 'W'));
    assert!(has(&ctx, &strong(12.0), 'a'));
}

#[test]
fn doto_and_semibold_first_in_chain() {
    let defs = with_ui_fonts(app_like_defs());
    let lucide = twenty2nd_ui::fonts::LUCIDE;
    let mono = defs.families[&FontFamily::Monospace].clone();
    assert_eq!(mono[1], lucide, "icons are the first fallback");
    let text_mono: Vec<_> = mono.iter().filter(|n| *n != lucide).collect();
    for name in [DOTO, SEMIBOLD] {
        let chain = &defs.families[&FontFamily::Name(name.into())];
        assert_eq!(chain[0], name);
        assert_eq!(chain[1], lucide, "{name}: icons are the first fallback");
        assert_eq!(
            chain[2..].iter().collect::<Vec<_>>(),
            text_mono,
            "{name} falls back to the Monospace chain"
        );
        assert!(defs.font_data.contains_key(name));
    }
}

#[test]
fn fallback_covers_vietnamese() {
    let ctx = ctx_with(with_ui_fonts(app_like_defs()));
    for font in [side_title(), strong(12.0)] {
        let missing: Vec<char> = "Dự án 1 ➜ ✗ ● ○"
            .chars()
            .filter(|&c| !has(&ctx, &font, c))
            .collect();
        assert!(missing.is_empty(), "{font:?} lacks {missing:?}");
    }
}

#[test]
fn tracked_sets_letter_spacing() {
    let job = tracked("RUN", state(), COLOR_FG, 0.8);
    assert_eq!(job.text, "RUN");
    assert_eq!(job.sections[0].format.extra_letter_spacing, 0.8);
    assert_eq!(job.sections[0].format.color, COLOR_FG);
    assert_eq!(job.sections[0].format.font_id, fonts::state());
}

#[test]
fn cap_text_uppercases() {
    assert_eq!(cap_text("worktrees"), "WORKTREES");
    assert_eq!(cap_text("dự án"), "DỰ ÁN");
}

#[test]
fn licences_present() {
    for text in [
        include_str!("../assets/fonts/OFL-Doto.txt"),
        include_str!("../assets/fonts/OFL-IBMPlexMono.txt"),
    ] {
        assert!(text.contains("SIL OPEN FONT LICENSE"));
    }
}
