//! The quick-open launcher's drawing (Orca's `+` menu and Cmd+K in one): a square popup hung
//! under a group's `+` button. The model (the fuzzy scorer, the rows, the state and what each
//! key does) lives in `twenty2nd_core::launcher`; this module draws it with egui and reads the
//! keys. What a pick does is the view's business: [`Launcher::ui`] only reports [`Outcome`]s.

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Event, Id, Key, Modifiers, Order, Rect, Sense, Shape, Ui,
    UiBuilder,
};
use twenty2nd_accounts::Tool;
use twenty2nd_core::launcher::{self as model, LauncherKey};
use twenty2nd_ui::badge::{badge, badge_width, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, vline};
use twenty2nd_ui::tokens::FONT_CAP_TRACKING;
use twenty2nd_ui::widgets;

use crate::accounts_view::picker_rows;
use crate::draw;
use crate::egui_adapt::{ToCore, ToEgui};
use crate::theme::t;

pub use twenty2nd_core::launcher::*;

/// Submenu width.
const SUB_WIDTH: f32 = 248.0;
const PAD: f32 = 12.0;
const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 24.0;
/// The list scrolls past this height.
const LIST_MAX_H: f32 = 312.0;

/// The launcher while open: the model plus its egui drawing.
pub struct Launcher {
    core: model::Launcher,
}

impl Launcher {
    pub fn new(anchor: Rect) -> Self {
        Launcher {
            core: model::Launcher::new(anchor.to_core()),
        }
    }

    #[cfg(test)]
    pub fn query(&self) -> &str {
        self.core.query()
    }

    #[cfg(test)]
    pub fn selected(&self) -> usize {
        self.core.selected()
    }

