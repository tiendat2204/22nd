//! Search over the visible screen and scrollback.
//!
//! The scan runs from the newest row upward in chunks, holding the terminal lock only while a
//! chunk's cells are copied out (never splitting a soft-wrapped logical line); folding and
//! matching happen after the lock is released, so a large history does not stall the reader
//! thread. Text is compared after canonical decomposition (NFD), so precomposed and decomposed
//! forms of the same text match each other.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

/// Search options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchOpts {
    pub case_sensitive: bool,
}

/// One hit, in the coordinates of the live screen at search time: 0 is the first visible row of
/// the live screen and history is negative. Lines shift as new output arrives, so a `Match` is
/// stale after any output and callers should search again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Match {
    pub line: i32,
    pub col_start: u16,
    /// Exclusive, on `end_line`.
    pub col_end: u16,
    /// Row where the match ends; differs from `line` for a match across a soft wrap.
    pub end_line: i32,
}

/// At most this many matches are returned: the ones nearest the live screen.
pub(crate) const MAX_MATCHES: usize = 1000;
/// Cells copied per lock acquisition, about (a chunk grows to keep a logical line whole, up
/// to twice this; a longer line is cut, see [`copy_chunk`]).
const CHUNK_CELLS: usize = 64 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A cell character copied out of the grid.
struct Raw {
    c: char,
    line: i32,
    col: u16,
    /// Columns the owning cell spans (2 for a wide character).
    width: u16,
    /// First char of its cell (later ones are zero-width marks).
    first: bool,
}

/// A decomposed, case-folded character with the cell it came from.
struct Ch {
    c: char,
    line: i32,
    col: u16,
    width: u16,
    mark: bool,
}

fn fold(c: char, case_sensitive: bool) -> char {
    if case_sensitive {
        return c;
    }
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// One chunk copied out of the grid.
struct Chunk {
    /// Logical lines, top to bottom. The first may start mid-line (see `cut`); the last ends
    /// at the chunk's `end` row even when that row wraps on.
    lines: Vec<Vec<Raw>>,
    /// The next `end` to scan (`None` at the top of history).
    next: Option<i32>,
    /// The first row, when the logical line above continues into it (a line longer than the
    /// chunk is cut there). The next chunk then ends `overlap` rows below it, and keeps only
    /// matches that start above it: those starting at or below it are this chunk's.
    cut: Option<i32>,
}

/// Copy the rows `[start, end]` (start moved up to a logical line start, unless that takes
/// more than `2 * rows` rows: then the line is cut, and the next chunk overlaps this one by
/// `overlap` rows so a match across the cut is still seen whole).
fn copy_chunk<T>(term: &Term<T>, end: i32, rows: usize, overlap: usize) -> Chunk {
    let grid = term.grid();
    let cols = grid.columns();
    let first = -(grid.history_size() as i32);
    let last = grid.screen_lines() as i32 - 1;
    let end = end.min(last);
    let wraps = |line: i32| {
        grid[Line(line)][Column(cols - 1)]
            .flags
            .contains(Flags::WRAPLINE)
    };
    let rows = rows.min(1 << 24) as i32;
    let mut start = (end - rows + 1).max(first);
    // A row below the previous chunk's start never continues upward into it, but this chunk's
    // first row may continue from the row above: pull that logical line in whole, if short.
    while start > first && wraps(start - 1) && end - start + 1 < 2 * rows {
        start -= 1;
    }
    let cut = (start > first && wraps(start - 1)).then_some(start);

    let mut lines = Vec::new();
    let mut cur: Vec<Raw> = Vec::new();
    for line in start..=end {
        let row = &grid[Line(line)];
        for col in 0..cols {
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
            cur.push(Raw {
                c: cell.c,
                line,
                col,
                width,
                first: true,
            });
            for &z in cell.zerowidth().unwrap_or(&[]) {
                cur.push(Raw {
                    c: z,
                    line,
                    col,
                    width,
                    first: false,
                });
            }
        }
        let wrapped = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        if wrapped && line < end {
            continue;
        }
        // Trailing blanks end a line; a line that goes on below `end` keeps them.
        if !wrapped {
            while cur.last().is_some_and(|r| r.c == ' ') {
                cur.pop();
            }
        }
        lines.push(std::mem::take(&mut cur));
    }
    let next = match cut {
        // The caller keeps `rows > overlap + 1`, so the scan still moves up.
        Some(start) => Some(start - 1 + overlap as i32),
        None => (start > first).then_some(start - 1),
    };
    Chunk { lines, next, cut }
}

/// NFD-decompose each cell (base plus marks, canonically ordered) and fold case.
fn decompose(raw: &[Raw], case_sensitive: bool) -> Vec<Ch> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let mut j = i + 1;
        while j < raw.len() && !raw[j].first {
            j += 1;
        }
        let r = &raw[i];
        let mut push = |c: char| {
            out.push(Ch {
                c: fold(c, case_sensitive),
                line: r.line,
                col: r.col,
                width: r.width,
                mark: canonical_combining_class(c) != 0,
            });
        };
        if j == i + 1 && r.c.is_ascii() {
            push(r.c);
        } else {
            raw[i..j].iter().map(|x| x.c).nfd().for_each(&mut push);
        }
        i = j;
    }
    out
}

