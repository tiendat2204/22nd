//! 22nd design system: tokens from the M4 mockups, fonts, a square egui style, painters,
//! frameless widgets and a shape auditor.

/// Design tokens generated at compile time from `assets/design.tokens`.
pub mod tokens {
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}

pub mod audit;
pub mod badge;
pub mod fonts;
pub mod icons;
pub mod logos;
pub mod paint;
pub mod plate;
pub mod status_mark;
pub mod style;
pub mod theme;
pub mod theme_import;
pub mod themes;
pub mod tokens_schema;
pub mod widgets;
