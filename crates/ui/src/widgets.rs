//! Small frameless widgets: coloured text segments (prompt lines), inverted chips, text
//! buttons, a hairline-underlined field with a block cursor, `+` focus marks and the
//! full-width band dialog. None of them paints a frame, outline, radius or shadow.

use std::borrow::Cow;
use std::time::Duration;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Frame, Id, Layout, Order, Pos2, Rect, Response,
    RichText, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo,
};

use crate::fonts;
use crate::paint::{corner_marks, hatch, hline};
use crate::tokens::{
    COLOR_BG, COLOR_DESTRUCTIVE, COLOR_DIM, COLOR_FAINT, COLOR_FG, COLOR_RULE, COLOR_RUNNING,
    COLOR_SURFACE, COLOR_WAITING, CURSOR_BLINK_MS, FONT_STATUS_SIZE, LAYOUT_STATUS_HEIGHT,
    LAYOUT_STATUS_PAD,
};

/// One run of text in one colour (borrowed, or owned when a space is prefixed).
#[derive(Debug, Clone, PartialEq)]
pub struct Seg<'a> {
    pub text: Cow<'a, str>,
    pub color: Color32,
}

/// Coloured segments on one line, never wrapped: cut with `…` at the available width.
pub fn segs(ui: &mut Ui, segs: &[Seg], font: FontId) -> Response {
    let mut job = LayoutJob::default();
    for seg in segs {
        job.append(&seg.text, 0.0, TextFormat::simple(font.clone(), seg.color));
    }
    job.wrap = TextWrapping {
        max_width: ui.available_width(),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, COLOR_FG);
    }
    response
}

/// The mockup's shell prompt: `➜ dir git:(branch) ✗ cmd`. No branch drops the `git:(…)` part;
/// a clean tree drops `✗`.
pub fn prompt_segs<'a>(
    dir: &'a str,
    branch: Option<&'a str>,
    dirty: bool,
    cmd: &'a str,
) -> Vec<Seg<'a>> {
    fn seg<'a>(text: impl Into<Cow<'a, str>>, color: Color32) -> Seg<'a> {
        Seg {
            text: text.into(),
            color,
        }
    }
    let mut out = vec![seg("➜", COLOR_RUNNING), seg(format!(" {dir}"), COLOR_DIM)];
    if let Some(branch) = branch {
        out.push(seg(" git:(", COLOR_FAINT));
        out.push(seg(branch, COLOR_FG));
        out.push(seg(")", COLOR_FAINT));
    }
    if dirty {
        out.push(seg(" ✗", COLOR_WAITING));
    }
    out.push(seg(format!(" {cmd}"), COLOR_FG));
    out
}

/// Keep the drive (`C:`) or UNC `\\server\share` prefix; when the rest is longer than
/// `max_chars` characters and has more than two components, show `prefix\…\` + the last two.
fn shorten_ps_path(path: String, max_chars: usize) -> String {
    // Verbatim forms first: `\\?\UNC\srv\share\x` is `\\srv\share\x`, `\\?\C:\x` is `C:\x`.
    let path = if let Some(rest) = path.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = path.strip_prefix("\\\\?\\") {
        rest.to_owned()
    } else {
        path
    };
    let comps = |s: &str| -> Vec<String> {
        s.split('\\')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (prefix, rest) = if let Some(unc) = path.strip_prefix("\\\\") {
        let mut it = unc.splitn(3, '\\');
        let (server, share) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
        (
            format!("\\\\{server}\\{share}"),
            it.next().unwrap_or("").to_owned(),
        )
    } else if path.chars().nth(1) == Some(':') {
        let n = path.chars().next().map_or(0, char::len_utf8) + 1;
        (path[..n].to_owned(), path[n..].to_owned())
    } else {
        (String::new(), path.clone())
    };
    let parts = comps(&rest);
    if rest.chars().count() <= max_chars || parts.len() <= 2 {
        return path;
    }
    let tail = parts[parts.len() - 2..].join("\\");
    if prefix.is_empty() {
        format!("…\\{tail}")
    } else {
        format!("{prefix}\\…\\{tail}")
    }
}

/// The Windows pane header, PowerShell style: `PS C:\…\repo [branch ✗]> name`. Forward slashes
/// (OSC 7) read as backslashes. A path longer than `max_chars` *characters* (not bytes) with more
/// than two components (after the drive or UNC `\\server\share`) shows `prefix\…\` + its last two components. No branch drops the `[…]`; a clean
/// tree drops `✗`.
pub fn ps_prompt_segs<'a>(
    cwd: &'a str,
    branch: Option<&'a str>,
    dirty: bool,
    name: &'a str,
    max_chars: usize,
) -> Vec<Seg<'a>> {
    fn seg<'a>(text: impl Into<Cow<'a, str>>, color: Color32) -> Seg<'a> {
        Seg {
            text: text.into(),
            color,
        }
    }
    let path = cwd.replace('/', "\\");
    let shown = shorten_ps_path(path, max_chars);
    let mut out = vec![
        seg("PS", COLOR_RUNNING),
        seg(format!(" {shown}"), COLOR_DIM),
    ];
    if let Some(branch) = branch {
        out.push(seg(" [", COLOR_FAINT));
        out.push(seg(branch, COLOR_FG));
        if dirty {
            out.push(seg(" ✗", COLOR_WAITING));
        }
        out.push(seg("]", COLOR_FAINT));
    }
    out.push(seg(">", COLOR_FAINT));
    out.push(seg(format!(" {name}"), COLOR_FG));
    out
}

