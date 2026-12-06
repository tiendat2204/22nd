//! The terminal cell: the advance of `m` in Plex Mono Regular, rows `FONT_TERM_LINE` apart at
//! the design size (scaled with the font size), glyphs centred in them.

use gpui::{px, Font, FontWeight, Window};
use twenty2nd_core::terminal::colors::TermLook;

use crate::fonts::MONO;

/// Cell size and the baseline below a row's top, in logical pixels. `baseline` is
/// informational: gpui centres glyphs itself from the line height (`ShapedLine::paint`), which
/// puts the baseline here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    pub w: f32,
    pub h: f32,
    pub baseline: f32,
}

/// The terminal font: Plex Mono Regular, or Bold.
pub fn term_font(bold: bool) -> Font {
    let mut f = gpui::font(MONO);
    f.weight = if bold {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    f
}

/// The cell at `font_size` points.
pub fn measure_cell(window: &Window, font_size: f32) -> CellMetrics {
    let ts = window.text_system();
    let id = ts.resolve_font(&term_font(false));
    let size = px(font_size);
    // Plex Mono's advance at the design size, should the font not answer.
    let w = ts
        .advance(id, size, 'm')
        .map_or(font_size * 0.6, |s| f32::from(s.width));
    let h = TermLook {
        font_size,
        ..TermLook::default()
    }
    .line_height();
    let baseline = f32::from(ts.baseline_offset(id, size, px(h)));
    CellMetrics { w, h, baseline }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{div, IntoElement, Render};
    use twenty2nd_design::tokens::{FONT_TERM_LINE, FONT_TERM_SIZE};

    struct Empty;

    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
        }
    }

    /// Over the real macOS text system (CoreText) with the bundled fonts.
    #[test]
    fn measure_cell_uses_m_advance() {
        let text = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
        let mut cx =
            gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, text);
        cx.update(|cx| crate::fonts::register(cx).expect("fonts register"));
        let window = cx.add_window(|_, _| Empty);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), &cx);
        let (cell, m_advance, w_advance, big) = vcx.update(|window, _| {
            let ts = window.text_system();
            let id = ts.resolve_font(&term_font(false));
            let m = f32::from(ts.advance(id, px(FONT_TERM_SIZE), 'm').unwrap().width);
            let w = f32::from(ts.advance(id, px(FONT_TERM_SIZE), 'W').unwrap().width);
            (
                measure_cell(window, FONT_TERM_SIZE),
                m,
                w,
                measure_cell(window, 20.0),
            )
        });
        assert_eq!(cell.w, m_advance);
        // Plex Mono: 600 units of 1000 per glyph, every glyph alike.
        assert!((cell.w - FONT_TERM_SIZE * 0.6).abs() < 0.01, "{cell:?}");
        assert_eq!(cell.w, w_advance, "monospaced");
        assert_eq!(cell.h, FONT_TERM_LINE);
        assert!(cell.baseline > 0.0 && cell.baseline < cell.h, "{cell:?}");
        assert_eq!(big.h, (20.0 * FONT_TERM_LINE / FONT_TERM_SIZE).round());
        assert!((big.w - 12.0).abs() < 0.01, "{big:?}");
        drop(vcx);
        cx.quit();
    }
}
