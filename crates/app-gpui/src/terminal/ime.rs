//! The terminal's side of the platform text-input protocol (NSTextInputClient on macOS), as a
//! pure model so every composition path is unit-tested without a window.
//!
//! A terminal has no editable document: everything already typed belongs to the shell. So the
//! "document" the input method sees is only the uncommitted marked text (the preedit). Ranges
//! the input method passes are UTF-16 offsets into that preedit. Anything committed leaves the
//! model at once as bytes for the PTY, exactly once.
//!
//! The AppKit rules followed here (NSTextInputClient docs):
//! - `insertText:replacementRange:` replaces the marked text when there is any (else the
//!   selection, which for us is the empty caret at the end), and the result is committed.
//! - `setMarkedText:selectedRange:replacementRange:` replaces the marked text (or inserts at
//!   the caret) and the result stays marked; an empty string ends the composition.
//! - `unmarkText` accepts the marked text as it is (commits it).
//!
//! Vietnamese Telex on Space sends `insertText("tiếng")`, `setMarkedText("")`,
//! `insertText(" ")` in one keystroke (see vendor/winit/22ND-PATCHES.md). gpui forwards every
//! `insertText` to the handler, so all three reach this model, and each commit goes out once.
//!
//! The model is spike 1's, unchanged. Around it (G3): [`strip_c0`] for commits, and
//! [`TermInputHandler`], the platform handler the terminal element registers. The view turns
//! each call into a core `InputEvent` (`Text`, `Ime(Commit)`, `Ime(Preedit)`) and sends it
//! through core's `translate`, so the bytes are egui's.

use std::borrow::Cow;
use std::ops::Range;

use gpui::{App, Bounds, Entity, EntityInputHandler, InputHandler, Pixels, UTF16Selection, Window};

use super::view::TerminalView;

/// What the view must do after an input-method call.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImeEffect {
    /// Text to send to the PTY (already final; empty means nothing).
    pub commit: String,
    /// The preedit changed (repaint the inline composition).
    pub preedit_changed: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImeModel {
    /// The marked (uncommitted) text; empty when not composing.
    marked: String,
    /// Caret / selection inside `marked`, in UTF-16 units.
    selected: Range<usize>,
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Byte offset of UTF-16 offset `u16_off` in `s` (clamped to the end).
fn byte_offset(s: &str, u16_off: usize) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= u16_off {
            return i;
        }
        units += c.len_utf16();
    }
    s.len()
}

impl ImeModel {
    pub fn marked(&self) -> &str {
        &self.marked
    }

    pub fn is_composing(&self) -> bool {
        !self.marked.is_empty()
    }

