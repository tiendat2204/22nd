//! F3: copy mode in the gpui terminal view (core's `terminal::copy_mode` drives it; its
//! motions are tested there). Here: keys never reach the session, the yank fills the
//! clipboard, the ways out (Esc, a click, the focus moving, the session ending, `/`), the
//! viewport scroll it asks for, and ⇧⌘X with the header's `COPY` mark in the workspace; a
//! yank that cannot read its lines warns and copies nothing; ⇧⌘X from the find field.

mod support;

use std::sync::Arc;

use gpui::{AppContext as _, Entity, Focusable as _};
use support::Harness;
use twenty2nd_client::Backend;
use twenty2nd_core::commands::{Command, Platform};
use twenty2nd_core::fake_backend::{blank_screen, lock, Call};
use twenty2nd_core::terminal::copy_mode::{cancel_notice, Cancelled};
use twenty2nd_gpui::terminal::view::TerminalView;
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Exit, Screen, Size};

/// `rows` written into a blank 80x24 screen, the cursor at `cursor`.
fn text_screen(rows: &[&str], cursor: (u16, u16)) -> Screen {
    let mut s = blank_screen(Size { cols: 80, rows: 24 });
    for (r, text) in rows.iter().enumerate() {
        for (c, ch) in text.chars().enumerate() {
            s.cells[r * 80 + c].ch = ch;
        }
    }
    s.cursor = cursor;
    s
}

/// A focused view on a session showing `rows`, in copy mode.
fn setup(h: &mut Harness, rows: &[&str], cursor: (u16, u16)) -> (SessionId, Entity<TerminalView>) {
    let id = h.add_session();
    lock(&h.backend().screens).insert(id, text_screen(rows, cursor));
    let backend: Arc<dyn Backend> = h.backend();
    let view = h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)));
    h.set_window_active(true);
    let handle = h.with_window(|_, cx| view.read(cx).focus_handle(cx));
    h.focus(&handle);
    h.update_in(&view, |v, cx| {
        v.set_focused(true, cx);
        v.set_copy_mode(true, cx);
    });
    (id, view)
}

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

fn copying(h: &mut Harness, view: &Entity<TerminalView>) -> bool {
    h.read_entity(view, |v| v.in_copy_mode())
}

fn copy_cursor(h: &mut Harness, view: &Entity<TerminalView>) -> Option<(u16, u16)> {
    h.read_entity(view, |v| v.frame().copy_cursor)
}

#[test]
fn copy_mode_starts_at_the_terminal_cursor_and_moves() {
    let mut h = Harness::new();
    let (_, view) = setup(&mut h, &["hello world", "second"], (3, 1));
    assert_eq!(copy_cursor(&mut h, &view), Some((3, 1)));
    assert!(
        h.read_entity(&view, |v| v.frame().cursor),
        "the block is drawn"
    );
    h.keys("k w");
    assert_eq!(copy_cursor(&mut h, &view), Some((6, 0)));
    h.keys("$");
    assert_eq!(copy_cursor(&mut h, &view), Some((10, 0)));
    h.keys("G");
    assert_eq!(copy_cursor(&mut h, &view), Some((0, 23)));
}

/// No key, text, composition or paste reaches the session while copy mode is on.
#[test]
fn copy_mode_keys_never_reach_the_session() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h, &["hello world", "second"], (0, 0));
    h.keys("h j k l w b e 0 $ g G H M L ctrl-u ctrl-d v V v x i a space tab backspace");
    h.keys("ctrl-c");
    assert!(!copying(&mut h, &view), "ctrl-c leaves");
    h.update_in(&view, |v, cx| v.set_copy_mode(true, cx));
    h.type_text("abc");
    h.ime(&["v"], "v");
    h.set_clipboard("pasted");
    h.keys("cmd-v");
    // G2: nor does a Finder copy's paths.
    h.set_clipboard_files(&["/tmp/a.png"]);
    h.keys("cmd-v");
    assert!(copying(&mut h, &view));
    assert_eq!(written(&h, id), b"");
    // Out of copy mode the terminal types again.
    h.keys("escape");
    assert!(!copying(&mut h, &view));
    h.type_text("x");
    assert_eq!(written(&h, id), b"x");
}

