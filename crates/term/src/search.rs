//! Search over the visible screen and scrollback.
//!
//! The scan runs from the newest row upward in chunks, holding the terminal lock only while a
//! chunk's cells are copied out (never splitting a soft-wrapped logical line); folding and
//! matching happen after the lock is released, so a large history does not stall the reader
//! thread. Text is compared after canonical decomposition (NFD), so precomposed and decomposed
//! forms of the same text match each other.

use std::sync::Mutex;

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

use crate::engine::{Raw, TermEngine};
use crate::session::lock;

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

/// A session's engine, as the session shares it with its parser thread.
pub(crate) type SharedEngine = Mutex<Box<dyn TermEngine>>;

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
fn copy_chunk(engine: &dyn TermEngine, end: i32, rows: usize, overlap: usize) -> Chunk {
    let first = -(engine.history_size() as i32);
    let last = engine.size().rows as i32 - 1;
    let end = end.min(last);
    let wraps = |line: i32| engine.wraps(line);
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
        engine.row(line, &mut cur);
        let wrapped = wraps(line);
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
pub(crate) fn search_term(term: &SharedEngine, query: &str, opts: SearchOpts) -> Vec<Match> {
    search_chunked_probe(term, query, opts, CHUNK_CELLS, &|| false, &|_| {})
        .map(|(m, _)| m)
        .unwrap_or_default()
}

/// [`search_term`] that asks `cancelled` before every chunk (`None` once it says yes) and also
/// returns the base the lines are relative to: the engine's
/// [`rows_scrolled`](TermEngine::rows_scrolled) count, sampled under the same lock as the
/// first chunk, with later chunks converted to it (output between chunks moves rows, not the
/// text). `line + base` is therefore a position output does not move, also once the
/// scrollback is full.
pub(crate) fn search_term_until(
    term: &SharedEngine,
    query: &str,
    opts: SearchOpts,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Vec<Match>, u64)> {
    search_chunked_probe(term, query, opts, CHUNK_CELLS, cancelled, &|_| {})
}

#[cfg(test)]
fn search_chunked(
    term: &SharedEngine,
    query: &str,
    opts: SearchOpts,
    chunk_cells: usize,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Vec<Match>, u64)> {
    search_chunked_probe(term, query, opts, chunk_cells, cancelled, &|_| {})
}

/// The scan; reports each chunk's copied cell count to `copied` (tests).
fn search_chunked_probe(
    term: &SharedEngine,
    query: &str,
    opts: SearchOpts,
    chunk_cells: usize,
    cancelled: &dyn Fn() -> bool,
    copied: &dyn Fn(usize),
) -> Option<(Vec<Match>, u64)> {
    // Read under the engine lock: the engine updates the count under it too. The live count,
    // as the rows copied are live also during a hold (not the shown one, which goes with
    // snapshots).
    let position = |engine: &dyn TermEngine| engine.rows_scrolled();
    let needle: Vec<char> = query.nfd().map(|c| fold(c, opts.case_sensitive)).collect();
    if needle.is_empty() {
        return Some((Vec::new(), position(&**lock(term))));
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
            let engine: &dyn TermEngine = &**guard;
            let now = position(engine);
            let cols = (engine.size().cols as usize).max(1);
            // Rows a match can span (a wide char takes two cells, plus a spacer per row), and
            // a margin so a kept match never ends on a cut chunk's last row.
            let overlap = (2 * needle.len()).div_ceil(cols) + 2;
            let rows = (chunk_cells / cols).max(overlap + 2);
            // Rows pushed into history since the last chunk moved `end` up by as much (a
            // taller resize pulls rows back out: the count goes down and `end` moves down).
            let pushed = rows_between(prev, now);
            let shift = |r: i32| r.saturating_sub(pushed);
            let e = if e == i32::MAX { e } else { shift(e) };
            let keep_above = cut.map(shift);
            let chunk = copy_chunk(engine, e, rows, overlap);
            (chunk, now, keep_above)
        };
        copied(chunk.lines.iter().map(Vec::len).sum());
        prev = now;
        let first = *base.get_or_insert(now);
        end = chunk.next;
        cut = chunk.cut;
        // Into the first chunk's coordinates (rows pushed since then moved these up).
        let delta = rows_between(first, now);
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

/// The rows-scrolled count's change from `from` to `to`, signed (a taller resize lowers the
/// count) and clamped so shifting a line by it cannot overflow.
fn rows_between(from: u64, to: u64) -> i32 {
    let half = i64::from(i32::MAX) / 2;
    (to as i64).wrapping_sub(from as i64).clamp(-half, half) as i32
}

/// `line`, live-relative when the rows-scrolled count was `base` (mod 2^32), relative to the
/// live screen now that the count is `now`: the rows scrolled since moved it up as many lines.
/// A `base` ahead of `now` (from a count that restarted, e.g. across a takeover) moves it down.
pub(crate) fn line_now(line: i32, base: u32, now: u64) -> i32 {
    let since = (now as u32).wrapping_sub(base) as i32;
    line.saturating_sub(since)
}

/// The primary screen's viewport in absolute rows: row `n` is the `n`th row the screen ever
/// had, counted with the engine's [`rows_scrolled`](TermEngine::rows_scrolled) count, so output does not
/// move it. Keeps what callers need of the engine as plain numbers. All live (also during a
/// hold): the count, history, offset and cursor go together.
#[cfg(any(unix, test))]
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
    /// The engine's [`scroll_epoch`](TermEngine::scroll_epoch): absolute rows taken in another epoch
    /// name other rows now.
    pub(crate) lost: u64,
}

#[cfg(any(unix, test))]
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

/// The engine's [`Viewport`]; `None` on the alternate screen (its rows are not counted, and it
/// has no history).
#[cfg(any(unix, test))]
pub(crate) fn viewport(engine: &dyn TermEngine) -> Option<Viewport> {
    if engine.alt_screen() {
        return None;
    }
    let scrolled = engine.rows_scrolled();
    Some(Viewport {
        scrolled,
        lost: engine.scroll_epoch(),
        history: engine.history_size() as u64,
        offset: engine.display_offset() as u64,
        cursor: scrolled + engine.cursor_line().max(0) as u64,
    })
}

/// Scroll the view back by `offset` rows (0 = the live screen; clamped to the history).
#[cfg(unix)]
pub(crate) fn scroll_to_offset(engine: &mut dyn TermEngine, offset: u64) {
    let want = offset.min(engine.history_size() as u64) as i64;
    let cur = engine.display_offset() as i64;
    if want != cur {
        engine.scroll_display((want - cur) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::conformance::test_sink;
    use crate::engine::{new_engine, EngineKind};
    use crate::Size;
    #[cfg(unix)]
    use crate::{CommandSpec, Session};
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

    fn texts(m: &[Match]) -> Vec<(i32, u16, u16)> {
        m.iter().map(|m| (m.line, m.col_start, m.col_end)).collect()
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
        assert!(
            s.scrolled_rows() > s.history_size() as u64,
            "history is full"
        );
        if s.engine() == EngineKind::Alacritty {
            // Ghostty trims whole pages, so it keeps somewhat fewer rows.
            assert_eq!(s.history_size(), crate::scrollback_lines());
        }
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

    /// The search tests that need only an engine, run on every engine
    /// (`search_conformance!(name, kind)`): the matcher, the chunked copy over
    /// [`wraps`](TermEngine::wraps) / [`row`](TermEngine::row), the anchors over
    /// [`rows_scrolled`](TermEngine::rows_scrolled), and engine-fed forms of the session tests
    /// above (which run through a PTY on the session's engine).
    macro_rules! search_conformance {
        ($name:ident, $kind:expr) => {
            mod $name {
                use super::*;
                use crate::engine::conformance::{lines, row_text};

                fn engine(cols: u16, rows: u16) -> Box<dyn TermEngine> {
                    new_engine($kind, Size { cols, rows }, test_sink()).expect("engine")
                }

                fn feed(text: &str, cols: u16, rows: u16) -> SharedEngine {
                    let mut engine = engine(cols, rows);
                    engine.write(text.as_bytes());
                    Mutex::new(engine)
                }

                /// The viewport row a live-relative `line` is drawn on (`None`: not in view).
                fn view_row(t: &SharedEngine, line: i32) -> Option<i32> {
                    let e = lock(t);
                    let row = line + e.display_offset() as i32;
                    (0..e.size().rows as i32).contains(&row).then_some(row)
                }

                /// The column of the first cell holding `ch` on row `line`.
                fn col_of(t: &SharedEngine, line: i32, ch: char) -> u16 {
                    let mut out = Vec::new();
                    lock(t).row(line, &mut out);
                    out.iter()
                        .find(|r| r.first && r.c == ch)
                        .unwrap_or_else(|| panic!("no {ch:?} on row {line}"))
                        .col
                }

                #[test]
                fn finds_visible_and_case() {
                    let t = feed("hello World\r\nxx world\r\nDONE", 40, 10);
                    let m = search_term(&t, "world", o(false));
                    assert_eq!(texts(&m), [(0, 6, 11), (1, 3, 8)]);
                    let m = search_term(&t, "world", o(true));
                    assert_eq!(texts(&m), [(1, 3, 8)]);
                    assert!(search_term(&t, "", o(false)).is_empty());
                    assert!(search_term(&t, "zzz", o(false)).is_empty());
                }

                #[test]
                fn finds_in_history_with_negative_lines_and_scrolls() {
                    let text: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
                    let t = feed(&format!("{text}DONE"), 40, 10);
                    let m = search_term(&t, "line5", o(true));
                    // line5, line50..line59
                    assert_eq!(m.len(), 11);
                    assert!(m[0].line < 0);
                    assert!(m.windows(2).all(|w| w[0].line < w[1].line));
                    assert_eq!(row_text(&**lock(&t), m[0].line), "line5");
                    lock(&t).scroll_to(m[0].line);
                    assert_eq!(view_row(&t, m[0].line), Some(5), "centred");
                    // Back to live output.
                    lock(&t).scroll_to(9);
                    assert_eq!(lock(&t).display_offset(), 0);
                }

                #[test]
                fn scroll_to_since_aims_where_the_line_is_after_more_output() {
                    let text: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
                    let t = feed(&format!("{text}DONE\r\n"), 40, 10);
                    let (m, base) = search_term_until(&t, "line5", o(true), &|| false).unwrap();
                    assert_eq!(base, lock(&t).rows_scrolled());
                    let more: String = (0..7).map(|i| format!("more{i}\r\n")).collect();
                    lock(&t).write(format!("{more}AGAIN").as_bytes());
                    let now = lock(&t).rows_scrolled();
                    assert_eq!(now, base + 7);
                    let line = line_now(m[0].line, base as u32, now);
                    assert_eq!(row_text(&**lock(&t), line), "line5");
                    lock(&t).scroll_to(line);
                    assert!(view_row(&t, line).is_some(), "line not in view");
                }

                #[test]
                fn matches_across_soft_wrap() {
                    // 10 columns: the 25-char token wraps over three rows.
                    let t = feed("abcdefghijKLMNOPQRSTuvwxy\r\nDONE", 10, 8);
                    let m = search_term(&t, "ijKLMN", o(true));
                    assert_eq!(m.len(), 1);
                    assert_eq!((m[0].line, m[0].col_start), (0, 8));
                    assert_eq!((m[0].end_line, m[0].col_end), (1, 4));
                    // A hard newline must not join.
                    assert!(search_term(&t, "yDONE", o(true)).is_empty());
                }

                #[test]
                fn unicode_wide_and_combining() {
                    let t = feed(
                        "Xin ch\u{e0}o Vi\u{1ec7}t Nam\r\n\u{4f60}\u{597d} world\r\ne\u{301}a\r\nDONE",
                        40,
                        10,
                    );
                    let m = search_term(&t, "Việt", o(true));
                    assert_eq!(texts(&m), [(0, 9, 13)]);
                    assert_eq!(search_term(&t, "VIỆT", o(false)).len(), 1);
                    // Wide chars occupy two columns each.
                    assert_eq!(texts(&search_term(&t, "好 w", o(true))), [(1, 2, 6)]);
                    // Combining mark attached to its cell.
                    assert_eq!(texts(&search_term(&t, "e\u{301}a", o(true))), [(2, 0, 2)]);
                }

                #[test]
                fn caps_results_and_is_fast_on_big_history() {
                    let text: String =
                        (0..5000).map(|i| format!("foo bar baz foo {i}\r\n")).collect();
                    let t = feed(&format!("{text}DONE"), 80, 24);
                    let start = std::time::Instant::now();
                    let m = search_term(&t, "foo", o(false));
                    let el = start.elapsed();
                    assert_eq!(m.len(), MAX_MATCHES);
                    assert!(el < std::time::Duration::from_millis(500), "slow: {el:?}");
                    let start = std::time::Instant::now();
                    assert!(search_term(&t, "nomatchhere", o(false)).is_empty());
                    let el = start.elapsed();
                    assert!(el < std::time::Duration::from_millis(500), "slow: {el:?}");
                }

                /// A match's `line + base` stays the same under output also once the scrollback
                /// is full (Ghostty trims it by whole pages).
                #[test]
                fn anchors_are_stable_once_scrollback_is_full() {
                    // Past the 5,000-line limit by more than a page: Ghostty has trimmed.
                    let rows: String = (0..12_000).map(|i| format!("row{i}\r\n")).collect();
                    let t = feed(&format!("{rows}DONE\r\n"), 40, 10);
                    {
                        let e = lock(&t);
                        assert!(e.rows_scrolled() > e.history_size() as u64, "history is full");
                    }
                    let (m1, base1) = search_term_until(&t, "row11990", o(true), &|| false).unwrap();
                    assert_eq!(m1.len(), 1);
                    let more: String = (0..300).map(|i| format!("more{i}\r\n")).collect();
                    lock(&t).write(format!("{more}FIN").as_bytes());
                    let (m2, base2) = search_term_until(&t, "row11990", o(true), &|| false).unwrap();
                    assert_eq!(m2.len(), 1);
                    assert!(m2[0].line < m1[0].line, "output moved the line up");
                    assert_eq!(
                        i64::from(m1[0].line) + base1 as i64,
                        i64::from(m2[0].line) + base2 as i64,
                        "the anchor moved"
                    );
                }

                /// Review Focus 5: a grapheme cluster (one wide cell once a program turns mode
                /// 2027 on, wherever the engine puts it otherwise) neither hides the text after
                /// it nor breaks a match across it, on screen or in history.
                #[test]
                fn search_finds_text_after_cluster() {
                    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
                    for mode in ["\x1b[?2027h", "\x1b[?2027l"] {
                        let text = format!(
                            "{mode}a{family}b tail\r\nx\u{1F1EF}\u{1F1F5}flag e\u{301}nd\r\n"
                        );
                        let t = feed(&text, 20, 10);
                        let b = col_of(&t, 0, 'b');
                        assert!(b >= 3, "{mode:?}: 'b' after a wide cluster, at {b}");
                        let m = search_term(&t, "b tail", o(true));
                        assert_eq!(texts(&m), [(0, b, b + 6)], "{mode:?}");
                        let whole = format!("a{family}b");
                        let m = search_term(&t, &whole, o(true));
                        assert_eq!(texts(&m), [(0, 0, b + 1)], "{mode:?}");
                        assert_eq!(search_term(&t, "flag", o(true)).len(), 1, "{mode:?}");
                        assert_eq!(search_term(&t, "e\u{301}nd", o(true)).len(), 1, "{mode:?}");
                        // The same rows from history.
                        lock(&t).write(&lines(0..20));
                        let m = search_term(&t, "b tail", o(true));
                        assert_eq!(m.len(), 1, "{mode:?}");
                        assert!(m[0].line < 0, "{mode:?}: in history");
                        assert_eq!(col_of(&t, m[0].line, 'b'), b, "{mode:?}");
                        assert_eq!((m[0].col_start, m[0].col_end), (b, b + 6), "{mode:?}");
                        assert_eq!(search_term(&t, &whole, o(true)).len(), 1, "{mode:?}");
                    }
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

                /// Branch review M3: a taller resize between two chunks pulls rows back out of
                /// history, so the rows-scrolled count goes down. The search still finds every
                /// older match, at lines that name the same text relative to its base.
                #[test]
                fn a_resize_that_lowers_the_count_between_chunks_keeps_older_matches() {
                    let text: String = (0..300).map(|i| format!("foo {i}\r\n")).collect();
                    let t = feed(&text, 40, 10);
                    let before = lock(&t).rows_scrolled();
                    let chunks = std::cell::Cell::new(0);
                    let (m, base) = search_chunked(&t, "foo", o(true), 10 * 40, &|| {
                        chunks.set(chunks.get() + 1);
                        if chunks.get() == 3 {
                            lock(&t).resize(Size { cols: 40, rows: 30 });
                        }
                        false
                    })
                    .unwrap();
                    let now = lock(&t).rows_scrolled();
                    assert!(now < before, "the taller screen lowered the count");
                    assert_eq!(base, before);
                    let found: Vec<String> = m
                        .iter()
                        .map(|m| row_text(&**lock(&t), line_now(m.line, base as u32, now)))
                        .collect();
                    let want: Vec<String> = (0..300).map(|i| format!("foo {i}")).collect();
                    assert_eq!(found, want);
                    assert!(chunks.get() > 3, "the resize landed between chunks");
                }

                /// Branch review M1: a search while a synchronized update holds output back
                /// reads the live rows, and its base is the live count that goes with them
                /// (Ghostty parses held output at once; alacritty leaves it unparsed), so its
                /// anchors still name the same text once the hold ends.
                #[test]
                fn a_search_during_a_hold_pairs_live_lines_with_the_live_count() {
                    let text: String = (0..30).map(|i| format!("foo {i}\r\n")).collect();
                    let t = feed(&text, 40, 10);
                    let more: String = (0..15).map(|i| format!("bar {i}\r\n")).collect();
                    lock(&t).write(format!("\x1b[?2026h{more}").as_bytes());
                    assert!(lock(&t).sync_deadline().is_some(), "the hold is open");
                    let (m, base) = search_term_until(&t, "foo", o(true), &|| false).unwrap();
                    {
                        let e = lock(&t);
                        assert_eq!(base, e.rows_scrolled(), "the base is the live count");
                        assert!(e.history_size() as u64 <= e.rows_scrolled(), "live history");
                    }
                    lock(&t).end_sync();
                    let now = lock(&t).rows_scrolled();
                    let found: Vec<String> = m
                        .iter()
                        .map(|m| row_text(&**lock(&t), line_now(m.line, base as u32, now)))
                        .collect();
                    let want: Vec<String> = (0..30).map(|i| format!("foo {i}")).collect();
                    assert_eq!(found, want);
                }

                #[test]
                fn history_is_reported_with_the_lines() {
                    let text: String = (0..100).map(|i| format!("foo {i}\r\n")).collect();
                    let t = feed(&text, 40, 10);
                    let (m, history) = search_term_until(&t, "foo", o(true), &|| false).unwrap();
                    assert_eq!(history, lock(&t).history_size() as u64);
                    assert_eq!(history, lock(&t).rows_scrolled());
                    assert!(m.iter().all(|m| m.line + history as i32 >= 0));
                }

                #[test]
                fn cap_keeps_newest_in_top_down_order() {
                    let text: String = (0..3000).map(|i| format!("foo {i}\r\n")).collect();
                    let t = feed(&text, 40, 10);
                    let m = search_term(&t, "foo", o(true));
                    assert_eq!(m.len(), MAX_MATCHES);
                    assert!(m.windows(2).all(|w| w[0].line < w[1].line));
                    let cursor = lock(&t).cursor_line();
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

                /// Final review S10: accents count both ways: "e" does not match "é" (NFC or
                /// NFD) any more than "é" matches "e"; an accented needle still matches either
                /// form.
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

                /// Final review S9: one logical line wrapped over the whole history is copied in
                /// bounded chunks (not all under one lock), and still every match is found
                /// exactly once, also across the places where the line was cut.
                #[test]
                fn a_huge_wrapped_line_is_copied_in_bounded_chunks() {
                    let cols: usize = 10;
                    let body: String = (0..2000).map(|i| format!("ab{:03}", i % 1000)).collect();
                    let t = feed(&format!("{body}\r\nDONE"), cols as u16, 8);
                    let rows = lock(&t).history_size() + 8;
                    assert!(rows > 900, "the line fills the history: {rows}");
                    let all = search_chunked(&t, "b99", o(true), usize::MAX / 2, &|| false)
                        .unwrap()
                        .0;
                    assert_eq!(all.len(), 2 * 10, "{all:?}");
                    for budget in [cols, 3 * cols, 7 * cols + 3, 64 * cols] {
                        let copied = std::cell::Cell::new(0usize);
                        let got =
                            search_chunked_probe(&t, "b99", o(true), budget, &|| false, &|n| {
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

                /// [`viewport`] over an engine: height changes keep the cursor's absolute row
                /// and the text at absolute rows; the alternate screen has none.
                #[cfg(unix)]
                #[test]
                fn engine_viewport_keeps_absolute_rows_over_resizes() {
                    let size = |rows| Size { cols: 20, rows };
                    let mut e = engine(20, 6);
                    let out: String = (0..30).map(|i| format!("\r\nline {i}")).collect();
                    e.write(out.as_bytes());
                    let text = |e: &dyn TermEngine, row: u64| {
                        row_text(e, (row as i64 - e.rows_scrolled() as i64) as i32)
                    };
                    let view = viewport(&*e).unwrap();
                    assert_eq!(text(&*e, view.cursor), "line 29");
                    assert_eq!(text(&*e, 11), "line 10");
                    for rows in [3, 10, 2, 6, 40, 6, 1, 6] {
                        e.resize(size(rows));
                        let v = viewport(&*e).unwrap();
                        assert_eq!(v.cursor, view.cursor, "rows {rows}");
                        assert_eq!(text(&*e, 11), "line 10", "rows {rows}");
                        assert!(v.scrolled >= v.history);
                    }
                    assert_eq!(viewport(&*e), Some(view));
                    e.write(b"\x1b[?1049h");
                    assert_eq!(viewport(&*e), None);
                }

                #[test]
                fn match_cannot_start_on_combining_mark() {
                    let t = feed("e\u{301}", 10, 2);
                    assert!(search_term(&t, "\u{301}", o(true)).is_empty());
                }
            }
        };
    }

    search_conformance!(alacritty, EngineKind::Alacritty);
    #[cfg(all(feature = "ghostty", target_os = "macos"))]
    search_conformance!(ghostty, EngineKind::Ghostty);
}
