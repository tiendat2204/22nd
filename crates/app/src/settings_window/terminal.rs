//! The Terminal page: font, contrast and cursor.

use eframe::egui::{self, pos2, vec2, Align2, Rect, Sense};
use twenty2nd_ui::theme::t;

use super::rows::{card, dropdown_row, info_row, section, toggle_row, BUTTON_RADIUS};
use super::PageCx;
use crate::draw::mono;
use crate::settings::CursorStyle;
use crate::shortcuts::Platform;

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
    "Font size",
    "Improve text contrast",
    "Font",
    "Cursor preview",
    "Cursor style",
    "Blink",
];

/// The sizes offered, in points.
const SIZES: [f32; 11] = [
    11.0, 12.0, 13.0, 13.5, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0,
];

/// The sub line under "Font size": the platform's keys.
fn font_hint(platform: Platform) -> &'static str {
    match platform {
        Platform::Mac => "⌘+ / ⌘− change it",
        Platform::Windows => "Ctrl+= / Ctrl+− change it",
    }
}

/// The font dropdown's entries: the list, plus the current size when ⌘+/⌘− left it between.
fn size_options(current: f32) -> Vec<(f32, String)> {
    let mut sizes = SIZES.to_vec();
    if !sizes.contains(&current) {
        sizes.push(current);
        sizes.sort_by(f32::total_cmp);
    }
    sizes.into_iter().map(|v| (v, v.to_string())).collect()
}

/// The preview's cursor thickness (the terminal's own is 2 pt).
const CURSOR_THICKNESS: f32 = 2.0;
const PREVIEW_H: f32 = 44.0;

