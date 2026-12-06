//! egui widget that draws a session from a `Backend` and forwards keyboard, IME, paste and wheel input to it.

use eframe::egui::output::IMEOutput;
use eframe::egui::{
    self, Align2, EventFilter, FontFamily, FontId, IMEPurpose, Pos2, Rect, Sense, Stroke,
    ViewportCommand,
};
#[cfg(test)]
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use twenty2nd_client::Backend;
use twenty2nd_core::terminal::colors::{match_tint, screen_colors_with, Dim};
use twenty2nd_core::terminal::glyphs::{row_glyphs_with, Glyph, Marks, RunStyle};
use twenty2nd_core::terminal::input::{translate, TermInput};
use twenty2nd_core::terminal::{cell_at, exit_message, grid_size, TerminalState};
use twenty2nd_design::Rgba;
#[cfg(test)]
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Cell, Screen, Size};

use crate::egui_adapt::{events_to_core, ToCore};
use crate::find_bar::{self, FindBar};
use crate::selection::{row_span, Anchored, Point};
use crate::settings::CursorStyle;
use crate::shortcuts::{consume_view_key, Platform, ViewKey};
use crate::theme::MONO_BOLD;
use twenty2nd_ui::color::c32;
#[cfg(test)]
use twenty2nd_ui::color::rgba;
use twenty2nd_ui::theme::{t, Theme};
use twenty2nd_ui::tokens::CURSOR_BLINK_MS;
use twenty2nd_ui::widgets::blink_visible;

pub use twenty2nd_core::terminal::colors::TermLook;

/// The bar and underline cursors' thickness, in points.
const CURSOR_THICKNESS: f32 = 2.0;

/// A session's egui view: draws its [`TerminalState`] (held by the workspace core) from
/// `backend.screen(id)` each frame and forwards input to the backend.
pub struct TerminalView {
    backend: Arc<dyn Backend>,
}

impl TerminalView {
    /// View of a session, rendered from `backend.screen(id)` each frame.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self { backend }
    }

    /// Draw the session `state` belongs to into `rect`. Only a `focused` view takes the
    /// keyboard and IME; any view reports clicks so the caller can focus it.
    pub fn ui(
        &self,
        state: &mut TerminalState,
        ui: &mut egui::Ui,
        rect: Rect,
        focused: bool,
    ) -> egui::Response {
        Frame {
            backend: &self.backend,
            state,
        }
        .ui(ui, rect, focused)
    }
}

/// A session's view and state, owned together (the widget tests drive one session alone).
#[cfg(test)]
pub(crate) struct OwnedView {
    view: TerminalView,
    state: TerminalState,
}

#[cfg(test)]
impl Deref for OwnedView {
    type Target = TerminalState;
    fn deref(&self) -> &TerminalState {
        &self.state
    }
}

#[cfg(test)]
impl DerefMut for OwnedView {
    fn deref_mut(&mut self) -> &mut TerminalState {
        &mut self.state
    }
}

#[cfg(test)]
impl OwnedView {
    pub fn new(backend: Arc<dyn Backend>, id: SessionId) -> Self {
        Self {
            view: TerminalView::new(backend),
            state: TerminalState::new(id),
        }
    }

    /// [`TerminalState::set_pane`] with an egui colour.
    pub fn set_pane(&mut self, surface: egui::Color32, level: f32, pad: f32) {
        self.state.set_pane(rgba(surface), level, pad);
    }

    /// The find bar, while open.
    pub(crate) fn find(&self) -> Option<&FindBar> {
        self.state.find.as_ref()
    }

    pub(crate) fn find_mut(&mut self) -> Option<&mut FindBar> {
        self.state.find.as_mut()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, rect: Rect, focused: bool) -> egui::Response {
        self.view.ui(&mut self.state, ui, rect, focused)
    }
}

/// One frame of a session's view: the backend it draws from and its state.
struct Frame<'a> {
    backend: &'a Arc<dyn Backend>,
    state: &'a mut TerminalState,
}

