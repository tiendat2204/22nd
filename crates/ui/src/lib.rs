//! 22nd design system on egui: a square egui style, the `Color32` theme mirror, fonts, painters,
//! frameless widgets and a shape auditor, over the framework-free data in `twenty2nd_design`.

/// Design tokens generated at compile time from `twenty2nd_design`'s `assets/design.tokens`.
pub use twenty2nd_design::tokens;
pub use twenty2nd_design::{icons, theme_import, themes, tokens_schema};

pub mod audit;
pub mod badge;
pub mod color;
pub mod fonts;
pub mod logos;
pub mod paint;
pub mod plate;
pub mod status_mark;
pub mod style;
pub mod theme;
pub mod widgets;
