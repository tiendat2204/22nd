//! Terminal input over the fake backend: keys, text, IME, clipboard, the wheel and mouse
//! selection, all through core's `translate`. Twins of egui's `terminal_view.rs` input tests
//! (same names where they exist); assertions are on the backend's write log and view state.

mod support;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, point, px, AppContext as _, Context, Entity, FocusHandle, Focusable as _, IntoElement,
    Keystroke, Modifiers, ParentElement as _, PlatformInput, Render, ScrollDelta, ScrollEvent,
    ScrollSource, Styled as _, TouchPhase, Window,
};
use support::Harness;
use twenty2nd_client::Backend;
use twenty2nd_core::commands::Platform;
use twenty2nd_core::fake_backend::{blank_screen, lock, Call};
use twenty2nd_core::prefs::settings::LinksOpenApps;
use twenty2nd_core::terminal::input::dropped_paths_text;
use twenty2nd_core::terminal::paste::PasteRefusal;
use twenty2nd_gpui::keymap::Quit;
use twenty2nd_gpui::terminal::view::{TerminalEvent, TerminalView};
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Exit, Screen, Size};

fn session(h: &Harness) -> SessionId {
    let id = h.add_session();
    lock(&h.backend().screens).insert(id, blank_screen(Size { cols: 80, rows: 24 }));
    id
}

fn focus_handle(h: &mut Harness, view: &Entity<TerminalView>) -> FocusHandle {
    h.with_window(|_, cx| view.read(cx).focus_handle(cx))
}

/// A view on a fresh session, mounted alone in an active window; focused unless `focused`
/// is false (then only the window's keyboard focus is on it).
fn setup_with(h: &mut Harness, focused: bool) -> (SessionId, Entity<TerminalView>) {
    let id = session(h);
    let backend: Arc<dyn Backend> = h.backend();
    let view = h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)));
    h.set_window_active(true);
    let handle = focus_handle(h, &view);
    h.focus(&handle);
    if focused {
        h.update_in(&view, |v, cx| v.set_focused(true, cx));
    }
    (id, view)
}

fn setup(h: &mut Harness) -> (SessionId, Entity<TerminalView>) {
    setup_with(h, true)
}

/// Every byte written to session `id`, in order.
fn written(h: &Harness, id: SessionId) -> Vec<u8> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(s, b) if s == id => Some(b),
            _ => None,
        })
        .flatten()
        .collect()
}

fn writes_total(h: &Harness) -> usize {
    h.backend()
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Write(..)))
        .count()
}

fn scrolls(h: &Harness, id: SessionId) -> Vec<i32> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Scroll(s, n) if s == id => Some(n),
            _ => None,
        })
        .collect()
}

fn edit_screen(
    h: &mut Harness,
    view: &Entity<TerminalView>,
    id: SessionId,
    f: impl FnOnce(&mut Screen),
) {
    if let Some(s) = lock(&h.backend().screens).get_mut(&id) {
        f(s);
    }
    h.update_in(view, |_, cx| cx.notify());
}

/// `rows` (top to bottom) written into a blank 80x24 screen, cursor below them.
fn text_screen(rows: &[&str], display_offset: usize) -> Screen {
    let mut s = blank_screen(Size { cols: 80, rows: 24 });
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

/// The centre of viewport cell (col, row) in window coordinates.
fn cell_center(h: &mut Harness, view: &Entity<TerminalView>, col: u16, row: u16) -> (f32, f32) {
    let (origin, cell) = h.read_entity(view, |v| (v.origin(), v.cell().expect("measured")));
    (
        f32::from(origin.x) + cell.w * (f32::from(col) + 0.5),
        f32::from(origin.y) + cell.h * (f32::from(row) + 0.5),
    )
}

fn drag_cells(h: &mut Harness, view: &Entity<TerminalView>, from: (u16, u16), to: (u16, u16)) {
    let a = cell_center(h, view, from.0, from.1);
    let b = cell_center(h, view, to.0, to.1);
    h.drag(a, b);
}

#[test]
fn plain_letter_is_sent_once_via_text() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    h.type_text("a");
    assert_eq!(written(&h, id), b"a");
}

#[test]
fn ctrl_letter_is_control_byte() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    h.keys("ctrl-c");
    assert_eq!(written(&h, id), b"\x03");
}

#[test]
fn shift_enter_is_esc_cr() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    h.keys("shift-enter");
    assert_eq!(written(&h, id), b"\x1b\r");
    h.keys("enter");
    assert_eq!(
        written(&h, id),
        b"\x1b\r\r",
        "Enter is CR once, not CR + the LF text"
    );
}

