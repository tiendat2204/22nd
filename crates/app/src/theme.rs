//! Portfolio palette and fonts.

use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily};

pub const BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0b);
pub const FG: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
#[allow(dead_code, reason = "palette for later UI")]
pub const DIM: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xaa);
#[allow(dead_code, reason = "palette for later UI")]
pub const FAINT: Color32 = Color32::from_rgb(0x71, 0x71, 0x7a);
#[allow(dead_code, reason = "palette for later UI")]
pub const SURFACE: Color32 = Color32::from_rgb(0x27, 0x27, 0x2a);

/// Font family name for IBM Plex Mono Bold (regular Plex Mono is `FontFamily::Monospace`).
pub const MONO_BOLD: &str = "plex-mono-bold";

/// Register IBM Plex Mono Regular as the monospace family and Plex Mono Bold as [`MONO_BOLD`],
/// both falling back to egui's default monospace fonts for glyphs Plex lacks.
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
    let fallbacks = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    mono.insert(0, "plex-mono".to_owned());
    let mut bold = vec![MONO_BOLD.to_owned()];
    bold.extend(fallbacks);
    fonts
        .families
        .insert(FontFamily::Name(MONO_BOLD.into()), bold);
    ctx.set_fonts(fonts);
}