fn match_line(hay: &[Ch], needle: &[char], out: &mut Vec<Match>) {
    if hay.len() < needle.len() {
        return;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        let h = &hay[i];
        let e = &hay[i + needle.len() - 1];
        // A match must start at a base character, not on a combining mark, and end where its
        // last cell's marks end: "e" does not match the "e" of "é", as "é" does not match "e".
        let whole = || {
            hay.get(i + needle.len())
                .is_none_or(|n| !(n.mark && n.line == e.line && n.col == e.col))
        };
        if h.c == needle[0]
            && !h.mark
            && hay[i..i + needle.len()]
                .iter()
                .zip(needle)
                .all(|(a, &b)| a.c == b)
            && whole()
        {
            out.push(Match {
                line: h.line,
                col_start: h.col,
                col_end: e.col + e.width,
                end_line: e.line,
            });
            i += needle.len();
        } else {
            i += 1;
        }
    }
}

/// Search the whole grid; matches are returned top to bottom, capped at `MAX_MATCHES` keeping
/// those nearest the live screen.
pub(crate) fn search_term<T>(term: &Mutex<Term<T>>, query: &str, opts: SearchOpts) -> Vec<Match> {
    search_chunked_probe(term, None, query, opts, CHUNK_CELLS, &|| false, &|_| {})
        .map(|(m, _)| m)
        .unwrap_or_default()
}

/// [`search_term`] that asks `cancelled` before every chunk (`None` once it says yes) and also
/// returns the base the lines are relative to: the count of rows ever scrolled into history
/// (`scrolled`, kept by [`advance_counted`]; the scrollback size when `None`), sampled under
/// the same lock as the first chunk, with later chunks converted to it (output between chunks
/// moves rows, not the text). `line + base` is therefore a position output does not move, also
/// once the scrollback is full.
pub(crate) fn search_term_until<T>(
    term: &Mutex<Term<T>>,
    scrolled: Option<&AtomicU64>,
    query: &str,
    opts: SearchOpts,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Vec<Match>, u64)> {
    search_chunked_probe(term, scrolled, query, opts, CHUNK_CELLS, cancelled, &|_| {})
}

#[cfg(test)]
fn search_chunked<T>(
    term: &Mutex<Term<T>>,
    query: &str,
    opts: SearchOpts,
    chunk_cells: usize,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Vec<Match>, u64)> {
    search_chunked_probe(term, None, query, opts, chunk_cells, cancelled, &|_| {})
}

