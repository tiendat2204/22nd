//! Terminal state export/import for handing a live session to another process.
//!
//! The payload (postcard) carries both grids with scrollback, the cursors, the mode bits that
//! programs set and the title. Not carried (healed by the resize nudge after a takeover): the
//! scroll region, OSC colour overrides, the kitty keyboard stack, tab stops and charsets.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};

use crate::engine::alacritty::{term_config, AlacrittyEngine, Dims};
use crate::engine::TermEngine;
use crate::session::EventProxy;

/// Largest grid a session runs, in cells. Mirrors `twenty2nd_proto::MAX_CELLS` (term does not
/// depend on proto); the two must stay equal.
pub const MAX_CELLS: usize = 500_000;

/// Widest grid a session runs, in columns.
pub const MAX_COLS: usize = 1000;

/// Soft size limit for an exported state: history is trimmed (oldest first) to fit.
pub const MAX_STATE_BYTES: usize = 8 * 1024 * 1024;

/// Cap for the untrimmed copy a handover keeps for rolling back in this process
/// (`Frozen::local_state`): a state that does not fit whole is not kept at all, so an upgrade
/// with several long, linked scrollbacks (each linked cell encodes its own copy of the URI)
/// cannot take the daemon out of memory before the new daemon has the PTYs.
pub const MAX_ROLLBACK_STATE_BYTES: usize = 4 * MAX_STATE_BYTES;

/// The alacritty_terminal build whose `Grid`/`Cell` layout the payload uses. Must match
/// Cargo.lock (a unit test checks), so a dependency bump reads as a mismatch, not garbage.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
const ALACRITTY: &str = "alacritty_terminal 0.26.0";

/// Version of the payload; `import` rejects any other.
pub const STATE_VERSION: u32 = 1;

/// A cursor without its charsets (not serializable; programs that use them re-select).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
#[derive(Serialize, Deserialize)]
struct CursorState {
    line: i32,
    col: usize,
    /// The pen: colours and attributes the next printed cell gets.
    template: Cell,
    input_needs_wrap: bool,
}

#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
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

/// `version` and `alacritty` must stay the first fields: `import` checks them alone before
/// decoding the rest.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
#[derive(Serialize, Deserialize)]
struct Payload {
    version: u32,
    /// [`ALACRITTY`] of the exporting build: the grid layout below is alacritty's.
    alacritty: String,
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

/// [`export_within`] with the [`MAX_STATE_BYTES`] budget.
#[cfg(test)]
pub(crate) fn export<T>(term: &mut Term<T>, title: Option<&str>) -> anyhow::Result<Vec<u8>> {
    export_within(term, title, Some(MAX_STATE_BYTES)).map(|(bytes, _)| bytes)
}

/// The payload for `term`: copies of its grids, cursors and modes. Leaves `term` as it was
/// (it briefly swaps screens to reach the inactive grid, which alacritty keeps private).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
fn payload<T>(term: &mut Term<T>, title: Option<&str>) -> Payload {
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
    Payload {
        version: STATE_VERSION,
        alacritty: ALACRITTY.to_owned(),
        cols: cols as u32,
        rows: rows as u32,
        cursor: CursorState::from(&active.cursor),
        saved_cursor: CursorState::from(&active.saved_cursor),
        primary_cursor: alt.as_ref().map(|_| CursorState::from(&primary.cursor)),
        mode_bits: mode.bits(),
        title: title.map(str::to_owned),
        primary,
        alt,
    }
}

/// The whole state, nothing dropped, but only if it encodes to at most `cap` bytes (`None`
/// past it). It is measured before it is encoded, so no buffer over `cap` is allocated.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn export_whole<T>(
    term: &mut Term<T>,
    title: Option<&str>,
    cap: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let payload = payload(term, title);
    let size =
        postcard::experimental::serialized_size(&payload).context("measure terminal state")?;
    if size > cap {
        return Ok(None);
    }
    postcard::to_stdvec(&payload)
        .context("encode terminal state")
        .map(Some)
}

