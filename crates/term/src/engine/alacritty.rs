//! [`TermEngine`] on alacritty_terminal: a `Term`, its parser and the rows-scrolled count.
//!
//! Everything that knows alacritty's types lives here (and in the v1 state codec,
//! `crate::state`): the rows-scrolled counting, the snapshot, the event listener and the
//! grid dimensions.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell as GridCell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, Processor, Rgb as VteRgb, StdSyncHandler};

use super::{EngineKind, Raw, TermEngine};
use crate::screen::{default_color, Cell, Rgb, Screen, Size};
use crate::session::{lock, EventProxy};
use crate::state;

/// The emulator config every terminal (new, adopted or restored) is built with.
pub(crate) fn term_config() -> Config {
    Config {
        scrolling_history: crate::scrollback_lines(),
        ..Default::default()
    }
}

/// Grid dimensions for `Term`; built only from a normalized `Size`.
pub(crate) struct Dims {
    pub(crate) cols: usize,
    pub(crate) rows: usize,
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

impl From<Size> for Dims {
    fn from(s: Size) -> Self {
        Dims {
            cols: s.cols as usize,
            rows: s.rows as usize,
        }
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let reply = match event {
            Event::Bell => return self.bell(),
            Event::Title(title) => return self.set_title(Some(title)),
            Event::ResetTitle => return self.set_title(None),
            Event::PtyWrite(text) => text,
            Event::ColorRequest(index, format) => {
                let c = default_color(index);
                format(VteRgb {
                    r: c.0,
                    g: c.1,
                    b: c.2,
                })
            }
            _ => return,
        };
        self.pty_write(reply.into_bytes());
    }
}

pub(crate) struct AlacrittyEngine {
    term: Term<EventProxy>,
    parser: Processor<StdSyncHandler>,
    /// Rows ever scrolled into the primary screen's history (see [`advance_counted`]).
    scrolled: ScrollCount,
    /// Bytes parsed per counted piece: no more than the scrollback, so one piece cannot
    /// scroll more rows than history holds.
    piece: usize,
}

impl AlacrittyEngine {
    /// An empty terminal of `size` (already normalized), its events going to `sink`.
    pub(crate) fn new(size: Size, sink: EventProxy) -> AlacrittyEngine {
        let term = Term::new(term_config(), &Dims::from(size), sink);
        AlacrittyEngine::from_term(term, 0)
    }

    /// Wrap a restored `term`; the rows-scrolled count starts at `history_rows` (the
    /// restored history size).
    pub(crate) fn from_term(term: Term<EventProxy>, history_rows: u64) -> AlacrittyEngine {
        AlacrittyEngine {
            term,
            parser: Processor::new(),
            scrolled: ScrollCount::new(history_rows),
            piece: crate::scrollback_lines().clamp(64, 4096),
        }
    }

    /// The `[first, last]` live-relative lines of the primary grid (or the active one).
    fn lines(&self) -> (i32, i32) {
        let grid = self.term.grid();
        (
            -(grid.history_size() as i32),
            grid.screen_lines() as i32 - 1,
        )
    }

