//! The row kit every Settings page draws with (mockup `.card` / `.rw`): sections, cards and
//! one kind of row per control. Every row has a `label` (what search matches) and an optional
//! `sub` line; a row whose label does not match the search draws nothing, and a card none of
//! whose rows shows draws nothing either (its section title goes with it).

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Id, Layout, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::theme::t;

use crate::draw::mono;

/// A row's least height.
pub const ROW_MIN_H: f32 = 42.0;
/// Space inside a row: left and right, and above and below its text.
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 10.0;
/// Between the text column and the control.
const GAP: f32 = 12.0;
/// Card corner radius (the rounded language: card 10).
pub const CARD_RADIUS: u8 = 10;
/// Segmented control: 8 outer, 6 inner.
pub const SEG_RADIUS: u8 = 8;
pub const SEG_INNER_RADIUS: u8 = 6;
/// Buttons and the dropdown's hover: 7.
pub const BUTTON_RADIUS: u8 = 7;
/// The toggle: 34×20, fully rounded.
const TOGGLE: Vec2 = vec2(34.0, 20.0);
/// Space above a section title, and between it and its card.
const SECTION_TOP: f32 = 14.0;
const SECTION_BELOW: f32 = 8.0;
/// Between two cards with no title between them.
const CARD_GAP: f32 = 12.0;

const LABEL_SIZE: f32 = 13.0;
const SUB_SIZE: f32 = 11.5;
const CONTROL_SIZE: f32 = 12.5;

/// The search as the rows see it, and what they did with it this pass.
#[derive(Debug, Default)]
pub struct Rows {
    /// The search, trimmed and lowercased (`to_lowercase`, so not only ASCII).
    pub query: String,
    /// Every label asked about this pass, shown or not.
    pub recorded: Vec<&'static str>,
    /// Rows shown this pass.
    pub hits: usize,
    /// A section title, and its faint sub text, waiting for its card (drawn only when the
    /// card shows).
    section: Option<(String, Option<String>)>,
    /// A note after the waiting section title, in `accent_text` (the Themes page's "in use").
    section_mark: Option<String>,
    /// Rows shown so far in the card being drawn (the first one has no rule above it).
    card_rows: usize,
    /// Cards drawn so far on this page.
    cards: usize,
}

/// True when `label` matches the lowercased `query` (an empty query matches everything).
pub fn matches(query: &str, label: &str) -> bool {
    query.is_empty() || label.to_lowercase().contains(query)
}

/// The query as [`Rows`] keeps it.
pub fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

impl Rows {
    pub fn new(query: &str) -> Self {
        Rows {
            query: normalize(query),
            ..Default::default()
        }
    }

    /// Record `label`; true when it shows (no search, or the label contains it).
    pub fn shows(&mut self, label: &'static str) -> bool {
        self.recorded.push(label);
        let shown = matches(&self.query, label);
        if shown {
            self.hits += 1;
        }
        shown
    }
}

/// A section title (mockup `.sec`) over the next card; it shows only when that card does.
pub fn section(_ui: &mut Ui, rows: &mut Rows, title: &str) {
    rows.section = Some((title.to_owned(), None));
    rows.section_mark = None;
}

/// A section title with a faint note after it (mockup `.sec span`).
pub fn section_sub(_ui: &mut Ui, rows: &mut Rows, title: &str, sub: &str) {
    rows.section = Some((title.to_owned(), Some(sub.to_owned())));
    rows.section_mark = None;
}

/// A [`section`] title followed by `mark` in `accent_text` (mockup `#p-themes`: "· in use").
pub fn section_marked(ui: &mut Ui, rows: &mut Rows, title: &str, mark: Option<&str>) {
    section(ui, rows, title);
    rows.section_mark = mark.map(str::to_owned);
}

