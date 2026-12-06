//! Lossless conversion between design's [`Rgba`] and egui's [`Color32`]: both hold the same
//! premultiplied sRGB bytes.

use egui::Color32;
use twenty2nd_design::Rgba;

/// `c` as egui paints it.
pub const fn c32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.to_array();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// `c` as design stores it.
pub const fn rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_array();
    Rgba::from_rgba_premultiplied(r, g, b, a)
}