impl Frame<'_> {
    /// Draw the session into `rect`. Only a `focused` view takes the keyboard and IME; any
    /// view reports clicks so the caller can focus it.
    fn ui(&mut self, ui: &mut egui::Ui, rect: Rect, focused: bool) -> egui::Response {
        let id = egui::Id::unique(("22nd-terminal", self.state.id));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        if self.state.find.is_some() && (response.clicked() || response.drag_started()) {
            if let Some(f) = &mut self.state.find {
                f.terminal_clicked();
            }
            response.request_focus();
        }
        // With the find bar open its field has the keyboard (until the terminal is clicked).
        let mut keyboard = focused
            && self
                .state
                .find
                .as_ref()
                .is_none_or(FindBar::terminal_has_keys);
        if focused && self.state.find.is_none() || keyboard && self.state.find.is_some() {
            // The terminal owns the keyboard: Tab, arrows and Escape go to the PTY, not focus moves.
            response.request_focus();
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }

        let font_size = self.state.look.font_size;
        let font = FontId::monospace(font_size);
        let bold = FontId::new(font_size, FontFamily::Name(MONO_BOLD.into()));
        let cell = ui
            .ctx()
            .fonts_mut(|f| egui::vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));
        // Rows are `FONT_TERM_LINE` apart at the design size (ui-2 `.term` 14/22), scaled with
        // the font size; glyphs sit centred in them.
        let row_h = cell.y;
        let cell = egui::vec2(cell.x, cell.y.max(self.state.look.line_height()));

        let inner = rect.shrink(self.state.pad);
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let origin = Pos2::new(snap(inner.min.x), snap(inner.min.y));
        let size = grid_size(inner.size().to_core(), cell.to_core());
        if self.state.last_size != Some(size) {
            if let Err(e) = self.backend.resize(self.state.id, size) {
                eprintln!("22nd: terminal resize failed: {e:#}");
            }
            self.state.last_size = Some(size);
            self.state.selection = None;
        }

        let painter = ui.painter_at(rect);
        // The terminal surface: the caller's pane fill, or else the terminal background.
        // Default-background cells paint nothing, so they show it.
        let surface = self.state.surface.unwrap_or_else(|| {
            painter.rect_filled(rect, 0.0, t().term_bg);
            t().src.term_bg
        });
        let Some(mut screen) = self.backend.screen(self.state.id) else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "connecting…",
                font,
                t().faint,
            );
            return response;
        };

        let mut find_scrolled = false;
        // The bar closed this frame: the frame's typing was the field's (an input method
        // commits the field's composition together with the Escape that closes it).
        let mut find_closed = false;
        let platform = self.state.platform;
        if focused && ui.input_mut(|i| consume_view_key(i, platform, ViewKey::Find)) {
            self.state
                .find
                .get_or_insert_with(|| FindBar::on(platform))
                .focus_field();
            keyboard = false;
        }
        if let Some(find) = &mut self.state.find {
            let out = find_bar::update(
                find,
                ui,
                self.backend.as_ref(),
                self.state.id,
                &screen,
                focused,
            );
            if out.close {
                self.close_find(&response);
                keyboard = focused;
                find_closed = true;
            }
            find_scrolled = out.scrolled;
        }
        if find_scrolled {
            if let Some(s) = self.backend.screen(self.state.id) {
                screen = s;
            }
        }

        self.follow_selection(&screen);
        self.track_selection(ui, &response, &screen, origin, cell, size);
        let typing = keyboard && !find_closed;
        if self.handle_input(ui, &screen, typing, response.hovered(), cell.y) {
            if let Some(s) = self.backend.screen(self.state.id) {
                screen = s;
                self.follow_selection(&screen);
            }
        }

        let cursor_rect = Rect::from_min_size(
            origin
                + egui::vec2(
                    screen.cursor.0 as f32 * cell.x,
                    screen.cursor.1 as f32 * cell.y,
                ),
            cell,
        );
        if keyboard {
            ui.ctx().output_mut(|o| {
                o.ime = Some(IMEOutput {
                    purpose: IMEPurpose::Terminal,
                    rect: inner,
                    cursor_rect,
                    should_interrupt_composition: false,
                })
            });
        }

        let window_focused = ui.input(|i| i.focused);
        // The cursor blinks only while it is on, the pane and the window are focused; any typing
        // (which `handle_input` stamps) restarts the visible phase. Nothing repaints otherwise.
        let now = ui.input(|i| i.time);
        let blinking = self.state.look.blink && focused && window_focused;
        let phase_visible = if blinking {
            let since = *self.state.blink_since.get_or_insert(now);
            let period = CURSOR_BLINK_MS as u64;
            let elapsed = Duration::from_secs_f64((now - since).max(0.0));
            let into = (elapsed.as_millis() % u128::from(period.max(1))) as u64;
            ui.ctx()
                .request_repaint_after(Duration::from_millis(period.max(1) - into));
            blink_visible(elapsed, period)
        } else {
            self.state.blink_since = None;
            true
        };
        let cursor = (screen.cursor_visible && self.state.preedit.is_empty() && phase_visible)
            .then_some(screen.cursor);
        let renderer = Renderer {
            painter: &painter,
            origin,
            cell,
            text_dy: snap((cell.y - row_h) / 2.0),
            font,
            bold,
        };
        // Each cell's colours once per frame, shared by the backgrounds and the glyphs.
        let dim = (self.state.text_level < 1.0).then_some(Dim {
            level: self.state.text_level,
            surface,
        });
        let lift = self
            .state
            .look
            .improve_contrast
            .then_some((&mut self.state.contrast, surface));
        let colors = screen_colors_with(t().src, &screen.cells, dim, lift);
        renderer.backgrounds(&screen, &colors);
        let find_spans = self.state.find.as_ref().map_or_else(Vec::new, |f| {
            find_bar::spans(
                f.matches(),
                f.current(),
                screen.display_offset,
                screen.size.rows,
                screen.size.cols,
            )
        });
        renderer.find_matches(&screen, &find_spans);
        if let Some((start, end)) = self.state.selection.as_ref().and_then(Anchored::visible) {
            renderer.selection(&screen, start, end);
        }
        // Block, focused pane in a focused window: filled with the glyph in the terminal
        // background; otherwise a flat surface plate (no outline box), the glyph stays readable.
        // Bar and underline never cover the glyph; they dim to `faint` when unfocused.
        let active = window_focused && focused;
        let shape = self.state.look.cursor;
        let block = cursor.filter(|_| active && shape == CursorStyle::Block);
        if cursor.is_some() {
            let (col, row) = screen.cursor;
            let idx = row as usize * screen.size.cols as usize + col as usize;
            let mut rect = cursor_rect;
            if screen.cells.get(idx).is_some_and(|c| c.wide) {
                rect.max.x += cell.x;
            }
            let mut color = if active { t().term_fg } else { t().faint };
            match shape {
                CursorStyle::Block if active => {}
                CursorStyle::Block => color = t().surface,
                CursorStyle::Bar => rect.max.x = rect.min.x + CURSOR_THICKNESS,
                CursorStyle::Underline => rect.min.y = rect.max.y - CURSOR_THICKNESS,
            }
            painter.rect_filled(rect, 0.0, color);
        }
        // After the selection and the cursor fills, which are opaque and would hide the match.
        renderer.current_match_outline(t(), &find_spans);
        let selected = self.state.selection.as_ref().and_then(Anchored::visible);
        let plate = cursor.filter(|_| block.is_none() && shape == CursorStyle::Block);
        renderer.glyphs(&screen, &colors, block, plate, selected, &find_spans);
        if !self.state.preedit.is_empty() {
            renderer.preedit(&self.state.preedit, cursor_rect.min);
        }
        if let Some(exit) = self.backend.info(self.state.id).and_then(|i| i.exit) {
            painter.text(
                rect.left_bottom() + egui::vec2(self.state.pad, -self.state.pad),
                Align2::LEFT_BOTTOM,
                exit_message(exit.code),
                FontId::monospace(font_size),
                t().dim,
            );
        }
        if let Some(find) = &mut self.state.find {
            let out = find_bar::show(
                find,
                ui,
                rect,
                self.backend.as_ref(),
                self.state.id,
                &screen,
                focused,
            );
            self.state.bar_pressed = out.pressed;
            if out.close {
                self.close_find(&response);
            }
        }
        response
    }

    /// Close the find bar; the terminal takes the keyboard back.
    fn close_find(&mut self, response: &egui::Response) {
        self.state.find = None;
        response.request_focus();
    }

    /// Keep the selection on its text as `screen` moves, or drop it.
    fn follow_selection(&mut self, screen: &Screen) {
        if self
            .state
            .selection
            .as_mut()
            .is_some_and(|s| !s.follow(screen))
        {
            self.state.selection = None;
        }
    }

    /// Press-drag-release selects cells; a click without a drag clears the selection.
    fn track_selection(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        screen: &Screen,
        origin: Pos2,
        cell: egui::Vec2,
        size: Size,
    ) {
        let at = |pos: Pos2| cell_at(pos.to_core(), origin.to_core(), cell.to_core(), size);
        if response.drag_started() {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                self.state.selection = Some(Anchored::start(screen, at(pos)));
            }
        }
        if response.dragged() {
            if let (Some(sel), Some(pos)) =
                (&mut self.state.selection, response.interact_pointer_pos())
            {
                sel.drag_to(screen, at(pos));
            }
        }
        if response.clicked() {
            self.state.selection = None;
        }
    }

    /// Forward this frame's input to the backend: everything when `focused`, otherwise only the
    /// wheel over a hovered view. Returns true when the viewport scrolled.
    fn handle_input(
        &mut self,
        ui: &egui::Ui,
        screen: &Screen,
        focused: bool,
        hovered: bool,
        cell_h: f32,
    ) -> bool {
        // A visible selection decides "copy, not ^C", even when its text trims to nothing.
        let has_selection = self.state.selection.is_some();
        let held = self.state.held;
        let mut input = ui.input(|i| {
            self.state.held = i.modifiers.to_core();
            translate(
                self.state.platform,
                &events_to_core(&i.events),
                held,
                screen,
                has_selection,
                hovered,
                cell_h,
            )
        });
        if !focused {
            input = TermInput {
                wheel_lines: input.wheel_lines,
                ..TermInput::default()
            };
        }
        if input.quit {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if let Some(preedit) = input.preedit {
            self.state.preedit = preedit;
        }
        if input.copy {
            if let Some(sel) = &self.state.selection {
                let text = sel.text();
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                }
            }
            // Windows Terminal dismisses the selection on copy, so the next Ctrl+C interrupts.
            if self.state.platform == Platform::Windows {
                self.state.selection = None;
            }
        }

        let mut scrolled = false;
        self.state.scroll_acc += input.wheel_lines;
        let whole = self.state.scroll_acc.trunc();
        if whole != 0.0 {
            let _ = self.backend.scroll(self.state.id, whole as i32);
            self.state.scroll_acc -= whole;
            scrolled = true;
        }

        if !input.bytes.is_empty() {
            self.state.selection = None;
            self.state.blink_since = Some(ui.input(|i| i.time));
            // Typing while scrolled back jumps to the live output, like other terminals.
            if screen.display_offset > 0 {
                let _ = self
                    .backend
                    .scroll(self.state.id, -(screen.display_offset as i32));
                scrolled = true;
            }
            // Fails only once the session has gone; nothing useful to do with the bytes then.
            let _ = self.backend.write(self.state.id, &input.bytes);
        }
        scrolled
    }
}