/// A card (mockup `.card`) around the rows `body` draws, with rules between them. Draws
/// nothing (and takes no room) when none of its rows shows.
pub fn card(ui: &mut Ui, rows: &mut Rows, body: impl FnOnce(&mut Ui, &mut Rows)) {
    let title = rows.section.take();
    let mark = rows.section_mark.take();
    let before = rows.hits;
    let top = ui.cursor().min;
    let w = ui.available_width();
    let title_h = if title.is_some() {
        SECTION_TOP + LABEL_SIZE + 4.0 + SECTION_BELOW
    } else if rows.cards > 0 {
        CARD_GAP
    } else {
        0.0
    };
    let title_slot = ui.painter().add(Shape::Noop);
    let mark_slot = ui.painter().add(Shape::Noop);
    let back_slot = ui.painter().add(Shape::Noop);
    let card_min = pos2(top.x, top.y + title_h);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(card_min, vec2(w, f32::INFINITY)))
            .layout(Layout::top_down(Align::Min)),
    );
    child.spacing_mut().item_spacing = Vec2::ZERO;
    rows.card_rows = 0;
    body(&mut child, rows);
    rows.card_rows = 0;
    if rows.hits == before {
        return;
    }
    rows.cards += 1;
    let card = Rect::from_min_size(card_min, vec2(w, child.min_rect().height()));
    ui.painter().set(
        back_slot,
        egui::epaint::RectShape::new(
            card,
            CARD_RADIUS,
            t().card,
            Stroke::new(1.0, t().rule2),
            StrokeKind::Inside,
        ),
    );
    if let Some((title, sub)) = title {
        let galley = ui
            .painter()
            .layout_no_wrap(title, fonts::strong(LABEL_SIZE), t().fg);
        let pos = pos2(top.x + 4.0, top.y + SECTION_TOP);
        let after = pos2(pos.x + galley.size().x, pos.y);
        let mut shapes = Vec::with_capacity(2);
        if let Some(sub) = sub {
            let sub = ui.painter().layout_no_wrap(sub, mono(SUB_SIZE), t().faint);
            let at = pos2(
                pos.x + galley.size().x + 8.0,
                pos.y + galley.size().y - sub.size().y,
            );
            shapes.push(Shape::galley(at, sub, t().faint));
        }
        shapes.push(Shape::galley(pos, galley, t().fg));
        ui.painter().set(title_slot, Shape::Vec(shapes));
        if let Some(mark) = mark {
            let mark =
                ui.painter()
                    .layout_no_wrap(mark, fonts::strong(LABEL_SIZE), t().accent_text);
            ui.painter()
                .set(mark_slot, Shape::galley(after, mark, t().accent_text));
        }
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(top, card.max));
}

/// A free-form row (the Accounts page's account blocks): `body` draws in the card's width,
/// inside the row padding, with the rule above it that every row but the first has. Hidden
/// (nothing drawn, `None`) when `label` does not match the search.
pub fn block<R>(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    if !rows.shows(label) {
        return None;
    }
    let top = ui.cursor().min.y;
    if rows.card_rows > 0 {
        ui.painter().hline(
            ui.max_rect().x_range(),
            top + 0.5,
            Stroke::new(1.0, t().rule2),
        );
    }
    rows.card_rows += 1;
    let inner = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(PAD_X as i8, PAD_Y as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        });
    Some(inner.inner)
}

/// Where a shown row's parts go.
struct RowRects {
    /// The whole row (the card's width).
    row: Rect,
    /// The control, right-aligned and centred on the row's height.
    control: Rect,
}

/// Lay out one shown row with a control of `control` size: the rule above it (not the first
/// in its card), the label and sub line on the left, wrapping before the control.
fn row_frame(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &str,
    sub: Option<&str>,
    control: Vec2,
) -> RowRects {
    let w = ui.available_width();
    let text_w = (w - 2.0 * PAD_X - control.x - GAP).max(40.0);
    let painter = ui.painter().clone();
    let label_g = painter.layout(label.to_owned(), mono(LABEL_SIZE), t().fg, text_w);
    let sub_g = sub.map(|s| painter.layout(s.to_owned(), mono(SUB_SIZE), t().faint, text_w));
    let text_h = label_g.size().y + sub_g.as_ref().map_or(0.0, |g| 2.0 + g.size().y);
    let h = (text_h.max(control.y) + 2.0 * PAD_Y).max(ROW_MIN_H);
    let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if rows.card_rows > 0 {
        painter.hline(row.x_range(), row.min.y + 0.5, Stroke::new(1.0, t().rule2));
    }
    rows.card_rows += 1;
    let mut y = row.center().y - text_h / 2.0;
    let x = row.min.x + PAD_X;
    let label_h = label_g.size().y;
    painter.galley(pos2(x, y), label_g, t().fg);
    y += label_h + 2.0;
    if let Some(g) = sub_g {
        painter.galley(pos2(x, y), g, t().faint);
    }
    let control = Rect::from_min_size(
        pos2(
            row.max.x - PAD_X - control.x,
            row.center().y - control.y / 2.0,
        ),
        control,
    );
    RowRects { row, control }
}

