//! egui widget that draws a session from a `Backend` and forwards keyboard, IME, paste and wheel input to it.

use eframe::egui::output::IMEOutput;
use eframe::egui::{
    self, Align2, Color32, Event, EventFilter, FontFamily, FontId, IMEPurpose, ImeEvent, Modifiers,
    MouseWheelUnit, Pos2, Rect, Sense, Stroke, ViewportCommand,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use twenty2nd_client::Backend;
use twenty2nd_proto::SessionId;
use twenty2nd_term::{encode_key, encode_paste, encode_text, Cell, Key, Mods, Rgb, Screen, Size};
use unicode_normalization::UnicodeNormalization;

use crate::find_bar::{self, FindBar};
use crate::selection::{row_span, Anchored, Point};
use crate::settings::{CursorStyle, FONT_MAX, FONT_MIN};
use crate::shortcuts::{consume_view_key, view_key_on, Platform, ViewKey};
use crate::theme::MONO_BOLD;
use twenty2nd_ui::theme::{contrast, dark, dim_toward, lift_contrast, t, Rgb8, Theme};
use twenty2nd_ui::tokens::{CURSOR_BLINK_MS, FONT_TERM_LINE, FONT_TERM_SIZE};
use twenty2nd_ui::widgets::blink_visible;

/// Contrast "improve contrast" lifts a foreground to (WCAG ratio).
const IMPROVED_CONTRAST: f32 = 3.0;
/// The bar and underline cursors' thickness, in points.
const CURSOR_THICKNESS: f32 = 2.0;
/// The most pairs the contrast cache holds before it starts over.
const CONTRAST_CACHE_MAX: usize = 4096;

/// How the terminal text and cursor look (the Terminal settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermLook {
    pub font_size: f32,
    pub improve_contrast: bool,
    pub cursor: CursorStyle,
    pub blink: bool,
}

impl Default for TermLook {
    fn default() -> Self {
        Self {
            font_size: FONT_TERM_SIZE,
            improve_contrast: false,
            cursor: CursorStyle::Block,
            blink: false,
        }
    }
}

impl TermLook {
    /// Row height in points: the design's line height scaled with the font size.
    fn line_height(&self) -> f32 {
        (self.font_size * FONT_TERM_LINE / FONT_TERM_SIZE).round()
    }
}

/// `lift_contrast` results per (foreground, background) pair, for the theme at address
/// `theme`: keyed by address, not name, since an untinted copy or a re-imported theme shares
/// its name with another.
#[derive(Default)]
struct ContrastCache {
    theme: usize,
    lifted: HashMap<(Color32, Color32), Color32>,
}

impl ContrastCache {
    fn lift(&mut self, theme: &Theme, fg: Color32, bg: Color32) -> Color32 {
        let key = std::ptr::from_ref(theme) as usize;
        if self.theme != key || self.lifted.len() >= CONTRAST_CACHE_MAX {
            self.lifted.clear();
            self.theme = key;
        }
        *self
            .lifted
            .entry((fg, bg))
            .or_insert_with(|| lift_contrast(fg, bg, IMPROVED_CONTRAST))
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lifted.len()
    }
}
/// Inset between the pane edge and the grid, in points.
const PADDING_X: f32 = twenty2nd_ui::tokens::LAYOUT_PANE_PAD;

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
    backend: Arc<dyn Backend>,
    id: SessionId,
    /// Grid size last sent to the backend.
    last_size: Option<Size>,
    /// Uncommitted IME composition, drawn at the cursor; never sent to the PTY.
    preedit: String,
    /// Fractional wheel lines not yet applied to the scrollback.
    scroll_acc: f32,
    /// Mouse selection, anchored to the text under it; cleared by typing, a click, a resize,
    /// or once that text can no longer be followed.
    selection: Option<Anchored>,
    /// The Cmd+F find bar, while open.
    find: Option<FindBar>,
    /// The bar was pressed on the last frame.
    bar_pressed: bool,
    /// Whose key conventions apply (always `Platform::CURRENT` outside tests).
    platform: Platform,
    /// The modifiers held when the last frame ended: this frame starts from them.
    held: Modifiers,
    /// The pane fill the caller painted under the grid (`None`: the view paints `term_bg`).
    surface: Option<Color32>,
    /// How strongly the text shows (1.0: as is); an inactive pane's body is dimmed.
    text_level: f32,
    /// The grid inset inside the pane (the pane style sets it).
    pad: f32,
    /// Font size, contrast and cursor from the settings.
    look: TermLook,
    contrast: ContrastCache,
    /// When the cursor's blink cycle last started (`None` while it is not blinking).
    blink_since: Option<f64>,
}

/// Text shown once the session's process has ended.
pub fn exit_message(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("process exited (code {code})"),
        None => "process exited".to_owned(),
    }
}

impl TerminalView {
    /// View of session `id`, rendered from `backend.screen(id)` each frame.
    pub fn new(backend: Arc<dyn Backend>, id: SessionId) -> Self {
        Self {
            backend,
            id,
            last_size: None,
            preedit: String::new(),
            scroll_acc: 0.0,
            selection: None,
            find: None,
            bar_pressed: false,
            platform: Platform::CURRENT,
            held: Modifiers::NONE,
            surface: None,
            text_level: 1.0,
            pad: PADDING_X,
            look: TermLook::default(),
            contrast: ContrastCache::default(),
            blink_since: None,
        }
    }

    /// Show the text and cursor as `look` says; a font size change resizes the grid on the
    /// next frame.
    pub fn set_look(&mut self, mut look: TermLook) {
        look.font_size = look.font_size.clamp(FONT_MIN, FONT_MAX);
        self.look = look;
    }

    /// Draw on a pane `surface` the caller has already painted (rounded), with the cells'
    /// text at `level` (1.0: as is; less dims it toward the background it sits on), the grid
    /// inset `pad` from the pane's edges.
    pub fn set_pane(&mut self, surface: Color32, level: f32, pad: f32) {
        self.surface = Some(surface);
        self.text_level = level;
        self.pad = pad;
    }

    #[cfg(test)]
    pub(crate) fn last_size(&self) -> Option<Size> {
        self.last_size
    }

    #[cfg(test)]
    pub(crate) fn text_level(&self) -> f32 {
        self.text_level
    }

    /// Use `p`'s key conventions (tests pin one so they run the same on any host).
    pub(crate) fn set_platform(&mut self, p: Platform) {
        self.platform = p;
    }

