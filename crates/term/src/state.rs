//! Terminal state export/import for handing a live session to another process.
//!
//! The payload (postcard) carries both grids with scrollback, the cursors, the mode bits that
//! programs set and the title. Not carried (healed by the resize nudge after a takeover): the
//! scroll region, OSC colour overrides, the kitty keyboard stack, tab stops and charsets.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};

use crate::session::Dims;

/// Largest grid a session runs, in cells. Mirrors `twenty2nd_proto::MAX_CELLS` (term does not
/// depend on proto); the two must stay equal.
pub const MAX_CELLS: usize = 500_000;

/// Widest grid a session runs, in columns.
pub const MAX_COLS: usize = 1000;

/// Version of the payload; `import` rejects any other.
pub const STATE_VERSION: u32 = 1;

/// A cursor without its charsets (not serializable; programs that use them re-select).
#[derive(Serialize, Deserialize)]
struct CursorState {
    line: i32,
    col: usize,
    /// The pen: colours and attributes the next printed cell gets.
    template: Cell,
    input_needs_wrap: bool,
}

impl CursorState {
    fn from(c: &Cursor<Cell>) -> CursorState {
        CursorState {
            line: c.point.line.0,
            col: c.point.column.0,
            template: c.template.clone(),
            input_needs_wrap: c.input_needs_wrap,
        }
    }

    /// Writes this cursor into `c`, clamped to a `rows` x `cols` grid.
    fn apply(self, c: &mut Cursor<Cell>, rows: usize, cols: usize) {
        c.point = Point::new(
            Line(self.line.clamp(0, rows as i32 - 1)),
            Column(self.col.min(cols - 1)),
        );
        c.template = self.template;
        c.input_needs_wrap = self.input_needs_wrap;
    }
}

/// `version` must stay the first field: `import` reads it alone before decoding the rest.
#[derive(Serialize, Deserialize)]
struct Payload {
    version: u32,
    cols: u32,
    rows: u32,
    primary: Grid<Cell>,
    alt: Option<Grid<Cell>>,
    /// Cursor and saved cursor of the active grid (`alt` when present).
    cursor: CursorState,
    saved_cursor: CursorState,
    /// The primary grid's cursor while the alternate screen is active.
    primary_cursor: Option<CursorState>,
    mode_bits: u32,
    title: Option<String>,
}

/// Serialize `term`'s grids, cursors and modes. Leaves `term` as it was (it briefly swaps
/// screens to reach the inactive grid, which alacritty keeps private).
pub(crate) fn export<T>(term: &mut Term<T>, title: Option<&str>) -> anyhow::Result<Vec<u8>> {
    let mode = *term.mode();
    let cols = term.grid().columns();
    let rows = term.grid().screen_lines();
    let (primary, alt) = if mode.contains(TermMode::ALT_SCREEN) {
        let alt = term.grid().clone();
        term.swap_alt();
        let primary = term.grid().clone();
        term.swap_alt();
        *term.grid_mut() = alt.clone();
        (primary, Some(alt))
    } else {
        (term.grid().clone(), None)
    };
    let active = alt.as_ref().unwrap_or(&primary);
    let payload = Payload {
        version: STATE_VERSION,
        cols: cols as u32,
        rows: rows as u32,
        cursor: CursorState::from(&active.cursor),
        saved_cursor: CursorState::from(&active.saved_cursor),
        primary_cursor: alt.as_ref().map(|_| CursorState::from(&primary.cursor)),
        mode_bits: mode.bits(),
        title: title.map(str::to_owned),
        primary,
        alt,
    };
    postcard::to_stdvec(&payload).context("encode terminal state")
}

/// Escape sequences that put a fresh `Term` into the modes in `mode` (relative to the
/// defaults `Term::new` starts with).
fn replay(mode: TermMode) -> Vec<u8> {
    let table: [(TermMode, bool, &[u8]); 14] = [
        (TermMode::SHOW_CURSOR, false, b"\x1b[?25l"),
        (TermMode::APP_CURSOR, true, b"\x1b[?1h"),
        (TermMode::APP_KEYPAD, true, b"\x1b="),
        (TermMode::BRACKETED_PASTE, true, b"\x1b[?2004h"),
        (TermMode::FOCUS_IN_OUT, true, b"\x1b[?1004h"),
        (TermMode::MOUSE_REPORT_CLICK, true, b"\x1b[?1000h"),
        (TermMode::MOUSE_DRAG, true, b"\x1b[?1002h"),
        (TermMode::MOUSE_MOTION, true, b"\x1b[?1003h"),
        (TermMode::SGR_MOUSE, true, b"\x1b[?1006h"),
        (TermMode::UTF8_MOUSE, true, b"\x1b[?1005h"),
        (TermMode::ALTERNATE_SCROLL, false, b"\x1b[?1007l"),
        (TermMode::LINE_WRAP, false, b"\x1b[?7l"),
        (TermMode::INSERT, true, b"\x1b[4h"),
        (TermMode::ORIGIN, true, b"\x1b[?6h"),
    ];
    let mut out = Vec::new();
    for (flag, when_set, seq) in table {
        if mode.contains(flag) == when_set {
            out.extend_from_slice(seq);
        }
    }
    out
}