    #[cfg(test)]
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "used by the Unix-only account tests")
    )]
    pub fn submenu_open(&self) -> bool {
        self.core.submenu_open()
    }

    fn field_id() -> Id {
        Id::unique("22nd-launcher-field-id")
    }

    /// The caret sits after the last character (so `→` opens the submenu instead of moving it).
    fn caret_at_end(&self, ctx: &egui::Context) -> bool {
        let Some(id) = ctx.data(|d| d.get_temp::<Id>(Self::field_id())) else {
            return true;
        };
        egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .is_none_or(|r| r.primary.index.0 >= self.core.query().chars().count())
    }

    /// Keys, before the field sees them (it would move its caret on the arrows and give up
    /// its focus on Enter): the same egui keys in the same order, each forwarded to the model.
    fn keys(&mut self, ctx: &egui::Context, rows: &[Row], input: &Input) -> Option<Outcome> {
        let take = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if take(Key::Escape) {
            return self.core.key(LauncherKey::Escape, true, rows, input);
        }
        take(Key::Tab);
        let (down, up) = (take(Key::ArrowDown), take(Key::ArrowUp));
        // Both in one frame: down wins, as before.
        if down {
            self.core.key(LauncherKey::Down, true, rows, input);
        } else if up {
            self.core.key(LauncherKey::Up, true, rows, input);
        }
        if self.core.submenu_open() {
            if take(Key::ArrowLeft) {
                self.core.key(LauncherKey::Left, true, rows, input);
            }
            if take(Key::ArrowRight) {
                self.core.key(LauncherKey::Right, true, rows, input);
            }
            return None;
        }
        let opens = rows
            .get(self.core.selected())
            .is_some_and(|r| r.tool.is_some());
        if opens && self.caret_at_end(ctx) && take(Key::ArrowRight) {
            self.core.key(LauncherKey::Right, true, rows, input);
        }
        None
    }

    /// Draw the launcher and run its keys. `Some` when a row was picked or it should close.
    pub fn ui(&mut self, ctx: &egui::Context, input: &Input) -> Option<Outcome> {
        let mut rows = model::rows(self.core.query(), input);
        if let Some(out) = self.keys(ctx, &rows, input) {
            return Some(out);
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 16.0);
        let anchor = self.core.anchor().to_egui();
        let x = anchor
            .min
            .x
            .min(screen.max.x - width - 8.0)
            .max(screen.min.x + 8.0);
        let pos = pos2(x, anchor.max.y + 2.0);
        let list_h = LIST_MAX_H.min((screen.max.y - pos.y - 110.0).max(ROW_H * 3.0));

        let mut changed = false;
        let mut clicked: Option<usize> = None;
        let mut chevron: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        let mut enter: Option<Pick> = None;
        let mut row_rects: Vec<Rect> = Vec::new();
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);

        let area = egui::Area::new(Id::unique("22nd-launcher"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(width);
                let back = ui.painter().add(Shape::Noop);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.add_space(PAD);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.vertical(|ui| {
                        ui.spacing_mut().text_edit_width = width - 2.0 * PAD;
                        let mut query = self.core.query().to_owned();
                        let r = widgets::field(ui, &mut query, "Search tabs, worktrees, commands");
                        if r.changed() {
                            self.core.set_query(&query);
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(Self::field_id(), r.id));
                        // Typing never leaves the field while the launcher is open.
                        if !r.has_focus() && ui.input(|i| i.focused) {
                            r.request_focus();
                        }
                        changed = r.changed();
                    });
                });
                ui.add_space(PAD - 2.0);
                let rule_y = ui.cursor().min.y;
                ui.add_space(1.0);
                if changed {
                    rows = model::rows(self.core.query(), input);
                }
                self.core.rank(&rows);
                // Enter acts on what is listed now: the same frame's typing is already in
                // the query and the rows are ranked for it.
                if ui
                    .ctx()
                    .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                {
                    enter = self.core.accept(&rows, input);
                }
                let reveal = self.core.reveal_take();
                let (selected, sub_row) = (self.core.selected(), self.core.sub_row());
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let mut last = None;
                        for (i, row) in rows.iter().enumerate() {
                            if last != Some(row.section) {
                                last = Some(row.section);
                                header(ui, row.section, width);
                            }
                            let active = selected == i || sub_row == Some(i);
                            let (rect, hit) = row_ui(ui, row, width, active);
                            row_rects.push(rect);
                            if reveal && selected == i && sub_row.is_none() {
                                ui.scroll_to_rect(rect, None);
                            }
                            if hit.hovered() && moved {
                                hovered = Some(i);
                            }
                            if hit.clicked() {
                                // A click on the `›` opens the submenu; elsewhere it runs.
                                let on_chevron = row.tool.is_some()
                                    && hit
                                        .interact_pointer_pos()
                                        .is_some_and(|p| p.x > rect.max.x - 36.0);
                                if on_chevron {
                                    chevron = Some(i);
                                } else {
                                    clicked = Some(i);
                                }
                            }
                        }
                        if rows.is_empty() {
                            let (r, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
                            ui.painter().text(
                                pos2(r.min.x + PAD, r.center().y),
                                Align2::LEFT_CENTER,
                                "No match",
                                fonts::body(),
                                t().faint,
                            );
                        }
                    });
                let foot_y = ui.cursor().min.y;
                footer(ui, width, self.core.submenu_open());
                let rect = Rect::from_min_max(
                    pos2(ui.min_rect().min.x, ui.min_rect().min.y),
                    pos2(ui.min_rect().min.x + width, ui.cursor().min.y),
                );
                ui.painter()
                    .set(back, Shape::rect_filled(rect, 0.0, t().card));
                let p = ui.painter();
                hline(p, rule_y, rect.x_range(), t().rule);
                hline(p, foot_y, rect.x_range(), t().rule);
                hline(p, rect.min.y, rect.x_range(), t().rule);
                hline(p, rect.max.y - 0.5, rect.x_range(), t().rule);
                vline(p, rect.min.x, rect.y_range(), t().rule);
                vline(p, rect.max.x - 0.5, rect.y_range(), t().rule);
                rect
            });
        let popup = area.inner.to_core();
        self.core.set_rects(popup, self.core.sub_rect());
        if let Some(pick) = enter {
            return Some(Outcome::Pick(pick));
        }

        // Pointer: hover follows the mouse (and opens an agent row's submenu), `›` opens it.
        if let Some(i) = hovered {
            self.core.select(i);
            match rows.get(i).and_then(|r| r.tool) {
                Some(_) => {
                    if self.core.sub_row() != Some(i) {
                        self.core.open_sub(i, &rows, input);
                    }
                }
                None => {
                    let inside = ctx
                        .input(|i| i.pointer.latest_pos())
                        .is_some_and(|p| self.core.sub_rect().to_egui().contains(p));
                    if !inside {
                        self.core.close_sub();
                    }
                }
            }
        }
        if let Some(i) = chevron {
            self.core.select(i);
            self.core.open_sub(i, &rows, input);
        }
        if let Some(i) = clicked {
            return rows.get(i).map(|r| Outcome::Pick(pick_of(r)));
        }
        if let Some(out) = self.sub_ui(ctx, input, &row_rects, pos.y) {
            return Some(out);
        }
        // Outside click or the window losing focus closes it; a press on the `+` is its own
        // toggle (the button decides).
        let outside = ctx.input(|i| {
            i.events.iter().any(|e| match e {
                Event::PointerButton {
                    pos, pressed: true, ..
                } => {
                    !self.core.popup().to_egui().contains(*pos)
                        && !self.core.sub_rect().to_egui().contains(*pos)
                        && !anchor.contains(*pos)
                }
                Event::WindowFocused(false) => true,
                _ => false,
            })
        });
        outside.then_some(Outcome::Close)
    }

    /// The account submenu, beside the popup at its row's height.
    fn sub_ui(
        &mut self,
        ctx: &egui::Context,
        input: &Input,
        row_rects: &[Rect],
        fallback_y: f32,
    ) -> Option<Outcome> {
        let (Some((tool, sub_sel)), Some(sub_row)) =
            (self.core.sub_selected(), self.core.sub_row())
        else {
            self.core
                .set_rects(self.core.popup(), Rect::NOTHING.to_core());
            return None;
        };
        let state = input.tools.iter().find(|s| s.tool == tool)?;
        let choices = picker_rows(state);
        let screen = ctx.content_rect();
        let y = row_rects.get(sub_row).map_or(fallback_y, |r| r.min.y - 1.0);
        let popup = self.core.popup().to_egui();
        let right = popup.max.x + 2.0;
        let x = if right + SUB_WIDTH <= screen.max.x - 4.0 {
            right
        } else {
            (popup.min.x - 2.0 - SUB_WIDTH).max(screen.min.x + 4.0)
        };
        let y = y
            .min(screen.max.y - (HEAD_H + ROW_H * choices.len() as f32) - 4.0)
            .max(screen.min.y + 4.0);
        let mut picked: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let tool_name = match tool {
            Tool::Claude => "CLAUDE ACCOUNT",
            Tool::Codex => "CODEX ACCOUNT",
        };
        let area = egui::Area::new(Id::unique("22nd-launcher-sub"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, y))
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(SUB_WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let back = ui.painter().add(Shape::Noop);
                caption(ui, tool_name, SUB_WIDTH);
                for (i, choice) in choices.iter().enumerate() {
                    let (rect, hit) =
                        ui.allocate_exact_size(vec2(SUB_WIDTH, ROW_H), Sense::click());
                    hit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, choice.text.as_str())
                    });
                    let active = sub_sel == i || hit.hovered();
                    paint_row_bg(ui, rect, active);
                    let mid = rect.center().y;
                    if choice.selected {
                        ui.painter().text(
                            pos2(rect.min.x + PAD, mid),
                            Align2::LEFT_CENTER,
                            Icon::Check.to_string(),
                            fonts::icon(13.0),
                            t().fg,
                        );
                    }
                    let label_x = rect.min.x + PAD + 22.0;
                    let detail = draw::fit_width(
                        ui.painter(),
                        &choice.detail,
                        fonts::body(),
                        SUB_WIDTH * 0.4,
                    );
                    let detail_w = draw::width(ui.painter(), &detail, fonts::body());
                    ui.painter().text(
                        pos2(rect.max.x - PAD, mid),
                        Align2::RIGHT_CENTER,
                        &detail,
                        fonts::body(),
                        twenty2nd_ui::color::c32(choice.detail_color),
                    );
                    let name = draw::fit_width(
                        ui.painter(),
                        &choice.text,
                        fonts::body(),
                        rect.max.x - PAD - detail_w - 10.0 - label_x,
                    );
                    ui.painter().text(
                        pos2(label_x, mid),
                        Align2::LEFT_CENTER,
                        name,
                        fonts::body(),
                        t().fg,
                    );
                    if hit.hovered() && moved {
                        hovered = Some(i);
                    }
                    if hit.clicked() {
                        picked = Some(i);
                    }
                }
                let rect = ui.min_rect();
                ui.painter()
                    .set(back, Shape::rect_filled(rect, 0.0, t().card));
                let p = ui.painter();
                hline(p, rect.min.y, rect.x_range(), t().rule);
                hline(p, rect.max.y - 0.5, rect.x_range(), t().rule);
                vline(p, rect.min.x, rect.y_range(), t().rule);
                vline(p, rect.max.x - 0.5, rect.y_range(), t().rule);
                rect
            });
        self.core.set_rects(self.core.popup(), area.inner.to_core());
        if let Some(i) = hovered {
            self.core.set_sub_selected(i);
        }
        if let Some(i) = picked {
            return self.core.pick_sub(i, input).map(Outcome::Pick);
        }
        None
    }
}

