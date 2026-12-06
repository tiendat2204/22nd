//! Glass maths: how much of the theme's `bg` the sidebar and title row need over the blurred
//! desktop so their text still reads (the frontend paints the tint).

use crate::theme::{contrast, Theme};
use crate::Rgba;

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
const MATERIALS_DARK: [Rgba; 3] = [
    Rgba::from_rgb(0x2a, 0x2a, 0x2a),
    Rgba::from_rgb(0x32, 0x32, 0x32),
    Rgba::from_rgb(0x64, 0x64, 0x64),
];
const MATERIALS_LIGHT: [Rgba; 3] = [
    Rgba::from_rgb(0xd0, 0xd0, 0xd0),
    Rgba::from_rgb(0xe4, 0xe4, 0xe4),
    Rgba::from_rgb(0xeb, 0xeb, 0xeb),
];

/// The material colours the blur can take behind a `dark` or light app (darkest first).
pub fn glass_materials(dark: bool) -> &'static [Rgba] {
    if dark {
        &MATERIALS_DARK
    } else {
        &MATERIALS_LIGHT
    }
}

/// What shows behind sidebar text: `theme.bg` at `alpha` over `material`, blended per sRGB
/// channel as the window server composites the window.
pub fn glass_backdrop(theme: &Theme, alpha: u8, material: Rgba) -> Rgba {
    let k = f32::from(alpha) / 255.0;
    let mix = |t: u8, m: u8| (k * f32::from(t) + (1.0 - k) * f32::from(m)).round() as u8;
    Rgba::from_rgb(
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