#[test]
fn y_yanks_the_selection_to_the_clipboard_and_leaves() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h, &["hello world", "second"], (0, 0));
    h.set_clipboard("before");
    h.keys("v e");
    assert!(copying(&mut h, &view));
    h.keys("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("hello"));
    assert!(!copying(&mut h, &view));
    // Line mode, and Enter.
    h.update_in(&view, |v, cx| v.set_copy_mode(true, cx));
    h.keys("shift-v j enter");
    assert_eq!(h.clipboard_text().as_deref(), Some("hello world\nsecond"));
    // ⌘C yanks as `y`.
    h.update_in(&view, |v, cx| v.set_copy_mode(true, cx));
    h.keys("w v e cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("world"));
    assert!(!copying(&mut h, &view));
    assert_eq!(written(&h, id), b"");
}

#[test]
fn y_without_a_selection_copies_nothing() {
    let mut h = Harness::new();
    let (_, view) = setup(&mut h, &["hello"], (0, 0));
    h.set_clipboard("kept");
    h.keys("y");
    assert!(!copying(&mut h, &view));
    assert_eq!(h.clipboard_text().as_deref(), Some("kept"));
}

#[test]
fn the_selection_is_drawn_with_the_selection_overlay() {
    let mut h = Harness::new();
    let (_, view) = setup(&mut h, &["hello world"], (0, 0));
    h.keys("v e");
    let selected = h.read_entity(&view, |v| {
        v.state().copy.as_ref().unwrap().selection_points()
    });
    assert_eq!(selected, Some(((0, 0), (4, 0))));
}

#[test]
fn escape_and_q_leave() {
    for key in ["escape", "q"] {
        let mut h = Harness::new();
        let (_, view) = setup(&mut h, &["hello"], (0, 0));
        h.keys(key);
        assert!(!copying(&mut h, &view), "{key}");
        assert_eq!(copy_cursor(&mut h, &view), None, "{key}");
    }
}

#[test]
fn a_click_in_the_pane_leaves() {
    let mut h = Harness::new();
    let (_, view) = setup(&mut h, &["hello"], (0, 0));
    let (origin, cell) = h.read_entity(&view, |v| (v.origin(), v.cell().expect("measured")));
    h.click(
        f32::from(origin.x) + cell.w * 2.5,
        f32::from(origin.y) + cell.h * 0.5,
    );
    assert!(!copying(&mut h, &view));
}

/// G4 with F3: the first click of a double-click leaves copy mode, and the second selects
/// the word as the mouse selection (drawn, since copy mode no longer owns the overlay).
#[test]
fn a_double_click_in_copy_mode_leaves_it_and_selects_the_word() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h, &["hello world"], (0, 0));
    let (origin, cell) = h.read_entity(&view, |v| (v.origin(), v.cell().expect("measured")));
    h.multi_click(
        f32::from(origin.x) + cell.w * 7.5,
        f32::from(origin.y) + cell.h * 0.5,
        2,
    );
    assert!(!copying(&mut h, &view));
    let text = h.read_entity(&view, |v| v.state().selection.as_ref().map(|s| s.text()));
    assert_eq!(text.as_deref(), Some("world"));
    assert_eq!(written(&h, id), b"");
}

#[test]
fn losing_the_focus_leaves() {
    let mut h = Harness::new();
    let (_, view) = setup(&mut h, &["hello"], (0, 0));
    h.update_in(&view, |v, cx| v.set_focused(false, cx));
    assert!(!copying(&mut h, &view));
}

#[test]
fn the_session_ending_leaves() {
    let mut h = Harness::new();
    let (id, view) = setup(&mut h, &["hello"], (0, 0));
    lock(&h.backend().infos).get_mut(&id).unwrap().exit = Some(Exit { code: Some(0) });
    h.update_in(&view, |_, cx| cx.notify());
    h.update_in(&view, |_, cx| cx.notify());
    assert!(!copying(&mut h, &view));
}

