//! Linear (reading-order) text selection over a viewport snapshot.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use twenty2nd_term::{Cell, Screen, Size};

use super::glyphs::cluster;

/// A cell position as `(col, row)` in viewport coordinates.
pub type Point = (u16, u16);

#[cfg(test)]
fn ordered(a: Point, b: Point) -> (Point, Point) {
    if (a.1, a.0) <= (b.1, b.0) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Columns of `row` covered by the selection from `start` to `end` (reading order, inclusive),
/// as a half-open range, or `None` when the row is outside it.
pub fn row_span(start: Point, end: Point, row: u16, cols: u16) -> Option<std::ops::Range<u16>> {
    if row < start.1 || row > end.1 || cols == 0 {
        return None;
    }
    let from = if row == start.1 {
        start.0.min(cols - 1)
    } else {
        0
    };
    let to = if row == end.1 {
        end.0.min(cols - 1) + 1
    } else {
        cols
    };
    (from < to).then_some(from..to)
}

/// Text of the cells from `start` to `end` inclusive (viewport points), in reading order
/// whichever way round they are given. See `lines_text`.
#[cfg(test)]
pub fn selection_text(screen: &Screen, start: Point, end: Point) -> String {
    let (start, end) = ordered(start, end);
    let last_row = end.1.min(screen.size.rows.saturating_sub(1));
    lines_text(
        (start.0, start.1 as i64),
        (end.0, last_row as i64),
        |line| screen_row(screen, line),
    )
}

/// Row `line` of `screen` and whether it soft-wraps into the next row.
fn screen_row(screen: &Screen, line: i64) -> Option<(&[Cell], bool)> {
    let row = usize::try_from(line).ok()?;
    let cols = screen.size.cols as usize;
    let cells = screen.cells.get(row * cols..(row + 1) * cols)?;
    Some((cells, screen.wrapped.get(row).copied().unwrap_or(false)))
}

/// Text from `start` to `end` (`(col, line)`, reading order, inclusive), reading each line
/// through `row`. Wide-character spacers and concealed cells are skipped, combining marks are
/// kept (composed to NFC like the renderer draws them). A soft-wrapped row joins the next one
/// as is; other rows lose their trailing spaces and end with `\n`. Missing rows read as empty.
pub fn lines_text<'a>(
    start: Pos,
    end: Pos,
    mut row: impl FnMut(i64) -> Option<(&'a [Cell], bool)>,
) -> String {
    let mut out = String::new();
    let mut line = start.1;
    while line <= end.1 {
        let (cells, wrapped) = row(line).unwrap_or((&[], false));
        let cols = cells.len();
        let mut from = if line == start.1 { start.0 as usize } else { 0 };
        let to = if line == end.1 {
            (end.0 as usize + 1).min(cols)
        } else {
            cols
        };
        // Starting on the right half of a wide character still takes the character.
        if from > 0 && from < cols && cells[from].wide_spacer {
            from -= 1;
        }
        let mut text = String::new();
        for cell in cells.get(from..to).unwrap_or_default() {
            // Concealed (SGR 8) cells never reach the clipboard.
            if !cell.wide_spacer && !cell.hidden {
                text.push_str(&cluster(cell));
            }
        }
        if wrapped && line != end.1 {
            out.push_str(&text);
        } else {
            out.push_str(text.trim_end_matches(' '));
            if line != end.1 {
                out.push('\n');
            }
        }
        line += 1;
    }
    out
}

/// What a multi-click selects (double-click: a word, triple-click: a line), and the steps a
/// drag from it then extends by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Word,
    Line,
}

impl Unit {
    /// The unit's cells around viewport cell `p` of `screen`, in reading order.
    pub fn range(self, screen: &Screen, p: Point) -> Option<(Point, Point)> {
        match self {
            Unit::Word => word_at(screen, p),
            Unit::Line => line_at(screen, p),
        }
    }
}

/// Characters a double-click keeps together besides letters and digits, so paths
/// (`~/a-b_c.rs:12`), URLs (`https://x.io/a?b=1&c=%20#f`) and `user@host` select whole.
const WORD_CHARS: &str = "-_./~:@%+=#?&";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    /// Any other character: selected on its own.
    Other,
    /// The cell a wide character did not fit in at a row end (ghostty's spacer head): a
    /// word runs over it onto the next row.
    Skip,
}

/// The viewport cell at linear index `i` (`row * cols + col`) and its kind. The right half of
/// a wide character is its left half's kind.
fn class(screen: &Screen, i: usize) -> Class {
    let cols = screen.size.cols as usize;
    let cell = &screen.cells[i];
    if cell.wide_spacer {
        return if !i.is_multiple_of(cols) && screen.cells[i - 1].wide {
            class(screen, i - 1)
        } else {
            Class::Skip
        };
    }
    match cell.ch {
        ' ' | '\0' => Class::Space,
        c if c.is_alphanumeric() || WORD_CHARS.contains(c) => Class::Word,
        _ => Class::Other,
    }
}

