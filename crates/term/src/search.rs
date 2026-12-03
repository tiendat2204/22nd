//! Search over the visible screen and scrollback.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::Term;

/// Search options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchOpts {
    pub case_sensitive: bool,
    /// Reserved; regex matching is not implemented yet and is treated as a literal search.
    pub regex: bool,
}

/// One hit. Lines are absolute: 0 is the first visible row of the live screen, history is negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub line: i32,
    pub col_start: u16,
    /// Exclusive, on `end_line`.
    pub col_end: u16,
    /// Row where the match ends; differs from `line` for a match across a soft wrap.
    pub end_line: i32,
}

pub(crate) const MAX_MATCHES: usize = 1000;

/// One searchable character with the cell it came from.
struct Ch {
    c: char,
    line: i32,
    col: u16,
    /// Columns the owning cell spans (2 for a wide character).
    width: u16,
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

/// Search every row, joining soft-wrapped rows into one logical line.
pub(crate) fn search_term<T>(term: &Term<T>, query: &str, opts: SearchOpts) -> Vec<Match> {
    let needle: Vec<char> = query
        .chars()
        .map(|c| fold(c, opts.case_sensitive))
        .collect();
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let grid = term.grid();
    let cols = grid.columns();
    let first = -(grid.history_size() as i32);
    let last = grid.screen_lines() as i32 - 1;

    let mut hay: Vec<Ch> = Vec::new();
    let mut folded: Vec<char> = Vec::new();
    for line in first..=last {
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
            let mut push = |c: char| {
                hay.push(Ch {
                    c,
                    line,
                    col: col as u16,
                    width,
                });
            };
            push(cell.c);
            for &z in cell.zerowidth().unwrap_or(&[]) {
                push(z);
            }
        }
        let wraps = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        if wraps && line < last {
            continue;
        }
        // End of a logical line: drop trailing blanks, then scan.
        while hay.last().is_some_and(|h| h.c == ' ') {
            hay.pop();
        }
        if hay.len() >= needle.len() {
            folded.clear();
            folded.extend(hay.iter().map(|h| fold(h.c, opts.case_sensitive)));
            let mut i = 0;
            while i + needle.len() <= folded.len() {
                if folded[i] == needle[0] && folded[i..i + needle.len()] == needle[..] {
                    let (s, e) = (&hay[i], &hay[i + needle.len() - 1]);
                    out.push(Match {
                        line: s.line,
                        col_start: s.col,
                        col_end: e.col + e.width,
                        end_line: e.line,
                    });
                    if out.len() >= MAX_MATCHES {
                        return out;
                    }
                    i += needle.len();
                } else {
                    i += 1;
                }
            }
        }
        hay.clear();
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandSpec, Session, Size};
    use std::time::{Duration, Instant};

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
            regex: false,
        }
    }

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
}
