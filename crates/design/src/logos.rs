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

/// The nearest rasterised size to `px` (16, 32 or 48); ties go to the larger one, so 24 is 32 and
/// 40 is 48. Never panics: any `px` falls back to the nearest size.
pub fn snap(px: u32) -> u32 {
    match px {
        0..=23 => 16,
        24..=39 => 32,
        _ => 48,
    }
}

/// Straight-alpha RGBA of `logo`, square at `snap(px)`. `px` is snapped with [`snap`]: 16, 32 and 48 are exact,
/// any other size uses the nearest of those (ties go larger).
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

/// `logo` as a white mark with its own alpha, square at `snap(px)`: painted with a tint it
/// becomes a one-colour mark (on a solid program plate). Derived from the build-time raster.
pub fn mask(logo: Logo, px: u32) -> Vec<u8> {
    raster(logo, px, true)
        .chunks(4)
        .flat_map(|p| [255, 255, 255, p[3]])
        .collect()
}