struct Renderer<'a> {
    painter: &'a egui::Painter,
    origin: Pos2,
    cell: egui::Vec2,
    /// Glyphs are drawn this far below the top of their cell.
    text_dy: f32,
    font: FontId,
    bold: FontId,
}

impl Renderer<'_> {
    fn pos(&self, col: usize, row: usize) -> Pos2 {
        self.origin + egui::vec2(col as f32 * self.cell.x, row as f32 * self.cell.y)
    }

    fn rows<'s>(&self, screen: &'s Screen) -> impl Iterator<Item = (usize, &'s [Cell])> {
        let cols = (screen.size.cols as usize).max(1);
        screen.cells.chunks(cols).enumerate()
    }

    /// Fill runs of non-default background per row; `colors` are the cells' ([`screen_colors`]).
    fn backgrounds(&self, screen: &Screen, colors: &[(Rgba, Rgba)]) {
        let term_bg = t().src.term_bg;
        let cols = (screen.size.cols as usize).max(1);
        for (row, cells) in self.rows(screen) {
            let colors = &colors[row * cols..row * cols + cells.len()];
            let mut run: Option<(usize, Rgba)> = None;
            for col in 0..=cells.len() {
                let bg = colors.get(col).map(|c| c.1).filter(|&bg| bg != term_bg);
                if let Some((start, run_bg)) = run {
                    if bg == Some(run_bg) {
                        continue;
                    }
                    let min = self.pos(start, row);
                    let max = self.pos(col, row) + egui::vec2(0.0, self.cell.y);
                    self.painter
                        .rect_filled(Rect::from_min_max(min, max), 0.0, c32(run_bg));
                }
                run = bg.map(|bg| (col, bg));
            }
        }
    }

    /// Square highlight behind the selected cells, drawn over the cell backgrounds.
    fn selection(&self, screen: &Screen, start: Point, end: Point) {
        for row in start.1..=end.1.min(screen.size.rows.saturating_sub(1)) {
            if let Some(span) = row_span(start, end, row, screen.size.cols) {
                let min = self.pos(span.start as usize, row as usize);
                let max = self.pos(span.end as usize, row as usize) + egui::vec2(0.0, self.cell.y);
                self.painter
                    .rect_filled(Rect::from_min_max(min, max), 0.0, t().selection);
            }
        }
    }

    /// Highlight behind every visible find match; the current one is a solid plate.
    fn find_matches(&self, _screen: &Screen, spans: &[find_bar::Span]) {
        for s in spans {
            let min = self.pos(s.col_start as usize, s.row as usize);
            let max = self.pos(s.col_end as usize, s.row as usize) + egui::vec2(0.0, self.cell.y);
            let fill = if s.current {
                t().waiting
            } else {
                c32(match_tint(t().src))
            };
            self.painter
                .rect_filled(Rect::from_min_max(min, max), 0.0, fill);
        }
    }

    /// An outline around the current match, drawn above the selection so it stays findable
    /// when the selection's opaque fill covers its plate.
    fn current_match_outline(&self, theme: &Theme, spans: &[find_bar::Span]) {
        for s in spans.iter().filter(|s| s.current) {
            let min = self.pos(s.col_start as usize, s.row as usize);
            let max = self.pos(s.col_end as usize, s.row as usize) + egui::vec2(0.0, self.cell.y);
            self.painter.rect_stroke(
                Rect::from_min_max(min, max),
                0.0,
                Stroke::new(1.5, theme.waiting),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Glyphs and underlines. The cell under a block `cursor` is drawn in the terminal background.
    fn glyphs(
        &self,
        screen: &Screen,
        colors: &[(Rgba, Rgba)],
        cursor: Option<(u16, u16)>,
        plate: Option<(u16, u16)>,
        selection: Option<(Point, Point)>,
        spans: &[find_bar::Span],
    ) {
        let cols = (screen.size.cols as usize).max(1);
        for (row, cells) in self.rows(screen) {
            let row_colors = &colors[row * cols..row * cols + cells.len()];
            let cursor_col = cursor
                .filter(|&(_, r)| r as usize == row)
                .map(|(c, _)| c as usize);
            let plate_col = plate
                .filter(|&(_, r)| r as usize == row)
                .map(|(c, _)| c as usize);
            let selected =
                selection.and_then(|(a, b)| row_span(a, b, row as u16, screen.size.cols));
            let matched = spans
                .iter()
                .find(|s| s.current && s.row as usize == row)
                .map(|s| s.col_start..s.col_end);
            let tinted = spans
                .iter()
                .filter(|s| !s.current && s.row as usize == row)
                .map(|s| s.col_start..s.col_end)
                .collect();
            let marks = Marks {
                selected,
                plate_col,
                matched,
                tinted,
            };
            for glyph in row_glyphs_with(t().src, cells, row_colors, cursor_col, marks) {
                match glyph {
                    Glyph::Underline { col, cells, fg } => {
                        let p = self.pos(col, row);
                        self.painter.hline(
                            p.x..=p.x + cells as f32 * self.cell.x,
                            p.y + self.cell.y - 1.0,
                            Stroke::new(1.0, c32(fg)),
                        );
                    }
                    Glyph::Run { col, text, style } => {
                        self.painter.text(
                            self.pos(col, row) + egui::vec2(0.0, self.text_dy),
                            Align2::LEFT_TOP,
                            text,
                            self.font(style.bold),
                            c32(style.fg),
                        );
                    }
                    Glyph::Cell {
                        col,
                        text,
                        wide,
                        style,
                    } => self.draw_cell(&text, wide, col, row, style),
                }
            }
        }
    }

    fn font(&self, bold: bool) -> FontId {
        if bold {
            self.bold.clone()
        } else {
            self.font.clone()
        }
    }

    /// A non-ASCII, combining or wide cell, positioned on its own so a fallback font's
    /// advance cannot shift the rest of the row. Wide glyphs are centred over two cells.
    fn draw_cell(&self, text: &str, wide: bool, col: usize, row: usize, style: RunStyle) {
        let galley =
            self.painter
                .layout_no_wrap(text.to_owned(), self.font(style.bold), c32(style.fg));
        let mut pos = self.pos(col, row) + egui::vec2(0.0, self.text_dy);
        if wide {
            pos.x += ((2.0 * self.cell.x - galley.size().x) / 2.0).max(0.0);
        }
        self.painter.galley(pos, galley, c32(style.fg));
    }

    /// IME composition text over the cursor, underlined.
    fn preedit(&self, text: &str, pos: Pos2) {
        let galley = self
            .painter
            .layout_no_wrap(text.to_owned(), self.font.clone(), t().term_fg);
        let rect = Rect::from_min_size(pos, egui::vec2(galley.size().x, self.cell.y));
        self.painter.rect_filled(rect, 0.0, t().term_bg);
        self.painter
            .galley(pos + egui::vec2(0.0, self.text_dy), galley, t().term_fg);
        self.painter.hline(
            rect.x_range(),
            rect.max.y - 1.0,
            Stroke::new(1.0, t().term_fg),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::terminal::PADDING_X;
    use twenty2nd_ui::theme::{dark, light};

    mod on_backend {
        use std::sync::Arc;

        use super::super::{OwnedView, TermLook};
        use crate::fake_backend::{blank_screen, Call, FakeBackend};
        use eframe::egui::{self, Event, Rect};
        use twenty2nd_term::Size;

        fn rect(w: f32, h: f32) -> Rect {
            Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h))
        }

        fn frame(
            ctx: &egui::Context,
            view: &mut OwnedView,
            area: Rect,
            focused: bool,
            events: Vec<Event>,
        ) -> egui::FullOutput {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                view.ui(ui, area, focused);
            });
            out.textures_delta.clear();
            out
        }

        /// `frame` with `held` as the frame's modifiers.
        fn frame_held(
            ctx: &egui::Context,
            view: &mut OwnedView,
            events: Vec<Event>,
            held: egui::Modifiers,
        ) -> egui::FullOutput {
            // egui-winit reports a modifier change as an event ahead of the keys.
            let mut all = vec![Event::ModifiersChanged(held)];
            all.extend(events);
            let input = egui::RawInput {
                events: all,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                view.ui(ui, rect(800.0, 600.0), true);
            });
            out.textures_delta.clear();
            out
        }

        /// Text the frame put on the clipboard.
        fn copied(out: &egui::FullOutput) -> Option<String> {
            out.platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            })
        }

        /// `rows` (top to bottom) written into a blank 80x24 screen, cursor below them.
        fn text_screen(rows: &[&str], display_offset: usize) -> twenty2nd_term::Screen {
            let size = Size { cols: 80, rows: 24 };
            let mut s = blank_screen(size);
            for (r, text) in rows.iter().enumerate() {
                for (c, ch) in text.chars().enumerate() {
                    s.cells[r * 80 + c].ch = ch;
                }
            }
            s.cursor = (0, rows.len() as u16);
            s.cursor_visible = display_offset == 0;
            s.display_offset = display_offset;
            s
        }

        #[test]
        fn copy_after_scrolling_takes_the_selected_text() {
            let (backend, mut view) = setup();
            let ctx = egui::Context::default();
            let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
            let rows: Vec<&str> = lines.iter().map(String::as_str).collect();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&rows[3..], 0));
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            // Select "line 4" .. "line 5" (viewport rows 1-2).
            let screen = text_screen(&rows[3..], 0);
            let mut sel = crate::selection::Anchored::start(&screen, (0, 1));
            sel.drag_to(&screen, (5, 2));
            view.selection = Some(sel);
            // Scroll back by 3: the same text is now on rows 4-5.
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&rows, 3));
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(copied(&out).as_deref(), Some("line 4\nline 5"));
        }

        /// A Windows view over "hello" with "ell" selected when `select`.
        fn windows_view(select: bool) -> (Arc<FakeBackend>, OwnedView, egui::Context) {
            let (backend, mut view) = setup();
            view.set_platform(twenty2nd_os::Platform::Windows);
            let screen = text_screen(&["hello"], 0);
            backend.screens.lock().unwrap().insert(7, screen.clone());
            let ctx = egui::Context::default();
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            if select {
                let mut sel = crate::selection::Anchored::start(&screen, (1, 0));
                sel.drag_to(&screen, (3, 0));
                view.selection = Some(sel);
            }
            (backend, view, ctx)
        }

        /// Every text shape's (text, colour) and every filled rect's colour in `out`.
        fn texts_and_fills(
            out: &egui::FullOutput,
        ) -> (Vec<(String, egui::Color32)>, Vec<egui::Color32>) {
            fn walk(
                s: &egui::Shape,
                texts: &mut Vec<(String, egui::Color32)>,
                fills: &mut Vec<egui::Color32>,
            ) {
                match s {
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts, fills)),
                    egui::Shape::Text(t) => {
                        let color = t
                            .galley
                            .job
                            .sections
                            .first()
                            .map_or(t.fallback_color, |s| s.format.color);
                        texts.push((t.galley.text().to_owned(), color));
                    }
                    egui::Shape::Rect(r) => fills.push(r.fill),
                    _ => {}
                }
            }
            let (mut texts, mut fills) = (Vec::new(), Vec::new());
            for c in &out.shapes {
                walk(&c.shape, &mut texts, &mut fills);
            }
            (texts, fills)
        }

        #[test]
        fn pad_insets_the_grid() {
            fn hello_x(shape: &egui::Shape) -> Option<f32> {
                match shape {
                    egui::Shape::Vec(v) => v.iter().find_map(hello_x),
                    egui::Shape::Text(t) if t.galley.text() == "hello" => Some(t.pos.x),
                    _ => None,
                }
            }
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            let ctx = egui::Context::default();
            let mut x_at = |pad: f32| {
                view.set_pane(twenty2nd_ui::theme::t().pane, 1.0, pad);
                let out = frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
                out.shapes.iter().find_map(|c| hello_x(&c.shape)).unwrap()
            };
            assert_eq!(x_at(8.0), 8.0);
            assert_eq!(x_at(16.0), 16.0);
        }

        #[test]
        fn inactive_body_is_dimmed_not_cursor_or_selection() {
            use twenty2nd_ui::theme::{dim_toward, t};
            let (backend, mut view) = setup();
            let mut screen = text_screen(&["hello", "world"], 0);
            screen.cursor = (2, 2);
            backend.screens.lock().unwrap().insert(7, screen.clone());
            let ctx = egui::Context::default();
            let surface = t().pane_inactive;
            view.set_pane(surface, 0.55, super::PADDING_X);
            // The first frame sizes the grid, which drops any selection.
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            let mut sel = crate::selection::Anchored::start(&screen, (0, 1));
            sel.drag_to(&screen, (4, 1));
            view.selection = Some(sel);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            let (texts, fills) = texts_and_fills(&out);
            let hello = texts
                .iter()
                .find(|(s, _)| s == "hello")
                .expect("hello drawn");
            assert_eq!(
                hello.1,
                dim_toward(t().term_fg, surface, 0.55),
                "body text dimmed"
            );
            // The selection fill and the unfocused cursor plate keep their colours.
            assert!(fills.contains(&t().selection), "selection fill");
            assert!(fills.contains(&t().surface), "cursor plate");
            // The view leaves the caller's pane fill alone: no square term_bg surface over it.
            assert!(!fills.contains(&t().term_bg), "no surface painted");
            // Selected text stays readable on the selection fill.
            let world = texts
                .iter()
                .find(|(s, _)| s == "world")
                .expect("world drawn");
            assert!(twenty2nd_ui::theme::contrast(world.1, t().selection) >= 4.5);

            // At full level (the active pane) the text is untouched.
            view.set_pane(t().pane, 1.0, super::PADDING_X);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            let (texts, _) = texts_and_fills(&out);
            let hello = texts
                .iter()
                .find(|(s, _)| s == "hello")
                .expect("hello drawn");
            assert_eq!(hello.1, t().term_fg);
        }

        /// `frame` at egui time `time`, the window focused or not.
        fn frame_at(
            ctx: &egui::Context,
            view: &mut OwnedView,
            time: f64,
            pane_focused: bool,
            window_focused: bool,
            events: Vec<Event>,
        ) -> egui::FullOutput {
            let input = egui::RawInput {
                time: Some(time),
                focused: window_focused,
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                view.ui(ui, rect(800.0, 600.0), pane_focused);
            });
            out.textures_delta.clear();
            out
        }

        fn repaint_delay(out: &egui::FullOutput) -> std::time::Duration {
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        }

        /// Every filled rect (rect, fill) in `out`.
        fn rects(out: &egui::FullOutput) -> Vec<(Rect, egui::Color32)> {
            fn walk(s: &egui::Shape, v: &mut Vec<(Rect, egui::Color32)>) {
                match s {
                    egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, v)),
                    egui::Shape::Rect(r) => v.push((r.rect, r.fill)),
                    _ => {}
                }
            }
            let mut v = Vec::new();
            for c in &out.shapes {
                walk(&c.shape, &mut v);
            }
            v
        }

        fn resizes(b: &FakeBackend) -> usize {
            b.calls()
                .iter()
                .filter(|c| matches!(c, Call::Resize(..)))
                .count()
        }

        fn look(f: impl FnOnce(&mut TermLook)) -> TermLook {
            let mut l = TermLook::default();
            f(&mut l);
            l
        }

        #[test]
        fn font_size_changes_cell_and_resizes_once() {
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            let ctx = egui::Context::default();
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 1);
            let rows_at = |size: f32| {
                (((600.0 - 2.0 * super::PADDING_X) / (size * 22.0 / 14.0).round()).floor()) as u16
            };
            assert_eq!(view.last_size().unwrap().rows, rows_at(14.0));
            assert_eq!(
                rows_at(14.0),
                (600.0 - 2.0 * super::PADDING_X).div_euclid(22.0) as u16
            );
            view.set_look(look(|l| l.font_size = 16.0));
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 2, "one resize for the step");
            assert_eq!(view.last_size().unwrap().rows, rows_at(16.0));
            // The ceiling: set again at 24, then once more (⌘+ held): no further resize.
            view.set_look(look(|l| l.font_size = 24.0));
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 3);
            view.set_look(look(|l| l.font_size = 24.0));
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 3, "24 stays");
            assert_eq!(view.last_size().unwrap().rows, rows_at(24.0));
            // Out-of-range sizes clamp in the view.
            view.set_look(look(|l| l.font_size = 40.0));
            frame(&ctx, &mut view, rect(800.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 3, "40 clamps to 24");
        }

        #[test]
        fn improve_contrast_lifts_dim_text_only_when_on() {
            let (backend, mut view) = setup();
            let mut screen = text_screen(&["hello"], 0);
            for c in &mut screen.cells[..5] {
                c.fg = twenty2nd_term::Rgb(0x55, 0x55, 0x55);
            }
            backend.screens.lock().unwrap().insert(7, screen);
            let ctx = egui::Context::default();
            let color = |view: &mut OwnedView| {
                let out = frame(&ctx, view, rect(800.0, 600.0), false, vec![]);
                texts_and_fills(&out)
                    .0
                    .into_iter()
                    .find(|(s, _)| s == "hello")
                    .unwrap()
                    .1
            };
            let program = color(&mut view);
            view.set_look(look(|l| l.improve_contrast = true));
            let lifted = color(&mut view);
            assert_ne!(program, lifted);
            assert!(twenty2nd_ui::theme::contrast(lifted, twenty2nd_ui::theme::t().term_bg) >= 3.0);
            view.set_look(TermLook::default());
            assert_eq!(color(&mut view), program, "off again: the program's colour");
        }

        #[test]
        fn contrast_lifts_against_the_pane_fill() {
            use twenty2nd_ui::theme::contrast;
            let (backend, mut view) = setup();
            let mut screen = text_screen(&["hello"], 0);
            for c in &mut screen.cells[..5] {
                c.fg = twenty2nd_term::Rgb(0x55, 0x55, 0x55);
            }
            backend.screens.lock().unwrap().insert(7, screen);
            let ctx = egui::Context::default();
            // A light pane fill: default-background cells paint nothing, so the text sits on it.
            let fill = egui::Color32::from_rgb(0x77, 0x77, 0x77);
            view.set_pane(fill, 1.0, super::PADDING_X);
            view.set_look(look(|l| l.improve_contrast = true));
            let hello = |view: &mut OwnedView| {
                let out = frame(&ctx, view, rect(800.0, 600.0), true, vec![]);
                texts_and_fills(&out)
                    .0
                    .into_iter()
                    .find(|(s, _)| s == "hello")
                    .unwrap()
                    .1
            };
            let c = hello(&mut view);
            assert!(contrast(c, fill) >= 3.0, "{c:?} on the pane fill");
            // The fill changing without a theme change must not reuse the old result.
            let dark_fill = egui::Color32::from_rgb(0x30, 0x30, 0x30);
            view.set_pane(dark_fill, 1.0, super::PADDING_X);
            let c = hello(&mut view);
            assert!(contrast(c, dark_fill) >= 3.0, "{c:?} on the new fill");
        }

        #[test]
        fn bar_and_underline_cursor_shapes() {
            use crate::settings::CursorStyle;
            use twenty2nd_ui::theme::t;
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            let ctx = egui::Context::default();
            let cursor_rects = |view: &mut OwnedView, pane: bool| {
                let out = frame(&ctx, view, rect(800.0, 600.0), pane, vec![]);
                let colour = if pane { t().term_fg } else { t().faint };
                rects(&out)
                    .into_iter()
                    .filter(|(_, c)| *c == colour)
                    .map(|(r, _)| r)
                    .collect::<Vec<_>>()
            };
            view.set_look(look(|l| l.cursor = CursorStyle::Bar));
            let bar = cursor_rects(&mut view, true);
            assert_eq!(bar.len(), 1);
            assert_eq!((bar[0].width(), bar[0].height()), (2.0, 22.0));
            view.set_look(look(|l| l.cursor = CursorStyle::Underline));
            let under = cursor_rects(&mut view, true);
            assert_eq!(under.len(), 1);
            assert_eq!(under[0].height(), 2.0);
            assert!(under[0].width() > 2.0);
            assert_eq!(under[0].max.y, bar[0].max.y, "at the cell's bottom");
            // Unfocused pane: the same shape in `faint`.
            let faint = cursor_rects(&mut view, false);
            assert_eq!(faint.len(), 1);
            assert_eq!(faint[0], under[0]);
            // The glyph under a bar is not recoloured as under a block.
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            assert!(!rects(&out).iter().any(|(_, c)| *c == t().surface));
        }

        #[test]
        fn blink_off_requests_no_repaint() {
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            let ctx = egui::Context::default();
            for i in 0..4 {
                frame_at(&ctx, &mut view, f64::from(i) * 0.1, true, true, vec![]);
            }
            let out = frame_at(&ctx, &mut view, 0.5, true, true, vec![]);
            assert!(
                repaint_delay(&out) > std::time::Duration::from_secs(1),
                "{:?}",
                repaint_delay(&out)
            );
        }

        #[test]
        fn blink_on_repaints_only_while_focused() {
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            view.set_look(look(|l| l.blink = true));
            let ctx = egui::Context::default();
            frame_at(&ctx, &mut view, 0.0, true, true, vec![]);
            frame_at(&ctx, &mut view, 0.1, true, true, vec![]);
            let out2 = frame_at(&ctx, &mut view, 0.2, true, true, vec![]);
            assert!(repaint_delay(&out2) <= std::time::Duration::from_millis(500));
            // Window unfocused: nothing.
            let out = frame_at(&ctx, &mut view, 0.3, true, false, vec![]);
            assert!(repaint_delay(&out) > std::time::Duration::from_secs(1));
            // Pane unfocused: nothing.
            let out = frame_at(&ctx, &mut view, 0.4, false, true, vec![]);
            assert!(repaint_delay(&out) > std::time::Duration::from_secs(1));
        }

        #[test]
        fn typing_restarts_blink_phase() {
            use twenty2nd_ui::theme::t;
            let (backend, mut view) = setup();
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, text_screen(&["hello"], 0));
            view.set_look(look(|l| l.blink = true));
            let ctx = egui::Context::default();
            let shown = |out: &egui::FullOutput| rects(out).iter().any(|(_, c)| *c == t().term_fg);
            assert!(shown(&frame_at(&ctx, &mut view, 0.0, true, true, vec![])));
            assert!(
                !shown(&frame_at(&ctx, &mut view, 0.6, true, true, vec![])),
                "off phase"
            );
            let typed = frame_at(
                &ctx,
                &mut view,
                0.7,
                true,
                true,
                vec![Event::Text("a".into())],
            );
            assert!(shown(&typed), "typing shows the cursor again");
            assert!(
                shown(&frame_at(&ctx, &mut view, 1.1, true, true, vec![])),
                "still its first half"
            );
            assert!(
                !shown(&frame_at(&ctx, &mut view, 1.3, true, true, vec![])),
                "off half of the new cycle"
            );
        }

        #[test]
        fn windows_ctrl_c_in_view_copies_a_selection_or_interrupts() {
            let (backend, mut view, ctx) = windows_view(true);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(copied(&out).as_deref(), Some("ell"));
            assert!(writes(&backend).is_empty());

            let (backend, mut view, ctx) = windows_view(false);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(copied(&out), None);
            assert_eq!(writes(&backend), vec![Call::Write(7, vec![0x03])]);
        }

        #[test]
        fn windows_copy_clears_the_selection_so_the_next_ctrl_c_interrupts() {
            let ctrl_shift = egui::Modifiers {
                ctrl: true,
                command: true,
                shift: true,
                ..egui::Modifiers::NONE
            };
            let ctrl_shift_c = Event::Key {
                key: egui::Key::C,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: ctrl_shift,
            };
            for copy in [Event::Copy, ctrl_shift_c] {
                let (backend, mut view, ctx) = windows_view(true);
                let out = frame(
                    &ctx,
                    &mut view,
                    rect(800.0, 600.0),
                    true,
                    vec![copy.clone()],
                );
                assert_eq!(copied(&out).as_deref(), Some("ell"), "{copy:?}");
                assert!(
                    view.selection.is_none(),
                    "{copy:?}: copy dismisses the selection"
                );
                frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
                assert_eq!(
                    writes(&backend),
                    vec![Call::Write(7, vec![0x03])],
                    "{copy:?}"
                );
            }
        }

        /// M3: Ctrl+Shift+C twice (egui-winit: `Copy` with Shift held) copies, then does
        /// nothing: the agent is never interrupted.
        #[test]
        fn windows_double_ctrl_shift_c_never_interrupts() {
            let ctrl_shift = egui::Modifiers {
                ctrl: true,
                command: true,
                shift: true,
                ..egui::Modifiers::NONE
            };
            let (backend, mut view, ctx) = windows_view(true);
            let out = frame_held(&ctx, &mut view, vec![Event::Copy], ctrl_shift);
            assert_eq!(copied(&out).as_deref(), Some("ell"));
            assert!(view.selection.is_none());
            let out = frame_held(&ctx, &mut view, vec![Event::Copy], ctrl_shift);
            assert_eq!(copied(&out), None);
            assert!(writes(&backend).is_empty(), "no ^C");
            // Without Shift, Ctrl+C with nothing selected still interrupts.
            let ctrl = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
            frame_held(&ctx, &mut view, vec![Event::Copy], ctrl);
            assert_eq!(writes(&backend), vec![Call::Write(7, vec![0x03])]);
        }

        #[test]
        fn mac_copy_keeps_the_selection() {
            let (backend, mut view) = setup();
            view.set_platform(twenty2nd_os::Platform::Mac);
            let screen = text_screen(&["hello"], 0);
            backend.screens.lock().unwrap().insert(7, screen.clone());
            let ctx = egui::Context::default();
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            let mut sel = crate::selection::Anchored::start(&screen, (1, 0));
            sel.drag_to(&screen, (3, 0));
            view.selection = Some(sel);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(copied(&out).as_deref(), Some("ell"));
            assert!(view.selection.is_some());
        }

        #[test]
        fn windows_ctrl_c_over_blank_selection_copies_nothing_and_never_interrupts() {
            let (backend, mut view, ctx) = windows_view(false);
            // Cells 10..=12 of "hello" are blank: the selection's text trims to "".
            let screen = text_screen(&["hello"], 0);
            let mut sel = crate::selection::Anchored::start(&screen, (10, 0));
            sel.drag_to(&screen, (12, 0));
            assert_eq!(sel.text(), "");
            view.selection = Some(sel);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(
                copied(&out),
                None,
                "an empty text leaves the clipboard alone"
            );
            assert!(
                writes(&backend).is_empty(),
                "a visible selection never interrupts"
            );
        }

        #[test]
        fn windows_f3_with_the_find_bar_closed_does_nothing() {
            let (backend, mut view, ctx) = windows_view(false);
            for m in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
                let f3 = Event::Key {
                    key: egui::Key::F3,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                };
                frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![f3]);
            }
            assert!(view.find().is_none(), "F3 does not open the bar");
            assert!(writes(&backend).is_empty(), "F3 is not typed");
        }

        /// Vietnamese Telex commits the field's composition when Escape closes the find bar:
        /// the commit and the Escape arrive in one frame, and the text was the field's.
        #[test]
        fn text_committed_as_the_find_bar_closes_stays_out_of_the_shell() {
            let (backend, mut view) = setup();
            let ctx = egui::Context::default();
            let r = rect(800.0, 600.0);
            frame(&ctx, &mut view, r, true, vec![]);
            let key = |key, modifiers| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            let cmd = egui::Modifiers {
                mac_cmd: true,
                command: true,
                ..egui::Modifiers::NONE
            };
            frame(&ctx, &mut view, r, true, vec![key(egui::Key::F, cmd)]);
            frame(&ctx, &mut view, r, true, vec![]);
            assert!(view.find().is_some(), "Cmd+F opened the bar");
            frame(
                &ctx,
                &mut view,
                r,
                true,
                vec![
                    Event::Ime(egui::ImeEvent::Commit("fix".into())),
                    key(egui::Key::Escape, egui::Modifiers::NONE),
                ],
            );
            assert!(view.find().is_none(), "Escape closed the bar");
            assert!(writes(&backend).is_empty(), "nothing reached the shell");
            // The next frame's typing is the terminal's again.
            frame(&ctx, &mut view, r, true, vec![Event::Text("a".into())]);
            assert_eq!(writes(&backend), vec![Call::Write(7, b"a".to_vec())]);
        }

        #[test]
        fn mac_copy_without_selection_sends_nothing() {
            let (backend, mut view) = setup();
            view.set_platform(twenty2nd_os::Platform::Mac);
            let ctx = egui::Context::default();
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            let out = frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![Event::Copy]);
            assert_eq!(copied(&out), None);
            assert!(writes(&backend).is_empty());
        }

        fn setup() -> (Arc<FakeBackend>, OwnedView) {
            let backend = Arc::new(FakeBackend::default());
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, blank_screen(Size { cols: 80, rows: 24 }));
            let mut view = OwnedView::new(backend.clone(), 7);
            // Mac conventions whatever the host; the Windows tests switch explicitly.
            view.set_platform(twenty2nd_os::Platform::Mac);
            (backend, view)
        }

        fn writes(b: &FakeBackend) -> Vec<Call> {
            b.calls()
                .into_iter()
                .filter(|c| matches!(c, Call::Write(..)))
                .collect()
        }

        #[test]
        fn focused_view_writes_keys_to_backend() {
            let (backend, mut view) = setup();
            assert_eq!(view.session(), 7);
            let ctx = egui::Context::default();
            frame(
                &ctx,
                &mut view,
                rect(800.0, 600.0),
                true,
                vec![Event::Text("a".into())],
            );
            assert_eq!(writes(&backend), vec![Call::Write(7, b"a".to_vec())]);
        }

        #[test]
        fn unfocused_view_sends_nothing() {
            let (backend, mut view) = setup();
            let ctx = egui::Context::default();
            let events = vec![Event::Text("a".into()), Event::Paste("x".into())];
            frame(&ctx, &mut view, rect(800.0, 600.0), false, events);
            assert!(writes(&backend).is_empty());
        }

        #[test]
        fn resize_sent_once_per_change() {
            let (backend, mut view) = setup();
            let ctx = egui::Context::default();
            let resizes = |b: &FakeBackend| {
                b.calls()
                    .into_iter()
                    .filter(|c| matches!(c, Call::Resize(..)))
                    .count()
            };
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            frame(&ctx, &mut view, rect(800.0, 600.0), true, vec![]);
            assert_eq!(resizes(&backend), 1);
            frame(&ctx, &mut view, rect(400.0, 600.0), true, vec![]);
            frame(&ctx, &mut view, rect(400.0, 600.0), false, vec![]);
            assert_eq!(resizes(&backend), 2);
        }

        #[test]
        fn missing_screen_draws_placeholder() {
            let backend = Arc::new(FakeBackend::default());
            let mut view = OwnedView::new(backend.clone(), 9);
            let ctx = egui::Context::default();
            frame(
                &ctx,
                &mut view,
                rect(800.0, 600.0),
                true,
                vec![Event::Text("a".into())],
            );
            assert!(writes(&backend).is_empty());
        }
    }

    #[test]
    fn current_match_outline_is_painted_over_a_selection() {
        for theme in [dark(), light()] {
            let ctx = egui::Context::default();
            let mut strokes = Vec::new();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.painter().clone();
                let r = Renderer {
                    painter: &painter,
                    origin: egui::pos2(0.0, 0.0),
                    cell: egui::vec2(8.0, 16.0),
                    text_dy: 0.0,
                    font: FontId::monospace(12.0),
                    bold: FontId::monospace(12.0),
                };
                let spans = [find_bar::Span {
                    row: 0,
                    col_start: 1,
                    col_end: 4,
                    current: true,
                }];
                r.current_match_outline(theme, &spans);
            });
            out.textures_delta.clear();
            for c in &out.shapes {
                collect_rects(&c.shape, &mut strokes);
            }
            let hit: Vec<_> = strokes
                .iter()
                .filter(|r| r.stroke.color == theme.waiting && r.stroke.width > 1.0)
                .collect();
            assert_eq!(hit.len(), 1, "{}", theme.name);
            assert!((hit[0].rect.width() - 24.0).abs() < 0.01);
        }
    }

    fn collect_rects(s: &egui::Shape, out: &mut Vec<egui::epaint::RectShape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_rects(s, out)),
            egui::Shape::Rect(r) => out.push(r.clone()),
            _ => {}
        }
    }
}