    /// `marked_text_range`: the whole preedit, or `None` when not composing. gpui uses this to
    /// decide whether a key goes to the input method first.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.is_composing().then(|| 0..utf16_len(&self.marked))
    }

    /// `selected_text_range`: the caret inside the preedit (at 0 when empty).
    pub fn selected_range(&self) -> Range<usize> {
        let len = utf16_len(&self.marked);
        self.selected.start.min(len)..self.selected.end.min(len)
    }

    pub fn text_len(&self) -> usize {
        utf16_len(&self.marked)
    }

    /// `text_for_range` over the preedit "document".
    pub fn text_for_range(&self, range: Range<usize>) -> (String, Range<usize>) {
        let len = self.text_len();
        let r = range.start.min(len)..range.end.min(len).max(range.start.min(len));
        let (a, b) = (
            byte_offset(&self.marked, r.start),
            byte_offset(&self.marked, r.end),
        );
        (self.marked[a..b].to_owned(), r)
    }

    pub fn set_selected_range(&mut self, range: Range<usize>) {
        self.selected = range;
    }

    /// The range a call replaces: the given one (clamped into the preedit), else the marked
    /// text, else the caret.
    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        let len = self.text_len();
        match range {
            Some(r) => {
                let s = r.start.min(len);
                s..r.end.min(len).max(s)
            }
            None if self.is_composing() => 0..len,
            None => {
                let s = self.selected_range();
                s.clone()
            }
        }
    }

    fn splice(&self, range: Range<usize>, text: &str) -> String {
        let (a, b) = (
            byte_offset(&self.marked, range.start),
            byte_offset(&self.marked, range.end),
        );
        let mut out = String::with_capacity(self.marked.len() + text.len());
        out.push_str(&self.marked[..a]);
        out.push_str(text);
        out.push_str(&self.marked[b..]);
        out
    }

    /// `insertText:replacementRange:`: the spliced preedit is committed as a whole.
    ///
    /// Exception: a line break or tab inserted with no explicit range while composing is
    /// appended after the preedit, not put in its place. Seen live with Apple Vietnamese Telex
    /// after the window lost and regained focus: the IME had silently reset, then sent
    /// `insertText("\r")` for Return, and the spec rule would have erased the typed word.
    pub fn insert_text(&mut self, range: Option<Range<usize>>, text: &str) -> ImeEffect {
        let was_composing = self.is_composing();
        let control = !text.is_empty() && text.chars().all(|c| matches!(c, '\r' | '\n' | '\t'));
        let target = if range.is_none() && control {
            let len = self.text_len();
            len..len
        } else {
            self.target(range)
        };
        let commit = self.splice(target, text);
        self.marked.clear();
        self.selected = 0..0;
        ImeEffect {
            commit,
            preedit_changed: was_composing,
        }
    }

    /// `setMarkedText:selectedRange:replacementRange:`. `selected` is relative to `text`.
    pub fn set_marked_text(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> ImeEffect {
        let target = self.target(range);
        let start = target.start;
        let next = self.splice(target, text);
        let inserted = utf16_len(text);
        let before = self.marked.clone();
        self.marked = next;
        self.selected = match selected {
            Some(s) => start + s.start.min(inserted)..start + s.end.min(inserted),
            None => start + inserted..start + inserted,
        };
        if self.marked.is_empty() {
            self.selected = 0..0;
        }
        ImeEffect {
            commit: String::new(),
            preedit_changed: before != self.marked,
        }
    }

    /// `unmarkText`: accept the preedit as typed.
    pub fn unmark(&mut self) -> ImeEffect {
        let commit = std::mem::take(&mut self.marked);
        self.selected = 0..0;
        ImeEffect {
            preedit_changed: !commit.is_empty(),
            commit,
        }
    }

    /// Drop the preedit without sending it (Ctrl-C, Escape: the composition is abandoned).
    pub fn cancel(&mut self) -> bool {
        let had = self.is_composing();
        self.marked.clear();
        self.selected = 0..0;
        had
    }
}

/// Committed text as PTY bytes. An input method that commits a line break (some send
/// `insertText("\n")` for Return) must look like the Return key to the shell: CR.
///
/// Spike 1's; the view does not use it. Commits go through core's `translate`, which keeps
/// egui's bytes (`encode_text`, the text as it is).
pub fn commit_bytes(text: &str) -> Vec<u8> {
    let t = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'));
    match t {
        Some(rest) => {
            let mut b = rest.as_bytes().to_vec();
            b.push(b'\r');
            b
        }
        None => text.as_bytes().to_vec(),
    }
}

/// `text` without its C0 controls, except `\r`, `\n` and `\t`. Input-method commits only:
/// a dead key followed by Option+← arrives as `insertText("´\x1c")` (spike 1, caveat 2), and
/// the arrow must not reach the shell as a control character.
pub fn strip_c0(s: &str) -> Cow<'_, str> {
    let drop = |c: char| c < ' ' && !matches!(c, '\r' | '\n' | '\t');
    if s.chars().any(drop) {
        Cow::Owned(s.chars().filter(|&c| !drop(c)).collect())
    } else {
        Cow::Borrowed(s)
    }
}

/// The platform input handler of a focused terminal, registered by the element on each paint.
/// It implements `InputHandler` directly (not through `ElementInputHandler`) to turn
/// press-and-hold off, as terminals do: holding a letter repeats it instead of opening the
/// accent picker. Every call goes to the view's [`EntityInputHandler`] impl, which the test
/// Harness drives too (`ime_probe`).
///
/// - `replace_text_in_range`: `Ime(Commit(text))` when marked text existed, else `Text(text)`.
/// - `replace_and_mark_text_in_range`: `Ime(Preedit(text))`.
/// - `unmark_text`: the marked text is committed as typed.
/// - `bounds_for_range`: the cursor cell (offset by the preedit before `range`), where the
///   candidate window goes.
pub struct TermInputHandler {
    pub view: Entity<TerminalView>,
}