/// Serialize `term`'s grids, cursors and modes. Leaves `term` as it was (it briefly swaps
/// screens to reach the inactive grid, which alacritty keeps private). Also says whether
/// anything had to be dropped to fit `budget`.
///
/// With a `budget` (`None`: keep everything) the result aims to stay under it: the oldest
/// scrollback of the copy is dropped until it fits; with no scrollback left, cell extras
/// (hyperlinks, combining marks, underline colours) are dropped. Then it is returned as is (a
/// 1000x500 grid in both screens can exceed [`MAX_STATE_BYTES`]); export never fails for size.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn export_within<T>(
    term: &mut Term<T>,
    title: Option<&str>,
    budget: Option<usize>,
) -> anyhow::Result<(Vec<u8>, bool)> {
    let mut payload = payload(term, title);
    let mut trimmed = false;
    loop {
        // Measured first, encoded only once it fits (or nothing is left to drop): the encoding
        // can be far larger than the grids it comes from (see below), so with a budget no
        // buffer bigger than that budget is allocated while trimming.
        let size =
            postcard::experimental::serialized_size(&payload).context("measure terminal state")?;
        let history = payload.primary.history_size();
        let encode = |payload: &Payload| {
            postcard::to_stdvec(payload)
                .context("encode terminal state")
                .map(|bytes| (bytes, trimmed))
        };
        let Some(budget) = budget.filter(|&b| size > b) else {
            return encode(&payload);
        };
        if history == 0 {
            // No history left to drop, yet over budget: cell extras are what can still be
            // unbounded (each linked cell serializes its own copy of an OSC 8 URI of any
            // length; combining marks pile up per cell). Drop them, keep the text. Without
            // extras the state is bounded by the grid caps; a frame the daemon still cannot
            // send is handed over blank there (see `hand_over`).
            let stripped =
                strip_extras(&mut payload.primary) | payload.alt.as_mut().is_some_and(strip_extras);
            if !stripped {
                return encode(&payload);
            }
            trimmed = true;
            continue;
        }
        // Scale history to the budget (with 10% slack), and at least halve it.
        let scaled = (history as u128 * budget as u128 * 9 / 10 / size as u128) as usize;
        payload.primary.update_history(scaled.min(history / 2));
        trimmed = true;
    }
}

/// Clear every cell's extras (hyperlink, combining marks, underline colour) in `grid`,
/// history included. `true` when any cell had some.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
fn strip_extras(grid: &mut Grid<Cell>) -> bool {
    let (cols, rows, history) = (grid.columns(), grid.screen_lines(), grid.history_size());
    let mut any = false;
    for line in -(history as i32)..rows as i32 {
        for col in 0..cols {
            any |= grid[Line(line)][Column(col)].extra.take().is_some();
        }
    }
    any
}

/// Escape sequences that put a fresh `Term` into the modes in `mode` (relative to the
/// defaults `Term::new` starts with).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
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