    fn in_range(&self, line: i32) -> bool {
        let (first, last) = self.lines();
        (first..=last).contains(&line)
    }
}

impl TermEngine for AlacrittyEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Alacritty
    }

    fn write(&mut self, bytes: &[u8]) {
        advance_counted(
            &mut self.parser,
            &mut self.term,
            bytes,
            &self.scrolled,
            self.piece,
        );
    }

    fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    fn end_sync(&mut self) {
        if self.sync_deadline().is_none() {
            return;
        }
        let parser = &mut self.parser;
        count_scrolled(&mut self.term, &self.scrolled, |t| parser.stop_sync(t));
    }

    fn resize(&mut self, size: Size) {
        resize_counted(&mut self.term, &self.scrolled, Dims::from(size));
    }

    fn size(&self) -> Size {
        let grid = self.term.grid();
        Size {
            cols: grid.columns() as u16,
            rows: grid.screen_lines() as u16,
        }
    }

    fn snapshot(&self) -> Screen {
        snapshot(&self.term)
    }

    fn alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    fn cursor_line(&self) -> i32 {
        self.term.grid().cursor.point.line.0
    }

    fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    fn scroll_display(&mut self, delta: i32) {
        self.term.scroll_display(Scroll::Delta(delta));
    }

    fn scroll_to(&mut self, line: i32) {
        scroll_term_to(&mut self.term, line);
    }

    fn rows_scrolled(&self) -> u64 {
        self.scrolled.load(Ordering::Acquire)
    }

    fn scroll_epoch(&self) -> u64 {
        self.scrolled.lost()
    }

    fn wraps(&self, line: i32) -> bool {
        if !self.in_range(line) {
            return false;
        }
        let grid = self.term.grid();
        grid[Line(line)][Column(grid.columns() - 1)]
            .flags
            .contains(Flags::WRAPLINE)
    }

    fn row(&self, line: i32, out: &mut Vec<Raw>) {
        if !self.in_range(line) {
            return;
        }
        let grid = self.term.grid();
        let row = &grid[Line(line)];
        for col in 0..grid.columns() {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };
            let col = col as u16;
            out.push(Raw {
                c: cell.c,
                line,
                col,
                width,
                first: true,
            });
            for &z in cell.zerowidth().unwrap_or(&[]) {
                out.push(Raw {
                    c: z,
                    line,
                    col,
                    width,
                    first: false,
                });
            }
        }
    }

    fn export_within(
        &mut self,
        title: Option<&str>,
        budget: Option<usize>,
    ) -> anyhow::Result<(Vec<u8>, bool)> {
        state::export_within(&mut self.term, title, budget)
    }

    fn export_whole(&mut self, title: Option<&str>, cap: usize) -> anyhow::Result<Option<Vec<u8>>> {
        state::export_whole(&mut self.term, title, cap)
    }
}

/// The rows ever scrolled into the primary screen's history (dereferences to the count),
/// with what it takes to keep the count true across the alternate screen: while it is up, a
/// resize changes the hidden primary screen's history, which is only seen again on leaving
/// it. Every update happens under the `Term` lock.
#[derive(Debug)]
pub(crate) struct ScrollCount {
    rows: AtomicU64,
    /// The scrollback size the `Term` was built with: a history at this size may have dropped
    /// rows, so its size change does not tell how many were pushed.
    cap: u64,
    alt: Mutex<AltStay>,
    /// Bumped when rows moved by an amount that cannot be known: absolute rows taken before
    /// it no longer name the same rows (see `search::Viewport::lost`).
    lost: AtomicU64,
}

/// What happened to the primary screen while the alternate screen was up.
#[derive(Debug, Default)]
struct AltStay {
    /// The primary history size on entering (`None`: not seen entering, e.g. restored there).
    entry: Option<u64>,
    resized: bool,
    /// Rows the resizes took off the screen height (each can push as many into history).
    shrunk: u64,
}

impl ScrollCount {
    /// A count starting at `rows`, for a `Term` built with [`term_config`].
    pub(crate) fn new(rows: u64) -> ScrollCount {
        ScrollCount::with_cap(rows, crate::scrollback_lines() as u64)
    }

    pub(crate) fn with_cap(rows: u64, cap: u64) -> ScrollCount {
        ScrollCount {
            rows: AtomicU64::new(rows),
            cap,
            alt: Mutex::new(AltStay::default()),
            lost: AtomicU64::new(0),
        }
    }

    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    pub(crate) fn lost(&self) -> u64 {
        self.lost.load(Ordering::Acquire)
    }

    fn add(&self, n: i64) {
        // Every writer holds the `Term` lock, so load + store does not race.
        let now = self.rows.load(Ordering::Acquire);
        let next = if n >= 0 {
            now.wrapping_add(n as u64)
        } else {
            now.saturating_sub(n.unsigned_abs())
        };
        self.rows.store(next, Ordering::Release);
    }

    fn entered_alt(&self, history: u64) {
        *lock(&self.alt) = AltStay {
            entry: Some(history),
            ..AltStay::default()
        };
    }

