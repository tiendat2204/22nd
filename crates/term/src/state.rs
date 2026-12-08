//! Terminal state export/import for handing a live session to another process.
//!
//! The state (postcard) is an [`Envelope`] ([`STATE_VERSION`] 2): the version, the tag of the
//! engine that wrote it ([`EngineKind::tag`]) and that engine's own bytes. `import` dispatches
//! on the tag to an engine this build has, and still reads a bare version 1 payload (the
//! alacritty payload below, as a v3 handoff sends it).
//!
//! The alacritty payload carries both grids with scrollback, the cursors, the mode bits that
//! programs set and the title. Not carried (healed by the resize nudge after a takeover): the
//! scroll region, OSC colour overrides, the kitty keyboard stack, tab stops and charsets. The
//! Ghostty bytes are a libghostty-vt snapshot plus the title (`engine/ghostty/state.rs`).

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};

use crate::engine::alacritty::{term_config, AlacrittyEngine, Dims};
use crate::engine::{EngineKind, TermEngine};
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

/// Version of the state format: 2 is the engine-tagged [`Envelope`]. `import` also reads
/// [`V1_VERSION`] (a bare alacritty payload) and rejects any other.
pub const STATE_VERSION: u32 = 2;

/// Version of the alacritty payload, also the whole state format before the envelope.
pub const V1_VERSION: u32 = 1;

/// The state: which engine wrote it, and that engine's own bytes (for alacritty exactly a
/// version 1 payload). `version` must stay the first field: `import` reads it alone first.
#[derive(Serialize, Deserialize)]
struct Envelope<'a> {
    version: u32,
    /// [`EngineKind::tag`] of the writer.
    engine: &'a str,
    bytes: &'a [u8],
}

/// Bytes postcard uses for `n` as a varint (a length prefix).
pub(crate) fn varint_len(n: usize) -> usize {
    let mut n = n as u64;
    let mut len = 1;
    while n >= 0x80 {
        n >>= 7;
        len += 1;
    }
    len
}

/// Bytes an envelope tagged `tag` adds around inner bytes of at most `max` bytes.
fn overhead(tag: &str, max: usize) -> usize {
    // version (one byte for 2), the tag with its length, the inner bytes' length.
    varint_len(STATE_VERSION as usize) + varint_len(tag.len()) + tag.len() + varint_len(max)
}

/// `inner` (bytes of the engine tagged `tag`) in an envelope.
fn wrap(tag: &str, inner: &[u8]) -> anyhow::Result<Vec<u8>> {
    postcard::to_stdvec(&Envelope {
        version: STATE_VERSION,
        engine: tag,
        bytes: inner,
    })
    .context("encode terminal state envelope")
}

/// The state of `engine` in an envelope, trimmed to fit `budget` (`None`: keep everything);
/// also says whether anything was dropped. The budget bounds the whole envelope; like the
/// engines' own export it is a target, not a failure (see [`export_v1_within`]).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn export_within(
    engine: &mut dyn TermEngine,
    title: Option<&str>,
    budget: Option<usize>,
) -> anyhow::Result<(Vec<u8>, bool)> {
    let tag = engine.kind().tag();
    let inner_budget = budget.map(|b| b.saturating_sub(overhead(tag, b)));
    let (inner, trimmed) = engine.export_within(title, inner_budget)?;
    Ok((wrap(tag, &inner)?, trimmed))
}

/// The whole state of `engine` in an envelope, if that is at most `cap` bytes (`None` past
/// it, without encoding more than `cap` allows).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn export_whole(
    engine: &mut dyn TermEngine,
    title: Option<&str>,
    cap: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let tag = engine.kind().tag();
    let Some(inner_cap) = cap.checked_sub(overhead(tag, cap)) else {
        return Ok(None);
    };
    match engine.export_whole(title, inner_cap)? {
        Some(inner) => wrap(tag, &inner).map(Some),
        None => Ok(None),
    }
}

/// The version a state starts with.
fn version_of(state: &[u8]) -> Option<u32> {
    postcard::take_from_bytes::<u32>(state).ok().map(|(v, _)| v)
}

