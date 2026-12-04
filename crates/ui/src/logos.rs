//! Provider logos (Claude, OpenAI) rasterised from `assets/logos/*.svg` by `build.rs` at 16, 32
//! and 48 px; nothing is rasterised at runtime.

mod data {
    include!(concat!(env!("OUT_DIR"), "/logos.rs"));
}

/// A provider mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Logo {
    Claude,
    OpenAi,
}

/// The nearest rasterised size to `px` (ties go to the larger one).
fn snap(px: u32) -> u32 {
    debug_assert!(
        matches!(px, 16 | 32 | 48),
        "logo size {px} is not one of 16, 32, 48"
    );
    match px {
        0..=23 => 16,
        24..=40 => 32,
        _ => 48,
    }
}

/// Straight-alpha RGBA of `logo` at `px` x `px`. `px` should be 16, 32 or 48; in release builds
/// any other size snaps to the nearest of those (ties go larger), in debug builds it asserts.
/// `dark` picks the white OpenAI mark; Claude's is the same on both themes.
pub fn raster(logo: Logo, px: u32, dark: bool) -> &'static [u8] {
    match (logo, dark, snap(px)) {
        (Logo::Claude, _, 16) => &data::CLAUDE_16,
        (Logo::Claude, _, 32) => &data::CLAUDE_32,
        (Logo::Claude, _, 48) => &data::CLAUDE_48,
        (Logo::OpenAi, false, 16) => &data::OPENAI_16,
        (Logo::OpenAi, false, 32) => &data::OPENAI_32,
        (Logo::OpenAi, false, 48) => &data::OPENAI_48,
        (Logo::OpenAi, true, 16) => &data::OPENAI_DARK_16,
        (Logo::OpenAi, true, 32) => &data::OPENAI_DARK_32,
        (Logo::OpenAi, true, _) => &data::OPENAI_DARK_48,
        _ => unreachable!("snap returns 16, 32 or 48"),
    }
}

/// The logo as an egui texture, uploaded once per (logo, size, theme) and cached in `ctx`.
pub fn texture(ctx: &egui::Context, logo: Logo, px: u32, dark: bool) -> egui::TextureHandle {
    let px = snap(px);
    let dark = dark && logo == Logo::OpenAi; // Claude's mark is theme-independent
    let key = egui::Id::unique(("twenty2nd-ui-logo", logo, px, dark));
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([px as usize; 2], raster(logo, px, dark));
    let handle = ctx.load_texture(
        match logo {
            Logo::Claude => format!("logo-claude-{px}"),
            Logo::OpenAi => format!("logo-openai-{px}-{dark}"),
        },
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    handle
}