    fn resized_in_alt(&self, old_rows: usize, new_rows: usize) {
        let mut alt = lock(&self.alt);
        alt.resized = true;
        alt.shrunk += old_rows.saturating_sub(new_rows) as u64;
    }

    /// Back on the primary screen, whose history is now `history`: rows the resizes pushed
    /// into it (or pulled out of it) are its size change, unless it may have hit the cap.
    fn left_alt(&self, history: u64) {
        let alt = std::mem::take(&mut *lock(&self.alt));
        if !alt.resized {
            return;
        }
        match alt.entry {
            Some(entry) if entry + alt.shrunk < self.cap && history < self.cap => {
                self.add(history as i64 - entry as i64);
            }
            entry => {
                if let Some(entry) = entry {
                    self.add(history as i64 - entry as i64);
                }
                self.lost.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

impl std::ops::Deref for ScrollCount {
    type Target = AtomicU64;
    fn deref(&self) -> &AtomicU64 {
        &self.rows
    }
}

/// Feed `bytes` to `term`, adding to `scrolled` every row pushed into the primary screen's
/// history, also once the scrollback is full and `history_size` stops growing. Bytes go in in
/// pieces of at most `piece`, so that one piece cannot scroll more rows than the history holds
/// (then the count would come out short); `piece` should not exceed the scrollback size.
///
/// A row is followed by its cells' address: alacritty rotates its ring of rows (and recycles
/// the oldest row in place once full) rather than moving cells, so the row that was on top of
/// the screen is found `k` rows up in history after `k` rows scrolled. Not counted: rows
/// pushed while the alternate screen is active (pieces are cut at each screen switch, see
/// [`AltSwitchSplit`]), and a burst over the history's size within one piece (e.g. a
/// synchronized update holding many screens) counts as the history's size. Resizes are counted
/// by [`resize_counted`].
pub(crate) fn advance_counted<T: EventListener>(
    parser: &mut Processor<StdSyncHandler>,
    term: &mut Term<T>,
    bytes: &[u8],
    scrolled: &ScrollCount,
    piece: usize,
) {
    for segment in AltSwitchSplit(bytes) {
        for part in segment.chunks(piece.max(1)) {
            count_scrolled(term, scrolled, |t| parser.advance(t, part));
        }
    }
}

/// Splits bytes before and after each alternate-screen switch (`CSI ? 47 / 1047 / 1049 h|l`),
/// so rows scrolled on the primary screen in the same read as a switch are counted (a piece
/// that switches screens counts nothing). A switch cut across reads is not seen: its piece
/// then counts nothing, as before.
struct AltSwitchSplit<'a>(&'a [u8]);

impl<'a> Iterator for AltSwitchSplit<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let bytes = self.0;
        if bytes.is_empty() {
            return None;
        }
        let mut at = 0;
        while let Some(i) = bytes[at..].iter().position(|&b| b == 0x1b) {
            let start = at + i;
            if let Some(len) = alt_switch_len(&bytes[start..]) {
                // Bytes before the switch first, then the switch on its own.
                let cut = if start > 0 { start } else { len };
                self.0 = &bytes[cut..];
                return Some(&bytes[..cut]);
            }
            at = start + 1;
        }
        self.0 = &[];
        Some(bytes)
    }
}

/// The length of the alternate-screen switch `bytes` starts with, if it starts with one.
fn alt_switch_len(bytes: &[u8]) -> Option<usize> {
    let params = bytes.strip_prefix(b"\x1b[?")?;
    let end = params
        .iter()
        .take(32)
        .position(|b| !(b.is_ascii_digit() || *b == b';'))?;
    if !matches!(params[end], b'h' | b'l') {
        return None;
    }
    params[..end]
        .split(|&b| b == b';')
        .any(|p| matches!(p, b"47" | b"1047" | b"1049"))
        .then_some(3 + end + 1)
}

/// Resize `term`, keeping the rows-scrolled count `scrolled` true to absolute rows: a shorter
/// screen pushes rows into history (when the cursor would fall off its bottom) and a taller one
/// pulls rows back out of it, and alacritty moves the cursor's screen line by as many rows, so
/// the count moves by the cursor's line change and the cursor keeps its absolute row. Pointer
/// tracking ([`count_scrolled`]) cannot be used: a width change reflows the rows.
///
/// On the alternate screen the hidden primary screen is resized too, out of reach: the change
/// of its history size is added on leaving the alternate screen (see [`count_scrolled`]), and
/// when that cannot be known (the history may have hit its cap) the count's
/// [`lost`](ScrollCount::lost) epoch is bumped instead.
///
/// Known drift: a width change rewraps history (rows above the cursor's gain or lose wrapped
/// lines), so absolute rows well above the cursor can be off by the rewrap difference. Left for
/// the engine migration, which tracks prompts natively.
pub(crate) fn resize_counted<T: EventListener>(
    term: &mut Term<T>,
    scrolled: &ScrollCount,
    dims: Dims,
) {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        scrolled.resized_in_alt(term.grid().screen_lines(), dims.rows);
        term.resize(dims);
        return;
    }
    let before = term.grid().cursor.point.line.0 as i64;
    term.resize(dims);
    let after = term.grid().cursor.point.line.0 as i64;
    scrolled.add(before - after);
}