/// The linear index (`row * cols + col`) of viewport cell `p`, when it is in the grid.
fn index(screen: &Screen, p: Point) -> Option<usize> {
    let Size { cols, rows } = screen.size;
    (p.0 < cols && p.1 < rows && screen.cells.len() == cols as usize * rows as usize)
        .then(|| p.1 as usize * cols as usize + p.0 as usize)
}

fn point(screen: &Screen, i: usize) -> Point {
    let cols = screen.size.cols as usize;
    ((i % cols) as u16, (i / cols) as u16)
}

fn wraps(screen: &Screen, row: usize) -> bool {
    screen.wrapped.get(row).copied().unwrap_or(false)
}

/// The next cell of the same logical line after `i` (`forward`) or before it: across a row
/// end only when the row soft-wraps.
fn step(screen: &Screen, i: usize, forward: bool) -> Option<usize> {
    let cols = screen.size.cols as usize;
    if forward {
        let next = i + 1;
        (next < screen.cells.len() && (!next.is_multiple_of(cols) || wraps(screen, i / cols)))
            .then_some(next)
    } else {
        (i > 0 && (!i.is_multiple_of(cols) || wraps(screen, i / cols - 1))).then(|| i - 1)
    }
}

/// The last cell of `kind` going from `i` one way, stepping over spacer heads between cells
/// of that kind.
fn run_end(screen: &Screen, mut i: usize, kind: Class, forward: bool) -> usize {
    let mut at = i;
    while let Some(next) = step(screen, at, forward) {
        match class(screen, next) {
            Class::Skip => at = next,
            k if k == kind => {
                i = next;
                at = next;
            }
            _ => break,
        }
    }
    i
}

/// What a double-click on viewport cell `p` selects, in reading order: the run of word
/// characters (letters, digits and [`WORD_CHARS`]) or of spaces around it, or the one other
/// character there. A wide character counts as both its cells; a word or blank run carries
/// on across soft-wrapped rows. `None` when `p` is outside the grid.
pub fn word_at(screen: &Screen, p: Point) -> Option<(Point, Point)> {
    let mut i = index(screen, p)?;
    let cols = screen.size.cols as usize;
    if screen.cells[i].wide_spacer && !i.is_multiple_of(cols) && screen.cells[i - 1].wide {
        i -= 1;
    }
    let (start, end) = match class(screen, i) {
        Class::Other | Class::Skip => (i, i),
        kind => (
            run_end(screen, i, kind, false),
            run_end(screen, i, kind, true),
        ),
    };
    // A run ending on a wide character's left half takes its right half too.
    let end = if screen.cells[end].wide && !(end + 1).is_multiple_of(cols) {
        end + 1
    } else {
        end
    };
    Some((point(screen, start), point(screen, end)))
}

/// What a triple-click on viewport cell `p` selects: its logical line, from the first column
/// of its first row to the last column of its last, soft-wrapped rows joined. `None` when `p`
/// is outside the grid.
pub fn line_at(screen: &Screen, p: Point) -> Option<(Point, Point)> {
    index(screen, p)?;
    let mut first = p.1 as usize;
    while first > 0 && wraps(screen, first - 1) {
        first -= 1;
    }
    let mut last = p.1 as usize;
    while last + 1 < screen.size.rows as usize && wraps(screen, last) {
        last += 1;
    }
    Some(((0, first as u16), (screen.size.cols - 1, last as u16)))
}

/// A cell position as `(col, absolute line)`: lines count from the top of the viewport when
/// the selection started and keep naming the same text while the screen scrolls.
pub type Pos = (u16, i64);

/// Lines of history a session keeps (alacritty's default); text further back is gone.
pub const SCROLLBACK_LINES: i64 = 10_000;

/// A mouse selection anchored to the text it covers, not to viewport rows. Each frame,
/// `follow` matches the new screen against the previous one to learn how far the content
/// moved (new output, scrolling), and caches the selected rows it has seen so the copy still
/// has rows that are scrolled out of view. When the move cannot be told for sure, `follow`
/// returns false and the caller drops the selection rather than highlight the wrong text.
#[derive(Debug, Clone)]
pub struct Anchored {
    anchor: Pos,
    head: Pos,
    /// Absolute line of viewport row 0.
    top: i64,
    size: Size,
    alt_screen: bool,
    display_offset: usize,
    /// Row of the cursor while following the live output; `None` while scrolled back.
    cursor_row: Option<u16>,
    hashes: Vec<u64>,
    /// Selected rows as last seen: cells and soft-wrap flag.
    cache: BTreeMap<i64, (Vec<Cell>, bool)>,
    /// A multi-click selection: its unit and the first one it took (absolute positions,
    /// reading order), which a drag keeps while extending by whole units.
    unit: Option<(Unit, Pos, Pos)>,
}

