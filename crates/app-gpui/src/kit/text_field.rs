//! A single-line text field on gpui's own primitives (gpui has no stock input), over
//! [`TextBuffer`]. It takes the editing actions and the mouse, and implements
//! `EntityInputHandler` so macOS `NSTextInputClient` (IME such as Vietnamese Telex, dead keys, the
//! character palette) talks to it. The element and input-handler shape follow gpui's own
//! `examples/input.rs` (Apache-2.0, part of the gpui crate); the model is spike 5's.
//!
//! A composition never outlives the focus: when the field loses focus, the marked text is
//! committed where it was typed (Review Focus 5). The caret does not blink (no idle repaints).

use std::ops::Range;

use gpui::{
    actions, div, fill, point, prelude::*, px, relative, size, App, Bounds, ClipboardItem,
    ContentMask, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, Style, Subscription, TextRun, UTF16Selection, UnderlineStyle, Window,
};
use twenty2nd_design::fonts::{chrome_size, ui_text_size};
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{FONT_BODY_LINE, FONT_BODY_SIZE};

use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::text_buffer::TextBuffer;

actions!(
    text_field,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteToStart,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Submit,
        SubmitShift,
        Escape,
        NavUp,
        NavDown,
        NavTab,
    ]
);

/// The field's key context.
pub const CONTEXT: &str = "TextField";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("alt-backspace", DeleteWordLeft, c),
        KeyBinding::new("cmd-backspace", DeleteToStart, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new("cmd-shift-left", SelectHome, c),
        KeyBinding::new("cmd-shift-right", SelectEnd, c),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("enter", Submit, c),
        KeyBinding::new("shift-enter", SubmitShift, c),
        KeyBinding::new("escape", Escape, c),
        KeyBinding::new("up", NavUp, c),
        KeyBinding::new("down", NavDown, c),
        KeyBinding::new("tab", NavTab, c),
    ]);
}

/// A key the field does not use, for its owner (G7 maps these 1:1 onto `LauncherKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    Up,
    Down,
    /// ← with the caret at the start.
    Left,
    /// → with the caret at the end.
    Right,
    Tab,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldEvent {
    /// The text changed by an edit (not by [`TextField::set_text`]).
    Changed(String),
    /// Enter (`shift`: Shift-Enter).
    Submitted {
        shift: bool,
    },
    /// Esc: the field's owner decides (it never reaches the window's own Esc).
    Escaped,
    Nav(NavKey),
}

pub struct TextField {
    focus: FocusHandle,
    buf: TextBuffer,
    placeholder: SharedString,
    /// The text last reported in [`FieldEvent::Changed`] (or set).
    reported: String,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// Horizontal scroll so the caret stays visible in a long text.
    scroll_x: Pixels,
    selecting: bool,
    /// The blur listener (made on the first render, which has the window).
    subs: Vec<Subscription>,
}

impl EventEmitter<FieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextField {
    pub fn new(cx: &mut Context<Self>, placeholder: &str) -> Self {
        TextField {
            focus: cx.focus_handle(),
            buf: TextBuffer::default(),
            placeholder: SharedString::from(placeholder.to_owned()),
            reported: String::new(),
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.),
            selecting: false,
            subs: Vec::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.buf.text
    }

    /// Replace the text (no [`FieldEvent::Changed`]); the caret goes to the end.
    pub fn set_text(&mut self, s: &str, cx: &mut Context<Self>) {
        self.end_composition(cx);
        self.buf = TextBuffer::with_text(s);
        self.reported = s.to_owned();
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The text shown while the field is empty.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Replace the text shown while the field is empty.
    pub fn set_placeholder(&mut self, s: &str, cx: &mut Context<Self>) {
        if self.placeholder != s {
            self.placeholder = SharedString::from(s.to_owned());
            cx.notify();
        }
    }

    /// Select the whole text (a prefilled prompt: typing replaces it, → keeps it).
    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.select_all();
        cx.notify();
    }