#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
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
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn import<T: EventListener>(
    bytes: &[u8],
    listener: T,
) -> anyhow::Result<(Term<T>, Option<String>)> {
    let (version, _) = postcard::take_from_bytes::<u32>(bytes).context("terminal state version")?;
    if version != STATE_VERSION {
        bail!("unsupported terminal state version {version} (expected {STATE_VERSION})");
    }
    let (_, rest) = postcard::take_from_bytes::<u32>(bytes).context("terminal state version")?;
    let (layout, _) = postcard::take_from_bytes::<String>(rest).context("terminal state layout")?;
    if layout != ALACRITTY {
        bail!("terminal state from {layout}, this build uses {ALACRITTY}");
    }
    let mut p: Payload = postcard::from_bytes(bytes).context("decode terminal state")?;
    let (cols, rows) = (p.cols as usize, p.rows as usize);
    if cols < 2 || rows < 1 || cols > MAX_COLS || cols * rows > MAX_CELLS {
        bail!("terminal state: invalid size {cols}x{rows}");
    }
    check_grid(&p.primary, cols, rows, "primary")?;
    if let Some(alt) = &p.alt {
        check_grid(alt, cols, rows, "alternate")?;
    }
    let mode = TermMode::from_bits_truncate(p.mode_bits);
    // The payload must not dictate memory: scrollback limits come from our config.
    let config = term_config();
    p.primary.update_history(config.scrolling_history);
    if let Some(alt) = p.alt.as_mut() {
        alt.update_history(0);
    }

    let mut term = Term::new(config, &Dims { cols, rows }, listener);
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

/// [`import`] as a session's engine: the rows-scrolled count starts at the restored history.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn import_engine(
    bytes: &[u8],
    sink: EventProxy,
) -> anyhow::Result<(Box<dyn TermEngine>, Option<String>)> {
    let (term, title) = import(bytes, sink)?;
    let history = term.grid().history_size() as u64;
    Ok((Box::new(AlacrittyEngine::from_term(term, history)), title))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;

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
        // cols follows the version and layout header: claim 21 columns for a 20-column grid.
        let at = postcard::to_stdvec(&STATE_VERSION).expect("encode").len()
            + postcard::to_stdvec(ALACRITTY).expect("encode").len();
        assert_eq!(bytes[at], 20);
        bytes[at] = 21;
        let err = import(&bytes, VoidListener).err().expect("must fail");
        assert!(format!("{err:#}").contains("grid"), "{err:#}");
    }

    #[test]
    fn wide_full_history_state_fits_budget() {
        let mut term = Term::new(
            Config::default(),
            &Dims {
                cols: 250,
                rows: 24,
            },
            VoidListener,
        );
        let mut parser = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        let mut out = Vec::new();
        for i in 0..10_000u32 {
            out.clear();
            let text: String = (0..240)
                .map(|j| char::from(b'a' + ((i + j) % 26) as u8))
                .collect();
            out.extend_from_slice(
                format!(
                    "\x1b[38;2;{};80;{}m{i:05}{text}\r\n",
                    i % 256,
                    (i * 7) % 256
                )
                .as_bytes(),
            );
            parser.advance(&mut term, &out);
        }
        assert!(term.grid().history_size() >= 9_000);
        let bytes = export(&mut term, None).expect("export");
        assert!(bytes.len() <= MAX_STATE_BYTES, "{} bytes", bytes.len());
        let (back, _) = import(&bytes, VoidListener).expect("import");
        // The newest output survives; only the oldest history was dropped.
        let last = back.grid().screen_lines() as i32 - 2;
        let line: String = (0..5)
            .map(|c| back.grid()[Line(last)][Column(c)].c)
            .collect();
        assert_eq!(line, "09999");
        assert!(back.grid().history_size() > 0);
    }

    /// Daemon audit item 8 (ruling B2): trimming history alone cannot bound the state. Every
    /// cell of a hyperlink carries its own copy of the URI when serialized (OSC 8 has no length
    /// limit), so a screen of linked text with no history at all could exceed the 16 MiB frame
    /// and be handed over blank. Past the history, export drops cell extras (links, combining
    /// marks, underline colours) and keeps the text.
    #[test]
    fn linked_screen_without_history_fits_budget() {
        let mut term = Term::new(
            Config::default(),
            &Dims {
                cols: 100,
                rows: 30,
            },
            VoidListener,
        );
        let uri = format!("https://example.invalid/{}", "x".repeat(10_000));
        let mut out = format!("\x1b]8;;{uri}\x1b\\").into_bytes();
        for row in 0..30 {
            let text: String = (0..99)
                .map(|c| char::from(b'a' + ((row + c) % 26) as u8))
                .collect();
            out.extend_from_slice(text.as_bytes());
            if row < 29 {
                out.extend_from_slice(b"\r\n");
            }
        }
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut term, &out);
        assert_eq!(term.grid().history_size(), 0);
        let bytes = export(&mut term, None).expect("export");
        assert!(bytes.len() <= MAX_STATE_BYTES, "{} bytes", bytes.len());
        let (back, _) = import(&bytes, VoidListener).expect("import");
        assert_eq!(back.grid()[Line(0)][Column(0)].c, 'a');
        assert_eq!(
            back.grid()[Line(29)][Column(98)].c,
            char::from(b'a' + ((29 + 98) % 26) as u8)
        );
    }

    /// The rollback copy of a handover: whole, or not at all past its cap.
    #[test]
    fn export_whole_keeps_everything_or_nothing() {
        let mut term = term_after(&b"line\r\n".repeat(300));
        let full = export_whole(&mut term, None, MAX_ROLLBACK_STATE_BYTES)
            .expect("export")
            .expect("fits");
        let (back, _) = import(&full, VoidListener).expect("import");
        assert_eq!(back.grid().history_size(), term.grid().history_size());
        let none = export_whole(&mut term, None, full.len() - 1).expect("export");
        assert!(none.is_none(), "a state over the cap is not kept");
    }

    #[test]
    fn small_state_keeps_full_history() {
        let mut term = term_after(&b"line\r\n".repeat(300));
        let history = term.grid().history_size();
        let bytes = export(&mut term, None).expect("export");
        let (back, _) = import(&bytes, VoidListener).expect("import");
        assert_eq!(back.grid().history_size(), history);
    }

    #[test]
    fn header_names_the_alacritty_version_in_cargo_lock() {
        let lock =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"))
                .expect("Cargo.lock");
        let block = lock
            .split("[[package]]")
            .find(|b| b.contains("name = \"alacritty_terminal\""))
            .expect("alacritty_terminal in Cargo.lock");
        let version = block
            .lines()
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("version line");
        assert_eq!(ALACRITTY, format!("alacritty_terminal {version}"));
    }

    #[test]
    fn rejects_other_alacritty_layout() {
        let mut term = term_after(b"x");
        let bytes = export(&mut term, None).expect("export");
        let (_, rest) = postcard::take_from_bytes::<u32>(&bytes).expect("version");
        let (_, rest) = postcard::take_from_bytes::<String>(rest).expect("layout");
        let mut forged = postcard::to_stdvec(&STATE_VERSION).expect("encode");
        forged.extend(postcard::to_stdvec("alacritty_terminal 0.0.1").expect("encode"));
        forged.extend_from_slice(rest);
        let err = import(&forged, VoidListener).err().expect("must fail");
        assert!(
            format!("{err:#}").contains("alacritty_terminal 0.0.1"),
            "{err:#}"
        );
    }
}
