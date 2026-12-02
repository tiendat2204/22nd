//! egui widget that draws a `Session` and forwards keyboard, IME, paste and wheel input to it.

use eframe::egui::output::IMEOutput;
use eframe::egui::{
    self, Align2, Color32, Event, EventFilter, FontFamily, FontId, IMEPurpose, ImeEvent, Modifiers,
    MouseWheelUnit, Pos2, Rect, Sense, Stroke, ViewportCommand,
};
use twenty2nd_term::{
    encode_key, encode_paste, encode_text, Cell, CommandSpec, Key, Mods, Rgb, Screen, Session, Size,
};
use unicode_normalization::UnicodeNormalization;

use crate::selection::{row_span, selection_text, Point, Selection};
use crate::theme::{BG, FG, MONO_BOLD, SURFACE};

const FONT_SIZE: f32 = 14.0;
/// Inset between the window edge and the grid, in points.
const PADDING: f32 = 8.0;
/// Size the PTY starts with; the first frame resizes it to the window.
const INITIAL_SIZE: Size = Size { cols: 80, rows: 24 };

/// Grid that fits in `available` points with cells of `cell` points (floored, at least 2x1).
pub fn grid_size(available: egui::Vec2, cell: egui::Vec2) -> Size {
    let fit = |avail: f32, cell: f32, min: u16| -> u16 {
        if cell <= 0.0 || !avail.is_finite() {
            return min;
        }
        ((avail / cell).floor().clamp(0.0, u16::MAX as f32) as u16).max(min)
    };
    Size {
        cols: fit(available.x, cell.x, 2),
        rows: fit(available.y, cell.y, 1),
    }
}

/// The viewport cell under `pos`, clamped to the grid.
fn cell_at(pos: Pos2, origin: Pos2, cell: egui::Vec2, size: Size) -> Point {
    let axis = |p: f32, o: f32, c: f32, n: u16| -> u16 {
        let i = if c > 0.0 { ((p - o) / c).floor() } else { 0.0 };
        i.clamp(0.0, n.saturating_sub(1) as f32) as u16
    };
    (
        axis(pos.x, origin.x, cell.x, size.cols),
        axis(pos.y, origin.y, cell.y, size.rows),
    )
}

pub struct TerminalView {
    session: Session,
    last_size: Size,
    /// Uncommitted IME composition, drawn at the cursor; never sent to the PTY.
    preedit: String,
    /// Fractional wheel lines not yet applied to the scrollback.
    scroll_acc: f32,
    /// Mouse selection in viewport cells; cleared by typing, a click or a resize.
    selection: Option<Selection>,
}

impl TerminalView {
    /// Spawn `cmd` on a new PTY and repaint `ctx` whenever it produces output.
    pub fn spawn(ctx: &egui::Context, cmd: CommandSpec) -> anyhow::Result<Self> {
        let session = Session::spawn(cmd, INITIAL_SIZE)?;
        let repaint = ctx.clone();
        session.set_wakeup(Box::new(move || repaint.request_repaint()));
        Ok(Self {
            session,
            last_size: INITIAL_SIZE,
            preedit: String::new(),
            scroll_acc: 0.0,
            selection: None,
        })
    }

    /// How the child ended, once it has.
    pub fn exited(&self) -> Option<twenty2nd_term::Exit> {
        self.session.exited()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let id = ui.scope_id().with("terminal");
        let response = ui.interact(rect, id, Sense::click_and_drag());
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

        let font = FontId::monospace(FONT_SIZE);
        let bold = FontId::new(FONT_SIZE, FontFamily::Name(MONO_BOLD.into()));
        let cell = ui
            .ctx()
            .fonts_mut(|f| egui::vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));

        let inner = rect.shrink(PADDING);
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let origin = Pos2::new(snap(inner.min.x), snap(inner.min.y));
        let size = grid_size(inner.size(), cell);
        if size != self.last_size {
            if let Err(e) = self.session.resize(size) {
                eprintln!("22nd: terminal resize failed: {e:#}");
            }
            self.last_size = size;
            self.selection = None;
        }

        self.track_selection(ui, &response, origin, cell, size);
        let mut screen = self.session.screen();
        if self.handle_input(ui, &screen, response.hovered(), cell.y) {
            screen = self.session.screen();
        }

