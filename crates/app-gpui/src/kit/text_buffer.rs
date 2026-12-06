//! The text field's editing model (spike 5's, unchanged in behaviour): UTF-8 text, the selection,
//! the IME's marked range and the UTF-16 offsets AppKit speaks. No gpui types, so it is unit
//! tested on its own, including Vietnamese Telex compositions.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Text, selection and IME state. Offsets are UTF-8 byte offsets on grapheme boundaries;
/// AppKit's UTF-16 offsets are converted at the edge.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextBuffer {
    pub text: String,
    pub selected: Range<usize>,
    /// The caret is at `selected.start` (a leftward selection).
    pub reversed: bool,
    /// The IME's uncommitted composition (underlined), if any.
    pub marked: Option<Range<usize>>,
}

impl TextBuffer {
    /// `text` with the caret at its end.
    pub fn with_text(text: &str) -> TextBuffer {
        let mut b = TextBuffer {
            text: text.to_owned(),
            ..Default::default()
        };
        b.move_to(text.len());
        b
    }

    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    /// No selection and the caret at offset 0.
    pub fn caret_at_start(&self) -> bool {
        self.selected.is_empty() && self.cursor() == 0
    }

    /// No selection and the caret after the last character.
    pub fn caret_at_end(&self) -> bool {
        self.selected.is_empty() && self.cursor() == self.text.len()
    }

    pub fn move_to(&mut self, offset: usize) {
        let o = offset.min(self.text.len());
        self.selected = o..o;
        self.reversed = false;
    }