/// Run `f` on `term` and add the rows it scrolled into history to `scrolled` (see
/// [`advance_counted`]).
pub(crate) fn count_scrolled<T>(
    term: &mut Term<T>,
    scrolled: &ScrollCount,
    f: impl FnOnce(&mut Term<T>),
) {
    let was_alt = term.mode().contains(TermMode::ALT_SCREEN);
    let history = term.grid().history_size() as u64;
    let top = top_row(term);
    f(term);
    let n = scrolled_since(term, top);
    if n > 0 {
        scrolled.fetch_add(n, Ordering::AcqRel);
    }
    match (was_alt, term.mode().contains(TermMode::ALT_SCREEN)) {
        (false, true) => scrolled.entered_alt(history),
        (true, false) => scrolled.left_alt(term.grid().history_size() as u64),
        _ => {}
    }
}

/// The addresses of the primary screen's top and bottom rows (`None` on the alternate
/// screen).
fn top_row<T>(term: &Term<T>) -> Option<[*const GridCell; 2]> {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let grid = term.grid();
    let bottom = grid.screen_lines() as i32 - 1;
    Some([
        &grid[Line(0)][Column(0)] as *const GridCell,
        &grid[Line(bottom)][Column(0)] as *const GridCell,
    ])
}

fn scrolled_since<T>(term: &Term<T>, before: Option<[*const GridCell; 2]>) -> u64 {
    let Some([top, bottom]) = before else {
        return 0;
    };
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return 0;
    }
    let grid = term.grid();
    let at = |line: i32, row: *const GridCell| std::ptr::eq(&grid[Line(line)][Column(0)], row);
    let screen = grid.screen_lines() as i32;
    // Still on screen (moved down by a reverse index, or not at all): nothing scrolled out.
    if (0..screen).any(|l| at(l, top)) {
        return 0;
    }
    let history = grid.history_size() as i32;
    if let Some(k) = (1..=history).find(|&k| at(-k, top)) {
        return k as u64;
    }
    // The top row is gone with erased history (`CSI 3 J`): a scroll shorter than the screen
    // still shows in how far the bottom row moved up.
    if let Some(l) = (-history..screen - 1).rev().find(|&l| at(l, bottom)) {
        return (screen - 1 - l) as u64;
    }
    (history + screen) as u64
}

/// Scroll so `line` is on screen; when it was not, put it in the middle row.
pub(crate) fn scroll_term_to<T: EventListener>(term: &mut Term<T>, line: i32) {
    let grid = term.grid();
    let rows = grid.screen_lines() as i32;
    let history = grid.history_size() as i32;
    let cur = grid.display_offset() as i32;
    let row = line + cur;
    if (0..rows).contains(&row) {
        return;
    }
    let want = (rows / 2 - line).clamp(0, history);
    term.scroll_display(Scroll::Delta(want - cur));
}