/// A switch (mockup `.tg`); true when clicked (and `value` flipped).
pub fn toggle_row(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: &mut bool,
) -> bool {
    if !rows.shows(label) {
        return false;
    }
    let r = row_frame(ui, rows, label, sub, TOGGLE);
    let resp = ui.interact(
        r.control,
        Id::unique(("22nd-settings-toggle", label)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    let clicked = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    if clicked {
        *value = !*value;
    }
    paint_toggle(ui, r.control, *value);
    clicked
}

fn paint_toggle(ui: &Ui, rect: Rect, on: bool) {
    let fill = if on { t().accent } else { t().surface };
    let radius = (rect.height() / 2.0) as u8;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, fill);
    let knob_r = rect.height() / 2.0 - 2.0;
    let cx = if on {
        rect.max.x - 2.0 - knob_r
    } else {
        rect.min.x + 2.0 + knob_r
    };
    painter.circle_filled(pos2(cx, rect.center().y), knob_r, t().ink_on(fill));
}

/// Width of `text` in `font`.
fn text_w(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x
}

/// A segmented control (mockup `.seg`); true when another option was picked.
pub fn segmented_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    if !rows.shows(label) {
        return false;
    }
    let font = mono(CONTROL_SIZE);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, s)| text_w(ui, s, font.clone()) + 24.0)
        .collect();
    let seg_h = 26.0;
    let size = vec2(widths.iter().sum::<f32>() + 4.0, seg_h);
    let r = row_frame(ui, rows, label, sub, size);
    let painter = ui.painter().clone();
    painter.rect_filled(r.control, SEG_RADIUS, t().surface);
    let mut x = r.control.min.x + 2.0;
    let mut changed = false;
    for (i, ((v, text), w)) in options.iter().zip(&widths).enumerate() {
        let cell = Rect::from_min_size(pos2(x, r.control.min.y + 2.0), vec2(*w, seg_h - 4.0));
        x += w;
        let resp = ui.interact(
            cell,
            Id::unique(("22nd-settings-seg", label, i)),
            Sense::click(),
        );
        let on = *value == *v;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *text));
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
        let on = *value == *v;
        if on {
            painter.rect_filled(cell, SEG_INNER_RADIUS, t().card);
        }
        let color = if on { t().fg } else { t().dim };
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            *text,
            font.clone(),
            color,
        );
        resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    changed
}

/// A dropdown (an `egui::ComboBox` drawn as the mockup's `.pick`: the value in `dim` and a
/// chevron, no frame); true when another option was picked.
pub fn dropdown_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    if !rows.shows(label) {
        return false;
    }
    let font = mono(LABEL_SIZE);
    let current = options
        .iter()
        .find(|(v, _)| *v == *value)
        .map_or("", |(_, s)| *s);
    let widest = options
        .iter()
        .map(|(_, s)| text_w(ui, s, font.clone()))
        .fold(0.0, f32::max);
    // The text, the chevron and the button's own padding.
    let w = widest + 34.0;
    let r = row_frame(ui, rows, label, sub, vec2(w, 26.0));
    let mut changed = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(r.control)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            let visuals = ui.visuals_mut();
            for (i, w) in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
                &mut visuals.widgets.open,
            ]
            .into_iter()
            .enumerate()
            {
                let fill = if i == 0 {
                    Color32::TRANSPARENT
                } else {
                    t().surface
                };
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke = Stroke::NONE;
                w.corner_radius = BUTTON_RADIUS.into();
                w.fg_stroke = Stroke::new(1.0, t().dim);
                w.expansion = 0.0;
            }
            egui::ComboBox::from_id_salt(("22nd-settings-pick", label))
                .selected_text(
                    egui::RichText::new(current)
                        .font(font.clone())
                        .color(t().dim),
                )
                .width(w)
                // Long lists (the font sizes) show whole, not behind a scroll bar.
                .height((options.len() as f32 * 28.0).min(380.0))
                .icon(pick_icon)
                .popup_style(egui::style::StyleModifier::new(popup_style))
                .show_ui(ui, |ui| {
                    for (v, text) in options {
                        let on = *value == *v;
                        let text = egui::RichText::new(*text).font(font.clone()).color(t().fg);
                        if ui.selectable_label(on, text).clicked() && !on {
                            *value = *v;
                            changed = true;
                        }
                    }
                });
        },
    );
    // `scope_builder` moved the cursor to the control's bottom: back to the row's.
    ui.advance_cursor_after_rect(r.row);
    changed
}

