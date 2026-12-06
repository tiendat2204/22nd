//! Small painting helpers shared by the sidebar, tab bar, panes and status line.

use eframe::egui::{
    text::LayoutJob, Align2, Color32, FontFamily, FontId, Painter, Pos2, TextFormat,
};

use twenty2nd_core::models::measure;

use crate::theme::MONO_BOLD;

/// UI text size (chrome, not terminal cells): the body token stepped by the text-size setting.
pub fn ui_size() -> f32 {
    twenty2nd_ui::fonts::chrome_size(
        twenty2nd_ui::tokens::FONT_BODY_SIZE,
        twenty2nd_ui::fonts::ui_text_size(),
    )
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
}

/// Coloured spans laid out on one line from `pos` (left, vertically centred); returns the end x.
pub fn spans(painter: &Painter, pos: Pos2, parts: &[(&str, Color32, bool)]) -> f32 {
    let mut job = LayoutJob::default();
    for (s, color, is_bold) in parts {
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: if *is_bold {
                    bold(ui_size())
                } else {
                    mono(ui_size())
                },
                color: *color,
                ..Default::default()
            },
        );
    }
    let galley = painter.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    let end = rect.max.x;
    painter.galley(rect.min, galley, Color32::WHITE);
    end
}

/// Width `s` takes in `font`.
pub fn width(painter: &Painter, s: &str, font: FontId) -> f32 {
    painter
        .layout_no_wrap(s.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// `s` cut with a trailing `…` so it is at most `max_w` wide in `font` (whole when it fits): core's
/// [`fit_width`](twenty2nd_core::models::measure::fit_width) search, measured in `font`.
pub fn fit_width(painter: &Painter, s: &str, font: FontId, max_w: f32) -> String {
    measure::fit_width_by(s, max_w, |t| width(painter, t, font.clone()))
}

pub use measure::ellipsize;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::egui_adapt::PainterMeasure;
    use eframe::egui;
    use measure::TextStyle;
    use twenty2nd_ui::fonts;

    #[test]
    fn fit_width_matches_painter() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let cases = [
                ("main", 200.0),
                ("feat/very-long-branch-name", 80.0),
                ("api-server:feat/rate-limit", 120.0),
                ("Dự án 1 — một cái tên dài", 60.0),
                ("x", 0.0),
            ];
            for (s, max_w) in cases {
                assert_eq!(
                    fit_width(painter, s, fonts::status(), max_w),
                    measure::fit_width(&PainterMeasure(painter), s, TextStyle::Status, max_w),
                    "{s} in {max_w}"
                );
            }
        });
        out.textures_delta.clear();
    }
}