#[test]
fn arrow_up_is_ss3() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.app_cursor = true);
    h.keys("up");
    assert_eq!(written(&h, id), b"\x1bOA");
}

#[test]
fn mac_option_text_is_plain() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    // macOS: Option+b is the key press, then "∫" from the input handler.
    let ks = Keystroke {
        modifiers: Modifiers::alt(),
        key: "b".into(),
        key_char: Some("∫".into()),
    };
    h.with_window(|window, cx| window.dispatch_keystroke(ks, cx));
    h.run_until_idle();
    assert_eq!(written(&h, id), "∫".as_bytes());
}

#[test]
fn cmd_keys_are_not_typed_and_cmd_q_quits() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    let quits = Rc::new(Cell::new(0));
    let seen = quits.clone();
    h.with_window(move |_, cx| {
        cx.on_action(move |_: &Quit, _| seen.set(seen.get() + 1));
    });
    h.keys("cmd-k cmd-shift-f cmd-1");
    assert_eq!(written(&h, id), b"", "⌘ chords are never typed");
    assert_eq!(quits.get(), 0);
    h.keys("cmd-q");
    assert_eq!(quits.get(), 1);
    assert_eq!(written(&h, id), b"");
}

#[test]
fn mac_copy_keeps_the_selection() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&["hello"], 0));
    drag_cells(&mut h, &view, (1, 0), (3, 0));
    h.keys("cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("ell"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    assert_eq!(written(&h, id), b"");
}

#[test]
fn mac_copy_without_selection_sends_nothing() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    h.keys("cmd-c");
    assert_eq!(h.clipboard_text(), None);
    assert_eq!(written(&h, id), b"");
}

#[test]
fn paste_uses_bracketed_mode() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.bracketed_paste = true);
    h.set_clipboard("x");
    h.keys("cmd-v");
    assert_eq!(written(&h, id), b"\x1b[200~x\x1b[201~");
}

/// G2: a Finder copy types its escaped paths (E4's escaping), not the pasteboard string.
#[test]
fn a_finder_copy_pastes_its_escaped_paths_not_the_names() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.bracketed_paste = true);
    h.set_clipboard_files(&["/Users/me/a b.png", r"/tmp/x\';open -a Calculator;#"]);
    h.keys("cmd-v");
    let typed = br"/Users/me/a\ b.png /tmp/x\\\'\;open\ -a\ Calculator\;\# ";
    assert_eq!(
        written(&h, id),
        [&b"\x1b[200~"[..], typed, b"\x1b[201~"].concat()
    );
}

/// G2: an image alone is saved in the paste dir and its escaped path typed; never for a
/// session that has ended (review M3).
#[test]
fn a_pasted_image_types_its_temp_path_unless_the_session_ended() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("22nd-paste");
    let d = dir.clone();
    h.update_in(&view, move |v, _| v.set_paste_dir(d));

    h.set_clipboard_png(b"\x89PNG shot");
    h.keys("cmd-v");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().unwrap().to_str().unwrap().to_owned();
    assert!(
        name.starts_with("paste-") && name.ends_with(".png"),
        "{name}"
    );
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"\x89PNG shot");
    assert_eq!(
        written(&h, id),
        dropped_paths_text(&files).text.into_bytes()
    );

    // The process ended: nothing typed, nothing saved.
    lock(&h.backend().infos).get_mut(&id).unwrap().exit = Some(Exit { code: Some(0) });
    let before = written(&h, id);
    h.keys("cmd-v");
    assert_eq!(written(&h, id), before);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn mac_bracketed_paste_keeps_crlf_as_m4() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.bracketed_paste = true);
    h.set_clipboard("a\r\nb");
    h.keys("cmd-v");
    assert_eq!(written(&h, id), b"\x1b[200~a\r\nb\x1b[201~");
}

#[test]
fn ime_commit_is_sent_once_even_with_matching_text() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    h.ime(&["ê", "ệ"], "ệ");
    assert_eq!(written(&h, id), "ệ".as_bytes());
    assert_eq!(h.read_entity(&view, |v| v.state().preedit.clone()), "");
    // The next key is its own keystroke, not a copy of the commit.
    h.type_text("a");
    assert_eq!(written(&h, id), "ệa".as_bytes());
}

#[test]
fn preedit_is_not_sent() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    h.ime_marks(&["t", "ti", "tie"]);
    assert_eq!(written(&h, id), b"");
    assert_eq!(h.read_entity(&view, |v| v.state().preedit.clone()), "tie");
    assert_eq!(h.read_entity(&view, |v| v.ime().marked().to_owned()), "tie");
    assert!(
        !h.read_entity(&view, |v| v.frame().cursor),
        "the preedit replaces the cursor"
    );
}