/// A pane whose session had already ended (its final log on screen) can still be copied.
#[test]
fn an_ended_pane_can_be_copied() {
    let mut h = Harness::new();
    let id = h.add_session();
    lock(&h.backend().screens).insert(id, text_screen(&["log one", "log two"], (0, 1)));
    lock(&h.backend().infos).get_mut(&id).unwrap().exit = Some(Exit { code: Some(0) });
    let backend: Arc<dyn Backend> = h.backend();
    let view = h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)));
    h.set_window_active(true);
    let handle = h.with_window(|_, cx| view.read(cx).focus_handle(cx));
    h.focus(&handle);
    h.update_in(&view, |v, cx| {
        v.set_focused(true, cx);
        v.set_copy_mode(true, cx);
    });
    h.update_in(&view, |_, cx| cx.notify());
    assert!(copying(&mut h, &view), "entering on an ended pane stays");
    assert_eq!(copy_cursor(&mut h, &view), Some((0, 1)));
    h.keys("k shift-v j y");
    assert!(!copying(&mut h, &view));
    assert_eq!(h.clipboard_text().as_deref(), Some("log one\nlog two"));
}

#[test]
fn slash_and_question_mark_open_the_find_bar() {
    for key in ["/", "?"] {
        let mut h = Harness::new();
        let (id, view) = setup(&mut h, &["hello"], (0, 0));
        h.keys(key);
        assert!(!copying(&mut h, &view), "{key}");
        assert!(h.read_entity(&view, |v| v.has_find()), "{key}");
        // The field has the keys: typing searches, nothing reaches the session.
        h.type_text("hel");
        assert_eq!(written(&h, id), b"", "{key}");
    }
}

/// Without a rows-scrolled count (the fake backend has none) a move above the screen scrolls
/// the viewport by rows.
#[test]
fn moving_above_the_screen_scrolls_the_viewport() {
    let mut h = Harness::new();
    let (id, _view) = setup(&mut h, &["hello"], (0, 0));
    h.keys("k");
    let scrolls: Vec<i32> = h
        .backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Scroll(s, n) if s == id => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(scrolls, vec![1]);
    h.keys("ctrl-u");
    assert_eq!(
        h.backend()
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Scroll(s, 12) if *s == id))
            .count(),
        1,
        "ctrl-u scrolls half a screen"
    );
}

/// In the workspace: ⇧⌘X enters copy mode on the focused pane and marks its header `COPY`;
/// a held ⇧⌘X toggles it once; Esc leaves and the mark goes.
#[test]
fn shift_cmd_x_enters_copy_mode_and_marks_the_header() {
    let mut h = Harness::new();
    h.open_rig();
    h.wait_core("the shell", |c| {
        c.pending_spawns.is_empty() && !c.infos.is_empty()
    });
    h.settle();
    let id = h.core(|c| c.focused_session_now()).expect("a focused pane");
    let mark = h.backend().calls().len();
    let copying = |h: &mut Harness| h.core(|c| c.terminal(id).is_some_and(|t| t.copy.is_some()));
    let header_mark = |h: &mut Harness| {
        h.frame()
            .panes
            .iter()
            .find(|p| p.session == id)
            .and_then(|p| p.header.clone())
            .and_then(|p| p.copy)
            .is_some()
    };
    assert!(!header_mark(&mut h));
    h.keys("cmd-shift-x");
    assert!(copying(&mut h));
    h.settle();
    assert!(header_mark(&mut h), "COPY in the header");
    h.keys("k j v");
    h.keys("escape");
    assert!(!copying(&mut h));
    h.settle();
    assert!(!header_mark(&mut h), "the mark goes");
    // Held, it toggles once.
    h.hold("cmd-shift-x", 3);
    assert!(copying(&mut h));
    h.keys("escape");
    // The palette runs it too.
    h.command(Command::CopyMode);
    assert!(copying(&mut h));
    h.command(Command::CopyMode);
    assert!(!copying(&mut h));
    let typed = h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..)));
    assert!(!typed, "nothing reached a PTY");
}