fn caption(ui: &mut Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEAD_H), Sense::hover());
    let galley = ui.painter().layout_job(fonts::tracked(
        &fonts::cap_text(text),
        fonts::cap(),
        t().dim,
        FONT_CAP_TRACKING,
    ));
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.min.x + PAD, y), galley, t().dim);
}

fn header(ui: &mut Ui, section: Section, width: f32) {
    caption(ui, section.title(), width);
}

fn paint_row_bg(ui: &Ui, rect: Rect, active: bool) {
    if active {
        ui.painter().rect_filled(rect, 0.0, t().selection);
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            0.0,
            t().fg,
        );
    }
}

/// One list row; returns its rect and its hit.
fn row_ui(ui: &mut Ui, row: &Row, width: f32, active: bool) -> (Rect, egui::Response) {
    let (rect, hit) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, row.entry.label.as_str())
    });
    if hit.hovered() && !active {
        ui.painter().rect_filled(rect, 0.0, t().surface);
    }
    paint_row_bg(ui, rect, active);
    let mid = rect.center().y;
    let painter = ui.painter().clone();
    painter.text(
        pos2(rect.min.x + PAD, mid),
        Align2::LEFT_CENTER,
        row.entry.icon.to_string(),
        fonts::icon(13.0),
        if active { t().fg } else { t().dim },
    );
    let label_x = rect.min.x + PAD + 24.0;
    let mut right = rect.max.x - PAD;
    if row.tool.is_some() {
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            Icon::ChevronRight.to_string(),
            fonts::icon(13.0),
            if active { t().fg } else { t().dim },
        );
        right -= 13.0 + 8.0;
    }
    if !row.entry.hint.is_empty() {
        let w = draw::width(&painter, &row.entry.hint, fonts::body());
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            &row.entry.hint,
            fonts::body(),
            t().faint,
        );
        right -= w + 10.0;
    }
    if let Some(state) = row.entry.state {
        let kind = BadgeKind::Agent(state);
        let w = badge_width(&painter, &kind);
        let at = Rect::from_min_size(pos2(right - w, mid - 9.0), vec2(w, 18.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(at)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        badge(&mut child, kind);
        right -= w + 10.0;
    }
    if !row.entry.detail.is_empty() {
        let text = draw::fit_width(
            &painter,
            &row.entry.detail,
            fonts::body(),
            (right - label_x) * 0.45,
        );
        let w = draw::width(&painter, &text, fonts::body());
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            &text,
            fonts::body(),
            t().faint,
        );
        right -= w + 12.0;
    }
    let label = draw::fit_width(&painter, &row.entry.label, fonts::body(), right - label_x);
    painter.text(
        pos2(label_x, mid),
        Align2::LEFT_CENTER,
        label,
        fonts::body(),
        t().fg,
    );
    (rect, hit)
}

/// The key hints under the list.
fn footer(ui: &mut Ui, width: f32, submenu: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let text = if submenu {
        "↑↓ move   ↵ run with account   ← back   esc close"
    } else {
        "↑↓ move   ↵ open   → account   esc close"
    };
    let font = fonts::cap();
    let text = draw::fit_width(ui.painter(), text, font.clone(), width - 2.0 * PAD);
    ui.painter().text(
        pos2(rect.min.x + PAD, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        t().faint,
    );
}