#[test]
fn telex_tieengs_vieetj_sends_exact_bytes() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    // Apple Vietnamese Simple Telex: Space commits the word, clears the mark, then inserts
    // the space, all in one keystroke.
    h.ime(
        &["t", "ti", "tie", "tiê", "tiên", "tiêng", "tiếng"],
        "tiếng",
    );
    h.ime_marks(&[""]);
    h.ime(&[], " ");
    h.ime(&["v", "vi", "vie", "viê", "viêt", "việt"], "việt");
    let want: &[u8] = &[
        0x74, 0x69, 0xe1, 0xba, 0xbf, 0x6e, 0x67, 0x20, 0x76, 0x69, 0xe1, 0xbb, 0x87, 0x74,
    ];
    assert_eq!(written(&h, id), want);
    assert_eq!(h.read_entity(&view, |v| v.state().preedit.clone()), "");
}

#[test]
fn ime_commit_with_c0_is_filtered() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h);
    // Option+e (dead ´), then Option+←: the arrow arrives as a C0 char in the commit.
    h.ime(&["´"], "´\x1c");
    assert_eq!(written(&h, id), "´".as_bytes());
}

/// Two terminals side by side; a press on one makes it the focused pane.
struct TwoPanes {
    a: Entity<TerminalView>,
    b: Entity<TerminalView>,
}

impl TwoPanes {
    fn new(backend: Arc<dyn Backend>, ids: (SessionId, SessionId), cx: &mut Context<Self>) -> Self {
        let pane = |id, cx: &mut Context<Self>| {
            let backend = Arc::clone(&backend);
            cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx))
        };
        let (a, b) = (pane(ids.0, cx), pane(ids.1, cx));
        for (this, other) in [(a.clone(), b.clone()), (b.clone(), a.clone())] {
            cx.subscribe(&this, move |_, pressed, e: &TerminalEvent, cx| {
                if *e == TerminalEvent::Pressed {
                    other.update(cx, |v, cx| v.set_focused(false, cx));
                    pressed.update(cx, |v, cx| v.set_focused(true, cx));
                }
            })
            .detach();
        }
        TwoPanes { a, b }
    }
}

impl Render for TwoPanes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .child(div().w(px(640.)).h_full().child(self.a.clone()))
            .child(div().w(px(640.)).h_full().child(self.b.clone()))
    }
}

#[test]
fn blur_ends_composition_in_terminal() {
    let mut h = Harness::new();
    let (ia, ib) = (session(&h), session(&h));
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| cx.new(|cx| TwoPanes::new(backend, (ia, ib), cx)));
    h.set_window_active(true);
    let (a, b) = h.read_entity(&host, |p| (p.a.clone(), p.b.clone()));
    let fa = focus_handle(&mut h, &a);
    h.focus(&fa);
    h.update_in(&a, |v, cx| v.set_focused(true, cx));

    // Telex mid-word in A, then a click on B.
    h.ime_marks(&["v", "vi", "vie", "viê", "việ"]);
    assert_eq!(written(&h, ia), b"");
    h.click(960., 400.);
    assert!(h.read_entity(&b, |v| v.is_focused()));
    assert!(!h.read_entity(&a, |v| v.is_focused()));

    // A's composition was committed where it was typed, once; B got nothing.
    assert_eq!(written(&h, ia), "việ".as_bytes());
    assert_eq!(written(&h, ib), b"");
    assert_eq!(h.read_entity(&a, |v| v.state().preedit.clone()), "");
    assert_eq!(h.read_entity(&a, |v| v.ime().marked_range()), None);

    // Nothing more reaches either session from the old composition.
    let n = writes_total(&h);
    h.update_in(&a, |_, cx| cx.notify());
    h.update_in(&b, |_, cx| cx.notify());
    assert_eq!(writes_total(&h), n);

    // Typing goes on in B only.
    h.type_text("x");
    assert_eq!(written(&h, ib), b"x");
    assert_eq!(written(&h, ia), "việ".as_bytes());

    // A composition in B, then the window loses its key status (⌘-Tab): committed in B.
    h.ime_marks(&["đ"]);
    h.deactivate_window();
    assert_eq!(written(&h, ib), "xđ".as_bytes());
    assert_eq!(h.read_entity(&b, |v| v.state().preedit.clone()), "");
    assert_eq!(written(&h, ia), "việ".as_bytes());
}