    /// The find bar, while open.
    #[cfg(test)]
    pub(crate) fn find(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn find_mut(&mut self) -> Option<&mut FindBar> {
        self.find.as_mut()
    }

    /// The find bar was pressed on the last frame (the pane should take the focus).
    pub fn bar_pressed(&self) -> bool {
        self.bar_pressed
    }

    #[allow(dead_code, reason = "contract API; the integration track uses it")]
    pub fn session(&self) -> SessionId {
        self.id
    }

    /// Draw the session into `rect`. Only a `focused` view takes the keyboard and IME; any
    /// view reports clicks so the caller can focus it.
    pub fn ui(&mut self, ui: &mut egui::Ui, rect: Rect, focused: bool) -> egui::Response {
        let id = egui::Id::unique(("22nd-terminal", self.id));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        if self.find.is_some() && (response.clicked() || response.drag_started()) {
            if let Some(f) = &mut self.find {
                f.terminal_clicked();
            }
            response.request_focus();
        }
        // With the find bar open its field has the keyboard (until the terminal is clicked).
        let mut keyboard = focused && self.find.as_ref().is_none_or(FindBar::terminal_has_keys);
        if focused && self.find.is_none() || keyboard && self.find.is_some() {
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

        let font_size = self.look.font_size;
        let font = FontId::monospace(font_size);
        let bold = FontId::new(font_size, FontFamily::Name(MONO_BOLD.into()));
        let cell = ui
            .ctx()
            .fonts_mut(|f| egui::vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));
        // Rows are `FONT_TERM_LINE` apart at the design size (ui-2 `.term` 14/22), scaled with
        // the font size; glyphs sit centred in them.
        let row_h = cell.y;
        let cell = egui::vec2(cell.x, cell.y.max(self.look.line_height()));

        let inner = rect.shrink(self.pad);
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let origin = Pos2::new(snap(inner.min.x), snap(inner.min.y));
        let size = grid_size(inner.size(), cell);
        if self.last_size != Some(size) {
            if let Err(e) = self.backend.resize(self.id, size) {
                eprintln!("22nd: terminal resize failed: {e:#}");
            }
            self.last_size = Some(size);
            self.selection = None;
        }

        let painter = ui.painter_at(rect);
        // The terminal surface: the caller's pane fill, or else the terminal background.
        // Default-background cells paint nothing, so they show it.
        let surface = self.surface.unwrap_or_else(|| {
            painter.rect_filled(rect, 0.0, t().term_bg);
            t().term_bg
        });
        let Some(mut screen) = self.backend.screen(self.id) else {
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
        let platform = self.platform;
        if focused && ui.input_mut(|i| consume_view_key(i, platform, ViewKey::Find)) {
            self.find
                .get_or_insert_with(|| FindBar::on(platform))
                .focus_field();
            keyboard = false;
        }
        if let Some(find) = &mut self.find {
            let out = find.update(ui, self.backend.as_ref(), self.id, &screen, focused);
            if out.close {
                self.close_find(&response);
                keyboard = focused;
                find_closed = true;
            }
            find_scrolled = out.scrolled;
        }
        if find_scrolled {
            if let Some(s) = self.backend.screen(self.id) {
                screen = s;
            }
        }

        self.follow_selection(&screen);
        self.track_selection(ui, &response, &screen, origin, cell, size);
        let typing = keyboard && !find_closed;
        if self.handle_input(ui, &screen, typing, response.hovered(), cell.y) {
            if let Some(s) = self.backend.screen(self.id) {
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
        let blinking = self.look.blink && focused && window_focused;
        let phase_visible = if blinking {
            let since = *self.blink_since.get_or_insert(now);
            let period = CURSOR_BLINK_MS as u64;
            let elapsed = Duration::from_secs_f64((now - since).max(0.0));
            let into = (elapsed.as_millis() % u128::from(period.max(1))) as u64;
            ui.ctx()
                .request_repaint_after(Duration::from_millis(period.max(1) - into));
            blink_visible(elapsed, period)
        } else {
            self.blink_since = None;
            true
        };
        let cursor = (screen.cursor_visible && self.preedit.is_empty() && phase_visible)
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
        let dim = (self.text_level < 1.0).then_some(Dim {
            level: self.text_level,
            surface,
        });
        let lift = self
            .look
            .improve_contrast
            .then_some((&mut self.contrast, surface));
        let colors = screen_colors_with(t(), &screen.cells, dim, lift);
        renderer.backgrounds(&screen, &colors);
        let find_spans = self.find.as_ref().map_or_else(Vec::new, |f| {
            find_bar::spans(
                f.matches(),
                f.current(),
                screen.display_offset,
                screen.size.rows,
                screen.size.cols,
            )
        });
        renderer.find_matches(&screen, &find_spans);
        if let Some((start, end)) = self.selection.as_ref().and_then(Anchored::visible) {
            renderer.selection(&screen, start, end);
        }
        // Block, focused pane in a focused window: filled with the glyph in the terminal
        // background; otherwise a flat surface plate (no outline box), the glyph stays readable.
        // Bar and underline never cover the glyph; they dim to `faint` when unfocused.
        let active = window_focused && focused;
        let shape = self.look.cursor;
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
        let selected = self.selection.as_ref().and_then(Anchored::visible);
        let plate = cursor.filter(|_| block.is_none() && shape == CursorStyle::Block);
        renderer.glyphs(&screen, &colors, block, plate, selected, &find_spans);
        if !self.preedit.is_empty() {
            renderer.preedit(&self.preedit, cursor_rect.min);
        }
        if let Some(exit) = self.backend.info(self.id).and_then(|i| i.exit) {
            painter.text(
                rect.left_bottom() + egui::vec2(self.pad, -self.pad),
                Align2::LEFT_BOTTOM,
                exit_message(exit.code),
                FontId::monospace(font_size),
                t().dim,
            );
        }
        if let Some(find) = &mut self.find {
            let out = find.show(ui, rect, self.backend.as_ref(), self.id, &screen, focused);
            self.bar_pressed = out.pressed;
            if out.close {
                self.close_find(&response);
            }
        }
        response
    }

    /// Close the find bar; the terminal takes the keyboard back.
    fn close_find(&mut self, response: &egui::Response) {
        self.find = None;
        response.request_focus();
    }

    /// Keep the selection on its text as `screen` moves, or drop it.
    fn follow_selection(&mut self, screen: &Screen) {
        if self.selection.as_mut().is_some_and(|s| !s.follow(screen)) {
            self.selection = None;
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
        let at = |pos: Pos2| cell_at(pos, origin, cell, size);
        if response.drag_started() {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                self.selection = Some(Anchored::start(screen, at(pos)));
            }
        }
        if response.dragged() {
            if let (Some(sel), Some(pos)) = (&mut self.selection, response.interact_pointer_pos()) {
                sel.drag_to(screen, at(pos));
            }
        }
        if response.clicked() {
            self.selection = None;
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
        let has_selection = self.selection.is_some();
        let held = self.held;
        let mut input = ui.input(|i| {
            self.held = i.modifiers;
            translate(
                self.platform,
                &i.events,
                held,
                screen,
                has_selection,
                hovered,
                cell_h,
            )
        });
        if !focused {
            input = Input {
                wheel_lines: input.wheel_lines,
                ..Input::default()
            };
        }
        if input.quit {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if let Some(preedit) = input.preedit {
            self.preedit = preedit;
        }
        if input.copy {
            if let Some(sel) = &self.selection {
                let text = sel.text();
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                }
            }
            // Windows Terminal dismisses the selection on copy, so the next Ctrl+C interrupts.
            if self.platform == Platform::Windows {
                self.selection = None;
            }
        }

        let mut scrolled = false;
        self.scroll_acc += input.wheel_lines;
        let whole = self.scroll_acc.trunc();
        if whole != 0.0 {
            let _ = self.backend.scroll(self.id, whole as i32);
            self.scroll_acc -= whole;
            scrolled = true;
        }

        if !input.bytes.is_empty() {
            self.selection = None;
            self.blink_since = Some(ui.input(|i| i.time));
            // Typing while scrolled back jumps to the live output, like other terminals.
            if screen.display_offset > 0 {
                let _ = self
                    .backend
                    .scroll(self.id, -(screen.display_offset as i32));
                scrolled = true;
            }
            // Fails only once the session has gone; nothing useful to do with the bytes then.
            let _ = self.backend.write(self.id, &input.bytes);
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
    /// The platform's quit key was pressed (Cmd+Q; Alt+F4, which winit normally keeps).
    quit: bool,
    /// Copy the selection (Cmd+C; on Windows Ctrl+Shift+C, or Ctrl+C, with a selection).
    copy: bool,
}

/// What one of egui's clipboard events does in a focused terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipAction {
    CopySelection,
    Send(Vec<u8>),
    Paste(String),
    None,
}

/// egui's clipboard events per platform. Mac: Copy -> CopySelection, Cut -> None, Paste -> Paste
/// (today's behaviour). Windows: Copy -> CopySelection if `has_selection`, else nothing with
/// Shift `held`, else Send([0x03]); Cut -> Send([0x18]); Paste -> Paste.
///
/// On Windows egui-winit turns Ctrl+C, Ctrl+Shift+C and Ctrl+Insert into `Copy`, Ctrl+X and
/// Shift+Delete into `Cut`, Ctrl+V and Shift+Insert into `Paste`, with no key event saying
/// which. `held` (the frame's modifiers) tells Ctrl+Shift+C apart: Windows Terminal's safe copy,
/// which never interrupts. Ctrl+Insert cannot be told from Ctrl+C, so without a selection it
/// also sends ^C, and Shift+Delete sends ^X (PSReadLine's Cut either way).
pub fn clipboard_action(
    p: Platform,
    ev: &Event,
    has_selection: bool,
    held: Modifiers,
) -> ClipAction {
    match (p, ev) {
        (_, Event::Paste(text)) => ClipAction::Paste(text.clone()),
        (Platform::Mac, Event::Copy) => ClipAction::CopySelection,
        (Platform::Windows, Event::Copy) if has_selection => ClipAction::CopySelection,
        (Platform::Windows, Event::Copy) if held.shift => ClipAction::None,
        (Platform::Windows, Event::Copy) => ClipAction::Send(vec![0x03]),
        (Platform::Windows, Event::Cut) => ClipAction::Send(vec![0x18]),
        _ => ClipAction::None,
    }
}

/// A chord the app owns, never typed into the terminal. Mac: anything with Cmd. Windows: the
/// view keys (find, copy, quit); app commands were already taken by `take_commands`, and every
/// other Ctrl / Ctrl+Shift chord reaches the shell (Ctrl+Shift+E is ^E, as in Windows Terminal).
pub fn is_app_chord(p: Platform, key: egui::Key, m: Modifiers) -> bool {
    match p {
        Platform::Mac => m.mac_cmd,
        Platform::Windows => view_key_on(p, key, m).is_some(),
    }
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

/// One frame of `events` for the terminal, with `p`'s key conventions. `held`: the modifiers
/// held as the frame starts, followed through its `ModifiersChanged` events (Windows: Shift
/// held at a `Copy` means Ctrl+Shift+C). `has_selection`: a non-empty selection exists (on
/// Windows Ctrl+C then copies instead of sending ^C).
fn translate(
    p: Platform,
    events: &[Event],
    held: Modifiers,
    screen: &Screen,
    has_selection: bool,
    hovered: bool,
    cell_h: f32,
) -> Input {
    let duplicate = ime_duplicate_texts(events);
    // egui-winit 0.38 reports Ctrl+C / Ctrl+X as Copy / Cut with no key event. Should a frame
    // ever carry both, the key is the same press: drop it so ^C / ^X go out once.
    let has_copy = events.iter().any(|e| matches!(e, Event::Copy));
    let has_cut = events.iter().any(|e| matches!(e, Event::Cut));
    let mut input = Input::default();
    // Windows: the last key pressed was Alt+character (not AltGr, which is Ctrl+Alt). winit
    // reports its text, which goes out as ESC + text (xterm meta, as Windows Terminal sends).
    let mut meta = false;
    let mut held = held;
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::ModifiersChanged(m) => held = *m,
            Event::Text(_) if duplicate[i] => {}
            Event::Text(text) => {
                if std::mem::take(&mut meta) {
                    input.bytes.push(0x1b);
                }
                input.bytes.extend(encode_text(text));
            }
            Event::Ime(ImeEvent::Commit(text)) => {
                input.preedit = Some(String::new());
                input.bytes.extend(encode_text(text));
            }
            Event::Ime(ImeEvent::Preedit { text, .. }) => input.preedit = Some(text.clone()),
            Event::Copy | Event::Cut | Event::Paste(_) => {
                match clipboard_action(p, event, has_selection, held) {
                    ClipAction::CopySelection => input.copy = true,
                    ClipAction::Send(bytes) => {
                        // ^C / ^X go to the shell; an uncommitted composition is abandoned.
                        input.preedit = Some(String::new());
                        input.bytes.extend(bytes);
                    }
                    ClipAction::Paste(text) => input.bytes.extend(encode_paste(
                        &text,
                        screen.bracketed_paste,
                        p == Platform::Windows,
                    )),
                    ClipAction::None => {}
                }
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                meta = false;
                if is_app_chord(p, *key, *modifiers) {
                    // App chords are dropped rather than typed. Mac: Cmd+V/C arrive as
                    // Paste/Copy and Cmd+Q quits. Windows: Alt+F4 quits (Ctrl+Shift+C arrives
                    // as `Copy`; should it come as a key, it copies too, never ^C).
                    match p {
                        Platform::Mac => input.quit |= *key == egui::Key::Q,
                        Platform::Windows => match view_key_on(p, *key, *modifiers) {
                            Some(ViewKey::Quit) => input.quit = true,
                            Some(ViewKey::CopySelection) => input.copy = true,
                            _ => {}
                        },
                    }
                    continue;
                }
                let ctrl_only = modifiers.ctrl && !modifiers.alt && !modifiers.shift;
                if p == Platform::Windows
                    && ctrl_only
                    && (*key == egui::Key::C && has_copy || *key == egui::Key::X && has_cut)
                {
                    continue;
                }
                if let Some(k) = map_key(*key, *modifiers) {
                    input
                        .bytes
                        .extend(encode_key(k, mods(*modifiers), screen.app_cursor));
                } else {
                    meta = p == Platform::Windows
                        && modifiers.alt
                        && !modifiers.ctrl
                        && !modifiers.mac_cmd;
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

/// `c` (the daemon resolves cells to 22nd Dark's palette) as `theme` paints it.
fn color(theme: &Theme, c: Rgb) -> Color32 {
    theme.term_color(Rgb8(c.0, c.1, c.2))
}

/// An inactive pane's text dimming: foregrounds move toward the background they sit on
/// (`surface` for default-background cells, which paint nothing over the pane).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dim {
    level: f32,
    surface: Color32,
}

/// [`cell_colors_in`] for every cell, in order, with foregrounds dimmed by `dim`. Neighbouring
/// cells usually share a style, so a cell with the previous cell's colours and flags reuses
/// its result (dimming included: it runs once per style run, not per cell).
#[cfg(test)]
fn screen_colors(theme: &Theme, cells: &[Cell], dim: Option<Dim>) -> Vec<(Color32, Color32)> {
    screen_colors_with(theme, cells, dim, None)
}

/// [`screen_colors`] with, when `lift` is given, every visible foreground lifted to 3:1 on what
/// it sits on first (before dimming): its own background, or `surface` (the pane fill) for
/// default-background cells, which paint nothing. The work is cached per (foreground,
/// backdrop) pair in the cache, so a changed surface never reuses an old result.
fn screen_colors_with(
    theme: &Theme,
    cells: &[Cell],
    dim: Option<Dim>,
    mut lift: Option<(&mut ContrastCache, Color32)>,
) -> Vec<(Color32, Color32)> {
    let mut out = Vec::with_capacity(cells.len());
    let mut prev = None;
    for cell in cells {
        let key = (cell.fg, cell.bg, cell.inverse, cell.dim, cell.hidden);
        let colors = match prev {
            Some((k, c)) if k == key => c,
            _ => {
                let (mut fg, bg) = cell_colors_in(theme, cell);
                if !cell.hidden {
                    if let Some((cache, surface)) = lift.as_mut() {
                        let under = if bg == theme.term_bg { *surface } else { bg };
                        fg = cache.lift(theme, fg, under);
                    }
                    if let Some(d) = dim {
                        let under = if bg == theme.term_bg { d.surface } else { bg };
                        fg = dim_toward(fg, under, d.level);
                    }
                }
                prev = Some((key, (fg, bg)));
                (fg, bg)
            }
        };
        out.push(colors);
    }
    out
}

/// Foreground and background as `theme` paints them, after applying `inverse`, then `dim`
/// (foreground two thirds of the way from the background to its colour) and `hidden`
/// (foreground drawn as background). Colours are remapped first, so dim blends towards the
/// theme's background.
fn cell_colors_in(theme: &Theme, cell: &Cell) -> (Color32, Color32) {
    let (fg, bg) = blended(theme, cell);
    // Dark is the palette the daemon resolves to: the remap is the identity and the floor below
    // can never fire, so the per-cell contrast maths is skipped (this runs per cell per frame).
    if std::ptr::eq(theme, dark()) {
        return (fg, bg);
    }
    // Remapping must never leave a pair less readable than 3:1 unless the program's own pair
    // (22nd Dark's palette, where the remap is the identity) already was: Light maps the default
    // text colour onto SGR 40's background, and black on white onto grey. Such text is drawn in
    // whichever ink reads. Concealed text stays concealed.
    if !cell.hidden {
        let (ofg, obg) = blended(dark(), cell);
        if contrast(fg, bg) < contrast(ofg, obg).min(3.0) {
            return (theme.ink_on(bg), bg);
        }
    }
    (fg, bg)
}

/// [`cell_colors_in`] before the readability check.
fn blended(theme: &Theme, cell: &Cell) -> (Color32, Color32) {
    let (fg, bg) = if cell.inverse {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    let (fg, bg) = (color(theme, fg), color(theme, bg));
    let fg = if cell.hidden {
        bg
    } else if cell.dim {
        let mix = |f: u8, b: u8| ((2 * f as u16 + b as u16 + 1) / 3) as u8;
        Color32::from_rgb(
            mix(fg.r(), bg.r()),
            mix(fg.g(), bg.g()),
            mix(fg.b(), bg.b()),
        )
    } else {
        fg
    };
    (fg, bg)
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

/// One thing to paint on a row.
#[derive(Debug, Clone, PartialEq)]
enum Glyph {
    /// ASCII cells of one style drawn as one string (trailing spaces trimmed).
    Run {
        col: usize,
        text: String,
        style: RunStyle,
    },
    /// A non-ASCII, combining or wide cell, positioned on its own.
    Cell {
        col: usize,
        text: String,
        wide: bool,
        style: RunStyle,
    },
    Underline {
        col: usize,
        cells: usize,
        fg: Color32,
    },
}

/// What is painted under a row's glyphs besides the cells' own backgrounds.
#[derive(Default)]
struct Marks {
    /// Selected columns.
    selected: Option<std::ops::Range<u16>>,
    /// The unfocused cursor's `surface` plate.
    plate_col: Option<usize>,
    /// Columns of the current find match (a solid `waiting` plate).
    matched: Option<std::ops::Range<u16>>,
    /// Columns of the other find matches (a translucent `waiting` tint).
    tinted: Vec<std::ops::Range<u16>>,
}

/// The tint the other find matches are painted with.
fn match_tint(theme: &Theme) -> Color32 {
    theme.waiting.gamma_multiply(0.3)
}

/// `tint` (premultiplied) painted over the opaque `under`.
fn composite(tint: Color32, under: Color32) -> Color32 {
    let keep = 255 - tint.a() as u16;
    let mix = |t: u8, u: u8| (t as u16 + (u as u16 * keep + 127) / 255).min(255) as u8;
    Color32::from_rgb(
        mix(tint.r(), under.r()),
        mix(tint.g(), under.g()),
        mix(tint.b(), under.b()),
    )
}

/// `fg` where it reads on `fill` (a selection or unfocused-cursor plate, which replaces the
/// cell's own background, so an inverse cell's light text would vanish), else the theme's
/// terminal foreground.
fn readable_on(theme: &Theme, fg: Color32, fill: Color32) -> Color32 {
    if contrast(fg, fill) >= 4.5 {
        fg
    } else {
        theme.term_fg
    }
}

/// What to paint for one row. The cell at `cursor_col` sits under a block cursor and is drawn
/// in the terminal background. Concealed (`hidden`) cells paint nothing at all, so a selection
/// or cursor behind them cannot reveal their text.
#[cfg(test)]
fn row_glyphs(
    theme: &Theme,
    cells: &[Cell],
    cursor_col: Option<usize>,
    marks: Marks,
) -> Vec<Glyph> {
    row_glyphs_with(
        theme,
        cells,
        &screen_colors(theme, cells, None),
        cursor_col,
        marks,
    )
}

/// [`row_glyphs`] with the cells' colours already worked out ([`screen_colors`]).
fn row_glyphs_with(
    theme: &Theme,
    cells: &[Cell],
    colors: &[(Color32, Color32)],
    cursor_col: Option<usize>,
    marks: Marks,
) -> Vec<Glyph> {
    let Marks {
        selected,
        plate_col,
        matched,
        tinted,
    } = marks;
    let mut out = Vec::new();
    let mut run: Option<(usize, RunStyle, String)> = None;
    let flush = |run: &mut Option<(usize, RunStyle, String)>, out: &mut Vec<Glyph>| {
        if let Some((col, style, text)) = run.take() {
            let text = text.trim_end();
            if !text.is_empty() {
                out.push(Glyph::Run {
                    col,
                    text: text.to_owned(),
                    style,
                });
            }
        }
    };
    for (col, cell) in cells.iter().enumerate() {
        if cell.wide_spacer {
            flush(&mut run, &mut out);
            continue;
        }
        let (mut fg, cell_bg) = colors[col];
        // The tint of a non-current match gets the same floor as a remapped pair: it must not
        // push the text below 3:1 unless it already was.
        if tinted.iter().any(|r| r.contains(&(col as u16))) {
            let under = composite(match_tint(theme), cell_bg);
            if !cell.hidden && contrast(fg, under) < contrast(fg, cell_bg).min(3.0) {
                fg = theme.ink_on(under);
            }
        }
        // Topmost background under the glyph wins: cursor, then selection, then the current
        // find match (they paint over each other in that order).
        if matched.as_ref().is_some_and(|r| r.contains(&(col as u16))) {
            fg = theme.ink_on(theme.waiting);
        }
        if selected.as_ref().is_some_and(|r| r.contains(&(col as u16))) {
            fg = readable_on(theme, fg, theme.selection);
        }
        if plate_col == Some(col) {
            fg = readable_on(theme, fg, theme.surface);
        }
        if cursor_col == Some(col) {
            fg = theme.term_bg;
        }
        let style = RunStyle {
            fg,
            bold: cell.bold,
        };
        let blank = cell.hidden || cell.ch == ' ';
        if cell.underline && !cell.hidden {
            out.push(Glyph::Underline {
                col,
                cells: if cell.wide { 2 } else { 1 },
                fg,
            });
        }
        if blank && !cell.wide {
            // A space looks the same in any style, so it never splits a run.
            if let Some((_, _, text)) = &mut run {
                text.push(' ');
            }
            continue;
        }
        if cell.hidden {
            // Wide concealed cell: nothing to draw, but it ends any run.
            flush(&mut run, &mut out);
            continue;
        }
        if is_simple(cell) {
            if run.as_ref().is_some_and(|(_, s, _)| *s != style) {
                flush(&mut run, &mut out);
            }
            run.get_or_insert_with(|| (col, style, String::new()))
                .2
                .push(cell.ch);
            continue;
        }
        flush(&mut run, &mut out);
        out.push(Glyph::Cell {
            col,
            text: cluster(cell),
            wide: cell.wide,
            style,
        });
    }
    flush(&mut run, &mut out);
    out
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

#[derive(Debug, Clone, Copy, PartialEq)]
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

    /// Fill runs of non-default background per row; `colors` are the cells' ([`screen_colors`]).
    fn backgrounds(&self, screen: &Screen, colors: &[(Color32, Color32)]) {
        let term_bg = t().term_bg;
        let cols = (screen.size.cols as usize).max(1);
        for (row, cells) in self.rows(screen) {
            let colors = &colors[row * cols..row * cols + cells.len()];
            let mut run: Option<(usize, Color32)> = None;
            for col in 0..=cells.len() {
                let bg = colors.get(col).map(|c| c.1).filter(|&bg| bg != term_bg);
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
                match_tint(t())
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
        colors: &[(Color32, Color32)],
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
            for glyph in row_glyphs_with(t(), cells, row_colors, cursor_col, marks) {
                match glyph {
                    Glyph::Underline { col, cells, fg } => {
                        let p = self.pos(col, row);
                        self.painter.hline(
                            p.x..=p.x + cells as f32 * self.cell.x,
                            p.y + self.cell.y - 1.0,
                            Stroke::new(1.0, fg),
                        );
                    }
                    Glyph::Run { col, text, style } => {
                        self.painter.text(
                            self.pos(col, row) + egui::vec2(0.0, self.text_dy),
                            Align2::LEFT_TOP,
                            text,
                            self.font(style.bold),
                            style.fg,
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
        let galley = self
            .painter
            .layout_no_wrap(text.to_owned(), self.font(style.bold), style.fg);
        let mut pos = self.pos(col, row) + egui::vec2(0.0, self.text_dy);
        if wide {
            pos.x += ((2.0 * self.cell.x - galley.size().x) / 2.0).max(0.0);
        }
        self.painter.galley(pos, galley, style.fg);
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
    use twenty2nd_ui::theme::light;

    /// The fixture cells' default colours (the daemon's palette), whatever the UI scheme.
    const TERM_FG: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
    const TERM_BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0b);

    #[test]
    fn exit_message_includes_code() {
        assert_eq!(exit_message(Some(0)), "process exited (code 0)");
        assert_eq!(exit_message(Some(130)), "process exited (code 130)");
        assert_eq!(exit_message(None), "process exited");
    }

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
        translate(
            Platform::Mac,
            events,
            Modifiers::NONE,
            &screen(),
            false,
            true,
            16.0,
        )
        .bytes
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
        let input = translate_on(Platform::Mac, &[preedit], false);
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
        let input = translate_on(Platform::Mac, &[key(egui::Key::K, cmd)], false);
        assert!(input.bytes.is_empty() && !input.quit);
        let input = translate_on(Platform::Mac, &[key(egui::Key::Q, cmd)], false);
        assert!(input.bytes.is_empty() && input.quit);
    }

    #[test]
    fn copy_event_requests_copy_and_types_nothing() {
        let input = translate_on(Platform::Mac, &[Event::Copy], false);
        assert!(input.copy && input.bytes.is_empty());
        assert!(!translate_on(Platform::Mac, &[Event::Text("c".into())], false).copy);
    }

    const W: Platform = Platform::Windows;

    fn ctrl_shift() -> Modifiers {
        Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        }
    }

    fn translate_on(p: Platform, events: &[Event], has_selection: bool) -> Input {
        translate_held(p, events, has_selection, Modifiers::NONE)
    }

    /// `translate_on` with `held` as the frame's modifiers.
    fn translate_held(
        p: Platform,
        events: &[Event],
        has_selection: bool,
        held: Modifiers,
    ) -> Input {
        translate(p, events, held, &screen(), has_selection, true, 16.0)
    }

    /// Windows (M3): egui-winit reports Ctrl+Shift+C as the same `Copy` as Ctrl+C; Shift held
    /// in the frame makes it copy-or-nothing, never ^C.
    #[test]
    fn windows_ctrl_shift_c_copies_or_does_nothing() {
        assert_eq!(
            clipboard_action(W, &Event::Copy, false, ctrl_shift()),
            ClipAction::None
        );
        assert_eq!(
            clipboard_action(W, &Event::Copy, true, ctrl_shift()),
            ClipAction::CopySelection
        );
        let input = translate_held(W, &[Event::Copy], false, ctrl_shift());
        assert!(input.bytes.is_empty() && !input.copy && input.preedit.is_none());
        let input = translate_held(W, &[Event::Copy], true, ctrl_shift());
        assert!(input.copy && input.bytes.is_empty());
        // Twice in one frame, nothing selected: still nothing.
        let input = translate_held(W, &[Event::Copy, Event::Copy], false, ctrl_shift());
        assert!(input.bytes.is_empty());
        // What counts is Shift at the `Copy`, as egui-winit reported it, not at the frame's end.
        let changed = |m| Event::ModifiersChanged(m);
        let tap = [changed(ctrl_shift()), Event::Copy, changed(Modifiers::NONE)];
        assert!(translate_held(W, &tap, false, Modifiers::NONE)
            .bytes
            .is_empty());
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let shift_let_go = [changed(ctrl), Event::Copy];
        assert_eq!(
            translate_held(W, &shift_let_go, false, ctrl_shift()).bytes,
            b"\x03"
        );
        // Plain Ctrl+C keeps interrupting.
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        assert_eq!(
            translate_held(W, &[Event::Copy], false, ctrl).bytes,
            b"\x03"
        );
        // macOS ignores the frame's modifiers: Copy is always a copy.
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(Platform::Mac, &Event::Copy, sel, ctrl_shift()),
                ClipAction::CopySelection
            );
        }
    }

    fn alt_key(k: egui::Key, shift: bool) -> Event {
        let m = Modifiers {
            alt: true,
            shift,
            ..Modifiers::NONE
        };
        key(k, m)
    }

    /// Windows (M2b): Alt+key text goes out as ESC + text (xterm meta, as Windows Terminal).
    #[test]
    fn windows_alt_text_is_meta_prefixed() {
        let ev = [alt_key(egui::Key::B, false), Event::Text("b".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bb");
        let ev = [alt_key(egui::Key::V, true), Event::Text("V".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bV");
        let ev = [alt_key(egui::Key::Period, false), Event::Text(".".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1b.");
        // Only the chord's own text: the next plain key types plainly.
        let ev = [
            alt_key(egui::Key::F, false),
            Event::Text("f".into()),
            key(egui::Key::A, Modifiers::NONE),
            Event::Text("a".into()),
        ];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bfa");
        // A named Alt key keeps its own encoding and marks no text.
        let ev = [
            alt_key(egui::Key::ArrowLeft, false),
            Event::Text("x".into()),
        ];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1b[Dx");
        // Text with no key before it (an IME, a dead key) is plain.
        assert_eq!(
            translate_on(W, &[Event::Text("é".into())], false).bytes,
            "é".as_bytes()
        );
    }

    /// AltGr arrives as Ctrl+Alt: never a meta prefix for its character.
    #[test]
    fn windows_altgr_text_is_untouched() {
        let altgr = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        let ev = [key(egui::Key::E, altgr), Event::Text("€".into())];
        let bytes = translate_on(W, &ev, false).bytes;
        assert!(bytes.ends_with("€".as_bytes()), "{bytes:?}");
        assert!(!bytes.ends_with("\x1b€".as_bytes()), "{bytes:?}");
        assert_eq!(
            bytes,
            translate_on(Platform::Mac, &ev, false).bytes,
            "same bytes as before M2"
        );
    }

    /// macOS: Option composes characters; its text is never meta-prefixed.
    #[test]
    fn mac_option_text_is_plain() {
        let ev = [alt_key(egui::Key::B, false), Event::Text("∫".into())];
        assert_eq!(bytes(&ev), "∫".as_bytes());
    }

    #[test]
    fn mac_clipboard_unchanged() {
        let m = Platform::Mac;
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(m, &Event::Copy, sel, Modifiers::NONE),
                ClipAction::CopySelection
            );
            assert_eq!(
                clipboard_action(m, &Event::Cut, sel, Modifiers::NONE),
                ClipAction::None
            );
        }
        assert_eq!(
            clipboard_action(m, &Event::Paste("x".into()), false, Modifiers::NONE),
            ClipAction::Paste("x".into())
        );
        assert_eq!(
            clipboard_action(m, &Event::Text("c".into()), true, Modifiers::NONE),
            ClipAction::None
        );
        let input = translate_on(m, &[Event::Copy, Event::Cut], false);
        assert!(input.copy && input.bytes.is_empty());
        let cmd_shift = Modifiers {
            shift: true,
            ..Modifiers::MAC_CMD
        };
        // Every Cmd chord is dropped; Cmd+Q (with or without Shift) quits.
        let input = translate_on(m, &[key(egui::Key::F, Modifiers::MAC_CMD)], false);
        assert!(input.bytes.is_empty() && !input.quit && !input.copy);
        assert!(translate_on(m, &[key(egui::Key::Q, cmd_shift)], false).quit);
        // Ctrl+Shift+F is not an app chord on the Mac.
        assert_eq!(
            translate_on(m, &[key(egui::Key::F, ctrl_shift())], false).bytes,
            b"\x06"
        );
    }

    #[test]
    fn windows_ctrl_c_without_selection_sends_etx() {
        assert_eq!(
            clipboard_action(W, &Event::Copy, false, Modifiers::NONE),
            ClipAction::Send(vec![0x03])
        );
        let input = translate_on(W, &[Event::Copy], false);
        assert_eq!(input.bytes, b"\x03");
        assert!(!input.copy);
    }

    #[test]
    fn windows_ctrl_c_with_selection_copies() {
        assert_eq!(
            clipboard_action(W, &Event::Copy, true, Modifiers::NONE),
            ClipAction::CopySelection
        );
        let input = translate_on(W, &[Event::Copy], true);
        assert!(input.copy && input.bytes.is_empty());
        // egui-winit sends Ctrl+Shift+C as `Copy`; should it ever arrive as a key, it copies
        // too, and without a selection does nothing (never ^C).
        let input = translate_on(W, &[key(egui::Key::C, ctrl_shift())], true);
        assert!(input.copy && input.bytes.is_empty());
        let input = translate_on(W, &[key(egui::Key::C, ctrl_shift())], false);
        assert!(input.bytes.is_empty());
    }

    #[test]
    fn windows_copy_and_key_in_one_frame_send_etx_once() {
        let ctrl_c = key(egui::Key::C, Modifiers::COMMAND | Modifiers::CTRL);
        let ctrl_x = key(egui::Key::X, Modifiers::COMMAND | Modifiers::CTRL);
        for events in [
            vec![Event::Copy, ctrl_c.clone()],
            vec![ctrl_c.clone(), Event::Copy],
        ] {
            assert_eq!(translate_on(W, &events, false).bytes, b"\x03", "{events:?}");
            let input = translate_on(W, &events, true);
            assert!(input.copy && input.bytes.is_empty(), "{events:?}");
        }
        assert_eq!(translate_on(W, &[Event::Cut, ctrl_x], false).bytes, b"\x18");
        // Without a clipboard event in the frame, Ctrl+C is still the plain control byte.
        assert_eq!(translate_on(W, &[ctrl_c], false).bytes, b"\x03");
    }

    #[test]
    fn windows_interrupt_clears_the_preedit() {
        let preedit = Event::Ime(ImeEvent::Preedit {
            text: "vi".into(),
            active_range_chars: None,
        });
        for ev in [Event::Copy, Event::Cut] {
            let input = translate_on(W, &[preedit.clone(), ev.clone()], false);
            assert_eq!(input.preedit.as_deref(), Some(""), "{ev:?}");
        }
        // A copy that only copies leaves the composition alone.
        let input = translate_on(W, &[preedit, Event::Copy], true);
        assert_eq!(input.preedit.as_deref(), Some("vi"));
    }

    #[test]
    fn windows_cut_sends_ctrl_x() {
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(W, &Event::Cut, sel, Modifiers::NONE),
                ClipAction::Send(vec![0x18])
            );
        }
        assert_eq!(translate_on(W, &[Event::Cut], true).bytes, b"\x18");
    }

    #[test]
    fn windows_paste_bracketed() {
        let paste = Event::Paste("a\nb".into());
        assert_eq!(
            clipboard_action(W, &paste, false, Modifiers::NONE),
            ClipAction::Paste("a\nb".into())
        );
        assert_eq!(
            translate_on(W, std::slice::from_ref(&paste), false).bytes,
            b"\x1b[200~a\nb\x1b[201~"
        );
        let crlf = Event::Paste("a\r\nb".into());
        assert_eq!(
            translate_on(W, std::slice::from_ref(&crlf), false).bytes,
            b"\x1b[200~a\rb\x1b[201~"
        );
        let mut plain = screen();
        plain.bracketed_paste = false;
        assert_eq!(
            translate(W, &[crlf], Modifiers::NONE, &plain, false, true, 16.0).bytes,
            b"a\rb"
        );
        assert_eq!(
            translate(W, &[paste], Modifiers::NONE, &plain, false, true, 16.0).bytes,
            b"a\rb"
        );
    }

    #[test]
    fn windows_ctrl_shift_letter_not_typed_when_bound() {
        let input = translate_on(W, &[key(egui::Key::F, ctrl_shift())], false);
        assert!(input.bytes.is_empty() && !input.quit && !input.copy);
        assert!(is_app_chord(W, egui::Key::F, ctrl_shift()));
        assert!(!is_app_chord(W, egui::Key::F, Modifiers::CTRL));
        let input = translate_on(W, &[key(egui::Key::F4, Modifiers::ALT)], false);
        assert!(input.bytes.is_empty() && input.quit);
        // F3 belongs to find; plain Ctrl+letter stays the terminal's.
        assert!(
            translate_on(W, &[key(egui::Key::F3, Modifiers::NONE)], false)
                .bytes
                .is_empty()
        );
        assert_eq!(
            translate_on(W, &[key(egui::Key::F, Modifiers::CTRL)], false).bytes,
            b"\x06"
        );
    }

    #[test]
    fn windows_unbound_ctrl_shift_letter_reaches_terminal_as_ctrl() {
        assert!(!is_app_chord(W, egui::Key::E, ctrl_shift()));
        assert_eq!(
            translate_on(W, &[key(egui::Key::E, ctrl_shift())], false).bytes,
            b"\x05"
        );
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
    fn mac_bracketed_paste_keeps_crlf_as_m4() {
        // Only Windows folds CRLF inside the markers; macOS bytes are the m4 bytes.
        assert_eq!(
            bytes(&[Event::Paste("a\r\nb".into())]),
            b"\x1b[200~a\r\nb\x1b[201~"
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
            translate(
                Platform::Mac,
                std::slice::from_ref(&wheel),
                Modifiers::NONE,
                &s,
                false,
                true,
                16.0
            )
            .wheel_lines,
            3.0
        );
        assert_eq!(
            translate(
                Platform::Mac,
                &[wheel],
                Modifiers::NONE,
                &s,
                false,
                false,
                16.0
            )
            .wheel_lines,
            0.0
        );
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
        assert_eq!(
            cell_colors_in(dark(), &cell),
            (Color32::from_rgb(170, 170, 170), TERM_BG)
        );
        assert_eq!(cell_colors_in(dark(), &plain('d')), (TERM_FG, TERM_BG));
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
        assert_eq!(
            cell_colors_in(dark(), &cell),
            (Color32::from_rgb(89, 89, 91), TERM_FG)
        );
    }

    #[test]
    fn contrast_is_cached_per_pair() {
        let grey = Cell {
            fg: Rgb(0x55, 0x55, 0x55),
            ..plain('g')
        };
        let cells = vec![grey.clone(), grey.clone(), plain('x'), grey];
        let mut cache = ContrastCache::default();
        let colors = screen_colors_with(dark(), &cells, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 2, "one entry per distinct (fg, bg)");
        assert_eq!(colors[0], colors[3]);
        assert!(contrast(colors[0].0, colors[0].1) >= 3.0);
        assert_eq!(colors[2].0, TERM_FG, "readable text is untouched");
        let one = vec![plain('a'), plain('b')];
        let mut cache = ContrastCache::default();
        screen_colors_with(dark(), &one, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 1);
        // A theme change starts the cache over.
        screen_colors_with(light(), &one, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.theme, std::ptr::from_ref(light()) as usize);
    }

    /// Two themes with one name (an untinted copy, or a re-imported theme) are different
    /// themes: the cache starts over rather than reuse the other's colours.
    #[test]
    fn contrast_cache_keys_by_theme_not_name() {
        use twenty2nd_ui::theme::egui_of;
        use twenty2nd_ui::themes::{find, untinted};
        let moss = egui_of(find("moss").unwrap());
        let plain = egui_of(untinted(moss.src));
        assert_eq!(moss.name, plain.name);
        let mut cache = ContrastCache::default();
        cache.lift(moss, Color32::from_gray(0x55), Color32::from_gray(0x20));
        assert_eq!(cache.len(), 1);
        cache.lift(plain, Color32::from_gray(0x66), Color32::from_gray(0x20));
        assert_eq!(cache.len(), 1, "a different theme starts over");
    }

    #[test]
    fn improve_contrast_off_keeps_program_colours() {
        let grey = Cell {
            fg: Rgb(0x55, 0x55, 0x55),
            ..plain('g')
        };
        let cells = [grey.clone()];
        assert_eq!(
            screen_colors(dark(), &cells, None)[0],
            cell_colors_in(dark(), &grey)
        );
        assert_eq!(
            screen_colors(dark(), &cells, None)[0].0,
            Color32::from_rgb(0x55, 0x55, 0x55)
        );
    }

    #[test]
    fn hidden_cells_stay_hidden_with_contrast_on() {
        let hidden = Cell {
            hidden: true,
            ..plain('h')
        };
        let mut cache = ContrastCache::default();
        let (fg, bg) = screen_colors_with(dark(), &[hidden], None, Some((&mut cache, TERM_BG)))[0];
        assert_eq!(fg, bg);
        assert_eq!(cache.len(), 0);
    }

    mod on_backend {
        use std::sync::Arc;

        use super::super::{TermLook, TerminalView};
        use crate::fake_backend::{blank_screen, Call, FakeBackend};
        use eframe::egui::{self, Event, Rect};
        use twenty2nd_term::Size;

        fn rect(w: f32, h: f32) -> Rect {
            Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h))
        }

        fn frame(
            ctx: &egui::Context,
            view: &mut TerminalView,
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
            view: &mut TerminalView,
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
        fn windows_view(select: bool) -> (Arc<FakeBackend>, TerminalView, egui::Context) {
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
            view: &mut TerminalView,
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
            let color = |view: &mut TerminalView| {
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
            let hello = |view: &mut TerminalView| {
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
            let cursor_rects = |view: &mut TerminalView, pane: bool| {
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

        fn setup() -> (Arc<FakeBackend>, TerminalView) {
            let backend = Arc::new(FakeBackend::default());
            backend
                .screens
                .lock()
                .unwrap()
                .insert(7, blank_screen(Size { cols: 80, rows: 24 }));
            let mut view = TerminalView::new(backend.clone(), 7);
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
            let mut view = TerminalView::new(backend.clone(), 9);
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

    fn texts(glyphs: &[Glyph]) -> Vec<String> {
        glyphs
            .iter()
            .filter_map(|g| match g {
                Glyph::Run { text, .. } | Glyph::Cell { text, .. } => Some(text.clone()),
                Glyph::Underline { .. } => None,
            })
            .collect()
    }

    #[test]
    fn row_glyphs_groups_runs_and_isolates_wide_cells() {
        let mut row: Vec<Cell> = "ab cd".chars().map(plain).collect();
        row.push(Cell {
            wide: true,
            ..plain('中')
        });
        row.push(Cell {
            wide_spacer: true,
            ..plain(' ')
        });
        assert_eq!(
            texts(&row_glyphs(dark(), &row, None, Marks::default())),
            vec!["ab cd", "中"]
        );
    }

    #[test]
    fn hidden_cells_paint_nothing_even_under_cursor_or_inverse() {
        let secret = |ch| Cell {
            hidden: true,
            underline: true,
            ..plain(ch)
        };
        let mut row = vec![plain('a'), secret('p'), secret('w'), plain('b')];
        row[2].inverse = true;
        // Selection only paints the background, so the glyph list is what decides visibility;
        // the cursor sits on a concealed cell.
        for cursor in [None, Some(1), Some(2)] {
            let glyphs = row_glyphs(dark(), &row, cursor, Marks::default());
            assert!(!glyphs.iter().any(|g| matches!(g, Glyph::Underline { .. })));
            let all: String = texts(&glyphs).concat();
            assert!(!all.contains('p') && !all.contains('w'), "{all:?}");
            assert!(all.contains('a') && all.contains('b'));
        }
        let wide = Cell {
            wide: true,
            hidden: true,
            ..plain('中')
        };
        assert!(row_glyphs(dark(), &[wide], Some(0), Marks::default()).is_empty());
    }

    #[test]
    fn hidden_draws_foreground_as_background() {
        let cell = Cell {
            hidden: true,
            ..plain('h')
        };
        assert_eq!(cell_colors_in(dark(), &cell), (TERM_BG, TERM_BG));
    }

    #[test]
    fn light_theme_repaints_default_cells_and_blends_dim_towards_its_background() {
        let l = light();
        assert_eq!(cell_colors_in(l, &plain('a')), (l.term_fg, l.term_bg));
        let dim = Cell {
            dim: true,
            ..plain('d')
        };
        let (fg, bg) = cell_colors_in(l, &dim);
        assert_eq!(bg, l.term_bg);
        // Two thirds of the way from white to near-black: still dark text, not Dark's grey.
        assert!(
            fg.r() < 0x80 && fg != Color32::from_rgb(170, 170, 170),
            "{fg:?}"
        );
        // Truecolour is the program's own choice and is never remapped.
        let tc = Cell {
            fg: Rgb(1, 2, 3),
            ..plain('t')
        };
        assert_eq!(cell_colors_in(l, &tc).0, Color32::from_rgb(1, 2, 3));
    }

    /// Selected cells keep their colours where those read on the selection fill; an inverse
    /// cell (light text on the dark default fg, which Light remaps) would not, so it falls back
    /// to the terminal foreground. Checked in both themes.
    #[test]
    fn selected_inverse_text_reads_on_the_selection_fill() {
        for theme in [dark(), light()] {
            let inv = Cell {
                inverse: true,
                ..plain('R')
            };
            let fg_of = |sel: Option<std::ops::Range<u16>>| match &row_glyphs(
                theme,
                std::slice::from_ref(&inv),
                None,
                Marks {
                    selected: sel,
                    ..Marks::default()
                },
            )[0]
            {
                Glyph::Run { style, .. } => style.fg,
                g => panic!("{g:?}"),
            };
            let unselected = fg_of(None);
            let selected = fg_of(Some(0..1));
            assert_eq!(unselected, theme.term_bg, "{}", theme.name);
            let r = contrast(selected, theme.selection);
            assert!(r >= 4.5, "{} selected inverse: {r:.2}", theme.name);
            if theme.dark {
                // Dark text on Dark's selection would not read either; falls back too.
                assert_eq!(selected, theme.term_fg);
            }
            // An ordinary cell keeps its own colour under the selection.
            let plain_fg = match &row_glyphs(
                theme,
                &[plain('p')],
                None,
                Marks {
                    selected: Some(0..1),
                    ..Marks::default()
                },
            )[0]
            {
                Glyph::Run { style, .. } => style.fg,
                g => panic!("{g:?}"),
            };
            assert_eq!(plain_fg, theme.term_fg);
        }
    }

    #[test]
    fn default_text_on_ansi_black_background_is_readable() {
        // SGR 40: the daemon gives the cell Dark's ansi[0] as its background.
        for theme in [dark(), light()] {
            let black = Cell {
                bg: Rgb(0x3f, 0x3f, 0x46),
                ..plain('v')
            };
            let (fg, bg) = cell_colors_in(theme, &black);
            let r = contrast(fg, bg);
            assert!(r >= 4.5, "{} {r:.2}", theme.name);
            // Concealed text on the same background stays invisible.
            let hidden = Cell {
                hidden: true,
                ..black
            };
            let (fg, bg) = cell_colors_in(theme, &hidden);
            assert_eq!(fg, bg, "{}", theme.name);
        }
    }

    #[test]
    fn unfocused_cursor_plate_keeps_inverse_text_readable() {
        for theme in [dark(), light()] {
            let inv = Cell {
                inverse: true,
                ..plain('R')
            };
            let g = row_glyphs(
                theme,
                std::slice::from_ref(&inv),
                None,
                Marks {
                    plate_col: Some(0),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            let r = contrast(style.fg, theme.surface);
            assert!(r >= 4.5, "{} {r:.2}", theme.name);
        }
    }

    #[test]
    fn remap_never_leaves_a_readable_pair_below_three_to_one() {
        for theme in [dark(), light()] {
            // SGR 30;47 (black on white-ish) and 0;40 (default text on black).
            for (fg, bg) in [
                (Rgb(0x3f, 0x3f, 0x46), Rgb(0xd4, 0xd4, 0xd8)),
                (Rgb(0xfa, 0xfa, 0xfa), Rgb(0x3f, 0x3f, 0x46)),
            ] {
                let c = Cell {
                    fg,
                    bg,
                    ..plain('x')
                };
                let (f, b) = cell_colors_in(theme, &c);
                assert!(contrast(f, b) >= 3.0, "{} {fg:?}/{bg:?}", theme.name);
            }
        }
        // A pair that was unreadable to begin with (bright black on ANSI black) is left alone.
        let low = Cell {
            fg: Rgb(0x71, 0x71, 0x7a),
            bg: Rgb(0x3f, 0x3f, 0x46),
            ..plain('x')
        };
        assert_eq!(
            cell_colors_in(dark(), &low),
            (
                Color32::from_rgb(0x71, 0x71, 0x7a),
                Color32::from_rgb(0x3f, 0x3f, 0x46)
            )
        );
        let l = light();
        // Light's remap makes that pair even worse than the program's own: ink takes over.
        assert_eq!(cell_colors_in(l, &low), (l.ink_on(l.ansi[0]), l.ansi[0]));
    }

    #[test]
    fn unfocused_cursor_on_a_current_match_cell_is_readable() {
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                &[plain('a')],
                None,
                Marks {
                    plate_col: Some(0),
                    matched: Some(0..1),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            assert!(contrast(style.fg, theme.surface) >= 4.5, "{}", theme.name);
        }
    }

    #[test]
    fn selected_cell_inside_the_current_match_is_readable() {
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                &[plain('a'), plain('b')],
                None,
                Marks {
                    selected: Some(0..1),
                    matched: Some(0..2),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            assert!(contrast(style.fg, theme.selection) >= 4.5, "{}", theme.name);
            // Both cells sit in one run only if they share a colour; unselected 'b' is on
            // the match plate.
            let all: Vec<_> = g
                .iter()
                .filter_map(|g| match g {
                    Glyph::Run { style, text, .. } => Some((text.clone(), style.fg)),
                    _ => None,
                })
                .collect();
            let b = all.iter().find(|(t, _)| t == "b").expect("b drawn once");
            assert!(contrast(b.1, theme.waiting) >= 4.5, "{}", theme.name);
        }
    }

    #[test]
    fn light_ansi_green_on_a_secondary_match_keeps_three_to_one() {
        // SGR 32: Dark's ansi[2] on the default background.
        let green = Cell {
            fg: Rgb(0x4a, 0xde, 0x80),
            ..plain('g')
        };
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                std::slice::from_ref(&green),
                None,
                Marks {
                    tinted: std::iter::once(0..1).collect(),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            let (own, bg) = cell_colors_in(theme, &green);
            let under = composite(match_tint(theme), bg);
            let floor = contrast(own, bg).min(3.0);
            assert!(contrast(style.fg, under) >= floor, "{}", theme.name);
            if theme.dark {
                assert_eq!(style.fg, own, "Dark already passes: unchanged");
            }
        }
        let l = light();
        let (own, bg) = cell_colors_in(l, &green);
        assert!(
            contrast(own, composite(match_tint(l), bg)) < 3.0,
            "needs the fix"
        );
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
