//! Dialogs as one band docked at the bottom of the main column (`context-a` `.band`): a 2 px
//! top rule in the variant colour, a label column (kind, Doto title, caption) and the body with
//! its buttons. The rest of the window is dimmed and takes no input while a band is open.

use eframe::egui::{self, pos2, vec2, Align, Color32, Layout, Order, Rect, Sense, Ui, UiBuilder};
use twenty2nd_ui::fonts::{self, cap_text, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, vline};
use twenty2nd_ui::tokens::{COLOR_DANGER, COLOR_DESTRUCTIVE, FONT_CAP_TRACKING};

use crate::theme::{FAINT, FG, HAIRLINE, PANEL};

/// What the band's main action does to the user's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// A step forward (create, add): fg rule.
    Primary,
    /// Loses data or stops work: red rule, red kind label, focus starts on cancel.
    Destructive,
}

/// The band's label column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandSpec<'a> {
    pub tone: Tone,
    pub icon: Icon,
    /// Kind word over the title (`destructive`, `create`).
    pub kind: &'a str,
    /// Doto title (`DELETE`).
    pub title: &'a str,
    /// Caption under the title (`worktree + branch`).
    pub caption: &'a str,
}

/// Label column width.
pub const LABEL_W: f32 = 200.0;
/// Height of the coloured top rule.
pub const TOP_RULE: f32 = 2.0;
const BODY_PAD_X: f32 = 20.0;
const BODY_PAD_TOP: f32 = 12.0;
const BODY_PAD_BOTTOM: f32 = 16.0;
/// Doto title size in the label column.
const TITLE_SIZE: f32 = 22.0;
/// Height used before the band has been measured once.
const FIRST_GUESS: f32 = 150.0;
/// Dims the window behind the band (square fill, no stroke).
const DIM: Color32 = Color32::from_rgba_premultiplied(5, 5, 6, 150);

/// Colour of the top rule and the kind label.
pub fn tone_colors(tone: Tone) -> (Color32, Color32) {
    match tone {
        Tone::Primary => (FG, FG),
        Tone::Destructive => (COLOR_DESTRUCTIVE, COLOR_DANGER),
    }
}

/// The band's rect: full width of `area`, `height` tall, docked at its bottom (never above it).
pub fn band_rect(area: Rect, height: f32) -> Rect {
    let h = height.clamp(0.0, area.height().max(0.0));
    Rect::from_min_max(pos2(area.min.x, area.max.y - h), area.max)
}

/// Draw the band for `spec` docked at the bottom of `area`. `body` fills the right column
/// (lines, fields, then the foot with the buttons). Returns what `body` returned.
pub fn band<R>(
    ctx: &egui::Context,
    area: Rect,
    id: &str,
    spec: &BandSpec,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let id = egui::Id::unique(("22nd-band", id));
    let height_id = id.with("height");
    let height = ctx
        .data(|d| d.get_temp::<f32>(height_id))
        .unwrap_or(FIRST_GUESS);
    let rect = band_rect(area, height);
    let screen = ctx.content_rect();
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ctx, |ui| {
            // The window behind takes no clicks while the band is open.
            let _block = ui.interact(screen, id.with("block"), Sense::click_and_drag());
            let _band = ui.interact(rect, id.with("band"), Sense::click());
            let painter = ui.painter().clone();
            for r in dim_rects(screen, rect) {
                painter.rect_filled(r, 0.0, DIM);
            }
            painter.rect_filled(rect, 0.0, PANEL);
            let (rule, kind_color) = tone_colors(spec.tone);
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width(), TOP_RULE)),
                0.0,
                rule,
            );
            let label = Rect::from_min_max(
                pos2(rect.min.x, rect.min.y + TOP_RULE),
                pos2((rect.min.x + LABEL_W).min(rect.max.x), rect.max.y),
            );
            vline(&painter, label.max.x - 0.5, label.y_range(), HAIRLINE);
            // Kind: icon + CAPS word.
            let mut y = label.min.y + 14.0;
            let x = label.min.x + 16.0;
            let icon = painter.layout_no_wrap(spec.icon.to_string(), fonts::icon(13.0), kind_color);
            let kind = painter.layout_job(tracked(
                &cap_text(spec.kind),
                fonts::strong(11.0),
                kind_color,
                FONT_CAP_TRACKING,
            ));
            let line_h = kind.size().y.max(icon.size().y);
            painter.galley(
                pos2(x, y + (line_h - icon.size().y) / 2.0),
                icon,
                kind_color,
            );
            painter.galley(
                pos2(x + 21.0, y + (line_h - kind.size().y) / 2.0),
                kind,
                kind_color,
            );
            y += line_h + 10.0;
            let title = painter.layout_no_wrap(
                cap_text(spec.title),
                egui::FontId::new(TITLE_SIZE, egui::FontFamily::Name(fonts::DOTO.into())),
                FG,
            );
            let title_h = title.size().y;
            painter.galley(pos2(x, y), title, FG);
            y += title_h + 8.0;
            let caption = painter.layout_job(tracked(
                &cap_text(spec.caption),
                egui::FontId::monospace(10.0),
                FAINT,
                FONT_CAP_TRACKING,
            ));
            let caption_h = caption.size().y;
            painter.galley(pos2(x, y), caption, FAINT);
            let label_used = y + caption_h + 14.0 - rect.min.y;

            let content = Rect::from_min_max(
                pos2(
                    label.max.x + BODY_PAD_X,
                    rect.min.y + TOP_RULE + BODY_PAD_TOP,
                ),
                pos2(rect.max.x - BODY_PAD_X, rect.max.y),
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(content)
                    .layout(Layout::top_down(Align::Min))
                    .id_salt(id.with("body")),
            );
            child.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let out = body(&mut child);
            let used = (child.min_rect().max.y - rect.min.y + BODY_PAD_BOTTOM).max(label_used);
            if (used - height).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(height_id, used));
                ctx.request_discard("band height changed");
            }
            hline(&painter, rect.max.y - 0.5, rect.x_range(), HAIRLINE);
            out
        })
        .inner
}