/// A static line `~/22nd $ ` with the chosen cursor shape, on the terminal background.
fn preview_row(ui: &mut egui::Ui, rows: &mut super::rows::Rows, style: CursorStyle) {
    if !rows.shows("Cursor preview") {
        return;
    }
    let w = ui.available_width();
    let (row, resp) = ui.allocate_exact_size(vec2(w, PREVIEW_H + 16.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Cursor preview"));
    let plate = row.shrink2(vec2(14.0, 8.0));
    let painter = ui.painter();
    painter.rect_filled(plate, BUTTON_RADIUS, t().term_bg);
    let font = mono(14.0);
    let text_pos = pos2(plate.min.x + 14.0, plate.center().y);
    let galley = painter.layout_no_wrap("~/22nd $ ".to_owned(), font.clone(), t().term_fg);
    let cell = painter
        .layout_no_wrap("M".to_owned(), font, t().term_fg)
        .size();
    let x = text_pos.x + galley.size().x;
    painter.text(
        text_pos,
        Align2::LEFT_CENTER,
        "~/22nd $ ",
        mono(14.0),
        t().term_fg,
    );
    let mut c = Rect::from_min_size(pos2(x, plate.center().y - cell.y / 2.0), cell);
    match style {
        CursorStyle::Block => {}
        CursorStyle::Bar => c.max.x = c.min.x + CURSOR_THICKNESS,
        CursorStyle::Underline => c.min.y = c.max.y - CURSOR_THICKNESS,
    }
    painter.rect_filled(c, 0.0, t().term_fg);
}

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let platform = cx.platform;
    let s = &mut *cx.settings;
    let rows = &mut *cx.rows;
    section(ui, rows, "Text");
    card(ui, rows, |ui, rows| {
        let sizes = size_options(s.font_size);
        let options: Vec<(f32, &str)> = sizes.iter().map(|(v, l)| (*v, l.as_str())).collect();
        dropdown_row(
            ui,
            rows,
            "Font size",
            Some(font_hint(platform)),
            &mut s.font_size,
            &options,
        );
        toggle_row(
            ui,
            rows,
            "Improve text contrast",
            Some("Lifts text that is hard to read on its background"),
            &mut s.improve_contrast,
        );
        info_row(ui, rows, "Font", None, "IBM Plex Mono");
    });
    section(ui, rows, "Cursor");
    card(ui, rows, |ui, rows| {
        preview_row(ui, rows, s.cursor_style);
        dropdown_row(
            ui,
            rows,
            "Cursor style",
            None,
            &mut s.cursor_style,
            &[
                (CursorStyle::Block, "Block"),
                (CursorStyle::Bar, "Bar"),
                (CursorStyle::Underline, "Underline"),
            ],
        );
        toggle_row(ui, rows, "Blink", None, &mut s.cursor_blink);
    });
}

#[cfg(test)]
mod tests {
    use super::super::interface::tests::{texts, Fx};
    use super::*;

    fn fx() -> Fx {
        Fx::new(show)
    }

    #[test]
    fn terminal_rows_write_settings() {
        let mut fx = fx();
        fx.pick("Font size", "18");
        assert_eq!(fx.settings.font_size, 18.0);
        fx.toggle("Improve text contrast");
        assert!(!fx.settings.improve_contrast);
        fx.pick("Cursor style", "Bar");
        assert_eq!(fx.settings.cursor_style, CursorStyle::Bar);
        fx.toggle("Blink");
        assert!(fx.settings.cursor_blink);
    }

    #[test]
    fn font_size_outside_list_is_shown() {
        let mut fx = fx();
        fx.settings.font_size = 17.5;
        let all = texts(&fx.run(vec![]));
        assert!(all.iter().any(|(t, _)| t == "17.5"), "{all:?}");
        let labels: Vec<String> = size_options(17.5).into_iter().map(|(_, l)| l).collect();
        assert_eq!(&labels[6..9], ["16", "17.5", "18"]);
        assert_eq!(size_options(14.0).len(), SIZES.len());
        assert_eq!(size_options(13.5)[3].1, "13.5");
    }

    #[test]
    fn windows_font_hint_says_ctrl() {
        let mut fx = fx();
        assert!(fx.find("⌘+ / ⌘− change it").is_some());
        fx.platform = Platform::Windows;
        assert!(fx.find("Ctrl+= / Ctrl+− change it").is_some());
        assert!(fx.find("⌘+ / ⌘− change it").is_none());
    }

    #[test]
    fn preview_follows_cursor_style() {
        let mut fx = fx();
        let mut widths = Vec::new();
        for style in [CursorStyle::Block, CursorStyle::Bar, CursorStyle::Underline] {
            fx.settings.cursor_style = style;
            let out = fx.run(vec![]);
            let cursor = out
                .shapes
                .iter()
                .flat_map(|c| match &c.shape {
                    eframe::egui::Shape::Vec(v) => v.clone(),
                    s => vec![s.clone()],
                })
                .filter_map(|s| match s {
                    eframe::egui::Shape::Rect(r) if r.fill == t().term_fg => Some(r.rect),
                    _ => None,
                })
                .next_back()
                .expect("the cursor");
            widths.push((cursor.width(), cursor.height()));
        }
        assert!(widths[0].0 > 4.0 && widths[0].1 > 10.0, "block {widths:?}");
        assert_eq!(widths[1].0, CURSOR_THICKNESS, "bar");
        assert_eq!(widths[2].1, CURSOR_THICKNESS, "underline");
        assert!(texts(&fx.run(vec![])).iter().any(|(t, _)| t == "~/22nd $ "));
    }

    #[test]
    fn every_label_is_drawn() {
        let mut fx = fx();
        fx.run(vec![]);
        assert_eq!(fx.recorded(), LABELS);
    }

    /// The open dropdown list follows the rounded language: its frame 8, its items 6, and no
    /// visible square rect.
    #[test]
    fn open_dropdown_is_rounded() {
        use eframe::egui::{epaint::RectShape, Shape};
        fn walk(s: &Shape, out: &mut Vec<RectShape>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Rect(r) => out.push(r.clone()),
                _ => {}
            }
        }
        let mut fx = fx();
        let y = fx.find("Cursor style").unwrap().center().y;
        fx.click_at(eframe::egui::pos2(20.0 + 560.0 - 34.0, y));
        let out = fx.run(vec![]);
        let mut rects = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut rects);
        }
        let list: Vec<&RectShape> = rects.iter().filter(|r| r.rect.min.y > y + 8.0).collect();
        let frame = list
            .iter()
            .find(|r| r.stroke.width == 1.0)
            .expect("the popup frame");
        assert_eq!(frame.corner_radius, 8.into());
        let items = list.iter().filter(|r| r.corner_radius == 6.into()).count();
        assert_eq!(items, 3, "one plate per item");
        for r in list
            .iter()
            .filter(|r| r.fill.a() > 0 || r.stroke.width > 0.0)
        {
            assert_ne!(r.corner_radius, 0.into(), "{r:?}");
        }
    }
}