/// Inverted chip: `FG` fill, `BG` text in `font`, `STATUS_PAD` either side, status-line tall.
pub fn chip(ui: &mut Ui, text: &str, font: FontId) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, COLOR_BG);
    let size = vec2(
        galley.size().x + 2.0 * LAYOUT_STATUS_PAD,
        galley.size().y.max(LAYOUT_STATUS_HEIGHT),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, COLOR_FG);
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley(pos2(rect.min.x + LAYOUT_STATUS_PAD, y), galley, COLOR_BG);
    }
    response
}

fn flat_button(ui: &mut Ui, label: &str, hover_fill: Color32) -> Response {
    let pad = ui.spacing().button_padding;
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::body(), Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(galley.size() + 2.0 * pad, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let hot = response.hovered() || response.is_pointer_button_down_on();
        if hot {
            ui.painter().rect_filled(rect, 0.0, hover_fill);
        }
        let color = if hot || response.has_focus() {
            COLOR_FG
        } else {
            COLOR_DIM
        };
        ui.painter().galley(rect.min + pad, galley, color);
    }
    focus_marks(ui, &response);
    response
}

/// A label that is a button: no frame, `SURFACE` behind it on hover, `+` marks on focus.
pub fn text_button(ui: &mut Ui, label: &str) -> Response {
    flat_button(ui, label, COLOR_SURFACE)
}

/// [`text_button`] for destructive actions: `DESTRUCTIVE` behind it on hover.
pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    flat_button(ui, label, COLOR_DESTRUCTIVE)
}

/// Frameless single-line text field with a hairline underline and an inverted block cursor
/// that blinks every `CURSOR_BLINK_MS` while focused (repainting only then).
pub fn field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let font = fonts::body();
    let output = ui
        .scope(|ui| {
            // egui's line cursor is replaced by the block cursor painted below.
            ui.visuals_mut().text_cursor.stroke = Stroke::NONE;
            TextEdit::singleline(text)
                .frame(Frame::NONE)
                .hint_text(RichText::new(hint).color(COLOR_FAINT))
                .font(font.clone())
                .text_color(COLOR_FG)
                .show(ui)
        })
        .inner;
    let response = output.response.response.clone();
    let rect = response.rect;
    hline(ui.painter(), rect.bottom(), rect.x_range(), COLOR_RULE);

    let since_id = response.id.with("focus-since");
    let viewport_focused = ui.input(|i| i.focused);
    if response.has_focus() && viewport_focused {
        let now = ui.input(|i| i.time);
        let since = ui.data_mut(|d| {
            if response.changed() {
                d.insert_temp(since_id, now);
            }
            *d.get_temp_mut_or_insert_with(since_id, || now)
        });
        let focused_for = Duration::from_secs_f64((now - since).max(0.0));
        let period = CURSOR_BLINK_MS as u64;
        if blink_visible(focused_for, period) {
            if let Some(range) = output.cursor_range {
                let cursor = range.primary;
                let at = output.galley.pos_from_cursor(cursor);
                let ch = text.chars().nth(cursor.index.0);
                let width = ui
                    .ctx()
                    .fonts_mut(|f| f.glyph_width(&font, ch.unwrap_or(' ')));
                let origin = output.galley_pos + at.min.to_vec2();
                let cell = block_cursor_rect(origin, vec2(width, at.height()));
                let painter = ui.painter();
                painter.rect_filled(cell, 0.0, COLOR_FG);
                if let Some(ch) = ch {
                    painter.text(cell.min, Align2::LEFT_TOP, ch, font.clone(), COLOR_BG);
                }
            }
        }
        let into_half = (focused_for.as_millis() % u128::from(period.max(1))) as u64;
        ui.ctx()
            .request_repaint_after(Duration::from_millis(period.max(1) - into_half));
    } else {
        ui.data_mut(|d| d.remove::<f64>(since_id));
    }
    focus_marks(ui, &response);
    response
}