    pub fn select_to(&mut self, offset: usize) {
        let o = offset.min(self.text.len());
        if self.reversed {
            self.selected.start = o;
        } else {
            self.selected.end = o;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    pub fn select_all(&mut self) {
        self.selected = 0..self.text.len();
        self.reversed = false;
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selected.clone()]
    }

    pub fn prev_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > offset).then_some(i))
            .unwrap_or(self.text.len())
    }

    /// `offset` moved to the nearer grapheme boundary (ties go left), so a click never lands
    /// inside a cluster such as decomposed (NFD) Vietnamese "ệ" = e + U+0302 + U+0323.
    pub fn snap_to_grapheme(&self, offset: usize) -> usize {
        let o = offset.min(self.text.len());
        let next = self.next_boundary(o);
        let prev = if o == 0 { 0 } else { self.prev_boundary(o) };
        // `o` itself is a boundary when the cluster starting at `prev` ends before it.
        if self.next_boundary(prev) == o || o == 0 || o == self.text.len() {
            return o;
        }
        if o - prev <= next - o {
            prev
        } else {
            next
        }
    }

    pub fn prev_word(&self, offset: usize) -> usize {
        self.text
            .unicode_word_indices()
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }

    pub fn next_word(&self, offset: usize) -> usize {
        self.text
            .unicode_word_indices()
            .find_map(|(i, w)| (i + w.len() > offset).then_some(i + w.len()))
            .unwrap_or(self.text.len())
    }

    pub fn offset_from_utf16(&self, utf16: usize) -> usize {
        let mut utf8 = 0;
        let mut n = 0;
        for ch in self.text.chars() {
            if n >= utf16 {
                break;
            }
            n += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    pub fn offset_to_utf16(&self, utf8: usize) -> usize {
        let mut utf16 = 0;
        let mut n = 0;
        for ch in self.text.chars() {
            if n >= utf8 {
                break;
            }
            n += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    pub fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }

    pub fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }

    /// The range an IME edit applies to: the given one, else the composition, else the
    /// selection.
    fn target(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|r| self.range_from_utf16(&r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone())
    }

    /// Commit `new` over `range_utf16` (AppKit `insertText:`), ending any composition.
    pub fn replace(&mut self, range_utf16: Option<Range<usize>>, new: &str) {
        let r = self.target(range_utf16);
        self.text.replace_range(r.clone(), new);
        let c = r.start + new.len();
        self.selected = c..c;
        self.reversed = false;
        self.marked = None;
    }

    /// Show `new` as the composition over `range_utf16` (AppKit `setMarkedText:`);
    /// `sel_utf16` is relative to `new`.
    pub fn replace_and_mark(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new: &str,
        sel_utf16: Option<Range<usize>>,
    ) {
        let r = self.target(range_utf16);
        self.text.replace_range(r.clone(), new);
        self.marked = (!new.is_empty()).then(|| r.start..r.start + new.len());
        let start16 = self.offset_to_utf16(r.start);
        let len16 = new.encode_utf16().count();
        self.selected = match sel_utf16 {
            Some(s) => {
                self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16)))
            }
            None => r.start + new.len()..r.start + new.len(),
        };
        self.reversed = false;
    }

    /// AppKit `unmarkText`: the composition stays as typed.
    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Delete the selection, or the grapheme before the caret; false when nothing changed.
    pub fn backspace(&mut self) -> bool {
        if self.selected.is_empty() {
            let prev = self.prev_boundary(self.cursor());
            if prev == self.cursor() {
                return false;
            }
            self.select_to(prev);
        }
        self.replace(None, "");
        true
    }

    /// Delete the selection, or the grapheme after the caret; false when nothing changed.
    pub fn delete(&mut self) -> bool {
        if self.selected.is_empty() {
            let next = self.next_boundary(self.cursor());
            if next == self.cursor() {
                return false;
            }
            self.select_to(next);
        }
        self.replace(None, "");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::TextBuffer;

    fn utf16_len(s: &str) -> usize {
        s.encode_utf16().count()
    }

    fn buf(text: &str) -> TextBuffer {
        TextBuffer {
            text: text.into(),
            ..Default::default()
        }
    }

    /// What AppKit sends while the macOS "Vietnamese – Simple Telex" input source composes
    /// "việt" from v-i-e-e-j-t, then a space: setMarkedText for each step (replacing the whole
    /// composition), then insertText of the final word, then the space as its own insertText.
    /// The field must end with exactly "việt " and no composition left.
    #[test]
    fn telex_composition_viet() {
        let mut b = TextBuffer::default();
        for step in ["v", "vi", "vie", "viê", "việ", "việt"] {
            b.replace_and_mark(None, step, Some(utf16_len(step)..utf16_len(step)));
            assert_eq!(b.text, step);
            assert_eq!(b.marked, Some(0..step.len()));
            assert_eq!(b.cursor(), step.len());
        }
        b.replace(None, "việt");
        assert_eq!(b.marked, None);
        b.replace(None, " ");
        assert_eq!(b.text, "việt ");
        assert_eq!(b.cursor(), "việt ".len());
    }

    /// Composition in the middle of existing text, then a second word: offsets stay byte
    /// offsets, AppKit sees UTF-16 ones.
    #[test]
    fn telex_in_the_middle_and_utf16() {
        let mut b = buf("Xin  bạn");
        b.move_to("Xin ".len());
        for step in ["c", "ch", "cha", "chà", "chào"] {
            b.replace_and_mark(None, step, Some(utf16_len(step)..utf16_len(step)));
        }
        assert_eq!(b.text, "Xin chào bạn");
        let m = b.marked.clone().unwrap();
        assert_eq!(&b.text[m.clone()], "chào");
        assert_eq!(b.range_to_utf16(&m), 4..8, "AppKit counts UTF-16 units");
        b.unmark();
        assert_eq!(b.marked, None);
        assert_eq!(b.text, "Xin chào bạn");
    }

    /// An explicit replacement range (Telex re-opening a committed word: "Vieetj" → AppKit
    /// replaces the earlier range) uses UTF-16 offsets that must map past multi-byte chars.
    #[test]
    fn replacement_range_after_multibyte() {
        let mut b = buf("đã viêt");
        b.move_to(b.text.len());
        // Replace "viêt" (UTF-16 3..7) with marked "việt".
        b.replace_and_mark(Some(3..7), "việt", Some(4..4));
        assert_eq!(b.text, "đã việt");
        assert_eq!(&b.text[b.marked.clone().unwrap()], "việt");
        b.replace(None, "việt");
        assert_eq!(b.text, "đã việt");
    }

    #[test]
    fn emoji_and_grapheme_steps() {
        let mut b = buf("a👍🏽b");
        b.move_to(1);
        let next = b.next_boundary(1);
        assert_eq!(&b.text[1..next], "👍🏽", "skin tone stays one grapheme");
        b.select_to(next);
        assert!(b.backspace());
        assert_eq!(b.text, "ab");
        assert_eq!(b.offset_to_utf16(b.text.len()), 2);
    }

    #[test]
    fn select_all_then_type_replaces() {
        let mut b = buf("font");
        b.select_all();
        assert_eq!(b.selected_text(), "font");
        b.replace(None, "tab");
        assert_eq!(b.text, "tab");
        assert_eq!(b.selected, 3..3);
    }

    #[test]
    fn word_motion() {
        let b = buf("tab bar position");
        assert_eq!(b.prev_word(16), 8);
        assert_eq!(b.next_word(0), 3);
        assert_eq!(b.next_word(3), 7);
    }

    #[test]
    fn reversed_selection() {
        let mut b = buf("abcdef");
        b.move_to(4);
        b.select_to(1);
        assert_eq!(b.selected, 1..4);
        assert!(b.reversed);
        assert_eq!(b.cursor(), 1);
        b.select_to(5);
        assert_eq!(b.selected, 4..5);
        assert!(!b.reversed);
    }

    #[test]
    fn move_to_clamps_past_the_end() {
        let mut b = buf("abc");
        b.move_to(99);
        assert_eq!(b.selected, 3..3);
        assert!(b.caret_at_end());
        assert!(!b.caret_at_start());
    }

    #[test]
    fn caret_edges_need_an_empty_selection() {
        let mut b = TextBuffer::with_text("abc");
        assert!(b.caret_at_end());
        b.select_all();
        assert!(!b.caret_at_end() && !b.caret_at_start());
        b.move_to(0);
        assert!(b.caret_at_start());
        let empty = TextBuffer::default();
        assert!(empty.caret_at_start() && empty.caret_at_end());
    }

    #[test]
    fn backspace_at_start_and_delete_at_end_do_nothing() {
        let mut b = buf("ab");
        b.move_to(0);
        assert!(!b.backspace());
        b.move_to(2);
        assert!(!b.delete());
        assert_eq!(b.text, "ab");
    }

    #[test]
    fn backspace_and_delete_remove_the_selection() {
        let mut b = buf("abcdef");
        b.move_to(1);
        b.select_to(4);
        assert!(b.delete());
        assert_eq!((b.text.as_str(), b.selected.clone()), ("aef", 1..1));
        b.select_to(3);
        assert!(b.backspace());
        assert_eq!((b.text.as_str(), b.selected.clone()), ("a", 1..1));
    }

    #[test]
    fn combining_mark_deletes_with_its_base() {
        // "e" + COMBINING ACUTE ACCENT is one grapheme.
        let mut b = buf("ae\u{301}z");
        b.move_to(1);
        assert!(b.delete());
        assert_eq!(b.text, "az");
        let mut b = TextBuffer::with_text("ae\u{301}");
        assert!(b.backspace());
        assert_eq!(b.text, "a");
    }

    #[test]
    fn surrogate_pairs_count_two_utf16_units() {
        let b = buf("😀x");
        assert_eq!(b.offset_to_utf16(4), 2);
        assert_eq!(b.offset_from_utf16(2), 4);
        assert_eq!(b.offset_to_utf16(5), 3);
        assert_eq!(b.range_to_utf16(&(0..5)), 0..3);
        assert_eq!(b.range_from_utf16(&(2..3)), 4..5);
    }

    #[test]
    fn utf16_offsets_past_the_end_clamp() {
        let b = buf("ạb");
        assert_eq!(b.offset_from_utf16(50), b.text.len());
        assert_eq!(b.offset_to_utf16(50), 2);
    }

    #[test]
    fn replace_with_an_explicit_range() {
        let mut b = TextBuffer::with_text("hello world");
        b.replace(Some(6..11), "there");
        assert_eq!(b.text, "hello there");
        assert_eq!(b.selected, 11..11);
    }

    #[test]
    fn empty_marked_text_ends_the_composition() {
        let mut b = TextBuffer::default();
        b.replace_and_mark(None, "v", Some(1..1));
        b.replace_and_mark(None, "", None);
        assert_eq!(b.text, "");
        assert_eq!(b.marked, None);
        assert_eq!(b.selected, 0..0);
    }

    #[test]
    fn marked_selection_none_puts_the_caret_after_it() {
        let mut b = TextBuffer::with_text("ab");
        b.move_to(1);
        b.replace_and_mark(None, "xyz", None);
        assert_eq!(b.text, "axyzb");
        assert_eq!(b.selected, 4..4);
        assert_eq!(b.marked, Some(1..4));
    }

    #[test]
    fn marked_selection_clamps_to_the_new_text() {
        let mut b = TextBuffer::default();
        b.replace_and_mark(None, "ab", Some(1..9));
        assert_eq!(b.selected, 1..2);
    }

    #[test]
    fn a_new_mark_replaces_the_old_composition_not_the_selection() {
        let mut b = TextBuffer::with_text("x ");
        b.replace_and_mark(None, "v", Some(1..1));
        b.replace_and_mark(None, "vi", Some(2..2));
        assert_eq!(b.text, "x vi");
        // A commit lands on the composition too.
        b.replace(None, "vì");
        assert_eq!(b.text, "x vì");
        assert_eq!(b.marked, None);
    }

    #[test]
    fn composing_over_a_selection_replaces_it() {
        let mut b = buf("abc");
        b.select_all();
        b.replace_and_mark(None, "đ", Some(1..1));
        assert_eq!(b.text, "đ");
        assert_eq!(b.marked, Some(0.."đ".len()));
    }

    #[test]
    fn unmark_keeps_text_and_caret() {
        let mut b = TextBuffer::default();
        b.replace_and_mark(None, "viê", Some(3..3));
        let caret = b.cursor();
        b.unmark();
        assert_eq!(b.text, "viê");
        assert_eq!(b.marked, None);
        assert_eq!(b.cursor(), caret);
    }

    #[test]
    fn word_motion_at_the_edges() {
        let b = buf("  tab bar  ");
        assert_eq!(b.prev_word(0), 0);
        assert_eq!(b.next_word(b.text.len()), b.text.len());
        assert_eq!(b.next_word(0), 5);
        assert_eq!(b.prev_word(b.text.len()), 6);
    }

    #[test]
    fn grapheme_steps_at_the_edges() {
        let b = buf("ab");
        assert_eq!(b.prev_boundary(0), 0);
        assert_eq!(b.next_boundary(2), 2);
        assert_eq!(b.next_boundary(0), 1);
        assert_eq!(b.prev_boundary(2), 1);
    }

    #[test]
    fn snap_to_grapheme_in_decomposed_vietnamese() {
        // "việt" in NFD: v, i, e + U+0323 + U+0302, t.
        let b = buf("vie\u{323}\u{302}t");
        let e = 2;
        let t = b.text.len() - 1;
        assert_eq!(b.next_boundary(e), t, "e and its marks are one grapheme");
        assert_eq!(b.snap_to_grapheme(e), e);
        assert_eq!(b.snap_to_grapheme(t), t);
        assert_eq!(
            b.snap_to_grapheme(e + 1),
            e,
            "just after the base: back to it"
        );
        assert_eq!(b.snap_to_grapheme(t - 1), t, "just before t: forward to it");
        assert_eq!(b.snap_to_grapheme(0), 0);
        assert_eq!(b.snap_to_grapheme(99), b.text.len());
    }

    #[test]
    fn select_all_on_empty_text() {
        let mut b = TextBuffer::default();
        b.select_all();
        assert_eq!(b.selected, 0..0);
        assert_eq!(b.selected_text(), "");
    }

    #[test]
    fn selected_text_of_a_reversed_selection() {
        let mut b = buf("chào bạn");
        b.move_to(b.text.len());
        b.select_to("chào ".len());
        assert!(b.reversed);
        assert_eq!(b.selected_text(), "bạn");
    }
}