    /// The IME composition's range in UTF-8 bytes, if one is open.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.buf.marked.clone()
    }

    /// No selection and the caret after the last character.
    pub fn caret_at_end(&self) -> bool {
        self.buf.caret_at_end()
    }

    /// Move the caret to the start, or (`end`) the end, ending a composition first.
    pub fn caret_to(&mut self, end: bool, cx: &mut Context<Self>) {
        self.end_ime();
        let to = if end { self.buf.text.len() } else { 0 };
        self.buf.move_to(to);
        cx.notify();
    }

    /// Commit an open composition where it was typed (on blur, or before a shortcut acts).
    pub fn end_composition(&mut self, cx: &mut Context<Self>) {
        if self.buf.marked.is_some() {
            self.buf.unmark();
            cx.notify();
        }
    }

    /// End an open composition before a key action acts: gpui runs a binding (⌘V, ⌘X, ⌥⌫,
    /// an arrow) with the marked range still open when the input method declines the key, and
    /// the edit must apply to the selection, not to the word being composed.
    fn end_ime(&mut self) {
        self.buf.unmark();
    }

    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        if self.buf.text != self.reported {
            self.reported = self.buf.text.clone();
            cx.emit(FieldEvent::Changed(self.reported.clone()));
        }
        cx.notify();
    }

    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn left(&mut self, _: &Left, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if self.buf.caret_at_start() {
            cx.emit(FieldEvent::Nav(NavKey::Left));
            return;
        }
        let b = &mut self.buf;
        let to = if b.selected.is_empty() {
            b.prev_boundary(b.cursor())
        } else {
            b.selected.start
        };
        b.move_to(to);
        self.moved(w, cx);
    }

    fn right(&mut self, _: &Right, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if self.buf.caret_at_end() {
            cx.emit(FieldEvent::Nav(NavKey::Right));
            return;
        }
        let b = &mut self.buf;
        let to = if b.selected.is_empty() {
            b.next_boundary(b.cursor())
        } else {
            b.selected.end
        };
        b.move_to(to);
        self.moved(w, cx);
    }

    fn word_left(&mut self, _: &WordLeft, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.prev_word(self.buf.cursor());
        self.buf.move_to(to);
        self.moved(w, cx);
    }

    fn word_right(&mut self, _: &WordRight, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.next_word(self.buf.cursor());
        self.buf.move_to(to);
        self.moved(w, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.prev_boundary(self.buf.cursor());
        self.buf.select_to(to);
        self.moved(w, cx);
    }

    fn select_right(&mut self, _: &SelectRight, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.next_boundary(self.buf.cursor());
        self.buf.select_to(to);
        self.moved(w, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.prev_word(self.buf.cursor());
        self.buf.select_to(to);
        self.moved(w, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        let to = self.buf.next_word(self.buf.cursor());
        self.buf.select_to(to);
        self.moved(w, cx);
    }

    fn select_all(&mut self, _: &SelectAll, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.select_all();
        self.moved(w, cx);
    }

    fn home(&mut self, _: &Home, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.move_to(0);
        self.moved(w, cx);
    }

    fn end(&mut self, _: &End, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.move_to(self.buf.text.len());
        self.moved(w, cx);
    }

    fn select_home(&mut self, _: &SelectHome, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.select_to(0);
        self.moved(w, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        self.buf.select_to(self.buf.text.len());
        self.moved(w, cx);
    }

    fn backspace(&mut self, _: &Backspace, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if self.buf.backspace() {
            self.edited(w, cx);
        }
    }

    fn delete(&mut self, _: &Delete, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if self.buf.delete() {
            self.edited(w, cx);
        }
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if self.buf.selected.is_empty() {
            let to = self.buf.prev_word(self.buf.cursor());
            self.buf.select_to(to);
        }
        self.buf.replace(None, "");
        self.edited(w, cx);
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        // macOS: ⌘⌫ deletes the selection when there is one, else back to the start.
        if self.buf.selected.is_empty() {
            if self.buf.cursor() == 0 {
                return;
            }
            self.buf.select_to(0);
        }
        self.buf.replace(None, "");
        self.edited(w, cx);
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        w: &mut Window,
        _: &mut Context<Self>,
    ) {
        w.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.buf.replace(None, &one_line(&text));
            self.edited(w, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.buf.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buf.selected_text().to_owned(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, w: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        if !self.buf.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buf.selected_text().to_owned(),
            ));
            self.buf.replace(None, "");
            self.edited(w, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Submitted { shift: false });
    }

    fn submit_shift(&mut self, _: &SubmitShift, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Submitted { shift: true });
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Escaped);
    }

    fn nav_up(&mut self, _: &NavUp, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Nav(NavKey::Up));
    }

    fn nav_down(&mut self, _: &NavDown, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Nav(NavKey::Down));
    }

    fn nav_tab(&mut self, _: &NavTab, _: &mut Window, cx: &mut Context<Self>) {
        self.end_ime();
        cx.emit(FieldEvent::Nav(NavKey::Tab));
    }

    fn index_for_mouse(&self, p: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if self.buf.text.is_empty() || line.text != self.buf.text {
            return 0;
        }
        let i = line.closest_index_for_x(p.x - bounds.left() + self.scroll_x);
        self.buf.snap_to_grapheme(i)
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        // A click moves the caret: the next setMarkedText must start there, not edit the old
        // composition.
        self.end_ime();
        let i = self.index_for_mouse(ev.position);
        if ev.click_count >= 2 {
            // Double click: the word under the pointer (a triple click: everything).
            if ev.click_count >= 3 {
                self.buf.select_all();
            } else {
                let start = self.buf.prev_word(self.buf.next_boundary(i));
                let end = self.buf.next_word(start);
                self.buf.selected = start..end;
                self.buf.reversed = false;
            }
            self.moved(w, cx);
            return;
        }
        self.selecting = true;
        if ev.modifiers.shift {
            self.buf.select_to(i);
        } else {
            self.buf.move_to(i);
        }
        self.moved(w, cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let i = self.index_for_mouse(ev.position);
            self.buf.select_to(i);
            self.moved(w, cx);
        }
    }
}

