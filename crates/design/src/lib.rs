//! 22nd's design data without a UI framework: colour tokens, themes and theme import, the
//! icon table, font and logo bytes, and the Glass and contrast maths. Frontends (egui's
//! `twenty2nd-ui`, later gpui) convert [`Rgba`] and paint.

/// Design tokens generated at compile time from `assets/design.tokens`.
pub mod tokens {
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}

pub mod band;
pub mod color;
pub mod fonts;
pub mod glass;
pub mod icons;
pub mod logos;
pub mod status;
pub mod theme;
pub mod theme_import;
pub mod themes;
pub mod tokens_schema;

pub use color::Rgba;