impl InputHandler for TermInputHandler {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.view.update(cx, |v, cx| {
            v.selected_text_range(ignore_disabled_input, window, cx)
        })
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.view
            .update(cx, |v, cx| v.marked_text_range(window, cx))
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.view
            .update(cx, |v, cx| v.text_for_range(range, adjusted, window, cx))
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view
            .update(cx, |v, cx| v.replace_text_in_range(range, text, window, cx));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |v, cx| {
            v.replace_and_mark_text_in_range(range, text, selected, window, cx)
        });
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.view.update(cx, |v, cx| v.unmark_text(window, cx));
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.view.update(cx, |v, cx| {
            v.bounds_for_range(range, Bounds::default(), window, cx)
        })
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.view
            .update(cx, |v, cx| v.character_index_for_point(point, window, cx))
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) {
        self.view
            .update(cx, |v, cx| v.set_selected_text_range(range, window, cx));
    }

    fn text_length_utf16(&mut self, window: &mut Window, cx: &mut App) -> Option<usize> {
        self.view
            .update(cx, |v, cx| v.text_length_utf16(window, cx))
    }

    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }
}

#[cfg(test)]
mod c0_tests {
    use super::*;

    #[test]
    fn strip_c0_keeps_line_breaks_and_tabs() {
        assert_eq!(strip_c0("´\x1c"), "´");
        assert_eq!(strip_c0("a\x00b\x1bc\x7f"), "abc\x7f");
        assert_eq!(strip_c0("việt\r\n\t"), "việt\r\n\t");
        assert!(matches!(strip_c0("tiếng"), Cow::Borrowed(_)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays a sequence and returns everything committed, in order.
    fn sent(m: &mut ImeModel, steps: &[Step]) -> String {
        let mut out = String::new();
        for s in steps {
            let e = match s {
                Step::Mark(t) => m.set_marked_text(None, t, None),
                Step::MarkSel(t, sel) => m.set_marked_text(None, t, Some(sel.clone())),
                Step::MarkIn(r, t) => m.set_marked_text(Some(r.clone()), t, None),
                Step::Insert(t) => m.insert_text(None, t),
                Step::InsertIn(r, t) => m.insert_text(Some(r.clone()), t),
                Step::Unmark => m.unmark(),
            };
            out.push_str(&e.commit);
        }
        out
    }

    enum Step {
        Mark(&'static str),
        MarkSel(&'static str, Range<usize>),
        MarkIn(Range<usize>, &'static str),
        Insert(&'static str),
        InsertIn(Range<usize>, &'static str),
        Unmark,
    }
    use Step::*;

    /// Plain typing with no input method: each insertText is committed once.
    #[test]
    fn plain_typing_commits_each_key_once() {
        let mut m = ImeModel::default();
        assert_eq!(
            sent(&mut m, &[Insert("l"), Insert("s"), Insert(" ")]),
            "ls "
        );
        assert!(!m.is_composing());
    }

    /// Apple Vietnamese Telex: "tieengs" composes as marked text and Space commits the word,
    /// then inserts the space in the same keystroke (the 22nd winit bug). Nothing doubled,
    /// nothing lost.
    #[test]
    fn telex_tieengs_space_vieetj() {
        let mut m = ImeModel::default();
        let steps = [
            Mark("t"),
            Mark("ti"),
            Mark("tie"),
            Mark("tiê"),
            Mark("tiên"),
            Mark("tiêng"),
            Mark("tiếng"),
            // Space: commit, clear, then the space itself.
            Insert("tiếng"),
            Mark(""),
            Insert(" "),
            Mark("v"),
            Mark("vi"),
            Mark("vie"),
            Mark("viê"),
            Mark("viêt"),
            Mark("việt"),
        ];
        assert_eq!(sent(&mut m, &steps), "tiếng ");
        assert_eq!(m.marked(), "việt");
        assert_eq!(m.marked_range(), Some(0..4));
        // Return commits the last word; the Return key itself is handled by the key path.
        assert_eq!(sent(&mut m, &[Insert("việt")]), "việt");
        assert!(!m.is_composing());
    }

    /// Telex variant that commits with an explicit replacement range over the whole preedit.
    #[test]
    fn telex_commit_with_replacement_range() {
        let mut m = ImeModel::default();
        let s = sent(
            &mut m,
            &[
                Mark("vieetj"),
                Mark("việt"),
                InsertIn(0..4, "việt"),
                Insert(" "),
            ],
        );
        assert_eq!(s, "việt ");
    }

    /// An input method that edits part of the preedit (replacement range inside it).
    #[test]
    fn partial_replacement_inside_preedit() {
        let mut m = ImeModel::default();
        sent(&mut m, &[Mark("tie")]);
        // Replace "e" (2..3) with "ê".
        sent(&mut m, &[MarkIn(2..3, "ê")]);
        assert_eq!(m.marked(), "tiê");
        assert_eq!(m.selected_range(), 3..3);
    }

    /// Japanese kana-kanji: romaji -> kana -> candidate -> commit.
    #[test]
    fn japanese_preedit_then_commit() {
        let mut m = ImeModel::default();
        let s = sent(
            &mut m,
            &[
                Mark("k"),
                Mark("か"),
                Mark("かn"),
                Mark("かん"),
                Mark("かんじ"),
                MarkSel("漢字", 0..2),
            ],
        );
        assert_eq!(s, "");
        assert_eq!(m.marked(), "漢字");
        assert_eq!(m.selected_range(), 0..2);
        assert_eq!(sent(&mut m, &[Insert("漢字")]), "漢字");
    }

    /// Chinese pinyin: preedit with spaces, commit of the chosen characters.
    #[test]
    fn chinese_pinyin_commit() {
        let mut m = ImeModel::default();
        let s = sent(
            &mut m,
            &[
                Mark("n"),
                Mark("ni"),
                Mark("ni h"),
                Mark("ni hao"),
                Insert("你好"),
            ],
        );
        assert_eq!(s, "你好");
    }

    /// unmarkText accepts the preedit once; a later unmark sends nothing.
    #[test]
    fn unmark_commits_once() {
        let mut m = ImeModel::default();
        assert_eq!(sent(&mut m, &[Mark("viê"), Unmark, Unmark]), "viê");
    }

    /// Emptying the preedit (Backspace through it, or Escape) sends nothing.
    #[test]
    fn emptied_preedit_sends_nothing() {
        let mut m = ImeModel::default();
        assert_eq!(sent(&mut m, &[Mark("a"), Mark(""), Unmark]), "");
        assert_eq!(m.marked_range(), None);
    }

    /// Cancel drops the preedit (Ctrl-C while composing).
    #[test]
    fn cancel_drops_preedit() {
        let mut m = ImeModel::default();
        sent(&mut m, &[Mark("tiê")]);
        assert!(m.cancel());
        assert_eq!(sent(&mut m, &[Unmark]), "");
    }

    /// UTF-16 ranges: an astral character (emoji) counts two units.
    #[test]
    fn utf16_ranges_with_astral_chars() {
        let mut m = ImeModel::default();
        sent(&mut m, &[Mark("a😀b")]);
        assert_eq!(m.marked_range(), Some(0..4));
        assert_eq!(m.text_for_range(1..3), ("😀".to_owned(), 1..3));
        sent(&mut m, &[MarkIn(3..4, "c")]);
        assert_eq!(m.marked(), "a😀c");
    }

    /// Out-of-range requests are clamped, never panic.
    #[test]
    fn ranges_are_clamped() {
        let mut m = ImeModel::default();
        assert_eq!(m.text_for_range(5..9), (String::new(), 0..0));
        assert_eq!(sent(&mut m, &[InsertIn(7..9, "x")]), "x");
    }

    /// Live bug (Telex, focus lost then regained): Return arrives as insertText("\r") while a
    /// stale preedit is held. The word must not be erased.
    #[test]
    fn line_break_insert_keeps_preedit() {
        let mut m = ImeModel::default();
        assert_eq!(sent(&mut m, &[Mark("việt"), Insert("\r")]), "việt\r");
    }

    #[test]
    fn newline_commit_is_cr() {
        assert_eq!(commit_bytes("\n"), b"\r");
        assert_eq!(commit_bytes("việt"), "việt".as_bytes());
    }
}