fn scroll_at(h: &mut Harness, x: f32, y: f32, dy: f32) {
    let ev = PlatformInput::Scroll(ScrollEvent {
        position: point(px(x), px(y)),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    h.with_window(|window, cx| {
        window.dispatch_event(ev, cx);
    });
    h.run_until_idle();
}

#[test]
fn wheel_points_become_lines_only_when_hovered() {
    let mut h = Harness::new();
    // The wheel scrolls a hovered pane whether or not it has the keyboard.
    let (id, view) = setup_with(&mut h, false);
    let cell_h = h.read_entity(&view, |v| v.cell().unwrap().h);
    scroll_at(&mut h, 400., 300., 3. * cell_h);
    assert_eq!(scrolls(&h, id), vec![3]);
    // Outside the pane: nothing.
    scroll_at(&mut h, 2000., 2000., 3. * cell_h);
    scroll_at(&mut h, -20., -20., 3. * cell_h);
    assert_eq!(scrolls(&h, id), vec![3]);
    // Fractions carry over.
    scroll_at(&mut h, 400., 300., 0.5 * cell_h);
    assert_eq!(scrolls(&h, id), vec![3]);
    scroll_at(&mut h, 400., 300., 0.5 * cell_h);
    assert_eq!(scrolls(&h, id), vec![3, 1]);
    assert_eq!(written(&h, id), b"");
}

#[test]
fn drag_selects_and_copy_takes_text() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["hello world", "second"], 0)
    });
    drag_cells(&mut h, &view, (6, 0), (2, 1));
    h.keys("cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("world\nsec"));
    // A click without a drag clears it; typing goes on as usual.
    let (x, y) = cell_center(&mut h, &view, 0, 3);
    h.click(x, y);
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    // Typing clears a selection too.
    drag_cells(&mut h, &view, (0, 0), (4, 0));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    h.type_text("q");
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert_eq!(written(&h, id), b"q");
}

/// Copy on selection (Rex's Terminal > Selection): off, a drag copies nothing.
#[test]
fn drag_copies_nothing_while_copy_on_select_is_off() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&["hello"], 0));
    drag_cells(&mut h, &view, (1, 0), (3, 0));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    assert_eq!(h.clipboard_text(), None);
}

/// On, finishing a drag copies its text as ⌘C does and keeps the selection; a click that only
/// clears the selection copies nothing.
#[test]
fn drag_copies_the_selection_with_copy_on_select() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["hello world", "second"], 0)
    });
    drag_cells(&mut h, &view, (6, 0), (2, 1));
    assert_eq!(h.clipboard_text().as_deref(), Some("world\nsec"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    h.set_clipboard("kept");
    let (x, y) = cell_center(&mut h, &view, 0, 3);
    h.click(x, y);
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert_eq!(h.clipboard_text().as_deref(), Some("kept"));
    assert_eq!(written(&h, id), b"");
}

/// G4: a double-click selects the word under the pointer (a path whole), ⌘C copies it, and
/// with Copy on selection the release copies it; no bytes reach the session.
#[test]
fn double_click_selects_a_word() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["cat ~/src/a-b.rs:12 (https://x.io/a?b=1)"], 0)
    });
    let (x, y) = cell_center(&mut h, &view, 9, 0);
    h.multi_click(x, y, 2);
    h.keys("cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("~/src/a-b.rs:12"));
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    let (x, y) = cell_center(&mut h, &view, 25, 0);
    h.multi_click(x, y, 2);
    assert_eq!(h.clipboard_text().as_deref(), Some("https://x.io/a?b=1"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    // A single click still clears it and copies nothing.
    h.set_clipboard("kept");
    h.multi_click(x, y, 1);
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert_eq!(h.clipboard_text().as_deref(), Some("kept"));
    assert_eq!(written(&h, id), b"");
}

/// G4: a triple-click selects the logical line, soft-wrapped rows joined.
#[test]
fn triple_click_selects_the_line() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    let long = "x".repeat(80);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["before", &long, "tail end", "after"], 0);
        s.wrapped[1] = true;
    });
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    let (x, y) = cell_center(&mut h, &view, 2, 2);
    h.multi_click(x, y, 3);
    assert_eq!(h.clipboard_text(), Some(format!("{long}tail end")));
    // A fourth click (AppKit keeps counting) still selects the line.
    h.set_clipboard("kept");
    h.multi_click(x, y, 4);
    assert_eq!(h.clipboard_text(), Some(format!("{long}tail end")));
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    assert_eq!(written(&h, id), b"");
}

/// G4: a word selection dropped mid-drag (here the program switched to the alternate
/// screen, which no selection survives) comes back by words from the press cell as the
/// drag goes on, not as a character selection.
#[test]
fn a_word_drag_whose_selection_was_dropped_rebuilds_it_by_words() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    let rows = ["alpha beta gamma", "delta epsilon"];
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&rows, 0));
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    let (x, y) = cell_center(&mut h, &view, 7, 0);
    h.multi_click(x, y, 1);
    h.press(x, y, 2);
    assert!(h.read_entity(&view, |v| v.state().selection.is_some()));
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&rows, 0);
        s.alt_screen = true;
    });
    let (tx, ty) = cell_center(&mut h, &view, 8, 1);
    h.move_pressed(tx, ty);
    h.release(tx, ty, 2);
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some(
            "beta gamma
delta epsilon"
        )
    );
    assert_eq!(written(&h, id), b"");
}