/// The scan; reports each chunk's copied cell count to `copied` (tests).
fn search_chunked_probe<T>(
    term: &Mutex<Term<T>>,
    scrolled: Option<&AtomicU64>,
    query: &str,
    opts: SearchOpts,
    chunk_cells: usize,
    cancelled: &dyn Fn() -> bool,
    copied: &dyn Fn(usize),
) -> Option<(Vec<Match>, u64)> {
    // Read under the terminal lock: `advance_counted` updates the count under it too.
    let position = |term: &Term<T>| match scrolled {
        Some(n) => n.load(Ordering::Acquire),
        None => term.grid().history_size() as u64,
    };
    let needle: Vec<char> = query.nfd().map(|c| fold(c, opts.case_sensitive)).collect();
    if needle.is_empty() {
        return Some((Vec::new(), position(&lock(term))));
    }
    // Chunks newest first; each holds its matches top to bottom.
    let mut chunks: Vec<Vec<Match>> = Vec::new();
    let mut total = 0;
    let mut end = Some(i32::MAX);
    // Where the previous chunk cut a long line (matches from there down were its own).
    let mut cut: Option<i32> = None;
    // Position when the first chunk was copied; `prev` is the one `end` is relative to.
    let mut base: Option<u64> = None;
    let mut prev = 0u64;
    while let Some(e) = end {
        if cancelled() {
            return None;
        }
        let (chunk, now, keep_above) = {
            let guard = lock(term);
            let grid = guard.grid();
            let now = position(&guard);
            let cols = grid.columns().max(1);
            // Rows a match can span (a wide char takes two cells, plus a spacer per row), and
            // a margin so a kept match never ends on a cut chunk's last row.
            let overlap = (2 * needle.len()).div_ceil(cols) + 2;
            let rows = (chunk_cells / cols).max(overlap + 2);
            // Rows pushed into history since the last chunk moved `end` up by as much.
            let pushed = now.wrapping_sub(prev).min(i32::MAX as u64 / 2) as i32;
            let shift = |r: i32| r.saturating_sub(pushed);
            let e = if e == i32::MAX { e } else { shift(e) };
            let keep_above = cut.map(shift);
            let chunk = copy_chunk(&guard, e, rows, overlap);
            (chunk, now, keep_above)
        };
        copied(chunk.lines.iter().map(Vec::len).sum());
        prev = now;
        let first = *base.get_or_insert(now);
        end = chunk.next;
        cut = chunk.cut;
        // Into the first chunk's coordinates (rows pushed since then moved these up).
        let delta = now.wrapping_sub(first).min(i32::MAX as u64 / 2) as i32;
        let mut found = Vec::new();
        for raw in &chunk.lines {
            match_line(&decompose(raw, opts.case_sensitive), &needle, &mut found);
        }
        if let Some(k) = keep_above {
            found.retain(|m| m.line < k);
        }
        for m in &mut found {
            m.line += delta;
            m.end_line += delta;
        }
        total += found.len();
        chunks.push(found);
        if total >= MAX_MATCHES {
            break;
        }
    }
    let mut out: Vec<Match> = chunks.into_iter().rev().flatten().collect();
    // Drop the oldest excess.
    out.drain(..out.len().saturating_sub(MAX_MATCHES));
    Some((out, base.unwrap_or(prev)))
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
    /// it no longer name the same rows (see [`Viewport::lost`]).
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
    /// A count starting at `rows`, for a `Term` built with [`term_config`](crate::term_config).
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

    #[cfg(unix)]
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
    dims: crate::session::Dims,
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
    let n = rows_scrolled(term, top);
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
fn top_row<T>(term: &Term<T>) -> Option<[*const Cell; 2]> {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let grid = term.grid();
    let bottom = grid.screen_lines() as i32 - 1;
    Some([
        &grid[Line(0)][Column(0)] as *const Cell,
        &grid[Line(bottom)][Column(0)] as *const Cell,
    ])
}

fn rows_scrolled<T>(term: &Term<T>, before: Option<[*const Cell; 2]>) -> u64 {
    let Some([top, bottom]) = before else {
        return 0;
    };
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return 0;
    }
    let grid = term.grid();
    let at = |line: i32, row: *const Cell| std::ptr::eq(&grid[Line(line)][Column(0)], row);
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
/// `line`, live-relative when the rows-scrolled count was `base` (mod 2^32), relative to the
/// live screen now that the count is `now`: the rows scrolled since moved it up as many lines.
/// A `base` ahead of `now` (from a count that restarted, e.g. across a takeover) moves it down.
pub(crate) fn line_now(line: i32, base: u32, now: u64) -> i32 {
    let since = (now as u32).wrapping_sub(base) as i32;
    line.saturating_sub(since)
}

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

/// The primary screen's viewport in absolute rows: row `n` is the `n`th row the screen ever
/// had, counted with the rows-scrolled count (see [`advance_counted`]), so output does not
/// move it. Keeps what callers need of the engine as plain numbers.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Viewport {
    /// Rows ever scrolled into history: the absolute row of the live screen's top line.
    pub(crate) scrolled: u64,
    /// Rows of history kept above the live screen.
    pub(crate) history: u64,
    /// Rows the view is scrolled back by (0 = following the live output).
    pub(crate) offset: u64,
    /// The cursor's absolute row.
    pub(crate) cursor: u64,
    /// The count's [`lost`](ScrollCount::lost) epoch: absolute rows taken in another epoch
    /// name other rows now.
    pub(crate) lost: u64,
}

