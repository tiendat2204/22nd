//! Screen row diffs sent from the daemon to mirroring clients.

use std::fmt;

use serde::{Deserialize, Serialize};
use twenty2nd_term::{palette, Cell, Screen, Size};

/// Largest grid (`cols * rows`) `apply` accepts: 1000 columns × 500 rows. The frame limit
/// bounds bytes, not cells, so a full update declaring a huge size with no rows would otherwise
/// make `apply` allocate a giant blank grid.
pub const MAX_CELLS: usize = 1000 * 500;

/// Widest grid a session runs (equals `twenty2nd_term::state::MAX_COLS`).
pub const MAX_COLS: u16 = 1000;

/// The size a session actually runs at for a requested `size`: at least 2x1, at most
/// [`MAX_COLS`] columns and [`MAX_CELLS`] cells (rows are dropped, never below 1). Mirrors the
/// term crate's own normalization, so the size reported to clients is the real one and every
/// screen it produces passes [`apply`].
pub fn clamp_size(size: Size) -> Size {
    let cols = size.cols.clamp(2, MAX_COLS);
    let max_rows = (MAX_CELLS / cols as usize).clamp(1, u16::MAX as usize) as u16;
    Size {
        cols,
        rows: size.rows.clamp(1, max_rows),
    }
}

/// Changes to apply to a mirrored `Screen`: every non-cell field, plus either all rows
/// (`full`) or only the rows that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenUpdate {
    pub size: Size,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub alt_screen: bool,
    pub bracketed_paste: bool,
    pub display_offset: usize,
    pub full: bool,
    /// `(row index, that row's cells)`.
    pub rows: Vec<(u16, Vec<Cell>)>,
    /// `Screen::wrapped` for every row (always complete, even in a partial update).
    pub wrapped: Vec<bool>,
    /// Rows ever scrolled into the session's history when this screen was taken, mod 2^32
    /// (the base of `DaemonMsg::Matches::history`). It grows with output also when the cells
    /// shown do not change (scrolled back at the scrollback cap, identical rows), and an update
    /// is sent when only it changed. Not part of `Screen`: [`apply`] leaves it to the caller.
    pub scrolled: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffError {
    /// A partial update arrived before any full one.
    NoBase,
    /// A partial update's size (or a row's length, or `wrapped`'s length) does not match, or
    /// the declared grid is empty or larger than [`MAX_CELLS`].
    SizeMismatch,
    RowOutOfRange(u16),
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffError::NoBase => f.write_str("partial screen update without a base screen"),
            DiffError::SizeMismatch => f.write_str("screen update size mismatch"),
            DiffError::RowOutOfRange(r) => write!(f, "screen update row {r} out of range"),
        }
    }
}

impl std::error::Error for DiffError {}

fn row(s: &Screen, r: usize) -> &[Cell] {
    let cols = s.size.cols as usize;
    &s.cells[r * cols..(r + 1) * cols]
}

/// Update that turns `prev` into `next`: every row when `prev` is `None` or its size differs
/// (`full`), else only the rows whose cells differ. Non-cell fields are always carried;
/// `scrolled` is `next`'s rows-scrolled count (see [`ScreenUpdate::scrolled`]).
pub fn diff(prev: Option<&Screen>, next: &Screen, scrolled: u32) -> ScreenUpdate {
    let base = prev.filter(|p| p.size == next.size && p.cells.len() == next.cells.len());
    let full = base.is_none();
    let rows = (0..next.size.rows as usize)
        .filter(|&r| base.is_none_or(|p| row(p, r) != row(next, r)))
        .map(|r| (r as u16, row(next, r).to_vec()))
        .collect();
    ScreenUpdate {
        size: next.size,
        cursor: next.cursor,
        cursor_visible: next.cursor_visible,
        app_cursor: next.app_cursor,
        alt_screen: next.alt_screen,
        bracketed_paste: next.bracketed_paste,
        display_offset: next.display_offset,
        full,
        rows,
        wrapped: next.wrapped.clone(),
        scrolled,
    }
}

