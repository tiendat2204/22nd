//! [`TermEngine`] on alacritty_terminal: a `Term`, its parser and the rows-scrolled count.

use std::sync::atomic::Ordering;
use std::time::Instant;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

use super::{EngineKind, Raw, TermEngine};
use crate::screen::{self, Screen, Size};
use crate::session::{Dims, EventProxy};
use crate::{search, state};

pub(crate) struct AlacrittyEngine {
    term: Term<EventProxy>,
    parser: Processor<StdSyncHandler>,
    /// Rows ever scrolled into the primary screen's history (see `search::advance_counted`).
    scrolled: search::ScrollCount,
    /// Bytes parsed per counted piece: no more than the scrollback, so one piece cannot
    /// scroll more rows than history holds.
    piece: usize,
}

impl AlacrittyEngine {
    /// An empty terminal of `size` (already normalized), its events going to `sink`.
    pub(crate) fn new(size: Size, sink: EventProxy) -> AlacrittyEngine {
        let term = Term::new(crate::term_config(), &Dims::from(size), sink);
        AlacrittyEngine::from_term(term, 0)
    }

    /// Wrap a restored `term`; the rows-scrolled count starts at `history_rows` (the
    /// restored history size).
    pub(crate) fn from_term(term: Term<EventProxy>, history_rows: u64) -> AlacrittyEngine {
        AlacrittyEngine {
            term,
            parser: Processor::new(),
            scrolled: search::ScrollCount::new(history_rows),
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
        search::advance_counted(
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
        search::count_scrolled(&mut self.term, &self.scrolled, |t| parser.stop_sync(t));
    }

    fn resize(&mut self, size: Size) {
        search::resize_counted(&mut self.term, &self.scrolled, Dims::from(size));
    }

    fn size(&self) -> Size {
        let grid = self.term.grid();
        Size {
            cols: grid.columns() as u16,
            rows: grid.screen_lines() as u16,
        }
    }

    fn snapshot(&self) -> Screen {
        screen::snapshot(&self.term)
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
        search::scroll_term_to(&mut self.term, line);
    }

    fn rows_scrolled(&self) -> u64 {
        self.scrolled.load(Ordering::Acquire)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::conformance::{lines, test_sink, text};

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
}