/// G4: a drag from a double-click extends by whole words, from a triple-click by lines.
#[test]
fn drag_after_a_double_click_extends_by_words() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["alpha beta gamma", "delta epsilon"], 0)
    });
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    let from = cell_center(&mut h, &view, 7, 0);
    let to = cell_center(&mut h, &view, 8, 1);
    h.drag_after_clicks(from, to, 2);
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some("beta gamma\ndelta epsilon")
    );
    let to = cell_center(&mut h, &view, 1, 0);
    h.drag_after_clicks(from, to, 2);
    assert_eq!(h.clipboard_text().as_deref(), Some("alpha beta"));
    let to = cell_center(&mut h, &view, 0, 1);
    h.drag_after_clicks(from, to, 3);
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some("alpha beta gamma\ndelta epsilon")
    );
}

#[test]
fn copy_after_scrolling_takes_the_selected_text() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
    let rows: Vec<&str> = lines.iter().map(String::as_str).collect();
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&rows[3..], 0));
    // Select "line 4" .. "line 5" (viewport rows 1-2).
    drag_cells(&mut h, &view, (0, 1), (5, 2));
    // Scroll back by 3: the same text is now on rows 4-5.
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&rows, 3));
    h.keys("cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("line 4\nline 5"));
}

#[test]
fn unfocused_view_sends_nothing() {
    let mut h = Harness::new();
    let (id, _view) = setup_with(&mut h, false);
    h.type_text("a");
    h.keys("enter ctrl-c");
    h.set_clipboard("x");
    h.keys("cmd-v");
    h.ime(&["v"], "v");
    assert_eq!(written(&h, id), b"");
}

#[test]
fn typing_while_scrolled_back_jumps_to_the_live_output() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.display_offset = 5);
    h.type_text("a");
    assert_eq!(scrolls(&h, id), vec![-5]);
    assert_eq!(written(&h, id), b"a");
}

#[test]
fn ime_candidate_window_sits_at_the_cursor() {
    use gpui::EntityInputHandler as _;
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.cursor = (4, 2));
    h.ime_marks(&["vi"]);
    let (origin, cell) = h.read_entity(&view, |v| (v.origin(), v.cell().unwrap()));
    let b = h
        .update_entity(&view, |v, window, cx| {
            v.bounds_for_range(0..0, gpui::Bounds::default(), window, cx)
        })
        .expect("bounds");
    assert_eq!(f32::from(b.origin.x), f32::from(origin.x) + 4. * cell.w);
    assert_eq!(f32::from(b.origin.y), f32::from(origin.y) + 2. * cell.h);
    assert_eq!(f32::from(b.size.height), cell.h);
}

#[test]
fn a_key_that_types_ends_the_composition_first() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    // The input method gave the key back with the word still marked: the word goes first.
    h.ime_marks(&["viê"]);
    h.keys("ctrl-c");
    assert_eq!(written(&h, id), "viê\x03".as_bytes());
    assert_eq!(h.read_entity(&view, |v| v.ime().marked_range()), None);
}

/// A terminal in a 640 x 400 box at the window's top-left (room around it to drag into).
struct SmallPane(Entity<TerminalView>);

impl Render for SmallPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(div().w(px(640.)).h(px(400.)).child(self.0.clone()))
    }
}

#[test]
fn drag_outside_the_pane_selects_to_the_clamped_edge() {
    let mut h = Harness::new();
    let id = session(&h);
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| {
        cx.new(|cx| SmallPane(cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx))))
    });
    h.set_window_active(true);
    let view = h.read_entity(&host, |p| p.0.clone());
    let handle = focus_handle(&mut h, &view);
    h.focus(&handle);
    h.update_in(&view, |v, cx| v.set_focused(true, cx));
    edit_screen(&mut h, &view, id, |s| *s = text_screen(&["hello world"], 0));
    let from = cell_center(&mut h, &view, 6, 0);
    // Below and to the right of the pane, still in the window.
    h.drag(from, (1100., 760.));
    let visible = h.read_entity(&view, |v| {
        v.state().selection.as_ref().and_then(|s| s.visible())
    });
    assert_eq!(
        visible,
        Some(((6, 0), (79, 23))),
        "clamped to the grid's last cell"
    );
    assert!(
        !h.read_entity(&view, |v| v.dragging()),
        "the release ends the drag"
    );
}