fn row_hashes(screen: &Screen) -> Vec<u64> {
    let cols = screen.size.cols.max(1) as usize;
    screen
        .cells
        .chunks(cols)
        .zip(&screen.wrapped)
        .map(|(cells, wrapped)| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for c in cells {
                c.ch.hash(&mut h);
                c.zerowidth.hash(&mut h);
            }
            wrapped.hash(&mut h);
            h.finish()
        })
        .collect()
}

fn blank_hash(cols: u16) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for _ in 0..cols {
        ' '.hash(&mut h);
        Vec::<char>::new().hash(&mut h);
    }
    false.hash(&mut h);
    h.finish()
}

fn live_cursor(screen: &Screen) -> Option<u16> {
    (screen.display_offset == 0).then_some(screen.cursor.1)
}

impl Anchored {
    /// Start selecting at viewport cell `at` of `screen`.
    pub fn start(screen: &Screen, at: Point) -> Anchored {
        let mut a = Anchored {
            anchor: (at.0, at.1 as i64),
            head: (at.0, at.1 as i64),
            top: 0,
            size: screen.size,
            alt_screen: screen.alt_screen,
            display_offset: screen.display_offset,
            cursor_row: live_cursor(screen),
            hashes: row_hashes(screen),
            cache: BTreeMap::new(),
            unit: None,
        };
        a.remember(screen);
        a
    }

    /// Select the visible `screen` (G5 Select All in Pane) down to its last row with text or
    /// the cursor (the blank rows under a prompt would copy as empty lines), followed from
    /// then on as a drag selection is.
    pub fn all(screen: &Screen) -> Anchored {
        let cols = screen.size.cols.max(1) as usize;
        let last_text = screen
            .cells
            .chunks(cols)
            .rposition(|row| row.iter().any(|c| c.ch != ' ' || !c.zerowidth.is_empty()))
            .unwrap_or(0) as u16;
        // The cursor counts only on the live screen (scrolled back, it is out of view).
        let last = last_text
            .max(live_cursor(screen).unwrap_or(0))
            .min(screen.size.rows.saturating_sub(1));
        let mut a = Anchored::start(screen, (0, 0));
        a.drag_to(screen, (screen.size.cols.saturating_sub(1), last));
        a
    }

    /// Select the `unit` (word or line) at viewport cell `at` of `screen`; dragging then
    /// extends it by whole units. `None` when `at` is outside the grid.
    pub fn by_unit(screen: &Screen, at: Point, unit: Unit) -> Option<Anchored> {
        let (s, e) = unit.range(screen, at)?;
        let mut a = Anchored::start(screen, s);
        a.head = (e.0, e.1 as i64);
        a.unit = Some((unit, a.anchor, a.head));
        a.remember(screen);
        Some(a)
    }

    /// Move the free end to viewport cell `at` of the screen last passed to `follow`.
    /// A word or line selection extends by whole units, always keeping its first one.
    pub fn drag_to(&mut self, screen: &Screen, at: Point) {
        self.head = (at.0, self.top + at.1 as i64);
        if let Some((unit, first, last)) = self.unit {
            if let Some((s, e)) = unit.range(screen, at) {
                let (s, e) = ((s.0, self.top + s.1 as i64), (e.0, self.top + e.1 as i64));
                let key = |p: Pos| (p.1, p.0);
                if key(s) < key(first) {
                    (self.anchor, self.head) = (last, s);
                } else {
                    (self.anchor, self.head) = (first, std::cmp::max_by_key(e, last, |p| key(*p)));
                }
            }
        }
        self.remember(screen);
    }

