//! Linear (reading-order) text selection over a viewport snapshot.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use twenty2nd_term::{Cell, Screen, Size};

use crate::terminal_view::cluster;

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
        };
        a.remember(screen);
        a
    }

    /// Move the free end to viewport cell `at` of the screen last passed to `follow`.
    pub fn drag_to(&mut self, screen: &Screen, at: Point) {
        self.head = (at.0, self.top + at.1 as i64);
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

    /// A screen of `cols` x `rows.len()` holding `rows`, padded with spaces. `中` takes two cells.
    fn screen(cols: u16, rows: &[&str]) -> Screen {
        let mut cells = Vec::new();
        for text in rows {
            let mut row = Vec::new();
            for ch in text.chars() {
                if ch == '中' {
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

    #[test]
    fn row_span_covers_middle_rows_fully() {
        assert_eq!(row_span((2, 0), (1, 2), 0, 5), Some(2..5));
        assert_eq!(row_span((2, 0), (1, 2), 1, 5), Some(0..5));
        assert_eq!(row_span((2, 0), (1, 2), 2, 5), Some(0..2));
        assert_eq!(row_span((2, 0), (1, 2), 3, 5), None);
    }
}