        let cursor_rect = Rect::from_min_size(
            origin
                + egui::vec2(
                    screen.cursor.0 as f32 * cell.x,
                    screen.cursor.1 as f32 * cell.y,
                ),
            cell,
        );
        ui.ctx().output_mut(|o| {
            o.ime = Some(IMEOutput {
                purpose: IMEPurpose::Terminal,
                rect: inner,
                cursor_rect,
                should_interrupt_composition: false,
            })
        });

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BG);
        let window_focused = ui.input(|i| i.focused);
        let cursor = (screen.cursor_visible && self.preedit.is_empty()).then_some(screen.cursor);
        let renderer = Renderer {
            painter: &painter,
            origin,
            cell,
            font,
            bold,
        };
        renderer.backgrounds(&screen);
        if let Some(selection) = self.selection {
            renderer.selection(&screen, selection);
        }
        // Focused: filled block with the glyph in BG. Unfocused window: hollow block.
        let block = cursor.filter(|_| window_focused);
        if cursor.is_some() {
            let (col, row) = screen.cursor;
            let idx = row as usize * screen.size.cols as usize + col as usize;
            let mut rect = cursor_rect;
            if screen.cells.get(idx).is_some_and(|c| c.wide) {
                rect.max.x += cell.x;
            }
            if block.is_some() {
                painter.rect_filled(rect, 0.0, FG);
            } else {
                let stroke = Stroke::new(1.0, FG);
                painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            }
        }
        renderer.glyphs(&screen, block);
        if !self.preedit.is_empty() {
            renderer.preedit(&self.preedit, cursor_rect.min);
        }
    }

    /// Press-drag-release selects cells; a click without a drag clears the selection.
    fn track_selection(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        origin: Pos2,
        cell: egui::Vec2,
        size: Size,
    ) {
        let at = |pos: Pos2| cell_at(pos, origin, cell, size);
        if response.drag_started() {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                self.selection = Some(Selection {
                    anchor: at(pos),
                    head: at(pos),
                });
            }
        }
        if response.dragged() {
            if let (Some(sel), Some(pos)) = (&mut self.selection, response.interact_pointer_pos()) {
                sel.head = at(pos);
            }
        }
        if response.clicked() {
            self.selection = None;
        }
    }

    /// Forward this frame's input to the PTY. Returns true when the viewport scrolled.
    fn handle_input(&mut self, ui: &egui::Ui, screen: &Screen, hovered: bool, cell_h: f32) -> bool {
        let input = ui.input(|i| translate(&i.events, screen, hovered, cell_h));
        if input.quit {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if let Some(preedit) = input.preedit {
            self.preedit = preedit;
        }
        if input.copy {
            if let Some(sel) = self.selection {
                let text = selection_text(screen, sel.anchor, sel.head);
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                }
            }
        }

        let mut scrolled = false;
        self.scroll_acc += input.wheel_lines;
        let whole = self.scroll_acc.trunc();
        if whole != 0.0 {
            self.session.scroll(whole as i32);
            self.scroll_acc -= whole;
            scrolled = true;
        }

        if !input.bytes.is_empty() {
            self.selection = None;
            // Typing while scrolled back jumps to the live output, like other terminals.
            if screen.display_offset > 0 {
                self.session.scroll(-(screen.display_offset as i32));
                scrolled = true;
            }
            // Fails only once the child has gone; nothing useful to do with the bytes then.
            let _ = self.session.write(&input.bytes);
        }
        scrolled
    }
}

/// What one frame of egui events means for the terminal.
#[derive(Debug, Default, PartialEq)]
struct Input {
    /// Encoded bytes for the PTY, in event order.
    bytes: Vec<u8>,
    /// New IME composition text, if it changed (empty once committed or cancelled).
    preedit: Option<String>,
    /// Wheel movement in lines; positive scrolls back into history.
    wheel_lines: f32,
    /// Cmd+Q was pressed.
    quit: bool,
    /// Cmd+C was pressed: copy the selection.
    copy: bool,
}