/// The open list in the rounded language: the frame 8 like the segmented control, its items
/// 6 like the control's inner cells (the app's square default would leave both at 0).
fn popup_style(style: &mut egui::Style) {
    let v = &mut style.visuals;
    v.menu_corner_radius = SEG_RADIUS.into();
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = SEG_INNER_RADIUS.into();
    }
}

/// The dropdown's chevron: Lucide `chevrons-up-down` in `dim`.
fn pick_icon(ui: &Ui, rect: Rect, _visuals: &egui::style::WidgetVisuals, _open: bool) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        Icon::ChevronsUpDown.to_string(),
        fonts::icon(13.0),
        t().dim,
    );
}

/// How a [`button_row`] button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Accent fill (mockup `.btn.pri`).
    Primary,
    /// `surface` fill (mockup `.btn`).
    Plain,
    /// `surface` fill, `dim` text, no hover and no click (a check already running).
    Disabled,
}

/// A row of buttons (mockup `.btn`); the index of the one clicked.
pub fn button_row(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    buttons: &[(&str, ButtonKind)],
) -> Option<usize> {
    titled_button_row(ui, rows, label, label, sub, buttons)
}

/// [`button_row`] whose drawn `title` changes while its search `label` stays fixed (the
/// update card: "22nd is up to date" is found by searching "Updates").
pub fn titled_button_row(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    title: &str,
    sub: Option<&str>,
    buttons: &[(&str, ButtonKind)],
) -> Option<usize> {
    if !rows.shows(label) {
        return None;
    }
    let font = mono(CONTROL_SIZE);
    let btn_h = 26.0;
    let widths: Vec<f32> = buttons
        .iter()
        .map(|(s, _)| text_w(ui, s, font.clone()) + 24.0)
        .collect();
    let gap = 8.0;
    let total = widths.iter().sum::<f32>() + gap * buttons.len().saturating_sub(1) as f32;
    let r = row_frame(ui, rows, title, sub, vec2(total, btn_h));
    let painter = ui.painter().clone();
    let mut x = r.control.min.x;
    let mut clicked = None;
    for (i, ((text, kind), w)) in buttons.iter().zip(&widths).enumerate() {
        let b = Rect::from_min_size(pos2(x, r.control.min.y), vec2(*w, btn_h));
        x += w + gap;
        let disabled = *kind == ButtonKind::Disabled;
        let resp = ui.interact(
            b,
            // Keyed by the card too: two cards may draw a row with the same label (Accounts:
            // "Add account" for Claude and for Codex), and card children share their ui id.
            Id::unique(("22nd-settings-btn", label, i, rows.cards)),
            if disabled {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, *text));
        let fill = match (kind, resp.hovered()) {
            (ButtonKind::Primary, false) => t().accent,
            (ButtonKind::Primary, true) => t().primary_hover,
            (ButtonKind::Plain, false) | (ButtonKind::Disabled, _) => t().surface,
            (ButtonKind::Plain, true) => t().secondary_hover,
        };
        painter.rect_filled(b, BUTTON_RADIUS, fill);
        let ink = if disabled { t().dim } else { t().ink_on(fill) };
        painter.text(b.center(), Align2::CENTER_CENTER, *text, font.clone(), ink);
        if disabled {
            continue;
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A read-only value on the right (in `dim`); the row's response senses clicks (the data
/// folder reveals itself). A hidden row answers with an empty, unclicked response.
pub fn info_row(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: &str,
) -> Response {
    if !rows.shows(label) {
        return ui.allocate_response(Vec2::ZERO, Sense::hover());
    }
    let font = mono(LABEL_SIZE);
    // A long value (the data folder's path) is cut with `…` so the label keeps its room
    // (review A10).
    let label_w = text_w(ui, label, font.clone());
    let room = (ui.available_width() - 2.0 * PAD_X - GAP - label_w).max(40.0);
    let value = crate::sidebar::fit(ui.painter(), value, font.clone(), room);
    let galley = ui.painter().layout_no_wrap(value, font, t().dim);
    let r = row_frame(ui, rows, label, sub, galley.size());
    ui.painter().galley(r.control.min, galley, t().dim);
    ui.interact(
        r.row,
        Id::unique(("22nd-settings-info", label)),
        Sense::click(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, PointerButton, RawInput};

    fn screen() -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 800.0))
    }

    /// One pass drawing `body` in a 560 px column; the shapes come back.
    fn pass(ctx: &Context, events: Vec<Event>, body: &mut dyn FnMut(&mut Ui)) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(screen()),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(20.0, 20.0), vec2(560.0, 760.0))),
                |ui| body(ui),
            );
        });
        out.textures_delta.clear();
        out
    }

    fn texts(out: &egui::FullOutput) -> Vec<String> {
        fn walk(s: &Shape, out: &mut Vec<String>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Text(t) => out.push(t.galley.job.text.clone()),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    fn rects(out: &egui::FullOutput) -> Vec<egui::epaint::RectShape> {
        let mut v = Vec::new();
        for c in &out.shapes {
            if let Shape::Rect(r) = &c.shape {
                v.push(r.clone());
            }
        }
        v
    }

    /// Two cards with a same-label button row (Accounts: "Add account" for Claude and Codex):
    /// each button gets its own id, so the first stays clickable.
    #[test]
    fn same_label_buttons_in_two_cards_are_both_clickable() {
        let ctx = Context::default();
        let mut hit = [false; 2];
        let draw = |ui: &mut Ui, hit: &mut [bool; 2], at: &mut Vec<Rect>| {
            let mut rows = Rows::new("");
            for slot in hit.iter_mut() {
                card(ui, &mut rows, |ui, rows| {
                    let before = ui.cursor().min;
                    if button_row(
                        ui,
                        rows,
                        "Add account",
                        None,
                        &[("Add…", ButtonKind::Primary)],
                    )
                    .is_some()
                    {
                        *slot = true;
                    }
                    let right = ui.max_rect().max.x;
                    at.push(Rect::from_min_max(before, pos2(right, ui.cursor().min.y)));
                });
            }
        };
        let mut at = Vec::new();
        pass(&ctx, vec![], &mut |ui| draw(ui, &mut hit, &mut at));
        // The button sits at the right end of the first card's row.
        let row = at[0];
        let p = pos2(row.max.x - 30.0, row.center().y);
        let press = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [
            vec![Event::PointerMoved(p)],
            vec![press(true)],
            vec![press(false)],
        ] {
            let mut at = Vec::new();
            pass(&ctx, events, &mut |ui| draw(ui, &mut hit, &mut at));
        }
        assert_eq!(
            hit,
            [true, false],
            "the first card's button must take the click"
        );
    }

    #[test]
    fn shows_matches_case_and_unicode() {
        let mut rows = Rows::new("  OUT ");
        assert_eq!(rows.query, "out");
        assert!(rows.shows("Active pane outline"));
        assert!(!rows.shows("Blink"));
        assert_eq!(rows.recorded, vec!["Active pane outline", "Blink"]);
        assert_eq!(rows.hits, 1);
        let mut rows = Rows::new("CỠ");
        assert_eq!(rows.query, "cỡ");
        assert!(!rows.shows("Font size"));
        let mut rows = Rows::new("");
        assert!(rows.shows("Anything"));
        assert!(matches("ä", "Ärger"), "Unicode lowercase");
        assert!(!matches("🙂", "Blink"));
    }

    #[test]
    fn a_card_without_shown_rows_draws_nothing() {
        let ctx = Context::default();
        let mut on = true;
        let mut cursor = 0.0;
        let out = pass(&ctx, vec![], &mut |ui| {
            let mut rows = Rows::new("zzz");
            section(ui, &mut rows, "Cursor");
            card(ui, &mut rows, |ui, rows| {
                toggle_row(ui, rows, "Blink", None, &mut on);
            });
            cursor = ui.cursor().min.y;
        });
        assert!(texts(&out).is_empty(), "{:?}", texts(&out));
        assert!(rects(&out).is_empty());
        assert_eq!(cursor, 20.0, "no room taken");
    }

    #[test]
    fn rows_are_42_high_with_rules_between() {
        let ctx = Context::default();
        let mut a = true;
        let mut b = false;
        let out = pass(&ctx, vec![], &mut |ui| {
            let mut rows = Rows::new("");
            section(ui, &mut rows, "Cursor");
            card(ui, &mut rows, |ui, rows| {
                let top = ui.cursor().min.y;
                toggle_row(ui, rows, "Blink", None, &mut a);
                assert_eq!(ui.cursor().min.y - top, ROW_MIN_H);
                toggle_row(ui, rows, "Other", Some("A sub line"), &mut b);
            });
        });
        let t = texts(&out);
        for want in ["Cursor", "Blink", "Other", "A sub line"] {
            assert!(t.iter().any(|s| s == want), "{want} in {t:?}");
        }
        let card = rects(&out)
            .into_iter()
            .find(|r| r.fill == twenty2nd_ui::theme::t().card)
            .expect("the card");
        assert_eq!(card.corner_radius, CARD_RADIUS.into());
        assert_eq!(card.rect.width(), 560.0);
        assert!(card.rect.height() >= 2.0 * ROW_MIN_H);
    }

    #[test]
    fn toggle_and_segmented_change_their_value() {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Abc {
            A,
            B,
        }
        let ctx = Context::default();
        let mut on = false;
        let mut seg = Abc::A;
        let mut changed = (false, false);
        let mut draw = |ui: &mut Ui, changed: &mut (bool, bool)| {
            let mut rows = Rows::new("");
            card(ui, &mut rows, |ui, rows| {
                changed.0 |= toggle_row(ui, rows, "Blink", None, &mut on);
                changed.1 |= segmented_row(
                    ui,
                    rows,
                    "Pick",
                    None,
                    &mut seg,
                    &[(Abc::A, "A"), (Abc::B, "B")],
                );
            });
        };
        pass(&ctx, vec![], &mut |ui| draw(ui, &mut changed));
        // The toggle sits at the right end of the first row; the segment B at the right end
        // of the second.
        let toggle = pos2(20.0 + 560.0 - PAD_X - 10.0, 20.0 + ROW_MIN_H / 2.0);
        let seg_b = pos2(20.0 + 560.0 - PAD_X - 10.0, 20.0 + ROW_MIN_H * 1.5);
        for at in [toggle, seg_b] {
            let press = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            pass(&ctx, vec![Event::PointerMoved(at)], &mut |ui| {
                draw(ui, &mut changed)
            });
            pass(&ctx, vec![press(true)], &mut |ui| draw(ui, &mut changed));
            pass(&ctx, vec![press(false)], &mut |ui| draw(ui, &mut changed));
        }
        assert!(on);
        assert_eq!(seg, Abc::B);
        assert_eq!(changed, (true, true));
    }

    #[test]
    fn dropdown_picks_from_its_list() {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Ab {
            Alpha,
            Beta,
        }
        let ctx = Context::default();
        let mut value = Ab::Alpha;
        let mut changed = false;
        let draw = |ui: &mut Ui, value: &mut Ab, changed: &mut bool| {
            let mut rows = Rows::new("");
            card(ui, &mut rows, |ui, rows| {
                *changed |= dropdown_row(
                    ui,
                    rows,
                    "Cursor style",
                    None,
                    value,
                    &[(Ab::Alpha, "Alpha"), (Ab::Beta, "Beta")],
                );
            });
        };
        let click =
            |ctx: &Context, at: egui::Pos2, draw: &mut dyn FnMut(&mut Ui)| -> egui::FullOutput {
                let press = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                pass(ctx, vec![Event::PointerMoved(at)], draw);
                pass(ctx, vec![press(true)], draw);
                pass(ctx, vec![press(false)], draw);
                pass(ctx, vec![], draw)
            };
        let out = pass(&ctx, vec![], &mut |ui| draw(ui, &mut value, &mut changed));
        assert!(texts(&out).iter().any(|s| s == "Alpha"));
        assert!(!texts(&out).iter().any(|s| s == "Beta"), "closed");
        let field = pos2(20.0 + 560.0 - PAD_X - 20.0, 20.0 + ROW_MIN_H / 2.0);
        let out = click(&ctx, field, &mut |ui| draw(ui, &mut value, &mut changed));
        let beta = {
            fn walk(s: &Shape, out: &mut Option<Rect>) {
                match s {
                    Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    Shape::Text(t) if t.galley.job.text == "Beta" => {
                        *out = Some(t.galley.rect.translate(t.pos.to_vec2()))
                    }
                    _ => {}
                }
            }
            let mut r = None;
            for c in &out.shapes {
                walk(&c.shape, &mut r);
            }
            r.expect("the open list shows Beta")
        };
        click(&ctx, beta.center(), &mut |ui| {
            draw(ui, &mut value, &mut changed)
        });
        assert_eq!(value, Ab::Beta);
        assert!(changed);
    }

    /// Review A10: a value too long for the row is cut with `…`, and the label keeps its one
    /// line.
    #[test]
    fn info_row_elides_a_long_value() {
        let ctx = Context::default();
        let long = "/a/very/long/data/folder/".repeat(12);
        let out = pass(&ctx, vec![], &mut |ui| {
            let mut rows = Rows::new("");
            card(ui, &mut rows, |ui, rows| {
                info_row(ui, rows, "Data folder", None, &long);
            });
        });
        let mut found = Vec::new();
        fn walk(s: &Shape, out: &mut Vec<(String, Rect)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Text(t) => out.push((
                    t.galley.job.text.clone(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, &mut found);
        }
        let (_, label) = found
            .iter()
            .find(|(t, _)| t == "Data folder")
            .expect("the label")
            .clone();
        let (value, at) = found
            .iter()
            .find(|(t, _)| t.starts_with("/a/very"))
            .expect("the value")
            .clone();
        assert!(value.ends_with('…'), "{value}");
        assert!(at.max.x <= 20.0 + 560.0, "inside the card");
        assert!(at.min.x > label.max.x, "right of the label");
        let line = ctx.fonts_mut(|f| f.row_height(&mono(LABEL_SIZE)));
        assert!(label.height() <= line + 1.0, "the label is one line");
    }

    /// A dropdown row with a sub line takes its whole height: the next row starts below it.
    #[test]
    fn dropdown_row_leaves_the_cursor_under_the_row() {
        let ctx = Context::default();
        let mut v = 80u8;
        pass(&ctx, vec![], &mut |ui| {
            let mut rows = Rows::new("");
            card(ui, &mut rows, |ui, rows| {
                let top = ui.cursor().min.y;
                dropdown_row(
                    ui,
                    rows,
                    "Quota warning level",
                    Some("Yellow dot on ⚙"),
                    &mut v,
                    &[(70, "70%"), (80, "80%")],
                );
                assert!(
                    ui.cursor().min.y - top >= ROW_MIN_H,
                    "{}",
                    ui.cursor().min.y - top
                );
            });
        });
    }

    #[test]
    fn button_and_info_rows() {
        let ctx = Context::default();
        let out = pass(&ctx, vec![], &mut |ui| {
            let mut rows = Rows::new("");
            card(ui, &mut rows, |ui, rows| {
                button_row(
                    ui,
                    rows,
                    "Quota",
                    None,
                    &[
                        ("Refresh", ButtonKind::Primary),
                        ("Other", ButtonKind::Plain),
                    ],
                );
                info_row(ui, rows, "Font", None, "IBM Plex Mono");
            });
            assert_eq!(rows.recorded, vec!["Quota", "Font"]);
        });
        let t = texts(&out);
        for want in ["Quota", "Refresh", "Other", "Font", "IBM Plex Mono"] {
            assert!(t.iter().any(|s| s == want), "{want} in {t:?}");
        }
    }

    /// Every colour a row draws text in reads at 4.5:1 on the card, and a button's label on
    /// its fill (R6).
    #[test]
    fn row_text_contrast() {
        use twenty2nd_ui::theme::{contrast, dark, light};
        for th in [dark(), light()] {
            for (name, c, bg) in [
                ("fg on card", th.fg, th.card),
                ("faint on card", th.faint, th.card),
                ("dim on card", th.dim, th.card),
                ("dim on surface", th.dim, th.surface),
                ("fg on surface", th.fg, th.surface),
                ("ink on accent", th.ink_on(th.accent), th.accent),
                ("ink on surface", th.ink_on(th.surface), th.surface),
            ] {
                let r = contrast(c, bg);
                assert!(r >= 4.5, "{} {name}: {r:.2}", th.name);
            }
        }
    }
}