fn resolve(color: Color, overrides: &Colors) -> Rgb {
    let index = match color {
        Color::Spec(c) => return Rgb(c.r, c.g, c.b),
        Color::Indexed(i) => i as usize,
        Color::Named(n) => n as usize,
    };
    match overrides[index] {
        Some(c) => Rgb(c.r, c.g, c.b),
        None => default_color(index),
    }
}

/// Copy the visible viewport out of `term`.
pub(crate) fn snapshot<T>(term: &Term<T>) -> Screen {
    let grid = term.grid();
    let cols = grid.columns();
    let rows = grid.screen_lines();
    let offset = grid.display_offset();
    let colors = term.colors();

    let mut cells = Vec::with_capacity(cols * rows);
    let mut wrapped = Vec::with_capacity(rows);
    for row in 0..rows {
        let line = &grid[Line(row as i32 - offset as i32)];
        wrapped.push(line[Column(cols - 1)].flags.contains(Flags::WRAPLINE));
        for col in 0..cols {
            let c = &line[Column(col)];
            let f = c.flags;
            cells.push(Cell {
                ch: c.c,
                zerowidth: c.zerowidth().map(<[char]>::to_vec).unwrap_or_default(),
                fg: resolve(c.fg, colors),
                bg: resolve(c.bg, colors),
                bold: f.contains(Flags::BOLD),
                italic: f.contains(Flags::ITALIC),
                underline: f.intersects(Flags::ALL_UNDERLINES),
                inverse: f.contains(Flags::INVERSE),
                dim: f.contains(Flags::DIM),
                hidden: f.contains(Flags::HIDDEN),
                wide: f.contains(Flags::WIDE_CHAR),
                wide_spacer: f.contains(Flags::WIDE_CHAR_SPACER),
            });
        }
    }

    let mode = term.mode();
    let point = grid.cursor.point;
    let cursor_row = point.line.0 + offset as i32;
    let in_view = (0..rows as i32).contains(&cursor_row);
    Screen {
        size: Size {
            cols: cols as u16,
            rows: rows as u16,
        },
        cells,
        wrapped,
        cursor: (
            point.column.0 as u16,
            cursor_row.clamp(0, rows as i32 - 1) as u16,
        ),
        cursor_visible: in_view && mode.contains(TermMode::SHOW_CURSOR),
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        display_offset: offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::conformance::{lines, test_sink, text};
    use alacritty_terminal::event::VoidListener;

    /// A bare `term`'s viewport with the count `scrolled` (as `search::viewport` reads it from
    /// an engine).
    #[cfg(unix)]
    fn viewport<T>(term: &Term<T>, scrolled: &ScrollCount) -> Option<crate::search::Viewport> {
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let grid = term.grid();
        let rows = scrolled.load(Ordering::Acquire);
        Some(crate::search::Viewport {
            scrolled: rows,
            lost: scrolled.lost(),
            history: grid.history_size() as u64,
            offset: grid.display_offset() as u64,
            cursor: rows + grid.cursor.point.line.0.max(0) as u64,
        })
    }

    /// The colour-table indices `screen::default_color` names by number are alacritty's.
    #[test]
    fn default_color_indices_are_alacrittys() {
        use crate::screen::palette;
        use alacritty_terminal::vte::ansi::NamedColor;
        assert_eq!(
            default_color(NamedColor::Foreground as usize),
            palette::DEFAULT_FG
        );
        assert_eq!(
            default_color(NamedColor::Background as usize),
            palette::DEFAULT_BG
        );
        assert_eq!(
            default_color(NamedColor::Cursor as usize),
            palette::DEFAULT_FG
        );
        assert_eq!(
            default_color(NamedColor::BrightForeground as usize),
            palette::DEFAULT_FG
        );
        assert_eq!(
            default_color(NamedColor::DimForeground as usize),
            palette::dim(palette::DEFAULT_FG)
        );
        assert_eq!(
            default_color(NamedColor::DimBlack as usize),
            palette::dim(palette::ANSI[0])
        );
        assert_eq!(
            default_color(NamedColor::DimWhite as usize),
            palette::dim(palette::ANSI[7])
        );
        assert_eq!(default_color(NamedColor::Red as usize), palette::ANSI[1]);
    }

    fn engine(cols: u16, rows: u16) -> AlacrittyEngine {
        AlacrittyEngine::new(Size { cols, rows }, test_sink())
    }

    #[test]
    fn from_term_starts_the_count_at_the_restored_history() {
        let mut e = engine(20, 10);
        e.write(&lines(0..30));
        let (bytes, trimmed) = e.export_within(Some("t"), None).unwrap();
        assert!(!trimmed);
        let (term, title) = state::import(&bytes, test_sink()).unwrap();
        assert_eq!(title.as_deref(), Some("t"));
        let history = term.grid().history_size() as u64;
        assert_eq!(history, 21);
        let mut e = AlacrittyEngine::from_term(term, history);
        assert_eq!(e.rows_scrolled(), 21);
        assert_eq!(text(&e.snapshot(), 0), "line 21");
        e.write(&lines(30..35));
        assert_eq!(e.rows_scrolled(), 26);
    }

    /// alacritty buffers held bytes in its parser: a snapshot during a hold shows the screen
    /// from before it.
    #[test]
    fn held_output_is_not_parsed_until_released() {
        let mut e = engine(20, 5);
        e.write(b"\x1b[?2026hheld");
        assert!(e.sync_deadline().is_some());
        assert_eq!(text(&e.snapshot(), 0), "");
        e.end_sync();
        assert_eq!(text(&e.snapshot(), 0), "held");
    }

    #[test]
    fn export_whole_respects_the_cap() {
        let mut e = engine(20, 5);
        e.write(b"hi");
        let whole = e.export_whole(None, usize::MAX).unwrap().expect("fits");
        assert_eq!(
            e.export_whole(None, whole.len()).unwrap(),
            Some(whole.clone())
        );
        assert_eq!(e.export_whole(None, whole.len() - 1).unwrap(), None);
    }

    #[test]
    fn colour_queries_reply_through_the_sink() {
        let mut e = engine(20, 5);
        let p = crate::engine::conformance::probe();
        e.write(b"\x1b]11;?\x07");
        let replies = p.replies();
        assert_eq!(replies.len(), 1);
        assert!(replies[0].starts_with(b"\x1b]11;rgb:"), "{replies:?}");
    }

    #[cfg(unix)]
    fn lines_term(rows: usize, n: usize) -> (Term<VoidListener>, ScrollCount) {
        let mut t = Term::new(Config::default(), &Dims { cols: 20, rows }, VoidListener);
        let scrolled = ScrollCount::with_cap(0, 10_000);
        let out: String = (0..n).map(|i| format!("\r\nline {i}")).collect();
        let mut p = Processor::<StdSyncHandler>::new();
        advance_counted(&mut p, &mut t, out.as_bytes(), &scrolled, 4096);
        (t, scrolled)
    }

    #[cfg(unix)]
    /// The text of the absolute row `row`.
    fn abs_row(t: &Term<VoidListener>, scrolled: &ScrollCount, row: u64) -> String {
        let line = row as i64 - scrolled.load(Ordering::Relaxed) as i64;
        let grid = t.grid();
        (0..grid.columns())
            .map(|c| grid[Line(line as i32)][Column(c)].c)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    /// A height change moves rows into or out of history: counted, so absolute rows keep
    /// their text, also over many resizes.
    #[cfg(unix)]
    #[test]
    fn resize_keeps_absolute_rows() {
        let (mut t, scrolled) = lines_term(6, 30);
        let view = viewport(&t, &scrolled).unwrap();
        assert_eq!(abs_row(&t, &scrolled, view.cursor), "line 29");
        assert_eq!(abs_row(&t, &scrolled, 11), "line 10");
        for rows in [3, 10, 2, 6, 40, 6, 1, 6] {
            resize_counted(&mut t, &scrolled, Dims { cols: 20, rows });
            let v = viewport(&t, &scrolled).unwrap();
            assert_eq!(v.cursor, view.cursor, "rows {rows}");
            assert_eq!(abs_row(&t, &scrolled, 11), "line 10", "rows {rows}");
            assert!(v.scrolled >= v.history);
        }
        assert_eq!(viewport(&t, &scrolled), Some(view));
    }

    #[test]
    fn alt_switch_split_cuts_around_screen_switches_only() {
        let parts: Vec<&[u8]> =
            AltSwitchSplit(b"ab\x1b[?1049hcd\x1b[?25lef\x1b[?1;47l\x1b[?1047h").collect();
        let want: [&[u8]; 5] = [
            b"ab",
            b"\x1b[?1049h",
            b"cd\x1b[?25lef",
            b"\x1b[?1;47l",
            b"\x1b[?1047h",
        ];
        assert_eq!(parts, want);
        assert_eq!(AltSwitchSplit(b"").count(), 0);
        assert_eq!(
            AltSwitchSplit(b"\x1b[?1049").collect::<Vec<_>>(),
            [b"\x1b[?1049"]
        );
    }

    /// A resize on the alternate screen resizes the hidden primary screen too: its history
    /// change is counted on leaving, so absolute rows keep their text.
    #[cfg(unix)]
    #[test]
    fn resize_on_the_alt_screen_is_counted_on_leaving() {
        for rows in [3, 10, 1, 40] {
            let (mut t, scrolled) = lines_term(6, 30);
            let view = viewport(&t, &scrolled).unwrap();
            let mut p = Processor::<StdSyncHandler>::new();
            advance_counted(&mut p, &mut t, b"\x1b[?1049hvim", &scrolled, 4096);
            resize_counted(&mut t, &scrolled, Dims { cols: 20, rows });
            advance_counted(&mut p, &mut t, b"\x1b[?1049l", &scrolled, 4096);
            let v = viewport(&t, &scrolled).unwrap();
            assert_eq!(v.cursor, view.cursor, "rows {rows}");
            assert_eq!(abs_row(&t, &scrolled, 11), "line 10", "rows {rows}");
            assert_eq!(v.lost, 0);
        }
    }

    /// At the scrollback cap the rows a resize on the alternate screen pushed are unknown: the
    /// lost epoch moves. Without a resize, it does not.
    #[cfg(unix)]
    #[test]
    fn resize_on_the_alt_screen_at_the_cap_is_lost() {
        let capped = || {
            let config = Config {
                scrolling_history: 20,
                ..Config::default()
            };
            let mut t = Term::new(config, &Dims { cols: 20, rows: 6 }, VoidListener);
            let scrolled = ScrollCount::with_cap(0, 20);
            let out: String = (0..60).map(|i| format!("\r\nline {i}")).collect();
            let mut p = Processor::<StdSyncHandler>::new();
            advance_counted(&mut p, &mut t, out.as_bytes(), &scrolled, 4096);
            assert_eq!(t.grid().history_size(), 20);
            (t, scrolled, p)
        };
        let (mut t, scrolled, mut p) = capped();
        advance_counted(&mut p, &mut t, b"\x1b[?1049h", &scrolled, 4096);
        advance_counted(&mut p, &mut t, b"\x1b[?1049l", &scrolled, 4096);
        assert_eq!(viewport(&t, &scrolled).unwrap().lost, 0);

        let (mut t, scrolled, mut p) = capped();
        advance_counted(&mut p, &mut t, b"\x1b[?1049h", &scrolled, 4096);
        resize_counted(&mut t, &scrolled, Dims { cols: 20, rows: 3 });
        assert_eq!(scrolled.lost(), 0, "known only on leaving");
        advance_counted(&mut p, &mut t, b"\x1b[?1049l", &scrolled, 4096);
        assert_eq!(viewport(&t, &scrolled).unwrap().lost, 1);
    }

    /// Output that scrolls in the same read as an alternate-screen switch (`cat big; vim`) is
    /// counted, both ways.
    #[test]
    fn rows_scrolled_next_to_an_alt_screen_switch_are_counted() {
        let mut t = Term::new(Config::default(), &Dims { cols: 20, rows: 6 }, VoidListener);
        let scrolled = ScrollCount::with_cap(0, 10_000);
        let mut p = Processor::<StdSyncHandler>::new();
        let lines =
            |r: std::ops::Range<usize>| -> String { r.map(|i| format!("line {i}\r\n")).collect() };
        let enter = format!("{}\x1b[?1049h\x1b[Hvim\r\n\r\n", lines(0..30));
        advance_counted(&mut p, &mut t, enter.as_bytes(), &scrolled, 4096);
        assert_eq!(scrolled.load(Ordering::Relaxed), 25);
        let leave = format!("\r\n\r\n\r\n\r\n\r\n\r\n\x1b[?1049l{}", lines(30..40));
        advance_counted(&mut p, &mut t, leave.as_bytes(), &scrolled, 4096);
        assert_eq!(
            scrolled.load(Ordering::Relaxed),
            t.grid().history_size() as u64
        );
        assert_eq!(scrolled.load(Ordering::Relaxed), 35);
    }

    /// Final review S6: rows scrolled into history are counted also once the scrollback is
    /// full (where `history_size` stops growing): the same as an uncapped terminal's history,
    /// through scroll regions, reverse index, clears and erased history.
    #[test]
    fn scrolled_rows_are_counted_past_the_scrollback_cap() {
        let dims = Dims { cols: 20, rows: 6 };
        let capped = |n| {
            Term::new(
                Config {
                    scrolling_history: n,
                    ..Config::default()
                },
                &dims,
                VoidListener,
            )
        };
        let mut small = capped(50);
        let mut parser = Processor::<StdSyncHandler>::new();
        let scrolled = ScrollCount::with_cap(0, 50);
        let mut stream = String::new();
        for i in 0..400 {
            stream.push_str(&format!("line {i}\r\n"));
            match i % 50 {
                // A scroll region not starting at the top: rows scroll, history does not.
                10 => stream.push_str("\x1b[2;5r\x1b[5;1H\n\n\n\x1b[r\x1b[6;1H"),
                // Reverse index at the top.
                20 => stream.push_str("\x1b[1;1H\x1bM\x1bM\x1b[6;1H"),
                // Clear the screen (scrolls the content into history) and erase history.
                30 => stream.push_str("\x1b[2J\x1b[6;1H"),
                40 => stream.push_str("\x1b[3J"),
                _ => {}
            }
            if i % 7 == 0 {
                advance_counted(&mut parser, &mut small, stream.as_bytes(), &scrolled, 16);
                stream.clear();
            }
        }
        advance_counted(&mut parser, &mut small, stream.as_bytes(), &scrolled, 16);
        assert!(
            scrolled.load(Ordering::Relaxed) > 4 * 50,
            "the small one went past its cap many times"
        );
        // The reference: the same output without erasing history, and no cap.
        let mut big2 = capped(100_000);
        let mut p2 = Processor::<StdSyncHandler>::new();
        let reference_scrolled = ScrollCount::with_cap(0, 100_000);
        let all: String = (0..400)
            .map(|i| {
                let mut l = format!("line {i}\r\n");
                match i % 50 {
                    10 => l.push_str("\x1b[2;5r\x1b[5;1H\n\n\n\x1b[r\x1b[6;1H"),
                    20 => l.push_str("\x1b[1;1H\x1bM\x1bM\x1b[6;1H"),
                    30 => l.push_str("\x1b[2J\x1b[6;1H"),
                    _ => {}
                }
                l
            })
            .collect();
        advance_counted(&mut p2, &mut big2, all.as_bytes(), &reference_scrolled, 16);
        assert_eq!(
            reference_scrolled.load(Ordering::Relaxed),
            big2.grid().history_size() as u64,
            "below the cap the count is the history size"
        );
        assert_eq!(
            scrolled.load(Ordering::Relaxed),
            big2.grid().history_size() as u64
        );
    }
}
