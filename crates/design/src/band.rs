//! The daemon error band's colours: a self-consistent dark band in either theme (22nd Dark's `fg`
//! and `dim` on a dark red), so it reads on Light's page too. The page around it and its border
//! follow the theme. Both frontends draw it.

use crate::Rgba;

/// Band background (dark red).
pub const BAND_BG: Rgba = Rgba::from_rgb(0x3b, 0x0d, 0x0d);
/// The headline.
pub const BAND_ACCENT: Rgba = Rgba::from_rgb(0xf8, 0x71, 0x71);
/// The explanation (22nd Dark's `fg`).
pub const BAND_TEXT: Rgba = Rgba::from_rgb(0xf4, 0xf4, 0xf5);
/// The error detail (22nd Dark's `dim`).
pub const BAND_DETAIL: Rgba = Rgba::from_rgb(0xc4, 0xc4, 0xcc);
/// A button on the band (gpui): a lighter red, still dark enough for the band's text.
pub const BAND_BUTTON: Rgba = Rgba::from_rgb(0x5c, 0x1c, 0x1c);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast, dark};

    #[test]
    fn band_text_is_dark_themes_and_reads() {
        assert_eq!((BAND_TEXT, BAND_DETAIL), (dark().fg, dark().dim));
        for c in [BAND_TEXT, BAND_DETAIL, BAND_ACCENT] {
            assert!(contrast(c, BAND_BG) >= 4.5, "{c:?}");
        }
        for c in [BAND_TEXT, BAND_DETAIL] {
            assert!(contrast(c, BAND_BUTTON) >= 4.5, "{c:?} on the button");
        }
    }
}