/// The block cursor's cell at `origin` (top-left of the character under it).
pub fn block_cursor_rect(origin: Pos2, cell: Vec2) -> Rect {
    Rect::from_min_size(origin, cell)
}

/// Cursor on during the first half of each `2 * period_ms` (on, off, on, …).
pub fn blink_visible(focused_for: Duration, period_ms: u64) -> bool {
    period_ms == 0 || (focused_for.as_millis() / u128::from(period_ms)).is_multiple_of(2)
}

/// `+` marks in `FG` on the corners of a focused widget; nothing otherwise.
pub fn focus_marks(ui: &Ui, response: &Response) {
    if response.has_focus() {
        corner_marks(ui.painter(), response.rect, COLOR_FG);
    }
}

/// Vertical padding above and below band content, and horizontal inset on narrow screens.
const BAND_PAD: f32 = 24.0;
/// Widest band content.
const BAND_MAX_CONTENT: f32 = 560.0;

/// The band spans `screen`'s width, `content_height + 2 * 24` tall, vertically centred; the
/// content is inset 24 px, at most 560 px wide and horizontally centred.
pub fn band_layout(screen: Rect, content_height: f32) -> (Rect, Rect) {
    let height = content_height + 2.0 * BAND_PAD;
    let top = screen.center().y - height / 2.0;
    let band = Rect::from_min_max(pos2(screen.min.x, top), pos2(screen.max.x, top + height));
    let width = (screen.width() - 2.0 * BAND_PAD).clamp(0.0, BAND_MAX_CONTENT);
    let left = screen.center().x - width / 2.0;
    let content = Rect::from_min_size(pos2(left, top + BAND_PAD), vec2(width, content_height));
    (band, content)
}

/// Scrim behind the band: the app stays faintly visible under the hatch.
const SCRIM: Color32 = Color32::from_rgba_premultiplied(8, 8, 10, 224);

/// A dialog as one full-width band over a hatch scrim: hairline rules on its top and bottom
/// edges, `title` as an inverted chip, then `add`. Input behind the band is blocked. The band
/// sizes to the content height measured on the previous pass (a pass is discarded when it
/// changes). Returns the band's response.
pub fn band_dialog(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let id = Id::unique(("twenty2nd-band-dialog", title));
    let height_id = id.with("content-height");
    let content_height = ctx
        .data(|d| d.get_temp::<f32>(height_id))
        .unwrap_or(LAYOUT_STATUS_HEIGHT * 4.0);
    let (band, content) = band_layout(screen, content_height);
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(&ctx, |ui| {
            // Swallow clicks and hovers meant for the app behind the scrim.
            let _scrim = ui.interact(screen, id.with("scrim"), Sense::click_and_drag());
            let band_response = ui.interact(band, id.with("band"), Sense::click());
            let painter = ui.painter();
            painter.rect_filled(screen, 0.0, SCRIM);
            hatch(painter, screen);
            painter.rect_filled(band, 0.0, COLOR_BG);
            hline(painter, band.top(), band.x_range(), COLOR_RULE);
            hline(painter, band.bottom(), band.x_range(), COLOR_RULE);

            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(content)
                    .layout(Layout::top_down(Align::Min)),
            );
            chip(&mut child, title, fonts::strong(FONT_STATUS_SIZE));
            add(&mut child);
            let used = child.min_rect().height();
            if (used - content_height).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(height_id, used));
                ctx.request_discard("band dialog height changed");
            }
            band_response
        })
        .inner
}