/// Marks `Event::Text`s that only repeat an IME commit.
///
/// A string the IME commits must reach the PTY once. On macOS winit suppresses the key event
/// for IME-handled keys, but an integration could also report the commit as `Text`. Such a
/// copy sits right next to its `Commit`, so only a `Text` immediately after (or else before)
/// a non-empty `Commit` with the same string counts, and each `Commit` cancels at most one.
/// Any other matching `Text` was a separate keystroke and is kept.
fn ime_duplicate_texts(events: &[Event]) -> Vec<bool> {
    let mut duplicate = vec![false; events.len()];
    for (i, event) in events.iter().enumerate() {
        let Event::Ime(ImeEvent::Commit(commit)) = event else {
            continue;
        };
        if commit.is_empty() {
            continue;
        }
        let neighbours = [i.checked_add(1), i.checked_sub(1)];
        for j in neighbours.into_iter().flatten() {
            if matches!(events.get(j), Some(Event::Text(t)) if t == commit) && !duplicate[j] {
                duplicate[j] = true;
                break;
            }
        }
    }
    duplicate
}

fn translate(events: &[Event], screen: &Screen, hovered: bool, cell_h: f32) -> Input {
    let duplicate = ime_duplicate_texts(events);
    let mut input = Input::default();
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::Text(_) if duplicate[i] => {}
            Event::Text(text) => input.bytes.extend(encode_text(text)),
            Event::Ime(ImeEvent::Commit(text)) => {
                input.preedit = Some(String::new());
                input.bytes.extend(encode_text(text));
            }
            Event::Ime(ImeEvent::Preedit { text, .. }) => input.preedit = Some(text.clone()),
            Event::Copy => input.copy = true,
            Event::Paste(text) => input
                .bytes
                .extend(encode_paste(text, screen.bracketed_paste)),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if modifiers.mac_cmd {
                    // Cmd shortcuts belong to the app: Cmd+V/C arrive as Paste/Copy, Cmd+Q quits,
                    // the rest are dropped rather than typed.
                    input.quit |= *key == egui::Key::Q;
                    continue;
                }
                if let Some(k) = map_key(*key, *modifiers) {
                    input
                        .bytes
                        .extend(encode_key(k, mods(*modifiers), screen.app_cursor));
                }
            }
            Event::MouseWheel { unit, delta, .. } if hovered => {
                input.wheel_lines += match unit {
                    MouseWheelUnit::Point => delta.y / cell_h,
                    MouseWheelUnit::Line => delta.y,
                    MouseWheelUnit::Page => delta.y * screen.size.rows as f32,
                };
            }
            _ => {}
        }
    }
    input
}

fn mods(m: Modifiers) -> Mods {
    Mods {
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
    }
}

/// Keys that are not plain text. Printable characters arrive as `Event::Text` (which also
/// covers Option-composed characters on macOS), so letters and symbols map here only with Ctrl.
fn map_key(key: egui::Key, m: Modifiers) -> Option<Key> {
    use egui::Key as E;
    let named = match key {
        E::Enter => Some(Key::Enter),
        E::Backspace => Some(Key::Backspace),
        E::Tab => Some(Key::Tab),
        E::Escape => Some(Key::Escape),
        E::ArrowUp => Some(Key::Up),
        E::ArrowDown => Some(Key::Down),
        E::ArrowLeft => Some(Key::Left),
        E::ArrowRight => Some(Key::Right),
        E::Home => Some(Key::Home),
        E::End => Some(Key::End),
        E::PageUp => Some(Key::PageUp),
        E::PageDown => Some(Key::PageDown),
        E::Delete => Some(Key::Delete),
        _ => None,
    };
    if named.is_some() || !m.ctrl {
        return named;
    }
    let c = match key {
        E::Space => ' ',
        E::OpenBracket => '[',
        E::Backslash => '\\',
        E::CloseBracket => ']',
        E::Num2 => '@',
        E::Num6 => '^',
        E::Minus | E::Slash => '_',
        _ => {
            let name = key.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphabetic() => c.to_ascii_lowercase(),
                _ => return None,
            }
        }
    };
    Some(Key::Char(c))
}