fn check_grid(grid: &Grid<Cell>, cols: usize, rows: usize, which: &str) -> anyhow::Result<()> {
    if grid.columns() != cols || grid.screen_lines() != rows {
        bail!(
            "terminal state: {which} grid is {}x{}, expected {cols}x{rows}",
            grid.columns(),
            grid.screen_lines()
        );
    }
    Ok(())
}

/// Rebuild a `Term` from `export`'s bytes. Returns the term and the saved title.
pub(crate) fn import<T: EventListener>(
    bytes: &[u8],
    listener: T,
) -> anyhow::Result<(Term<T>, Option<String>)> {
    let (version, _) = postcard::take_from_bytes::<u32>(bytes).context("terminal state version")?;
    if version != STATE_VERSION {
        bail!("unsupported terminal state version {version} (expected {STATE_VERSION})");
    }
    let p: Payload = postcard::from_bytes(bytes).context("decode terminal state")?;
    let (cols, rows) = (p.cols as usize, p.rows as usize);
    if cols < 2 || rows < 1 || cols > MAX_COLS || cols * rows > MAX_CELLS {
        bail!("terminal state: invalid size {cols}x{rows}");
    }
    check_grid(&p.primary, cols, rows, "primary")?;
    if let Some(alt) = &p.alt {
        check_grid(alt, cols, rows, "alternate")?;
    }
    let mode = TermMode::from_bits_truncate(p.mode_bits);

    let mut term = Term::new(Config::default(), &Dims { cols, rows }, listener);
    *term.grid_mut() = p.primary;
    if let Some(alt) = p.alt {
        if let Some(c) = p.primary_cursor {
            // `swap_alt` copies this into the primary's saved cursor, as entering the
            // alternate screen did originally.
            c.apply(&mut term.grid_mut().cursor, rows, cols);
        }
        term.swap_alt();
        *term.grid_mut() = alt;
    }

    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, &replay(mode));

    // Cursors last: replaying ORIGIN homes the cursor.
    let grid = term.grid_mut();
    p.cursor.apply(&mut grid.cursor, rows, cols);
    p.saved_cursor.apply(&mut grid.saved_cursor, rows, cols);
    Ok((term, p.title))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;

    use super::*;

    fn term_after(bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &Dims { cols: 20, rows: 5 }, VoidListener);
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut term, bytes);
        term
    }

    #[test]
    fn modes_and_pen_round_trip() {
        let mut term = term_after(
            b"\x1b[?25l\x1b[?1h\x1b=\x1b[?1004h\x1b[?1002h\x1b[?1006h\x1b[?1007l\x1b[?7l\x1b[4h\
              \x1b[3;4r\x1b[2;7H\x1b[31;1m",
        );
        let bytes = export(&mut term, None).expect("export");
        let (back, title) = import(&bytes, VoidListener).expect("import");
        assert_eq!(title, None);
        assert_eq!(back.mode(), term.mode());
        assert_eq!(back.grid().cursor.point, term.grid().cursor.point);
        assert_eq!(back.grid().cursor.template, term.grid().cursor.template);
    }

    #[test]
    fn export_leaves_alt_screen_term_unchanged() {
        let mut term = term_after(b"base\x1b[?1049h\x1b[HALT");
        let point = term.grid().cursor.point;
        export(&mut term, None).expect("export");
        assert!(term.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(term.grid().cursor.point, point);
        assert_eq!(term.grid()[Line(0)][Column(0)].c, 'A');
    }

    #[test]
    fn rejects_mismatched_grid() {
        let mut term = term_after(b"x");
        let mut bytes = export(&mut term, None).expect("export");
        // cols is the second varint: claim 21 columns for a 20-column grid.
        assert_eq!(bytes[1], 20);
        bytes[1] = 21;
        let err = import(&bytes, VoidListener).err().expect("must fail");
        assert!(format!("{err:#}").contains("grid"), "{err:#}");
    }
}