fn blank() -> Cell {
    Cell {
        ch: ' ',
        zerowidth: Vec::new(),
        fg: palette::DEFAULT_FG,
        bg: palette::DEFAULT_BG,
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

/// Apply `update` to the mirrored screen. A `full` update replaces `base` (rows it omits are
/// blank); a partial one needs a base of the same size. On error `base` is left unchanged.
pub fn apply(base: &mut Option<Screen>, update: ScreenUpdate) -> Result<(), DiffError> {
    let cols = update.size.cols as usize;
    let nrows = update.size.rows;
    // Validate the declared size before allocating or touching `base`.
    if cols == 0 || nrows == 0 || cols * nrows as usize > MAX_CELLS {
        return Err(DiffError::SizeMismatch);
    }
    if update.wrapped.len() != nrows as usize {
        return Err(DiffError::SizeMismatch);
    }
    if !update.full {
        match base {
            None => return Err(DiffError::NoBase),
            Some(b) if b.size != update.size => return Err(DiffError::SizeMismatch),
            Some(_) => {}
        }
    }
    for (r, cells) in &update.rows {
        if *r >= nrows {
            return Err(DiffError::RowOutOfRange(*r));
        }
        if cells.len() != cols {
            return Err(DiffError::SizeMismatch);
        }
    }

    let screen = if update.full {
        base.insert(Screen {
            size: update.size,
            cells: vec![blank(); cols * nrows as usize],
            wrapped: Vec::new(),
            cursor: (0, 0),
            cursor_visible: false,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: false,
            display_offset: 0,
        })
    } else {
        base.as_mut().expect("checked above")
    };
    for (r, cells) in update.rows {
        let start = r as usize * cols;
        screen.cells[start..start + cols].clone_from_slice(&cells);
    }
    screen.wrapped = update.wrapped;
    screen.cursor = update.cursor;
    screen.cursor_visible = update.cursor_visible;
    screen.app_cursor = update.app_cursor;
    screen.alt_screen = update.alt_screen;
    screen.bracketed_paste = update.bracketed_paste;
    screen.display_offset = update.display_offset;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_size_matches_apply_limits() {
        let c = |cols, rows| clamp_size(Size { cols, rows });
        assert_eq!(c(0, 0), Size { cols: 2, rows: 1 });
        assert_eq!(c(80, 24), Size { cols: 80, rows: 24 });
        assert_eq!(
            c(5000, 5000),
            Size {
                cols: 1000,
                rows: 500
            }
        );
        assert_eq!(
            c(200, 9000),
            Size {
                cols: 200,
                rows: 2500
            }
        );
        assert_eq!(
            c(2, u16::MAX),
            Size {
                cols: 2,
                rows: u16::MAX
            }
        );
        for (cols, rows) in [(1000, 1000), (65535, 65535), (3, 60000)] {
            let s = c(cols, rows);
            assert!(s.cols as usize * s.rows as usize <= MAX_CELLS);
        }
    }

    fn blank() -> Cell {
        Cell {
            ch: ' ',
            zerowidth: Vec::new(),
            fg: palette::DEFAULT_FG,
            bg: palette::DEFAULT_BG,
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

    fn screen(cols: u16, rows: u16) -> Screen {
        Screen {
            size: Size { cols, rows },
            cells: vec![blank(); cols as usize * rows as usize],
            wrapped: vec![false; rows as usize],
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: false,
            display_offset: 0,
        }
    }

    fn set(s: &mut Screen, col: u16, row: u16, ch: char) {
        let i = row as usize * s.size.cols as usize + col as usize;
        s.cells[i].ch = ch;
    }

    #[test]
    fn diff_full_when_no_prev() {
        let s = screen(10, 4);
        let u = diff(None, &s, 0);
        assert!(u.full);
        assert_eq!(u.rows.len(), 4);
        assert!(u.rows.iter().enumerate().all(|(i, r)| r.0 as usize == i));
        assert!(u.rows.iter().all(|r| r.1.len() == 10));
    }

    #[test]
    fn diff_only_changed_rows() {
        let a = screen(10, 8);
        let mut b = a.clone();
        set(&mut b, 3, 5, 'x');
        let u = diff(Some(&a), &b, 0);
        assert!(!u.full);
        assert_eq!(u.rows.len(), 1);
        assert_eq!(u.rows[0].0, 5);
        assert_eq!(u.rows[0].1[3].ch, 'x');
    }

    #[test]
    fn diff_no_change_is_empty() {
        let a = screen(10, 8);
        let mut b = a.clone();
        b.cursor = (4, 2);
        b.app_cursor = true;
        b.display_offset = 3;
        let u = diff(Some(&a), &b, 7);
        assert!(!u.full);
        assert!(u.rows.is_empty());
        assert_eq!(u.scrolled, 7, "the count rides along");
        assert_eq!(u.cursor, (4, 2));
        assert!(u.app_cursor);
        assert_eq!(u.display_offset, 3);
    }

    #[test]
    fn diff_full_on_resize() {
        let a = screen(10, 8);
        let b = screen(12, 8);
        let u = diff(Some(&a), &b, 0);
        assert!(u.full);
        assert_eq!(u.size, Size { cols: 12, rows: 8 });
        assert_eq!(u.rows.len(), 8);
    }

    #[test]
    fn apply_reconstructs() {
        // Deterministic LCG so the "random" edits are reproducible.
        let mut seed: u32 = 0x2222;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % n
        };
        let a = screen(20, 10);
        let mut base = None;
        apply(&mut base, diff(None, &a, 0)).unwrap();
        assert_eq!(base.as_ref(), Some(&a));

        let mut prev = a;
        for _ in 0..3 {
            let mut b = prev.clone();
            for _ in 0..5 {
                let ch = char::from(b'a' + next(26) as u8);
                set(&mut b, next(20) as u16, next(10) as u16, ch);
            }
            b.cursor = (next(20) as u16, next(10) as u16);
            b.alt_screen = next(2) == 1;
            b.bracketed_paste = next(2) == 1;
            b.cursor_visible = next(2) == 1;
            apply(&mut base, diff(Some(&prev), &b, 0)).unwrap();
            assert_eq!(base.as_ref(), Some(&b));
            prev = b;
        }
    }

    #[test]
    fn diff_round_trip_keeps_wrapped() {
        let a = screen(10, 4);
        let mut b = a.clone();
        b.wrapped[1] = true;
        // Only the flag changes: no cell rows to send, but the flag must still arrive.
        let u = diff(Some(&a), &b, 0);
        assert!(u.rows.is_empty());
        let mut base = Some(a.clone());
        apply(&mut base, u).unwrap();
        assert_eq!(base.as_ref(), Some(&b));

        let mut fresh = None;
        apply(&mut fresh, diff(None, &b, 0)).unwrap();
        assert_eq!(fresh.as_ref(), Some(&b));

        let mut bad = diff(Some(&a), &b, 0);
        bad.wrapped.pop();
        assert_eq!(apply(&mut base, bad), Err(DiffError::SizeMismatch));
    }

    #[test]
    fn apply_rejects_oversized_grid() {
        let existing = screen(10, 4);
        let huge = |cols: u16, rows: u16| ScreenUpdate {
            size: Size { cols, rows },
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: false,
            display_offset: 0,
            full: true,
            rows: Vec::new(),
            wrapped: vec![false; rows as usize],
            scrolled: 0,
        };
        for u in [
            huge(u16::MAX, u16::MAX),
            huge(1001, 500),
            huge(0, 24),
            huge(80, 0),
        ] {
            let mut base = Some(existing.clone());
            assert_eq!(apply(&mut base, u), Err(DiffError::SizeMismatch));
            assert_eq!(base.as_ref(), Some(&existing), "base must be unchanged");
        }
        // Wrong wrapped length on a full update is rejected before allocating, too.
        let mut bad = huge(80, 24);
        bad.wrapped.pop();
        let mut base = None;
        assert_eq!(apply(&mut base, bad), Err(DiffError::SizeMismatch));
        assert!(base.is_none());
        // The limit itself is accepted.
        let mut base = None;
        apply(&mut base, huge(1000, 500)).unwrap();
        assert_eq!(base.unwrap().cells.len(), MAX_CELLS);
    }

    #[test]
    fn apply_partial_without_base_errors() {
        let a = screen(10, 4);
        let mut b = a.clone();
        set(&mut b, 0, 1, 'x');
        let mut base = None;
        assert_eq!(
            apply(&mut base, diff(Some(&a), &b, 0)),
            Err(DiffError::NoBase)
        );
        assert!(base.is_none());
    }

    #[test]
    fn apply_partial_size_mismatch_errors() {
        let a = screen(10, 4);
        let mut b = a.clone();
        set(&mut b, 0, 1, 'x');
        let u = diff(Some(&a), &b, 0);
        let mut base = Some(screen(11, 4));
        assert_eq!(apply(&mut base, u.clone()), Err(DiffError::SizeMismatch));

        let mut bad = u;
        bad.rows[0].0 = 9;
        let mut base = Some(a);
        assert_eq!(apply(&mut base, bad), Err(DiffError::RowOutOfRange(9)));
    }
}