    /// The endpoints in reading order.
    pub fn ordered(&self) -> (Pos, Pos) {
        if (self.anchor.1, self.anchor.0) <= (self.head.1, self.head.0) {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// Track `screen`, the next frame of the same session. False when the selection must be
    /// dropped: the grid was resized or switched screens, the move could not be matched, or
    /// the selected text left the scrollback.
    pub fn follow(&mut self, screen: &Screen) -> bool {
        if screen.size != self.size || screen.alt_screen != self.alt_screen {
            return false;
        }
        let hashes = row_hashes(screen);
        let cursor_row = live_cursor(screen);
        if hashes != self.hashes || screen.display_offset != self.display_offset {
            let Some(k) = self.shift(&hashes, cursor_row, screen.display_offset) else {
                return false;
            };
            self.top += k;
            self.hashes = hashes;
            self.display_offset = screen.display_offset;
        }
        self.cursor_row = cursor_row;
        // History keeps SCROLLBACK_LINES above the live screen's top row.
        let oldest = self.top + screen.display_offset as i64 - SCROLLBACK_LINES;
        if self.ordered().0 .1 < oldest {
            return false;
        }
        self.remember(screen);
        true
    }

    /// How many lines the viewport moved down through the text (new row `r` shows what old
    /// row `r + k` showed). Rows at or below either cursor may have been rewritten in place,
    /// so only rows above both are compared; a candidate must match every compared row.
    fn shift(&self, new: &[u64], new_cursor: Option<u16>, new_offset: usize) -> Option<i64> {
        let rows = new.len() as i64;
        let old_limit = self.cursor_row.map_or(rows, i64::from);
        let new_limit = new_cursor.map_or(rows, i64::from);
        let blank = blank_hash(self.size.cols);
        // (matches, compared rows with text)
        let check = |k: i64| -> Option<bool> {
            let mut evidence = false;
            for r in 0..rows {
                let o = r + k;
                if o < 0 || o >= rows || r >= new_limit || o >= old_limit {
                    continue;
                }
                if new[r as usize] != self.hashes[o as usize] {
                    return None;
                }
                evidence |= new[r as usize] != blank;
            }
            Some(evidence)
        };
        // Scrolling moves the view by the change in display offset (no new output).
        let hint = self.display_offset as i64 - new_offset as i64;
        let mut candidates = Vec::new();
        if hint != 0 && hint.abs() < rows {
            candidates.push(hint);
        }
        candidates.push(0);
        candidates.extend((1..rows).chain((1..rows).map(|k| -k)));
        let mut fallback = None;
        for k in candidates {
            match check(k) {
                Some(true) => return Some(k),
                Some(false) if fallback.is_none() && k == 0 && hint == 0 => fallback = Some(0),
                _ => {}
            }
        }
        // A jump of a screen or more has no overlap to compare: trust the offset change.
        if hint.abs() >= rows {
            return Some(hint);
        }
        fallback
    }

    /// Cache the selected rows visible in `screen`.
    fn remember(&mut self, screen: &Screen) {
        let (start, end) = self.ordered();
        for r in 0..screen.size.rows {
            let line = self.top + r as i64;
            if line < start.1 || line > end.1 {
                continue;
            }
            if let Some((cells, wrapped)) = screen_row(screen, r as i64) {
                self.cache.insert(line, (cells.to_vec(), wrapped));
            }
        }
        self.cache.retain(|l, _| *l >= start.1 && *l <= end.1);
    }

    /// The selected text, including rows scrolled out of view since they were seen.
    pub fn text(&self) -> String {
        let (start, end) = self.ordered();
        lines_text(start, end, |line| {
            self.cache.get(&line).map(|(c, w)| (c.as_slice(), *w))
        })
    }

    /// The visible part as viewport points in reading order, or `None` when none of it is
    /// on screen.
    pub fn visible(&self) -> Option<(Point, Point)> {
        let (start, end) = self.ordered();
        let rows = self.size.rows as i64;
        let (first, last) = (start.1 - self.top, end.1 - self.top);
        if last < 0 || first >= rows || rows == 0 {
            return None;
        }
        let s = if first < 0 {
            (0, 0)
        } else {
            (start.0, first as u16)
        };
        let e = if last >= rows {
            (self.size.cols.saturating_sub(1), (rows - 1) as u16)
        } else {
            (end.0, last as u16)
        };
        Some((s, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_term::{Cell, Rgb, Size};

    fn cell(ch: char) -> Cell {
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

    /// A screen of `cols` x `rows.len()` holding `rows`, padded with spaces. `中`, `文`, `字`
    /// and `😀` take two cells.
    fn screen(cols: u16, rows: &[&str]) -> Screen {
        let mut cells = Vec::new();
        for text in rows {
            let mut row = Vec::new();
            for ch in text.chars() {
                if matches!(ch, '中' | '文' | '字' | '😀') {
                    row.push(Cell {
                        wide: true,
                        ..cell(ch)
                    });
                    row.push(Cell {
                        wide_spacer: true,
                        ..cell(' ')
                    });
                } else {
                    row.push(cell(ch));
                }
            }
            row.resize(cols as usize, cell(' '));
            cells.extend(row);
        }
        Screen {
            size: Size {
                cols,
                rows: rows.len() as u16,
            },
            cells,
            wrapped: vec![false; rows.len()],
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: false,
            display_offset: 0,
        }
    }

    #[test]
    fn hidden_cells_never_copied() {
        let mut s = screen(10, &["pw:secret"]);
        for c in &mut s.cells[3..9] {
            c.hidden = true;
        }
        assert_eq!(selection_text(&s, (0, 0), (9, 0)), "pw:");
        let mut s = screen(10, &["ab", "cd"]);
        s.cells[10].hidden = true;
        assert_eq!(selection_text(&s, (0, 0), (9, 1)), "ab\nd");
    }

    /// G5 Select All in Pane: the whole visible screen, followed like a drag selection.
    #[test]
    fn all_selects_the_visible_screen() {
        let s = screen(6, &["one", "two", "three"]);
        let a = Anchored::all(&s);
        assert_eq!(a.visible(), Some(((0, 0), (5, 2))));
        assert_eq!(
            a.text(),
            "one
two
three"
        );
        assert_eq!(a.ordered(), ((0, 0), (5, 2)));
        // The blank rows below the text are left out, but not the cursor's row or a gap.
        let mut s = screen(6, &["one", "", "two", "", "", ""]);
        assert_eq!(
            Anchored::all(&s).text(),
            "one

two"
        );
        s.cursor = (0, 3);
        assert_eq!(Anchored::all(&s).visible(), Some(((0, 0), (5, 3))));
        assert_eq!(
            Anchored::all(&s).text(),
            "one

two
"
        );
        // Scrolled back, the cursor is out of view: its row does not count.
        s.cursor = (0, 5);
        s.display_offset = 2;
        assert_eq!(Anchored::all(&s).visible(), Some(((0, 0), (5, 2))));
        assert_eq!(
            Anchored::all(&s).text(),
            "one

two"
        );
        // A blank screen: its first row (the cursor's).
        let s = screen(6, &["", ""]);
        assert_eq!(Anchored::all(&s).visible(), Some(((0, 0), (5, 0))));
    }

    #[test]
    fn single_row() {
        let s = screen(10, &["hello"]);
        assert_eq!(selection_text(&s, (1, 0), (3, 0)), "ell");
    }

    #[test]
    fn single_row_trims_trailing_spaces() {
        let s = screen(10, &["ab"]);
        assert_eq!(selection_text(&s, (0, 0), (9, 0)), "ab");
    }

    #[test]
    fn multi_row() {
        let s = screen(6, &["one", "two", "three"]);
        assert_eq!(selection_text(&s, (1, 0), (2, 2)), "ne\ntwo\nthr");
    }

    #[test]
    fn reversed_endpoints() {
        let s = screen(6, &["one", "two", "three"]);
        assert_eq!(selection_text(&s, (2, 2), (1, 0)), "ne\ntwo\nthr");
        assert_eq!(selection_text(&s, (2, 0), (0, 0)), "one");
    }

    #[test]
    fn wide_char_once() {
        let s = screen(6, &["a中b"]);
        assert_eq!(selection_text(&s, (0, 0), (3, 0)), "a中b");
        // Starting or ending on either half still yields the character once.
        assert_eq!(selection_text(&s, (2, 0), (3, 0)), "中b");
        assert_eq!(selection_text(&s, (0, 0), (1, 0)), "a中");
    }

    #[test]
    fn combining_mark_composed() {
        let mut s = screen(4, &["e"]);
        s.cells[0].zerowidth = vec!['\u{302}', '\u{301}'];
        assert_eq!(selection_text(&s, (0, 0), (3, 0)), "ế");
    }

    #[test]
    fn empty_rows_kept_as_blank_lines() {
        let s = screen(4, &["a", "", "b"]);
        assert_eq!(selection_text(&s, (0, 0), (3, 2)), "a\n\nb");
    }

    #[test]
    fn soft_wrapped_url_copies_as_one_line() {
        // A 26-char URL in 10 columns wraps twice; a space sits right at the first wrap.
        let mut s = screen(10, &["https://ex", "ample.com/", "a b/c/d", "next"]);
        s.wrapped = vec![true, true, false, false];
        assert_eq!(
            selection_text(&s, (0, 0), (9, 3)),
            "https://example.com/a b/c/d\nnext"
        );
        let mut s = screen(6, &["echo  ", "x", ""]);
        s.wrapped = vec![true, false, false];
        // Trailing spaces at a wrap are part of the line; at a hard line end they are trimmed.
        assert_eq!(selection_text(&s, (0, 0), (5, 1)), "echo  x");
    }

    /// A live screen (cursor on the last row) showing `rows`.
    fn live(rows: &[&str]) -> Screen {
        let mut s = screen(8, rows);
        s.cursor = (2, rows.len() as u16 - 1);
        s
    }

    #[test]
    fn selection_follows_new_output() {
        let s0 = live(&["a1", "a2", "a3", "a4", "$ "]);
        let mut sel = Anchored::start(&s0, (0, 1));
        sel.drag_to(&s0, (1, 2));
        assert_eq!(sel.text(), "a2\na3");
        // Two lines of output scroll everything up by two.
        let s1 = live(&["a3", "a4", "o1", "o2", "$ "]);
        assert!(sel.follow(&s1));
        assert_eq!(sel.visible(), Some(((0, 0), (1, 0))));
        assert_eq!(sel.text(), "a2\na3");
    }

    #[test]
    fn selection_survives_scrolling_back() {
        let s0 = live(&["a1", "a2", "a3", "a4", "$ "]);
        let mut sel = Anchored::start(&s0, (0, 1));
        sel.drag_to(&s0, (1, 2));
        // Scrolled back by 2: the viewport now starts two lines higher.
        let mut s1 = screen(8, &["h1", "h2", "a1", "a2", "a3"]);
        s1.display_offset = 2;
        assert!(sel.follow(&s1));
        assert_eq!(sel.visible(), Some(((0, 3), (1, 4))));
        assert_eq!(sel.text(), "a2\na3");
        // And forward by 4 (past the live screen is not possible; offset back to 0).
        assert!(sel.follow(&s0));
        assert_eq!(sel.visible(), Some(((0, 1), (1, 2))));
    }

    #[test]
    fn rewritten_cursor_row_does_not_move_selection() {
        let s0 = live(&["a1", "a2", "a3", "a4", "50%"]);
        let mut sel = Anchored::start(&s0, (0, 0));
        sel.drag_to(&s0, (1, 0));
        let s1 = live(&["a1", "a2", "a3", "a4", "90%"]);
        assert!(sel.follow(&s1));
        assert_eq!(sel.visible(), Some(((0, 0), (1, 0))));
        assert_eq!(sel.text(), "a1");
    }

    #[test]
    fn unmatched_screen_drops_selection() {
        let s0 = live(&["a1", "a2", "a3", "a4", "$ "]);
        let mut sel = Anchored::start(&s0, (0, 1));
        // `clear` and new, unrelated text.
        assert!(!sel.follow(&live(&["z1", "z2", "z3", "z4", "$ "])));
        let mut sel = Anchored::start(&s0, (0, 1));
        assert!(!sel.follow(&live(&["a1", "a2", "a3", "a4", "$ ", "x"])));
    }

    #[test]
    fn selection_dropped_once_its_text_leaves_the_scrollback() {
        let s0 = live(&["l0", "l1", "l2", "l3", "$ "]);
        let mut sel = Anchored::start(&s0, (0, 0));
        let mut n = 2;
        let mut alive = true;
        let mut frames = 0;
        // Two new lines per frame, so consecutive screens overlap.
        while alive && frames < 6000 {
            let (a, b, c, d) = (n, n + 1, n + 2, n + 3);
            let rows = [
                format!("l{a}"),
                format!("l{b}"),
                format!("l{c}"),
                format!("l{d}"),
            ];
            let mut v: Vec<&str> = rows.iter().map(String::as_str).collect();
            v.push("$ ");
            alive = sel.follow(&live(&v));
            n += 2;
            frames += 1;
        }
        assert!(!alive, "selection outlived the scrollback");
        let lines_scrolled = (n - 2) as i64;
        assert!(
            lines_scrolled > SCROLLBACK_LINES && lines_scrolled <= SCROLLBACK_LINES + 2,
            "{lines_scrolled}"
        );
    }

    /// The text of `word_at` / `line_at`'s range, as a drag over the same cells copies it.
    fn word(s: &Screen, p: Point) -> String {
        let (a, b) = word_at(s, p).expect("in the grid");
        selection_text(s, a, b)
    }

    #[test]
    fn word_at_takes_paths_and_urls_whole() {
        let s = screen(
            80,
            &["cat ~/src/a-b_c.rs:12 https://x.io/a?b=1&c=%20#f me@host +x=y"],
        );
        assert_eq!(word(&s, (4, 0)), "~/src/a-b_c.rs:12");
        assert_eq!(word(&s, (12, 0)), "~/src/a-b_c.rs:12");
        assert_eq!(word(&s, (20, 0)), "~/src/a-b_c.rs:12");
        assert_eq!(word(&s, (30, 0)), "https://x.io/a?b=1&c=%20#f");
        assert_eq!(word(&s, (50, 0)), "me@host");
        assert_eq!(word(&s, (57, 0)), "+x=y");
        assert_eq!(word(&s, (1, 0)), "cat");
        assert_eq!(word_at(&s, (12, 0)), Some(((4, 0), (20, 0))));
    }

    #[test]
    fn word_at_stops_at_brackets_quotes_and_commas() {
        let s = screen(40, &["(src/main.rs:12),\"a,b\" [x] it's"]);
        assert_eq!(word(&s, (3, 0)), "src/main.rs:12");
        // A non-word character on its own is selected alone.
        assert_eq!(word_at(&s, (0, 0)), Some(((0, 0), (0, 0))));
        assert_eq!(word(&s, (15, 0)), ")");
        assert_eq!(word(&s, (16, 0)), ",");
        assert_eq!(word(&s, (18, 0)), "a");
        assert_eq!(word(&s, (20, 0)), "b");
        assert_eq!(word(&s, (24, 0)), "x");
        assert_eq!(word(&s, (27, 0)), "it");
    }

    #[test]
    fn word_at_on_spaces_takes_the_run_of_spaces() {
        let s = screen(10, &["ab   cd"]);
        assert_eq!(word_at(&s, (3, 0)), Some(((2, 0), (4, 0))));
        // Past the text: the blank run to the row end (it copies as nothing).
        assert_eq!(word_at(&s, (8, 0)), Some(((7, 0), (9, 0))));
        assert_eq!(word(&s, (8, 0)), "");
    }

    #[test]
    fn word_at_edges_of_the_grid() {
        let s = screen(6, &["abc de", "fghijk"]);
        assert_eq!(word_at(&s, (0, 0)), Some(((0, 0), (2, 0))));
        assert_eq!(word_at(&s, (5, 0)), Some(((4, 0), (5, 0))));
        // Not wrapped: the next row is another line.
        assert_eq!(word_at(&s, (0, 1)), Some(((0, 1), (5, 1))));
        assert_eq!(word_at(&s, (6, 0)), None);
        assert_eq!(word_at(&s, (0, 2)), None);
        assert_eq!(line_at(&s, (0, 2)), None);
    }

    #[test]
    fn word_at_takes_wide_characters_as_cell_pairs() {
        let s = screen(20, &["a 中文字 b😀c 中,x"]);
        // 中 at 2-3, 文 4-5, 字 6-7: either half of any of them takes the run.
        assert_eq!(word_at(&s, (2, 0)), Some(((2, 0), (7, 0))));
        assert_eq!(word_at(&s, (5, 0)), Some(((2, 0), (7, 0))));
        assert_eq!(word_at(&s, (7, 0)), Some(((2, 0), (7, 0))));
        assert_eq!(word(&s, (5, 0)), "中文字");
        // An emoji is not a word character: it is selected alone, both cells.
        assert_eq!(word_at(&s, (11, 0)), Some(((10, 0), (11, 0))));
        assert_eq!(word(&s, (11, 0)), "😀");
        assert_eq!(word(&s, (9, 0)), "b");
        assert_eq!(word(&s, (12, 0)), "c");
        // A wide letter next to punctuation.
        assert_eq!(word_at(&s, (15, 0)), Some(((14, 0), (15, 0))));
        assert_eq!(word(&s, (16, 0)), ",");
    }

    #[test]
    fn word_at_joins_soft_wrapped_rows() {
        let mut s = screen(10, &["$ https://", "example.co", "m/a b", "next"]);
        s.wrapped = vec![true, true, false, false];
        let url = Some(((2, 0), (2, 2)));
        assert_eq!(word_at(&s, (4, 0)), url);
        assert_eq!(word_at(&s, (5, 1)), url);
        assert_eq!(word_at(&s, (1, 2)), url);
        assert_eq!(word(&s, (5, 1)), "https://example.com/a");
        // A hard line end stops the word.
        assert_eq!(word_at(&s, (0, 3)), Some(((0, 3), (3, 3))));
    }

    #[test]
    fn word_at_crosses_a_wide_character_pushed_to_the_next_row() {
        // ghostty marks the cell a wide character did not fit in (SPACER_HEAD) as a spacer.
        let mut s = screen(10, &["012345678", "中x y"]);
        s.cells[9].wide_spacer = true;
        s.wrapped = vec![true, false];
        assert_eq!(word_at(&s, (0, 0)), Some(((0, 0), (2, 1))));
        assert_eq!(word_at(&s, (1, 1)), Some(((0, 0), (2, 1))));
        assert_eq!(word(&s, (1, 1)), "012345678中x");
    }

    #[test]
    fn line_at_takes_the_logical_line() {
        let mut s = screen(10, &["first", "one two th", "ree 中", "next", ""]);
        s.wrapped = vec![false, true, false, false, false];
        assert_eq!(line_at(&s, (3, 2)), Some(((0, 1), (9, 2))));
        assert_eq!(line_at(&s, (0, 1)), Some(((0, 1), (9, 2))));
        let (a, b) = line_at(&s, (9, 1)).unwrap();
        assert_eq!(selection_text(&s, a, b), "one two three 中");
        assert_eq!(line_at(&s, (2, 0)), Some(((0, 0), (9, 0))));
        assert_eq!(line_at(&s, (2, 3)), Some(((0, 3), (9, 3))));
        // A blank line selects the row and copies as nothing.
        let (a, b) = line_at(&s, (4, 4)).unwrap();
        assert_eq!((a, b), ((0, 4), (9, 4)));
        assert_eq!(selection_text(&s, a, b), "");
    }

    #[test]
    fn word_selection_copies_what_a_drag_over_it_copies() {
        let s = live(&["ls a.txt", "$ "]);
        let sel = Anchored::by_unit(&s, (4, 0), Unit::Word).unwrap();
        // ⌘C and Copy on selection both copy `Anchored::text`.
        assert_eq!(sel.text(), "a.txt");
        let (a, b) = sel.visible().unwrap();
        assert_eq!((a, b), ((3, 0), (7, 0)));
        let mut drag = Anchored::start(&s, a);
        drag.drag_to(&s, b);
        assert_eq!(sel.text(), drag.text());
        let sel = Anchored::by_unit(&s, (6, 1), Unit::Line).unwrap();
        assert_eq!(sel.visible(), Some(((0, 1), (7, 1))));
        assert_eq!(sel.text(), "$");
    }

    #[test]
    fn word_selection_extends_by_words() {
        let s = screen(30, &["alpha beta gamma", "delta epsilon"]);
        let mut sel = Anchored::by_unit(&s, (7, 0), Unit::Word).unwrap();
        assert_eq!(sel.text(), "beta");
        // Forward into the middle of a later word: through its end.
        sel.drag_to(&s, (12, 0));
        assert_eq!(sel.text(), "beta gamma");
        sel.drag_to(&s, (2, 1));
        assert_eq!(sel.text(), "beta gamma\ndelta");
        // Backward: from the start of the earlier word to the end of the first one.
        sel.drag_to(&s, (1, 0));
        assert_eq!(sel.text(), "alpha beta");
        assert_eq!(sel.visible(), Some(((0, 0), (9, 0))));
        // Back inside the first word: just it.
        sel.drag_to(&s, (8, 0));
        assert_eq!(sel.text(), "beta");
    }

    #[test]
    fn line_selection_extends_by_lines() {
        let mut s = screen(6, &["one", "two th", "ree", "four"]);
        s.wrapped = vec![false, true, false, false];
        let mut sel = Anchored::by_unit(&s, (1, 2), Unit::Line).unwrap();
        assert_eq!(sel.text(), "two three");
        sel.drag_to(&s, (0, 3));
        assert_eq!(sel.text(), "two three\nfour");
        sel.drag_to(&s, (2, 0));
        assert_eq!(sel.text(), "one\ntwo three");
        assert_eq!(sel.visible(), Some(((0, 0), (5, 2))));
    }

    #[test]
    fn word_selection_extends_after_new_output() {
        let s0 = live(&["a1 b1", "a2 b2", "$ "]);
        let mut sel = Anchored::by_unit(&s0, (3, 0), Unit::Word).unwrap();
        // One line of output scrolls everything up by one.
        let s1 = live(&["a2 b2", "o1 o2", "$ "]);
        assert!(sel.follow(&s1));
        sel.drag_to(&s1, (0, 0));
        assert_eq!(sel.text(), "b1\na2");
    }

    /// gpui's drag reads the backend's newest screen, which may have scrolled since the last
    /// frame: following it before `drag_to` reads the pointer's cell against the new lines
    /// (without, the head would land two lines off), and following it again in the next frame
    /// changes nothing.
    #[test]
    fn drag_on_a_newer_screen_after_follow_reads_the_new_lines() {
        let s0 = live(&["a1", "a2", "a3", "a4", "$ "]);
        let s1 = live(&["a3", "a4", "o1", "o2", "$ "]);
        let mut plain = Anchored::start(&s0, (0, 1));
        let mut word = Anchored::by_unit(&s0, (0, 1), Unit::Word).unwrap();
        for sel in [&mut plain, &mut word] {
            assert!(sel.follow(&s1));
            // The pointer is over "a4", row 1 of the newer screen.
            sel.drag_to(&s1, (1, 1));
            assert_eq!(
                sel.text(),
                "a2
a3
a4"
            );
            assert!(sel.follow(&s1));
            assert_eq!(
                sel.text(),
                "a2
a3
a4"
            );
            assert_eq!(sel.visible(), Some(((0, 0), (1, 1))));
        }
    }

    #[test]
    fn row_span_covers_middle_rows_fully() {
        assert_eq!(row_span((2, 0), (1, 2), 0, 5), Some(2..5));
        assert_eq!(row_span((2, 0), (1, 2), 1, 5), Some(0..5));
        assert_eq!(row_span((2, 0), (1, 2), 2, 5), Some(0..2));
        assert_eq!(row_span((2, 0), (1, 2), 3, 5), None);
    }
}