#[test]
fn dropped_files_type_their_escaped_paths_as_one_paste() {
    // E4 (Rex's Insert File): Finder files dropped on the pane.
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| s.bracketed_paste = true);
    h.drop_files(
        400.,
        300.,
        vec![
            "/Users/me/shot.png".into(),
            "/Users/me/ảnh chụp 1.png".into(),
        ],
    );
    assert_eq!(
        written(&h, id),
        "\x1b[200~/Users/me/shot.png /Users/me/ảnh\\ chụp\\ 1.png \x1b[201~".as_bytes()
    );
}

/// One terminal in the left half of the window; the right half is bare. Records the view's
/// events.
struct PaneAndGap {
    pane: Entity<TerminalView>,
    events: Rc<std::cell::RefCell<Vec<TerminalEvent>>>,
}

impl PaneAndGap {
    fn new(backend: Arc<dyn Backend>, id: SessionId, cx: &mut Context<Self>) -> Self {
        let pane = cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx));
        let events: Rc<std::cell::RefCell<Vec<TerminalEvent>>> = Rc::default();
        let log = Rc::clone(&events);
        cx.subscribe(&pane, move |_, _, e: &TerminalEvent, _| {
            log.borrow_mut().push(e.clone())
        })
        .detach();
        PaneAndGap { pane, events }
    }
}

impl Render for PaneAndGap {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .child(div().w(px(640.)).h_full().child(self.pane.clone()))
            .child(div().w(px(640.)).h_full())
    }
}

#[test]
fn a_drop_beside_the_pane_or_of_refused_names_types_nothing() {
    let mut h = Harness::new();
    let id = session(&h);
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| cx.new(|cx| PaneAndGap::new(backend, id, cx)));
    h.set_window_active(true);
    let (view, events) = h.read_entity(&host, |p| (p.pane.clone(), Rc::clone(&p.events)));
    let f = focus_handle(&mut h, &view);
    h.focus(&f);
    h.update_in(&view, |v, cx| v.set_focused(true, cx));

    // Inside the window, off the pane: nothing typed, nothing told.
    h.drop_files(960., 400., vec!["/tmp/x.png".into()]);
    assert_eq!(written(&h, id), b"");
    assert!(events.borrow().is_empty());

    // A newline or ESC in a name: refused, never altered; the owner hears the count.
    h.drop_files(
        320.,
        400.,
        vec!["/tmp/two\nlines.png".into(), "/tmp/a\x1b[201~;id".into()],
    );
    assert_eq!(written(&h, id), b"");
    assert_eq!(
        *events.borrow(),
        vec![TerminalEvent::Dropped {
            typed: false,
            skipped: 2
        }]
    );

    // A good name beside a refused one: the good one goes in, after `Pressed`.
    events.borrow_mut().clear();
    h.drop_files(320., 400., vec!["/tmp/ok.png".into(), "/tmp/bad\n".into()]);
    assert_eq!(written(&h, id), b"/tmp/ok.png ");
    assert_eq!(
        *events.borrow(),
        vec![
            TerminalEvent::Pressed,
            TerminalEvent::Dropped {
                typed: true,
                skipped: 1
            }
        ]
    );
}

/// G2: a pasted name the drop rules refuse is not typed; the owner hears the count.
#[test]
fn a_pasted_refused_name_types_the_rest_and_tells_the_owner() {
    let mut h = Harness::new();
    let id = session(&h);
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| cx.new(|cx| PaneAndGap::new(backend, id, cx)));
    h.set_window_active(true);
    let (view, events) = h.read_entity(&host, |p| (p.pane.clone(), Rc::clone(&p.events)));
    let f = focus_handle(&mut h, &view);
    h.focus(&f);
    h.update_in(&view, |v, cx| v.set_focused(true, cx));

    h.set_clipboard_files(&["/tmp/ok.png", "/tmp/bad\n"]);
    h.keys("cmd-v");
    assert_eq!(written(&h, id), b"/tmp/ok.png ");
    assert_eq!(
        *events.borrow(),
        vec![TerminalEvent::PasteRefused(PasteRefusal::Skipped(1))]
    );

    // Only refused names: nothing typed, still told.
    events.borrow_mut().clear();
    h.set_clipboard_files(&["/tmp/a\x1b[201~;id"]);
    h.keys("cmd-v");
    assert_eq!(written(&h, id), b"/tmp/ok.png ");
    assert_eq!(
        *events.borrow(),
        vec![TerminalEvent::PasteRefused(PasteRefusal::Skipped(1))]
    );
}

