//! Linear (reading-order) text selection over a viewport snapshot.

use twenty2nd_term::Screen;

use crate::terminal_view::cluster;

/// A cell position as `(col, row)` in viewport coordinates.
pub type Point = (u16, u16);

/// Mouse selection: fixed where the drag started, moving with the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub head: Point,
}

impl Selection {
    /// The endpoints in reading order.
    pub fn ordered(&self) -> (Point, Point) {
        ordered(self.anchor, self.head)
    }
}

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

/// Text of the cells from `start` to `end` inclusive, in reading order whichever way round
/// they are given. Wide-character spacers and concealed cells are skipped, combining marks are kept (composed to
/// NFC like the renderer draws them), trailing spaces are trimmed from each row, and rows are
/// joined with `\n`.
pub fn selection_text(screen: &Screen, start: Point, end: Point) -> String {
    let (start, end) = ordered(start, end);
    let cols = screen.size.cols;
    let last_row = end.1.min(screen.size.rows.saturating_sub(1));
    let mut lines = Vec::new();
    for row in start.1..=last_row {
        let Some(span) = row_span(start, end, row, cols) else {
            continue;
        };
        let base = row as usize * cols as usize;
        let mut from = span.start as usize;
        // Starting on the right half of a wide character still takes the character.
        if from > 0 && screen.cells.get(base + from).is_some_and(|c| c.wide_spacer) {
            from -= 1;
        }
        let mut line = String::new();
        for cell in screen
            .cells
            .get(base + from..base + span.end as usize)
            .unwrap_or_default()
        {
            // Concealed (SGR 8) cells never reach the clipboard.
            if !cell.wide_spacer && !cell.hidden {
                line.push_str(&cluster(cell));
            }
        }
        lines.push(line.trim_end_matches(' ').to_owned());
    }
    lines.join("\n")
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
    fn row_span_covers_middle_rows_fully() {
        assert_eq!(row_span((2, 0), (1, 2), 0, 5), Some(2..5));
        assert_eq!(row_span((2, 0), (1, 2), 1, 5), Some(0..5));
        assert_eq!(row_span((2, 0), (1, 2), 2, 5), Some(0..2));
        assert_eq!(row_span((2, 0), (1, 2), 3, 5), None);
    }
}