#[cfg(unix)]
impl Viewport {
    /// The oldest absolute row still in the scrollback.
    pub(crate) fn oldest(&self) -> u64 {
        self.scrolled.saturating_sub(self.history)
    }

    /// The absolute row at the top of the view.
    pub(crate) fn top(&self) -> u64 {
        self.scrolled.saturating_sub(self.offset)
    }

    /// The scroll offset that puts absolute `row` at the top of the view, as far as the
    /// history allows (rows on the live screen give 0).
    pub(crate) fn offset_for(&self, row: u64) -> u64 {
        self.scrolled.saturating_sub(row).min(self.history)
    }

    /// The absolute `row` relative to the live screen (negative = history).
    #[cfg(test)]
    pub(crate) fn line_of(&self, row: u64) -> i32 {
        (row as i64 - self.scrolled as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }
}

/// `term`'s [`Viewport`] with the rows-scrolled count `scrolled`; `None` on the alternate
/// screen (its rows are not counted, and it has no history).
#[cfg(unix)]
pub(crate) fn viewport<T>(term: &Term<T>, scrolled: &ScrollCount) -> Option<Viewport> {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let grid = term.grid();
    let lost = scrolled.lost();
    let scrolled = scrolled.load(Ordering::Acquire);
    Some(Viewport {
        scrolled,
        lost,
        history: grid.history_size() as u64,
        offset: grid.display_offset() as u64,
        cursor: scrolled + grid.cursor.point.line.0.max(0) as u64,
    })
}

/// Scroll the view back by `offset` rows (0 = the live screen; clamped to the history).
#[cfg(unix)]
pub(crate) fn scroll_to_offset<T: EventListener>(term: &mut Term<T>, offset: u64) {
    let grid = term.grid();
    let want = offset.min(grid.history_size() as u64) as i64;
    let cur = grid.display_offset() as i64;
    if want != cur {
        term.scroll_display(Scroll::Delta((want - cur) as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Dims;
    #[cfg(unix)]
    use crate::{CommandSpec, Session, Size};
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use std::sync::atomic::Ordering;
    #[cfg(unix)]
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    fn spawn(script: &str, cols: u16, rows: u16) -> Session {
        Session::spawn(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: Some("/tmp".into()),
                env: vec![("LC_ALL".into(), "en_US.UTF-8".into())],
                env_remove: Vec::new(),
            },
            Size { cols, rows },
        )
        .expect("spawn")
    }

    /// Wait until the screen shows the `DONE` marker (printed last).
    #[cfg(unix)]
    fn wait_done(s: &Session) {
        let start = Instant::now();
        loop {
            let sc = s.screen();
            let text: String = sc.cells.iter().map(|c| c.ch).collect();
            if text.contains("DONE") {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn o(case: bool) -> SearchOpts {
        SearchOpts {
            case_sensitive: case,
        }
    }

    #[cfg(unix)]
    #[test]
    fn finds_visible_and_case() {
        let s = spawn("printf 'hello World\\nxx world\\nDONE'; sleep 30", 40, 10);
        wait_done(&s);
        let m = s.search("world", o(false));
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].line, m[0].col_start, m[0].col_end), (0, 6, 11));
        assert_eq!((m[1].line, m[1].col_start, m[1].col_end), (1, 3, 8));
        let m = s.search("world", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].line, 1);
        assert!(s.search("", o(false)).is_empty());
        assert!(s.search("zzz", o(false)).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn finds_in_history_with_negative_lines_and_scrolls() {
        let s = spawn(
            "i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done; echo DONE; sleep 30",
            40,
            10,
        );
        wait_done(&s);
        let m = s.search("line5", o(true));
        // line5, line50..line59
        assert_eq!(m.len(), 11);
        assert!(m[0].line < 0);
        assert!(m.windows(2).all(|w| w[0].line < w[1].line));
        s.scroll_to(m[0].line);
        let sc = s.screen();
        let off = sc.display_offset as i32;
        let row = (m[0].line + off) as usize;
        assert!(row < 10, "line not in view");
        let cols = sc.size.cols as usize;
        let text: String = sc.cells[row * cols..row * cols + 5]
            .iter()
            .map(|c| c.ch)
            .collect();
        assert_eq!(text, "line5");
        // Back to live output.
        s.scroll_to(9);
        assert_eq!(s.screen().display_offset, 0);
    }

    #[test]
    fn line_now_moves_by_the_rows_scrolled_since() {
        assert_eq!(line_now(-5, 100, 100), -5);
        assert_eq!(line_now(-5, 100, 103), -8);
        // The count wraps at 2^32 like a search's base.
        assert_eq!(line_now(-5, u32::MAX, 1 << 32), -6);
        assert_eq!(line_now(-5, u32::MAX - 1, (1 << 33) + 1), -8);
        // A count that restarted lower moves it down rather than far away.
        assert_eq!(line_now(-5, 100, 98), -3);
        assert_eq!(line_now(i32::MIN + 1, 0, 5), i32::MIN);
    }

    #[cfg(unix)]
    #[test]
    fn scroll_to_since_aims_where_the_line_is_after_more_output() {
        let s = spawn(
            "i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done; echo DONE; \
             read x; i=0; while [ $i -lt 7 ]; do echo more$i; i=$((i+1)); done; echo AGAIN; sleep 30",
            40,
            10,
        );
        wait_done(&s);
        let (m, base) = s.search_until("line5", o(true), &|| false).unwrap();
        let (screen, counted) = s.screen_counted();
        assert_eq!(counted, s.scrolled_rows());
        assert_eq!(screen, s.screen());
        s.write(b"\r").unwrap();
        let t = Instant::now();
        // All of it (the program then sleeps): the count no longer moves.
        while !s
            .screen()
            .cells
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .contains("AGAIN")
        {
            assert!(t.elapsed() < Duration::from_secs(10), "no more output");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(s.scrolled_rows() >= base + 8);
        s.scroll_to_since(m[0].line, base as u32);
        let sc = s.screen();
        let now = m[0].line - (s.scrolled_rows() - base) as i32;
        let row = (now + sc.display_offset as i32) as usize;
        assert!(row < 10, "line not in view");
        let cols = sc.size.cols as usize;
        let text: String = sc.cells[row * cols..row * cols + 6]
            .iter()
            .map(|c| c.ch)
            .collect();
        assert_eq!(text, "line5 ");
    }

    #[cfg(unix)]
    #[test]
    fn matches_across_soft_wrap() {
        // 10 columns: the 25-char token wraps over three rows.
        let s = spawn("printf 'abcdefghijKLMNOPQRSTuvwxy\\nDONE'; sleep 30", 10, 8);
        wait_done(&s);
        let m = s.search("ijKLMN", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].line, m[0].col_start), (0, 8));
        assert_eq!((m[0].end_line, m[0].col_end), (1, 4));
        // A hard newline must not join.
        assert!(s.search("yDONE", o(true)).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unicode_wide_and_combining() {
        let s = spawn(
            "printf 'Xin ch\\303\\240o Vi\\341\\273\\207t Nam\\n\\344\\275\\240\\345\\245\\275 world\\ne\\314\\201a\\nDONE'; sleep 30",
            40,
            10,
        );
        wait_done(&s);
        let m = s.search("Việt", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].line, m[0].col_start, m[0].col_end), (0, 9, 13));
        let m = s.search("VIỆT", o(false));
        assert_eq!(m.len(), 1);
        // Wide chars occupy two columns each.
        let m = s.search("好 w", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].line, m[0].col_start, m[0].col_end), (1, 2, 6));
        // Combining mark attached to its cell.
        let m = s.search("e\u{301}a", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].line, m[0].col_start, m[0].col_end), (2, 0, 2));
    }

    #[cfg(unix)]
    #[test]
    fn caps_results_and_is_fast_on_big_history() {
        let s = spawn(
            "i=0; while [ $i -lt 5000 ]; do echo foo bar baz foo $i; i=$((i+1)); done; echo DONE; sleep 30",
            80,
            24,
        );
        wait_done(&s);
        let t = Instant::now();
        let m = s.search("foo", o(false));
        let el = t.elapsed();
        assert_eq!(m.len(), MAX_MATCHES);
        assert!(el < Duration::from_millis(500), "slow: {el:?}");
        let t = Instant::now();
        let m = s.search("nomatchhere", o(false));
        assert!(m.is_empty());
        assert!(t.elapsed() < Duration::from_millis(500));
    }

    fn feed(text: &str, cols: usize, rows: usize) -> Mutex<Term<VoidListener>> {
        let mut term = Term::new(Config::default(), &Dims { cols, rows }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut term, text.as_bytes());
        Mutex::new(term)
    }

    fn texts(m: &[Match]) -> Vec<(i32, u16, u16)> {
        m.iter().map(|m| (m.line, m.col_start, m.col_end)).collect()
    }

    #[test]
    fn wrapped_match_on_chunk_boundary_is_found() {
        let text = "abcdefghijKLMNOPQRST\r\n".repeat(30);
        let t = feed(&text, 10, 8);
        let all = search_chunked(&t, "ijKLMN", o(true), 100_000, &|| false)
            .unwrap()
            .0;
        assert_eq!(all.len(), 30);
        for rows in 1..=9 {
            assert_eq!(
                search_chunked(&t, "ijKLMN", o(true), rows * 10, &|| false)
                    .unwrap()
                    .0,
                all,
                "rows={rows}"
            );
        }
    }

    #[test]
    fn cancelled_search_stops_between_chunks() {
        let text: String = (0..300).map(|i| format!("foo {i}\r\n")).collect();
        let t = feed(&text, 40, 10);
        let checks = std::cell::Cell::new(0);
        let r = search_chunked(&t, "foo", o(true), 10 * 40, &|| {
            checks.set(checks.get() + 1);
            checks.get() > 3
        });
        assert!(r.is_none());
        assert_eq!(checks.get(), 4, "asked before every chunk, stopped at once");
    }

    #[test]
    fn history_is_reported_with_the_lines() {
        let text: String = (0..100).map(|i| format!("foo {i}\r\n")).collect();
        let t = feed(&text, 40, 10);
        let (m, history) = search_term_until(&t, None, "foo", o(true), &|| false).unwrap();
        assert_eq!(history, lock(&t).grid().history_size() as u64);
        assert!(m.iter().all(|m| m.line + history as i32 >= 0));
    }

    #[test]
    fn cap_keeps_newest_in_top_down_order() {
        let text: String = (0..3000).map(|i| format!("foo {i}\r\n")).collect();
        let t = feed(&text, 40, 10);
        let m = search_term(&t, "foo", o(true));
        assert_eq!(m.len(), MAX_MATCHES);
        assert!(m.windows(2).all(|w| w[0].line < w[1].line));
        let cursor = lock(&t).grid().cursor.point.line.0;
        assert_eq!(m.last().unwrap().line, cursor - 1);
    }

    #[test]
    fn nfc_nfd_equivalence() {
        let nfc = "Vi\u{1ec7}t";
        let nfd = "Vie\u{323}\u{302}t";
        for (grid, query) in [(nfc, nfd), (nfd, nfc), (nfd, nfd), (nfc, nfc)] {
            let t = feed(&format!("xx {grid} yy"), 40, 4);
            let m = search_term(&t, query, o(true));
            assert_eq!(texts(&m), vec![(0, 3, 7)], "grid {grid:?} query {query:?}");
        }
        // Mark order does not matter.
        let t = feed("a\u{302}\u{323}", 10, 2);
        assert_eq!(search_term(&t, "a\u{323}\u{302}", o(true)).len(), 1);
        assert_eq!(search_term(&t, "\u{1ea1}\u{302}", o(true)).len(), 1);
        // Case-insensitive across forms.
        let t = feed("VI\u{1ec6}T", 20, 2);
        assert_eq!(search_term(&t, "vie\u{323}\u{302}t", o(false)).len(), 1);
    }

    /// Final review S10: accents count both ways: "e" does not match "é" (NFC or NFD) any
    /// more than "é" matches "e"; an accented needle still matches either form.
    #[test]
    fn accent_matching_is_symmetric() {
        for grid in ["caf\u{e9} x", "cafe\u{301} x"] {
            let t = feed(grid, 20, 2);
            assert!(search_term(&t, "cafe", o(true)).is_empty(), "{grid:?}");
            assert!(search_term(&t, "cafe ", o(true)).is_empty(), "{grid:?}");
            assert_eq!(search_term(&t, "caf\u{e9}", o(true)).len(), 1, "{grid:?}");
            assert_eq!(search_term(&t, "cafe\u{301}", o(true)).len(), 1, "{grid:?}");
            assert_eq!(search_term(&t, "caf", o(true)).len(), 1, "{grid:?}");
        }
        let t = feed("cafe x", 20, 2);
        assert!(search_term(&t, "caf\u{e9}", o(true)).is_empty());
        // A partial accent stack is not a match either.
        let t = feed("a\u{323}\u{302}", 10, 2);
        assert!(search_term(&t, "a\u{323}", o(true)).is_empty());
    }

    /// Final review S9: one logical line wrapped over the whole history is copied in bounded
    /// chunks (not all under one lock), and still every match is found exactly once, also
    /// across the places where the line was cut.
    #[test]
    fn a_huge_wrapped_line_is_copied_in_bounded_chunks() {
        let cols = 10;
        let body: String = (0..2000).map(|i| format!("ab{:03}", i % 1000)).collect();
        let t = feed(&format!("{body}\r\nDONE"), cols, 8);
        let rows = lock(&t).grid().history_size() + 8;
        assert!(rows > 900, "the line fills the history: {rows}");
        let all = search_chunked(&t, "b99", o(true), usize::MAX / 2, &|| false)
            .unwrap()
            .0;
        assert_eq!(all.len(), 2 * 10, "{all:?}");
        for budget in [cols, 3 * cols, 7 * cols + 3, 64 * cols] {
            let copied = std::cell::Cell::new(0usize);
            let got = search_chunked_probe(&t, None, "b99", o(true), budget, &|| false, &|n| {
                copied.set(copied.get().max(n));
            })
            .unwrap()
            .0;
            assert_eq!(got, all, "budget={budget}");
            assert!(
                copied.get() <= 2 * budget.max(8 * cols) + 2 * cols,
                "budget={budget}: a chunk copied {} cells",
                copied.get()
            );
        }
        // Long needles across cuts too.
        let needle: String = (100..110).map(|i| format!("ab{i:03}")).collect();
        let all = search_chunked(&t, &needle, o(true), usize::MAX / 2, &|| false)
            .unwrap()
            .0;
        assert_eq!(all.len(), 2);
        for budget in [cols, 5 * cols] {
            let got = search_chunked(&t, &needle, o(true), budget, &|| false)
                .unwrap()
                .0;
            assert_eq!(got, all, "budget={budget}");
        }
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

    /// Final review S6: a match's `line + base` stays the same under output also once the
    /// scrollback is full, and a scan does not drift between chunks while output arrives.
    #[cfg(unix)]
    #[test]
    fn anchors_are_stable_once_scrollback_is_full() {
        let s = spawn(
            "i=0; while [ $i -lt 6000 ]; do echo row$i; i=$((i+1)); done; echo DONE; read x; \
             i=0; while [ $i -lt 300 ]; do echo more$i; i=$((i+1)); done; echo FIN; sleep 30",
            40,
            10,
        );
        wait_done(&s);
        assert_eq!(
            s.history_size(),
            crate::scrollback_lines(),
            "history is full"
        );
        let (m1, base1) = s.search_until("row5990", o(true), &|| false).unwrap();
        assert_eq!(m1.len(), 1);
        s.write(b"\n").unwrap();
        let start = Instant::now();
        while s.search("FIN", o(true)).is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
        let (m2, base2) = s.search_until("row5990", o(true), &|| false).unwrap();
        assert_eq!(m2.len(), 1);
        assert!(m2[0].line < m1[0].line, "output moved the line up");
        assert_eq!(
            i64::from(m1[0].line) + base1 as i64,
            i64::from(m2[0].line) + base2 as i64,
            "the anchor moved"
        );
    }

    #[test]
    fn match_cannot_start_on_combining_mark() {
        let t = feed("e\u{301}", 10, 2);
        assert!(search_term(&t, "\u{301}", o(true)).is_empty());
    }
}