#[test]
fn files_dropped_on_an_unfocused_pane_go_there_and_focus_it() {
    let mut h = Harness::new();
    let (ia, ib) = (session(&h), session(&h));
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| cx.new(|cx| TwoPanes::new(backend, (ia, ib), cx)));
    h.set_window_active(true);
    let (a, b) = h.read_entity(&host, |p| (p.a.clone(), p.b.clone()));
    let fa = focus_handle(&mut h, &a);
    h.focus(&fa);
    h.update_in(&a, |v, cx| v.set_focused(true, cx));

    // The fish quote breakout (review C1) goes in as one escaped word.
    h.drop_files(960., 400., vec![r"/tmp/x\';open -a Calculator;#".into()]);
    let typed = br"/tmp/x\\\'\;open\ -a\ Calculator\;\# ";
    assert_eq!(written(&h, ib), typed);
    assert_eq!(written(&h, ia), b"");
    assert!(
        h.read_entity(&b, |v| v.is_focused()),
        "the drop pane takes the keys"
    );
    assert!(!h.read_entity(&a, |v| v.is_focused()));
    h.type_text("x");
    assert_eq!(written(&h, ib), [&typed[..], b"x"].concat());
}

/// G3: the link under the pointer, as the last frame underlined it.
fn hovered_url(h: &mut Harness, view: &Entity<TerminalView>) -> Option<String> {
    h.read_entity(view, |v| v.hovered_link().map(|l| l.url.clone()))
}

/// G3: the underline (and the pointing hand) shows only while ⌘ is held over a link: pressing
/// ⌘ with the pointer still shows it, moving off the link or releasing ⌘ hides it.
#[test]
fn cmd_hover_marks_a_link_only_while_cmd_is_held() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["see https://x.io/a now"], 0)
    });
    let (x, y) = cell_center(&mut h, &view, 8, 0);
    h.hover(x, y);
    assert_eq!(hovered_url(&mut h, &view), None, "no ⌘: no underline");
    // Review M1: typing (the pointer still) must not end the hover.
    h.type_text("x");
    h.modifiers_change(Modifiers::command());
    assert_eq!(
        hovered_url(&mut h, &view).as_deref(),
        Some("https://x.io/a")
    );
    let (x0, y0) = cell_center(&mut h, &view, 1, 0);
    h.hover_with(x0, y0, Modifiers::command());
    assert_eq!(hovered_url(&mut h, &view), None, "off the link");
    h.hover_with(x, y, Modifiers::command());
    assert_eq!(
        hovered_url(&mut h, &view).as_deref(),
        Some("https://x.io/a")
    );
    h.modifiers_change(Modifiers::default());
    assert_eq!(hovered_url(&mut h, &view), None, "⌘ released");
    // ⌘ with other modifiers still counts (⇧⌘).
    h.modifiers_change(Modifiers {
        platform: true,
        shift: true,
        ..Modifiers::default()
    });
    assert_eq!(
        hovered_url(&mut h, &view).as_deref(),
        Some("https://x.io/a")
    );
    assert_eq!(written(&h, id), b"x", "only the typed key");
}

/// G3: ⌘-click opens a web link, selects nothing and sends nothing; a plain click and a
/// double-click on a link still select as before (G4) and open nothing.
#[test]
fn cmd_click_opens_a_web_link_and_a_plain_click_still_selects() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["(https://x.io/a?b=1). and http://y.io/z"], 0)
    });
    let (x, y) = cell_center(&mut h, &view, 10, 0);
    h.click_with(x, y, Modifiers::command(), 1);
    assert_eq!(h.opened_url().as_deref(), Some("https://x.io/a?b=1"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert!(!h.read_entity(&view, |v| v.dragging()), "no drag began");
    // The second click of a ⌘ double-click (the last press opened a link) opens nothing more
    // and selects nothing.
    let (zx, zy) = cell_center(&mut h, &view, 32, 0);
    h.click_with(zx, zy, Modifiers::command(), 2);
    assert_eq!(h.opened_url().as_deref(), Some("https://x.io/a?b=1"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    // Review M4: a plain click, then a ⌘-click AppKit counts as its double-click: it opens.
    let (px0, py0) = cell_center(&mut h, &view, 24, 0);
    h.multi_click(px0, py0, 1);
    h.click_with(zx, zy, Modifiers::command(), 2);
    assert_eq!(h.opened_url().as_deref(), Some("http://y.io/z"));
    // Plain clicks: a double-click selects the word, nothing opens.
    h.update_in(&view, |v, _| v.set_copy_on_select(true));
    h.multi_click(x, y, 2);
    assert_eq!(h.clipboard_text().as_deref(), Some("https://x.io/a?b=1"));
    assert_eq!(h.opened_url().as_deref(), Some("http://y.io/z"));
    // ⌘-click off a link acts as a plain click (clears the selection).
    h.click_with(px0, py0, Modifiers::command(), 1);
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert_eq!(h.opened_url().as_deref(), Some("http://y.io/z"));
    assert_eq!(written(&h, id), b"");
}

/// Review M2: ⌘-click opens the link the last frame underlined when it covers the clicked
/// cell, even if output moved the text under the pointer since that frame.
#[test]
fn cmd_click_opens_the_underlined_link_not_a_newer_screens() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["see https://seen.io/a now", "and https://next.io/b"], 0)
    });
    let (x, y) = cell_center(&mut h, &view, 8, 0);
    h.hover_with(x, y, Modifiers::command());
    assert_eq!(
        hovered_url(&mut h, &view).as_deref(),
        Some("https://seen.io/a")
    );
    // Output scrolls one row with no frame in between: row 0 now holds the other link.
    if let Some(s) = lock(&h.backend().screens).get_mut(&id) {
        *s = text_screen(&["and https://next.io/b", ""], 0);
    }
    h.press_release_here(x, y, Modifiers::command());
    assert_eq!(h.opened_url().as_deref(), Some("https://seen.io/a"));
    assert_eq!(written(&h, id), b"");
}