fn color(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Foreground and background after applying `inverse`, then `dim` (foreground two thirds of
/// the way from the background to its colour) and `hidden` (foreground drawn as background).
fn cell_colors(cell: &Cell) -> (Color32, Color32) {
    let (fg, bg) = if cell.inverse {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    let fg = if cell.hidden {
        bg
    } else if cell.dim {
        let mix = |f: u8, b: u8| ((2 * f as u16 + b as u16 + 1) / 3) as u8;
        Rgb(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
    } else {
        fg
    };
    (color(fg), color(bg))
}

/// ASCII cells in the same style are drawn as one string; Plex Mono gives them all one advance.
fn is_simple(cell: &Cell) -> bool {
    !cell.wide && cell.zerowidth.is_empty() && (cell.ch == ' ' || cell.ch.is_ascii_graphic())
}

/// The cell's base character plus combining marks, composed to NFC so that e.g. NFD
/// "e\u{302}\u{301}" uses the font's precomposed "ế" instead of stacking marks.
pub(crate) fn cluster(cell: &Cell) -> String {
    std::iter::once(cell.ch)
        .chain(cell.zerowidth.iter().copied())
        .nfc()
        .collect()
}

struct Renderer<'a> {
    painter: &'a egui::Painter,
    origin: Pos2,
    cell: egui::Vec2,
    font: FontId,
    bold: FontId,
}

#[derive(Clone, Copy, PartialEq)]
struct RunStyle {
    fg: Color32,
    bold: bool,
}

impl Renderer<'_> {
    fn pos(&self, col: usize, row: usize) -> Pos2 {
        self.origin + egui::vec2(col as f32 * self.cell.x, row as f32 * self.cell.y)
    }

    fn rows<'s>(&self, screen: &'s Screen) -> impl Iterator<Item = (usize, &'s [Cell])> {
        let cols = (screen.size.cols as usize).max(1);
        screen.cells.chunks(cols).enumerate()
    }

    /// Fill runs of non-default background per row.
    fn backgrounds(&self, screen: &Screen) {
        for (row, cells) in self.rows(screen) {
            let mut run: Option<(usize, Color32)> = None;
            for col in 0..=cells.len() {
                let bg = cells
                    .get(col)
                    .map(|c| cell_colors(c).1)
                    .filter(|&bg| bg != BG);
                if let Some((start, run_bg)) = run {
                    if bg == Some(run_bg) {
                        continue;
                    }
                    let min = self.pos(start, row);
                    let max = self.pos(col, row) + egui::vec2(0.0, self.cell.y);
                    self.painter
                        .rect_filled(Rect::from_min_max(min, max), 0.0, run_bg);
                }
                run = bg.map(|bg| (col, bg));
            }
        }
    }

    /// Square highlight behind the selected cells, drawn over the cell backgrounds.
    fn selection(&self, screen: &Screen, selection: Selection) {
        let (start, end) = selection.ordered();
        for row in start.1..=end.1.min(screen.size.rows.saturating_sub(1)) {
            if let Some(span) = row_span(start, end, row, screen.size.cols) {
                let min = self.pos(span.start as usize, row as usize);
                let max = self.pos(span.end as usize, row as usize) + egui::vec2(0.0, self.cell.y);
                self.painter
                    .rect_filled(Rect::from_min_max(min, max), 0.0, SURFACE);
            }
        }
    }

    /// Glyphs and underlines. The cell under a block `cursor` is drawn in `BG`.
    fn glyphs(&self, screen: &Screen, cursor: Option<(u16, u16)>) {
        let mut text = String::new();
        for (row, cells) in self.rows(screen) {
            let mut run: Option<(usize, RunStyle)> = None;
            for (col, cell) in cells.iter().enumerate() {
                let (mut fg, _) = cell_colors(cell);
                if cursor == Some((col as u16, row as u16)) {
                    fg = BG;
                }
                let style = RunStyle {
                    fg,
                    bold: cell.bold,
                };
                if cell.underline && !cell.wide_spacer {
                    let width = if cell.wide { 2.0 } else { 1.0 } * self.cell.x;
                    let p = self.pos(col, row);
                    self.painter.hline(
                        p.x..=p.x + width,
                        p.y + self.cell.y - 1.0,
                        Stroke::new(1.0, fg),
                    );
                }

                if cell.wide_spacer {
                    if let Some((start, s)) = run.take() {
                        self.draw_run(&mut text, start, row, s);
                    }
                    continue;
                }
                if is_simple(cell) {
                    // A space looks the same in any style, so it never splits a run.
                    let fits = cell.ch == ' ' || run.is_some_and(|(_, s)| s == style);
                    if run.is_some() && !fits {
                        if let Some((start, s)) = run.take() {
                            self.draw_run(&mut text, start, row, s);
                        }
                    }
                    if run.is_none() {
                        if cell.ch == ' ' {
                            continue;
                        }
                        run = Some((col, style));
                    }
                    text.push(cell.ch);
                    continue;
                }
                if let Some((start, s)) = run.take() {
                    self.draw_run(&mut text, start, row, s);
                }
                self.draw_cell(cell, col, row, style);
            }
            if let Some((start, style)) = run.take() {
                self.draw_run(&mut text, start, row, style);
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

    fn draw_run(&self, text: &mut String, col: usize, row: usize, style: RunStyle) {
        let trimmed = text.trim_end();
        if !trimmed.is_empty() {
            self.painter.text(
                self.pos(col, row),
                Align2::LEFT_TOP,
                trimmed,
                self.font(style.bold),
                style.fg,
            );
        }
        text.clear();
    }

    /// A non-ASCII, combining or wide cell, positioned on its own so a fallback font's
    /// advance cannot shift the rest of the row. Wide glyphs are centred over two cells.
    fn draw_cell(&self, cell: &Cell, col: usize, row: usize, style: RunStyle) {
        let galley = self
            .painter
            .layout_no_wrap(cluster(cell), self.font(style.bold), style.fg);
        let mut pos = self.pos(col, row);
        if cell.wide {
            pos.x += ((2.0 * self.cell.x - galley.size().x) / 2.0).max(0.0);
        }
        self.painter.galley(pos, galley, style.fg);
    }

    /// IME composition text over the cursor, underlined.
    fn preedit(&self, text: &str, pos: Pos2) {
        let galley = self
            .painter
            .layout_no_wrap(text.to_owned(), self.font.clone(), FG);
        let rect = Rect::from_min_size(pos, egui::vec2(galley.size().x, self.cell.y));
        self.painter.rect_filled(rect, 0.0, BG);
        self.painter.galley(pos, galley, FG);
        self.painter
            .hline(rect.x_range(), rect.max.y - 1.0, Stroke::new(1.0, FG));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_size_exact_fit() {
        assert_eq!(
            grid_size(egui::vec2(800.0, 480.0), egui::vec2(8.0, 16.0)),
            Size {
                cols: 100,
                rows: 30
            }
        );
    }

    #[test]
    fn grid_size_floors() {
        assert_eq!(
            grid_size(egui::vec2(803.0, 479.0), egui::vec2(8.0, 16.0)),
            Size {
                cols: 100,
                rows: 29
            }
        );
    }

    #[test]
    fn grid_size_has_minimum() {
        assert_eq!(
            grid_size(egui::vec2(5.0, 5.0), egui::vec2(8.0, 16.0)),
            Size { cols: 2, rows: 1 }
        );
    }

    fn screen() -> Screen {
        Screen {
            size: Size { cols: 80, rows: 24 },
            cells: Vec::new(),
            wrapped: Vec::new(),
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: true,
            display_offset: 0,
        }
    }

    fn key(key: egui::Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn bytes(events: &[Event]) -> Vec<u8> {
        translate(events, &screen(), true, 16.0).bytes
    }

    #[test]
    fn ime_commit_is_sent_once_even_with_matching_text() {
        let commit = Event::Ime(ImeEvent::Commit("ệ".into()));
        let text = Event::Text("ệ".into());
        assert_eq!(bytes(std::slice::from_ref(&commit)), "ệ".as_bytes());
        assert_eq!(bytes(&[commit.clone(), text.clone()]), "ệ".as_bytes());
        assert_eq!(bytes(&[text, commit]), "ệ".as_bytes());
    }

    #[test]
    fn ime_dedupe_only_adjacent() {
        let commit = Event::Ime(ImeEvent::Commit("a".into()));
        let events = [commit, Event::Text("b".into()), Event::Text("a".into())];
        assert_eq!(bytes(&events), b"aba");
    }

    #[test]
    fn preedit_is_not_sent() {
        let preedit = Event::Ime(ImeEvent::Preedit {
            text: "tie".into(),
            active_range_chars: None,
        });
        let input = translate(&[preedit], &screen(), true, 16.0);
        assert!(input.bytes.is_empty());
        assert_eq!(input.preedit.as_deref(), Some("tie"));
    }

    #[test]
    fn plain_letter_is_sent_once_via_text() {
        let events = [key(egui::Key::A, Modifiers::NONE), Event::Text("a".into())];
        assert_eq!(bytes(&events), b"a");
    }

    #[test]
    fn ctrl_letter_is_control_byte() {
        assert_eq!(bytes(&[key(egui::Key::C, Modifiers::CTRL)]), b"\x03");
    }

    #[test]
    fn shift_enter_is_esc_cr() {
        assert_eq!(bytes(&[key(egui::Key::Enter, Modifiers::SHIFT)]), b"\x1b\r");
        assert_eq!(bytes(&[key(egui::Key::Enter, Modifiers::NONE)]), b"\r");
    }

    #[test]
    fn cmd_keys_are_not_typed_and_cmd_q_quits() {
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        let input = translate(&[key(egui::Key::K, cmd)], &screen(), true, 16.0);
        assert!(input.bytes.is_empty() && !input.quit);
        let input = translate(&[key(egui::Key::Q, cmd)], &screen(), true, 16.0);
        assert!(input.bytes.is_empty() && input.quit);
    }

    #[test]
    fn copy_event_requests_copy_and_types_nothing() {
        let input = translate(&[Event::Copy], &screen(), true, 16.0);
        assert!(input.copy && input.bytes.is_empty());
        assert!(!translate(&[Event::Text("c".into())], &screen(), true, 16.0).copy);
    }

    #[test]
    fn cell_at_clamps_to_grid() {
        let origin = Pos2::new(10.0, 20.0);
        let cell = egui::vec2(8.0, 16.0);
        let size = Size { cols: 80, rows: 24 };
        assert_eq!(cell_at(Pos2::new(10.0, 20.0), origin, cell, size), (0, 0));
        assert_eq!(cell_at(Pos2::new(27.9, 52.0), origin, cell, size), (2, 2));
        assert_eq!(cell_at(Pos2::new(0.0, 0.0), origin, cell, size), (0, 0));
        assert_eq!(
            cell_at(Pos2::new(5000.0, 5000.0), origin, cell, size),
            (79, 23)
        );
    }

    #[test]
    fn paste_uses_bracketed_mode() {
        assert_eq!(
            bytes(&[Event::Paste("a\nb".into())]),
            b"\x1b[200~a\nb\x1b[201~"
        );
    }

    #[test]
    fn wheel_points_become_lines_only_when_hovered() {
        let wheel = Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 48.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        };
        let s = screen();
        assert_eq!(
            translate(std::slice::from_ref(&wheel), &s, true, 16.0).wheel_lines,
            3.0
        );
        assert_eq!(translate(&[wheel], &s, false, 16.0).wheel_lines, 0.0);
    }

    fn plain(ch: char) -> Cell {
        Cell {
            ch,
            zerowidth: Vec::new(),
            fg: Rgb(0xfa, 0xfa, 0xfa),
            bg: Rgb(0x09, 0x09, 0x0b),
            bold: false,
            italic: false,
            underline: false,
            inverse: false,
            dim: false,
            hidden: false,
            wide: false,
            wide_spacer: false,
        }
    }

    #[test]
    fn nfd_cluster_composes() {
        let cell = Cell {
            zerowidth: vec!['\u{302}', '\u{301}'],
            ..plain('e')
        };
        assert_eq!(cluster(&cell), "ế");
    }

    #[test]
    fn dim_blends_foreground_toward_background() {
        let cell = Cell {
            dim: true,
            ..plain('d')
        };
        assert_eq!(cell_colors(&cell), (Color32::from_rgb(170, 170, 170), BG));
        assert_eq!(cell_colors(&plain('d')), (FG, BG));
    }

    #[test]
    fn dim_applies_to_inverse_foreground() {
        let cell = Cell {
            dim: true,
            inverse: true,
            ..plain('d')
        };
        // Inverse puts the light colour behind and the dark one in front; dim moves the
        // dark foreground a third of the way toward it.
        assert_eq!(cell_colors(&cell), (Color32::from_rgb(89, 89, 91), FG));
    }

    #[test]
    fn hidden_draws_foreground_as_background() {
        let cell = Cell {
            hidden: true,
            ..plain('h')
        };
        assert_eq!(cell_colors(&cell), (BG, BG));
    }
}