/// The parts of `screen` outside `band` (up to four rects), so the dim never covers the band.
pub fn dim_rects(screen: Rect, band: Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut push = |r: Rect| {
        if r.is_positive() {
            out.push(r);
        }
    };
    push(Rect::from_min_max(
        screen.min,
        pos2(screen.max.x, band.min.y),
    ));
    push(Rect::from_min_max(
        pos2(screen.min.x, band.max.y),
        screen.max,
    ));
    push(Rect::from_min_max(
        pos2(screen.min.x, band.min.y),
        pos2(band.min.x, band.max.y),
    ));
    push(Rect::from_min_max(
        pos2(band.max.x, band.min.y),
        pos2(screen.max.x, band.max.y),
    ));
    out
}

/// One body line: a faint icon then `text` in `color`.
pub fn line(ui: &mut Ui, icon: Icon, icon_color: Color32, text: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let g = ui
            .painter()
            .layout_no_wrap(icon.to_string(), fonts::icon(13.0), icon_color);
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
        ui.painter().galley(
            pos2(r.min.x, r.center().y - g.size().y / 2.0),
            g,
            icon_color,
        );
        ui.add(
            egui::Label::new(egui::RichText::new(text).font(fonts::body()).color(color))
                .wrap()
                .selectable(false),
        );
    });
}

/// The foot: a faint hint on the left, then `buttons` right-aligned (added right to left).
pub fn foot<R>(ui: &mut Ui, hint: &str, buttons: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(hint)
                .font(egui::FontId::monospace(11.0))
                .color(FAINT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            buttons(ui)
        })
        .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_docks_at_the_bottom_of_the_main_column() {
        let main = Rect::from_min_max(pos2(300.0, 36.0), pos2(1440.0, 876.0));
        let b = band_rect(main, 166.0);
        assert_eq!(
            b,
            Rect::from_min_max(pos2(300.0, 710.0), pos2(1440.0, 876.0))
        );
        // Never taller than the column.
        assert_eq!(band_rect(main, 5000.0), main);
    }

    #[test]
    fn dim_covers_everything_but_the_band() {
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
        let b = Rect::from_min_max(pos2(300.0, 710.0), pos2(1440.0, 876.0));
        let rects = dim_rects(screen, b);
        let area: f32 = rects.iter().map(|r| r.area()).sum();
        assert_eq!(area, screen.area() - b.area());
        assert!(rects.iter().all(|r| !r.intersects(b.shrink(0.5))));
    }

    #[test]
    fn destructive_band_is_red() {
        assert_eq!(tone_colors(Tone::Destructive).0, COLOR_DESTRUCTIVE);
        assert_eq!(tone_colors(Tone::Destructive).1, COLOR_DANGER);
        assert_eq!(tone_colors(Tone::Primary).0, FG);
    }
}
