//! core's [`Measure`] over gpui's text system: each [`TextStyle`] maps to the family and size
//! egui's `PainterMeasure` uses (C9a), so both frontends cut text at the same widths.

use gpui::{font, px, Font, FontWeight, Hsla, SharedString, TextRun, Window};
use twenty2nd_core::models::measure::{Measure, TextStyle};
use twenty2nd_design::fonts::{chrome_size, ui_text_size};
use twenty2nd_design::tokens::{
    FONT_BODY_SIZE, FONT_CAP_SIZE, FONT_SIDE_SIZE, FONT_SIDE_TITLE_SIZE, FONT_STATUS_SIZE,
};

use crate::fonts::{DOTO, MONO};

/// Text widths in the window's text system.
pub struct GpuiMeasure<'a>(pub &'a Window);

/// The font and size (points) of `style`, at the current interface text size:
/// - Body / Side / Status / Cap: Plex Mono at their chrome sizes, stepped by the text size;
/// - SideHead: Doto Black at its token size (not stepped, like egui's `side_title`);
/// - `Strong(sz)`: Plex Mono SemiBold at `sz`, stepped (egui's `fonts::strong`);
/// - `Mono(sz)`: Plex Mono at exactly `sz`.
pub fn font_for(style: TextStyle) -> (Font, f32) {
    let chrome = |base: f32| chrome_size(base, ui_text_size());
    match style {
        TextStyle::Body => (font(MONO), chrome(FONT_BODY_SIZE)),
        TextStyle::Side => (font(MONO), chrome(FONT_SIDE_SIZE)),
        TextStyle::Status => (font(MONO), chrome(FONT_STATUS_SIZE)),
        TextStyle::Cap => (font(MONO), chrome(FONT_CAP_SIZE)),
        TextStyle::SideHead => (
            Font {
                weight: FontWeight::BLACK,
                ..font(DOTO)
            },
            FONT_SIDE_TITLE_SIZE,
        ),
        TextStyle::Strong(size) => (
            Font {
                weight: FontWeight::SEMIBOLD,
                ..font(MONO)
            },
            chrome(size),
        ),
        TextStyle::Mono(size) => (font(MONO), size),
    }
}

impl Measure for GpuiMeasure<'_> {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let (font, size) = font_for(style);
        let run = TextRun {
            len: text.len(),
            font,
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.0.text_system().shape_line(
            SharedString::from(text.to_owned()),
            px(size),
            &[run],
            None,
        );
        f32::from(line.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_map_to_egui_s_fonts() {
        // The default (Medium) text size: chrome sizes are the tokens.
        assert_eq!(font_for(TextStyle::Body).1, FONT_BODY_SIZE);
        assert_eq!(font_for(TextStyle::Status).1, FONT_STATUS_SIZE);
        assert_eq!(font_for(TextStyle::Side).0.family.as_ref(), MONO);
        assert_eq!(font_for(TextStyle::SideHead).0.family.as_ref(), DOTO);
        assert_eq!(font_for(TextStyle::SideHead).1, FONT_SIDE_TITLE_SIZE);
        let (strong, size) = font_for(TextStyle::Strong(11.0));
        assert_eq!((strong.weight, size), (FontWeight::SEMIBOLD, 11.0));
        let (mono, size) = font_for(TextStyle::Mono(14.0));
        assert_eq!((mono.weight, size), (FontWeight::NORMAL, 14.0));
    }
}