/// One line: CR LF, LF and CR each become a space.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.buf.range_from_utf16(&range_utf16);
        actual.replace(self.buf.range_to_utf16(&r));
        Some(self.buf.text[r].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buf.range_to_utf16(&self.buf.selected),
            reversed: self.buf.reversed,
        })
    }

    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.buf.selected = self.buf.range_from_utf16(&r);
        self.buf.reversed = false;
        self.moved(w, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buf.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buf.marked.as_ref().map(|r| self.buf.range_to_utf16(r))
    }

    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.buf.unmark();
        self.edited(w, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.replace(range, &one_line(text));
        self.edited(w, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.replace_and_mark(range, text, sel);
        self.edited(w, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        if line.text != self.buf.text {
            return None;
        }
        let r = self.buf.range_from_utf16(&range_utf16);
        let x0 = bounds.left() - self.scroll_x;
        Some(Bounds::from_corners(
            point(x0 + line.x_for_index(r.start), bounds.top()),
            point(x0 + line.x_for_index(r.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&p)?;
        let line = self.last_layout.as_ref()?;
        if line.text != self.buf.text {
            return None;
        }
        let i = line.closest_index_for_x(local.x + self.scroll_x);
        Some(self.buf.offset_to_utf16(self.buf.snap_to_grapheme(i)))
    }
}

struct TextElement {
    field: Entity<TextField>,
}

struct Prepaint {
    line: Option<ShapedLine>,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let theme = t();
        let f = self.field.read(cx);
        let b = &f.buf;
        let style = window.text_style();
        let (shown, color) = if b.text.is_empty() {
            (f.placeholder.clone(), hsla(theme.dim))
        } else {
            (SharedString::from(b.text.clone()), hsla(theme.fg))
        };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match b.marked.as_ref() {
            Some(m) if !b.text.is_empty() => vec![
                TextRun {
                    len: m.start,
                    ..run.clone()
                },
                TextRun {
                    len: m.end - m.start,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: shown.len() - m.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            _ => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(shown, font_size, &runs, None);

        // Keep the caret inside the field.
        let caret_x = if b.text.is_empty() {
            px(0.)
        } else {
            line.x_for_index(b.cursor())
        };
        let width = bounds.size.width - px(2.);
        let mut scroll = f.scroll_x;
        if caret_x - scroll > width {
            scroll = caret_x - width;
        } else if caret_x < scroll {
            scroll = caret_x;
        }
        if line.width <= width {
            scroll = px(0.);
        }
        let x0 = bounds.left() - scroll;
        let (selection, caret) = if b.selected.is_empty() {
            let caret = Bounds::new(
                point(x0 + caret_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            );
            (None, Some(fill(caret, hsla(theme.fg))))
        } else {
            let sel = Bounds::from_corners(
                point(x0 + line.x_for_index(b.selected.start), bounds.top()),
                point(x0 + line.x_for_index(b.selected.end), bounds.bottom()),
            );
            (Some(fill(sel, hsla(theme.selection))), None)
        };
        Prepaint {
            line: Some(line),
            caret,
            selection,
            scroll_x: scroll,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        pre: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        let focused = focus.is_focused(window);
        if focused {
            crate::ime_probe::register(&self.field, cx);
        }
        let Some(line) = pre.line.take() else {
            return;
        };
        let scroll = pre.scroll_x;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(sel) = pre.selection.take() {
                window.paint_quad(sel);
            }
            line.paint(
                point(bounds.left() - scroll, bounds.top()),
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
            if focused {
                if let Some(caret) = pre.caret.take() {
                    window.paint_quad(caret);
                }
            }
        });
        self.field.update(cx, |f, _| {
            f.last_layout = Some(line);
            f.last_bounds = Some(bounds);
            f.scroll_x = scroll;
        });
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.subs.is_empty() {
            let focus = self.focus.clone();
            self.subs.push(cx.on_blur(&focus, window, |this, _, cx| {
                this.end_composition(cx);
            }));
        }
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .font_family(MONO)
            .text_size(px(chrome_size(FONT_BODY_SIZE, ui_text_size())))
            .line_height(px(FONT_BODY_LINE))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            // F7: Edit → Copy / Paste dispatch the terminal's actions; a field takes them too.
            .on_action(cx.listener(|f, _: &crate::keymap::Copy, w, cx| f.copy(&Copy, w, cx)))
            .on_action(cx.listener(|f, _: &crate::keymap::Paste, w, cx| f.paste(&Paste, w, cx)))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::submit_shift))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::nav_up))
            .on_action(cx.listener(Self::nav_down))
            .on_action(cx.listener(Self::nav_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { field: cx.entity() })
    }
}

#[cfg(test)]
mod tests {
    use super::one_line;

    #[test]
    fn pasted_newlines_become_spaces() {
        assert_eq!(one_line("a\nb\r\nc\rd"), "a b c d");
        assert_eq!(one_line("plain"), "plain");
    }
}