/// G3: a URL soft-wrapped over two rows is one link: ⌘ on either row marks it, and ⌘-click
/// opens the whole URL.
#[test]
fn cmd_click_on_a_wrapped_link_opens_the_whole_url() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h);
    let first = format!("{}https://example.com/", "x ".repeat(30));
    assert_eq!(first.chars().count(), 80, "fills the row");
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&[&first, "very/long/path ok"], 0);
        s.wrapped[0] = true;
    });
    let (x, y) = cell_center(&mut h, &view, 3, 1);
    h.hover_with(x, y, Modifiers::command());
    assert_eq!(
        hovered_url(&mut h, &view).as_deref(),
        Some("https://example.com/very/long/path")
    );
    let (x, y) = cell_center(&mut h, &view, 70, 0);
    h.click_with(x, y, Modifiers::command(), 1);
    assert_eq!(
        h.opened_url().as_deref(),
        Some("https://example.com/very/long/path")
    );
    assert_eq!(written(&h, id), b"");
}

/// G3: `file://` and `mailto:` links follow Links that open apps: Ask tells the owner (the
/// shell shows the band), Always opens, Never tells the owner to warn; none selects or types.
#[test]
fn cmd_click_on_an_app_link_follows_links_open_apps() {
    let mut h = Harness::new();
    let id = session(&h);
    let backend: Arc<dyn Backend> = h.backend();
    let host = h.mount(move |_, cx| cx.new(|cx| PaneAndGap::new(backend, id, cx)));
    h.set_window_active(true);
    let (view, events) = h.read_entity(&host, |p| (p.pane.clone(), Rc::clone(&p.events)));
    let f = focus_handle(&mut h, &view);
    h.focus(&f);
    h.update_in(&view, |v, cx| v.set_focused(true, cx));
    edit_screen(&mut h, &view, id, |s| {
        *s = text_screen(&["open file:///tmp/a.txt or mailto:me@x.io"], 0)
    });
    let file = cell_center(&mut h, &view, 8, 0);
    let mail = cell_center(&mut h, &view, 30, 0);
    let clicked = |h: &mut Harness, (x, y): (f32, f32)| {
        events.borrow_mut().clear();
        h.click_with(x, y, Modifiers::command(), 1);
        events
            .borrow()
            .iter()
            .filter(|e| **e != TerminalEvent::Pressed)
            .cloned()
            .collect::<Vec<_>>()
    };

    // Ask (the default): the owner hears the URL; nothing opens yet.
    assert_eq!(
        clicked(&mut h, file),
        [TerminalEvent::AskOpenLink("file:///tmp/a.txt".into())]
    );
    assert_eq!(
        clicked(&mut h, mail),
        [TerminalEvent::AskOpenLink("mailto:me@x.io".into())]
    );
    assert_eq!(h.opened_url(), None);

    h.update_in(&view, |v, _| v.set_links_open_apps(LinksOpenApps::Never));
    assert_eq!(clicked(&mut h, file), [TerminalEvent::LinkRefused]);
    assert_eq!(h.opened_url(), None);

    h.update_in(&view, |v, _| v.set_links_open_apps(LinksOpenApps::Always));
    assert!(clicked(&mut h, mail).is_empty());
    assert_eq!(h.opened_url().as_deref(), Some("mailto:me@x.io"));
    assert!(h.read_entity(&view, |v| v.state().selection.is_none()));
    assert_eq!(written(&h, id), b"");
}