/// The envelope of a version 2 state.
fn envelope_of(state: &[u8]) -> Option<Envelope<'_>> {
    (version_of(state)? == STATE_VERSION)
        .then(|| postcard::from_bytes(state).ok())
        .flatten()
}

/// Which engine wrote `state`: a version 1 payload is alacritty's; an envelope names its
/// engine (`None` for a tag no build of this version knows, such as another libghostty-vt).
/// Says nothing about whether this build can run that engine ([`EngineKind::available`]).
pub fn engine_of(state: &[u8]) -> Option<EngineKind> {
    match version_of(state)? {
        V1_VERSION => Some(EngineKind::Alacritty),
        STATE_VERSION => {
            let env = envelope_of(state)?;
            [EngineKind::Alacritty, EngineKind::Ghostty]
                .into_iter()
                .find(|k| k.tag() == env.engine)
        }
        _ => None,
    }
}

/// `state` as a version 1 payload, for a peer that reads only that (handoff 3): an
/// alacritty envelope gives its inner bytes, a version 1 payload itself; anything else
/// (a Ghostty state, an unknown tag or version, nothing) gives empty bytes, which the peer
/// restores as a blank screen.
pub fn legacy_v1(envelope: &[u8]) -> Vec<u8> {
    match version_of(envelope) {
        Some(V1_VERSION) => envelope.to_vec(),
        Some(STATE_VERSION) => envelope_of(envelope)
            .filter(|env| env.engine == EngineKind::Alacritty.tag())
            .map(|env| env.bytes.to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `state` holds no screen: empty, or an envelope with no inner bytes (a state the sender
/// could not fit; the engine tag is still worth keeping). The adopter starts blank, with no
/// restore error.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn is_blank(state: &[u8]) -> bool {
    state.is_empty() || envelope_of(state).is_some_and(|env| env.bytes.is_empty())
}

/// A state with no screen that still names its engine: the adopter starts a blank terminal on
/// `kind` (when it has that engine) with no restore error. For a state that could not be made
/// or sent.
pub fn blank_state(kind: EngineKind) -> Vec<u8> {
    // Encoding a tag and no bytes cannot fail; empty bytes are blank too (on alacritty).
    wrap(kind.tag(), &[]).unwrap_or_default()
}

/// What a freeze hands over for one session's screen (see `Session::freeze`).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) struct Handover {
    /// The state for the adopter, within [`MAX_STATE_BYTES`] (a target; see
    /// [`export_within`]).
    pub(crate) state: Vec<u8>,
    /// The untrimmed state for a rollback in this process, when `state` had to drop history
    /// and the whole one fits [`MAX_ROLLBACK_STATE_BYTES`].
    pub(crate) local_state: Option<Vec<u8>>,
    /// Why `state` is [`blank_state`] although the session had a screen. Names what failed,
    /// never any state bytes.
    pub(crate) error: Option<String>,
}

/// The states a freeze hands over for `engine`. An export that fails hands over
/// [`blank_state`] of the engine (blank screen, same engine, child kept) and says why.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn handover(engine: &mut dyn TermEngine, title: Option<&str>) -> Handover {
    match export_within(engine, title, Some(MAX_STATE_BYTES)) {
        Ok((state, true)) => {
            // Only a rollback copy: without it a rollback restores the trimmed state.
            let full = export_whole(engine, title, MAX_ROLLBACK_STATE_BYTES);
            Handover {
                state,
                local_state: full.ok().flatten(),
                error: None,
            }
        }
        Ok((state, false)) => Handover {
            state,
            local_state: None,
            error: None,
        },
        Err(e) => Handover {
            state: blank_state(engine.kind()),
            local_state: None,
            error: Some(format!("{e:#}")),
        },
    }
}

/// The tags of the engines this build runs, for errors.
fn available_tags() -> String {
    [EngineKind::Alacritty, EngineKind::Ghostty]
        .into_iter()
        .filter(|k| k.available())
        .map(EngineKind::tag)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rebuild an engine from a state: a version 1 payload (alacritty), or an envelope whose tag
/// is an engine this build has. Returns the engine and the saved title. An envelope from any
/// other engine fails with `terminal state from {tag}, this build runs {tags}`.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn import(
    bytes: &[u8],
    sink: EventProxy,
) -> anyhow::Result<(Box<dyn TermEngine>, Option<String>)> {
    let (version, _) = postcard::take_from_bytes::<u32>(bytes).context("terminal state version")?;
    match version {
        V1_VERSION => import_alacritty(bytes, sink),
        STATE_VERSION => {
            let env: Envelope<'_> =
                postcard::from_bytes(bytes).context("decode terminal state envelope")?;
            if env.engine == EngineKind::Alacritty.tag() {
                return import_alacritty(env.bytes, sink);
            }
            #[cfg(all(feature = "ghostty", target_os = "macos"))]
            if env.engine == EngineKind::Ghostty.tag() {
                let (engine, title) = crate::engine::ghostty::state::import(env.bytes, sink)
                    .with_context(|| format!("terminal state from {}", env.engine))?;
                return Ok((Box::new(engine), title));
            }
            bail!(
                "terminal state from {}, this build runs {}",
                env.engine,
                available_tags()
            )
        }
        _ => bail!(
            "unsupported terminal state version {version} (expected {V1_VERSION} or \
             {STATE_VERSION})"
        ),
    }
}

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

/// The alacritty payload (version 1). `version` and `alacritty` must stay the first fields:
/// `import_v1` checks them alone before decoding the rest.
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

/// [`export_v1_within`] with the [`MAX_STATE_BYTES`] budget.
#[cfg(test)]
pub(crate) fn export_v1<T>(term: &mut Term<T>, title: Option<&str>) -> anyhow::Result<Vec<u8>> {
    export_v1_within(term, title, Some(MAX_STATE_BYTES)).map(|(bytes, _)| bytes)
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
        version: V1_VERSION,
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
pub(crate) fn export_v1_whole<T>(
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
pub(crate) fn export_v1_within<T>(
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

/// Rebuild a `Term` from an alacritty payload (version 1). Returns the term, the saved title
/// and the primary screen's history size (also when the alternate screen is active, whose grid
/// has none).
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
pub(crate) fn import_v1<T: EventListener>(
    bytes: &[u8],
    listener: T,
) -> anyhow::Result<(Term<T>, Option<String>, u64)> {
    let (version, _) = postcard::take_from_bytes::<u32>(bytes).context("terminal state version")?;
    if version != V1_VERSION {
        bail!("unsupported alacritty state version {version} (expected {V1_VERSION})");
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
    let history = p.primary.history_size() as u64;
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
    Ok((term, p.title, history))
}

/// [`import_v1`] as a session's engine: the rows-scrolled count starts at the restored
/// primary history.
#[cfg_attr(not(unix), allow(dead_code))] // handoff only (Unix)
fn import_alacritty(
    bytes: &[u8],
    sink: EventProxy,
) -> anyhow::Result<(Box<dyn TermEngine>, Option<String>)> {
    let (term, title, history) = import_v1(bytes, sink)?;
    Ok((Box::new(AlacrittyEngine::from_term(term, history)), title))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;

    use super::*;
    use crate::engine::conformance::test_sink;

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
        let bytes = export_v1(&mut term, None).expect("export");
        let (back, title, _) = import_v1(&bytes, VoidListener).expect("import");
        assert_eq!(title, None);
        assert_eq!(back.mode(), term.mode());
        assert_eq!(back.grid().cursor.point, term.grid().cursor.point);
        assert_eq!(back.grid().cursor.template, term.grid().cursor.template);
    }

    #[test]
    fn export_leaves_alt_screen_term_unchanged() {
        let mut term = term_after(b"base\x1b[?1049h\x1b[HALT");
        let point = term.grid().cursor.point;
        export_v1(&mut term, None).expect("export");
        assert!(term.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(term.grid().cursor.point, point);
        assert_eq!(term.grid()[Line(0)][Column(0)].c, 'A');
    }

    #[test]
    fn rejects_mismatched_grid() {
        let mut term = term_after(b"x");
        let mut bytes = export_v1(&mut term, None).expect("export");
        // cols follows the version and layout header: claim 21 columns for a 20-column grid.
        let at = postcard::to_stdvec(&V1_VERSION).expect("encode").len()
            + postcard::to_stdvec(ALACRITTY).expect("encode").len();
        assert_eq!(bytes[at], 20);
        bytes[at] = 21;
        let err = import_v1(&bytes, VoidListener).err().expect("must fail");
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
        let bytes = export_v1(&mut term, None).expect("export");
        assert!(bytes.len() <= MAX_STATE_BYTES, "{} bytes", bytes.len());
        let (back, _, _) = import_v1(&bytes, VoidListener).expect("import");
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
        let bytes = export_v1(&mut term, None).expect("export");
        assert!(bytes.len() <= MAX_STATE_BYTES, "{} bytes", bytes.len());
        let (back, _, _) = import_v1(&bytes, VoidListener).expect("import");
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
        let full = export_v1_whole(&mut term, None, MAX_ROLLBACK_STATE_BYTES)
            .expect("export")
            .expect("fits");
        let (back, _, _) = import_v1(&full, VoidListener).expect("import");
        assert_eq!(back.grid().history_size(), term.grid().history_size());
        let none = export_v1_whole(&mut term, None, full.len() - 1).expect("export");
        assert!(none.is_none(), "a state over the cap is not kept");
    }

    #[test]
    fn small_state_keeps_full_history() {
        let mut term = term_after(&b"line\r\n".repeat(300));
        let history = term.grid().history_size();
        let bytes = export_v1(&mut term, None).expect("export");
        let (back, _, _) = import_v1(&bytes, VoidListener).expect("import");
        assert_eq!(back.grid().history_size(), history);
    }

    /// The tag in the envelope and the layout name inside its v1 payload both name the
    /// alacritty_terminal of Cargo.lock.
    #[test]
    fn header_names_the_alacritty_version_in_cargo_lock() {
        // Cargo sets the manifest dir at run time too: `env!` would bake in the checkout this
        // binary was built in, which is gone once a reused target dir outlives it.
        let manifest = std::env::var("CARGO_MANIFEST_DIR")
            .unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_owned());
        let lock =
            std::fs::read_to_string(format!("{manifest}/../../Cargo.lock")).expect("Cargo.lock");
        let block = lock
            .split("[[package]]")
            .find(|b| b.contains("name = \"alacritty_terminal\""))
            .expect("alacritty_terminal in Cargo.lock");
        let version = block
            .lines()
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("version line");
        let want = format!("alacritty_terminal {version}");
        assert_eq!(ALACRITTY, want);
        let mut e = alacritty_engine(b"x");
        let (state, _) = export_within(&mut e, None, None).expect("export");
        let env = envelope(&state);
        assert_eq!(env.engine, want);
        // The v1 layout name follows the payload's version, at the start of the inner bytes.
        let (version, rest) = postcard::take_from_bytes::<u32>(env.bytes).expect("version");
        assert_eq!(version, V1_VERSION);
        let (layout, _) = postcard::take_from_bytes::<String>(rest).expect("layout");
        assert_eq!(layout, want);
    }

    #[test]
    fn blank_state_is_blank_and_names_its_engine() {
        for kind in [EngineKind::Alacritty, EngineKind::Ghostty] {
            let state = blank_state(kind);
            assert!(is_blank(&state));
            assert_eq!(engine_of(&state), Some(kind));
            let env = envelope(&state);
            assert_eq!((env.version, env.bytes), (STATE_VERSION, &[][..]));
        }
        assert!(legacy_v1(&blank_state(EngineKind::Alacritty)).is_empty());
    }

    /// An engine whose export always fails (a Ghostty snapshot can: see
    /// `engine/ghostty/state.rs`); everything else is alacritty's.
    struct FailingExport(AlacrittyEngine, EngineKind);

    impl TermEngine for FailingExport {
        fn kind(&self) -> EngineKind {
            self.1
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes)
        }
        fn sync_deadline(&self) -> Option<std::time::Instant> {
            self.0.sync_deadline()
        }
        fn end_sync(&mut self) {
            self.0.end_sync()
        }
        fn holds_unparsed(&self) -> bool {
            self.0.holds_unparsed()
        }
        fn resize(&mut self, size: crate::screen::Size) {
            self.0.resize(size)
        }
        fn size(&self) -> crate::screen::Size {
            self.0.size()
        }
        fn snapshot(&self) -> crate::screen::Screen {
            self.0.snapshot()
        }
        fn alt_screen(&self) -> bool {
            self.0.alt_screen()
        }
        fn cursor_line(&self) -> i32 {
            self.0.cursor_line()
        }
        fn history_size(&self) -> usize {
            self.0.history_size()
        }
        fn display_offset(&self) -> usize {
            self.0.display_offset()
        }
        fn scroll_display(&mut self, delta: i32) {
            self.0.scroll_display(delta)
        }
        fn scroll_to(&mut self, line: i32) {
            self.0.scroll_to(line)
        }
        fn rows_scrolled(&self) -> u64 {
            self.0.rows_scrolled()
        }
        fn shown_rows_scrolled(&self) -> u64 {
            self.0.shown_rows_scrolled()
        }
        fn scroll_epoch(&self) -> u64 {
            self.0.scroll_epoch()
        }
        fn wraps(&self, line: i32) -> bool {
            self.0.wraps(line)
        }
        fn row(&self, line: i32, out: &mut Vec<crate::engine::Raw>) {
            self.0.row(line, out)
        }
        fn export_within(
            &mut self,
            _: Option<&str>,
            _: Option<usize>,
        ) -> anyhow::Result<(Vec<u8>, bool)> {
            bail!("libghostty-vt: snapshot encode failed (-2)")
        }
        fn export_whole(&mut self, _: Option<&str>, _: usize) -> anyhow::Result<Option<Vec<u8>>> {
            bail!("libghostty-vt: snapshot encode failed (-2)")
        }
    }

    /// Fix round 1: a failed export hands over a blank state of the same engine, and the
    /// reason; it does not turn the session into an alacritty one or lose the error.
    #[test]
    fn failed_export_hands_over_a_blank_state_and_the_error() {
        for kind in [EngineKind::Alacritty, EngineKind::Ghostty] {
            let mut e = FailingExport(alacritty_engine(b"secret screen text"), kind);
            let h = handover(&mut e, Some("title"));
            assert_eq!(h.state, blank_state(kind));
            assert_eq!(h.local_state, None);
            let err = h.error.expect("the error is kept");
            assert!(err.contains("snapshot encode failed"), "{err}");
            assert!(!err.contains("secret"), "no state contents in the error");
        }
        // A working export: no error, the real state.
        let mut e = alacritty_engine(b"fine");
        let h = handover(&mut e, None);
        assert_eq!(h.error, None);
        assert!(!is_blank(&h.state));
        assert_eq!(engine_of(&h.state), Some(EngineKind::Alacritty));
    }

    fn alacritty_engine(bytes: &[u8]) -> AlacrittyEngine {
        let mut e = AlacrittyEngine::new(crate::screen::Size { cols: 20, rows: 5 }, test_sink());
        e.write(bytes);
        e
    }

    fn envelope(bytes: &[u8]) -> Envelope<'_> {
        postcard::from_bytes(bytes).expect("an envelope")
    }

    fn forged(tag: &str, inner: &[u8]) -> Vec<u8> {
        postcard::to_stdvec(&Envelope {
            version: STATE_VERSION,
            engine: tag,
            bytes: inner,
        })
        .expect("encode")
    }

    #[test]
    fn envelope_round_trip_alacritty() {
        assert_eq!(STATE_VERSION, 2);
        let mut e = alacritty_engine(b"one\r\ntwo\x1b[31m red");
        let (inner, _) = e.export_within(Some("t"), None).expect("inner");
        let (state, trimmed) = export_within(&mut e, Some("t"), Some(MAX_STATE_BYTES)).unwrap();
        assert!(!trimmed);
        let env = envelope(&state);
        assert_eq!(env.version, 2);
        assert_eq!(env.engine, EngineKind::Alacritty.tag());
        assert_eq!(
            env.bytes,
            &inner[..],
            "the envelope carries the v1 payload as is"
        );
        assert_eq!(engine_of(&state), Some(EngineKind::Alacritty));
        let (back, title) = import(&state, test_sink()).expect("import");
        assert_eq!(back.kind(), EngineKind::Alacritty);
        assert_eq!(title.as_deref(), Some("t"));
        assert_eq!(back.snapshot(), e.snapshot());
        let whole = export_whole(&mut e, Some("t"), usize::MAX)
            .unwrap()
            .expect("fits");
        assert_eq!(whole, state);
        assert_eq!(
            export_whole(&mut e, Some("t"), whole.len()).unwrap(),
            Some(whole.clone())
        );
        assert_eq!(
            export_whole(&mut e, Some("t"), whole.len() - 1).unwrap(),
            None
        );
    }

    /// The budget bounds the envelope, header included.
    #[test]
    fn envelope_fits_the_budget() {
        // Wide and long enough that alacritty really drops rows (it keeps up to 1000 freed
        // rows cached, and those still serialize).
        let size = crate::screen::Size {
            cols: 250,
            rows: 24,
        };
        let mut e = AlacrittyEngine::new(size, test_sink());
        for i in 0..3_000u32 {
            let text: String = (0..240)
                .map(|j| char::from(b'a' + ((i + j) % 26) as u8))
                .collect();
            e.write(format!("\x1b[38;2;{};80;9m{i:05}{text}\r\n", i % 256).as_bytes());
        }
        let (whole, trimmed) = export_within(&mut e, None, None).unwrap();
        assert!(!trimmed);
        let (same, trimmed) = export_within(&mut e, None, Some(whole.len())).unwrap();
        assert!(
            !trimmed,
            "a budget of exactly the envelope's size drops nothing"
        );
        assert_eq!(same, whole);
        let budget = whole.len() / 2;
        let (state, trimmed) = export_within(&mut e, None, Some(budget)).unwrap();
        assert!(trimmed);
        assert!(state.len() <= budget, "{} > {budget}", state.len());
        let (back, _) = import(&state, test_sink()).expect("import");
        assert!(back.history_size() < e.history_size());
    }

    /// G32: a state taken with the alternate screen up seeds the count from the primary
    /// history, not the alternate grid's (none): after leaving the alternate screen the count
    /// covers the history, as on Ghostty.
    #[test]
    fn import_on_the_alt_screen_seeds_the_count_from_the_primary_history() {
        let mut e = alacritty_engine(&b"line\r\n".repeat(100));
        let history = e.history_size();
        assert!(history >= 90, "{history}");
        e.write(b"\x1b[?1049hvim");
        assert_eq!(e.history_size(), 0, "the alternate grid has no history");
        let (state, _) = export_within(&mut e, None, None).unwrap();
        let (mut back, _) = import(&state, test_sink()).expect("import");
        assert!(back.alt_screen());
        back.write(b"\x1b[?1049l");
        assert_eq!(back.history_size(), history);
        assert!(
            back.rows_scrolled() >= back.history_size() as u64,
            "count {} < history {}",
            back.rows_scrolled(),
            back.history_size()
        );
    }

    #[test]
    fn v1_bytes_still_import() {
        let mut e = alacritty_engine(b"from v1\x1b]2;x\x07");
        let (v1, _) = e.export_within(Some("v1 title"), None).expect("v1");
        assert_eq!(postcard::take_from_bytes::<u32>(&v1).unwrap().0, V1_VERSION);
        assert_eq!(engine_of(&v1), Some(EngineKind::Alacritty));
        let (back, title) = import(&v1, test_sink()).expect("import v1");
        assert_eq!(back.kind(), EngineKind::Alacritty);
        assert_eq!(title.as_deref(), Some("v1 title"));
        assert_eq!(back.snapshot(), e.snapshot());
    }

    #[test]
    fn legacy_v1_unwraps_alacritty_and_blanks_ghostty() {
        let mut e = alacritty_engine(b"legacy");
        let (inner, _) = e.export_within(None, None).unwrap();
        let (state, _) = export_within(&mut e, None, None).unwrap();
        assert_eq!(legacy_v1(&state), inner);
        assert_eq!(legacy_v1(&inner), inner, "v1 bytes pass through");
        let ghostty = forged(EngineKind::Ghostty.tag(), b"snapshot bytes");
        assert_eq!(engine_of(&ghostty), Some(EngineKind::Ghostty));
        assert!(legacy_v1(&ghostty).is_empty());
        let other = forged("libghostty-vt 1.0.1 snapshot v1", b"snapshot bytes");
        assert_eq!(engine_of(&other), None);
        assert!(legacy_v1(&other).is_empty());
        assert!(legacy_v1(&[]).is_empty());
        assert_eq!(engine_of(&[]), None);
        let unknown = postcard::to_stdvec(&99u32).unwrap();
        assert!(legacy_v1(&unknown).is_empty());
        assert_eq!(engine_of(&unknown), None);
    }

    /// An envelope with no inner bytes (a state too large to send) restores as a blank
    /// terminal on its engine.
    #[test]
    fn empty_envelope_is_blank() {
        assert!(is_blank(&[]));
        assert!(is_blank(&forged(EngineKind::Alacritty.tag(), &[])));
        assert!(is_blank(&forged(EngineKind::Ghostty.tag(), &[])));
        assert!(!is_blank(&forged(EngineKind::Ghostty.tag(), b"x")));
        let mut e = alacritty_engine(b"x");
        let (v1, _) = e.export_within(None, None).unwrap();
        assert!(!is_blank(&v1));
    }

    /// Review Focus 2: a ghostty state reaching a build without the ghostty engine fails with
    /// the tag named (the session then starts blank on alacritty and keeps the child).
    #[cfg(not(all(feature = "ghostty", target_os = "macos")))]
    #[test]
    fn ghostty_state_without_ghostty_starts_blank() {
        let state = forged(EngineKind::Ghostty.tag(), b"a libghostty-vt snapshot");
        let err = import(&state, test_sink()).err().expect("must fail");
        let err = format!("{err:#}");
        assert_eq!(
            err,
            "terminal state from libghostty-vt 1.0.2 snapshot v1, this build runs \
             alacritty_terminal 0.26.0"
        );
    }

    #[test]
    fn unknown_engine_is_rejected_by_name() {
        let state = forged("libghostty-vt 1.0.1 snapshot v1", b"bytes");
        let err = format!(
            "{:#}",
            import(&state, test_sink()).err().expect("must fail")
        );
        assert!(
            err.starts_with("terminal state from libghostty-vt 1.0.1 snapshot v1, this build runs alacritty_terminal 0.26.0"),
            "{err}"
        );
    }

    #[test]
    fn rejects_unknown_version() {
        let err = import(&postcard::to_stdvec(&3u32).unwrap(), test_sink())
            .err()
            .expect("must fail");
        assert!(format!("{err:#}").contains("state version 3"), "{err:#}");
    }

    #[test]
    fn rejects_other_alacritty_layout() {
        let mut term = term_after(b"x");
        let bytes = export_v1(&mut term, None).expect("export");
        let (_, rest) = postcard::take_from_bytes::<u32>(&bytes).expect("version");
        let (_, rest) = postcard::take_from_bytes::<String>(rest).expect("layout");
        let mut forged = postcard::to_stdvec(&V1_VERSION).expect("encode");
        forged.extend(postcard::to_stdvec("alacritty_terminal 0.0.1").expect("encode"));
        forged.extend_from_slice(rest);
        let err = import_v1(&forged, VoidListener).err().expect("must fail");
        assert!(
            format!("{err:#}").contains("alacritty_terminal 0.0.1"),
            "{err:#}"
        );
    }
}