/// The workspace with its first pane focused, that pane's session showing `rows`.
fn workspace(rows: &[&str], cursor: (u16, u16)) -> (Harness, SessionId) {
    let mut h = Harness::new();
    h.open_rig();
    h.wait_core("the shell", |c| {
        c.pending_spawns.is_empty() && !c.infos.is_empty()
    });
    h.settle();
    let id = h.core(|c| c.focused_session_now()).expect("a focused pane");
    lock(&h.backend().screens).insert(id, text_screen(rows, cursor));
    h.settle();
    (h, id)
}

fn core_copying(h: &mut Harness, id: SessionId) -> bool {
    h.core(|c| c.terminal(id).is_some_and(|t| t.copy.is_some()))
}

/// A PTY write in the calls after `mark`.
fn typed_since(h: &Harness, mark: usize) -> bool {
    h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..)))
}

/// A yank over lines it cannot read (the fake backend never scrolls) gives up after its wait:
/// the clipboard keeps what it had, copy mode ends, and a Warning says so (not how many:
/// those lines may well exist).
#[test]
fn a_yank_it_cannot_finish_copies_nothing_and_warns() {
    let (mut h, id) = workspace(&["live"], (0, 0));
    let mark = h.backend().calls().len();
    h.set_clipboard("kept");
    h.keys("cmd-shift-x");
    h.settle();
    h.keys("v");
    // The viewport now shows the 24 rows 40 above the screen: the 16 between never show.
    let mut back = text_screen(&["old"], (0, 0));
    back.display_offset = 40;
    lock(&h.backend().screens).insert(id, back);
    h.keys("g");
    h.keys("y");
    assert!(core_copying(&mut h, id), "waiting for the rows");
    h.advance(std::time::Duration::from_millis(1200));
    assert!(!core_copying(&mut h, id));
    assert_eq!(h.clipboard_text().as_deref(), Some("kept"));
    assert_eq!(
        h.core(|c| c.message.clone()).as_deref(),
        Some(cancel_notice(Cancelled::NotShown).as_str())
    );
    assert_eq!(h.core(|c| c.info_message.clone()), None, "a warning");
    assert!(!typed_since(&h, mark));
}

/// ⇧⌘X while the find field has the keyboard: the pane takes it back, so copy mode's keys
/// arrive.
#[test]
fn shift_cmd_x_from_the_find_field_gives_the_keys_to_copy_mode() {
    let (mut h, id) = workspace(&["hello world", "second"], (3, 1));
    let mark = h.backend().calls().len();
    h.keys("cmd-f");
    h.type_text("sec");
    h.settle();
    h.keys("cmd-shift-x");
    h.settle();
    assert!(core_copying(&mut h, id));
    let cursor = |h: &mut Harness| {
        h.core(|c| {
            c.terminal(id)
                .and_then(|t| t.copy.as_ref())
                .and_then(|m| m.cursor_point())
        })
    };
    assert_eq!(cursor(&mut h), Some((3, 1)));
    h.keys("k");
    assert_eq!(cursor(&mut h), Some((3, 0)), "k reached copy mode");
    h.keys("escape");
    assert!(!core_copying(&mut h, id));
    assert!(!typed_since(&h, mark));
}

/// G5: Select All in Pane (palette) leaves copy mode and selects the screen's text rows; ⌘C
/// copies them; nothing reaches the PTY.
#[test]
fn select_all_in_pane_leaves_copy_mode_and_cmd_c_copies_the_screen() {
    let (mut h, id) = workspace(&["first line", "second line"], (0, 1));
    h.keys("cmd-shift-x");
    assert!(core_copying(&mut h, id));
    let mark = h.backend().calls().len();
    h.command(Command::SelectAllInPane);
    assert!(!core_copying(&mut h, id), "copy mode leaves");
    h.settle();
    assert!(
        h.core(|c| c.terminal(id).is_some_and(|t| t.selection.is_some())),
        "the selection survives the next frames"
    );
    h.keys("cmd-c");
    assert_eq!(
        h.clipboard_text().as_deref(),
        Some("first line\nsecond line")
    );
    assert!(!typed_since(&h, mark), "nothing reached a PTY");
}
