//! The same behaviour tests for every [`TermEngine`](super::TermEngine):
//! `engine_conformance!(name, make)` expands to a `mod name` of them, `make` building a fresh
//! engine of the given size on a [`test_sink`].

use std::cell::RefCell;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use crate::screen::Screen;
use crate::screen::Size;
use crate::session::{lock, EventProxy, Parts, TermEvent, WriterMsg};

/// What a [`test_sink`] saw: replies queued for the writer, the title, the hook's events.
pub(crate) struct Probe {
    input_rx: Receiver<WriterMsg>,
    title: Arc<Mutex<Option<String>>>,
    events: Arc<Mutex<Vec<TermEvent>>>,
}

impl Probe {
    pub(crate) fn replies(&self) -> Vec<Vec<u8>> {
        self.input_rx
            .try_iter()
            .filter_map(|m| m.bytes().map(<[u8]>::to_vec))
            .collect()
    }

    pub(crate) fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    pub(crate) fn events(&self) -> Vec<TermEvent> {
        lock(&self.events).clone()
    }
}

thread_local! {
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
}

/// A fresh event sink, as a session builds one; its [`Probe`] is kept for [`probe`] (per test
/// thread, the last sink made).
pub(crate) fn test_sink() -> EventProxy {
    let mut sink = None;
    let parts = Parts::new(|proxy| {
        sink = Some(proxy.clone());
        let size = Size { cols: 2, rows: 1 };
        Ok((
            super::new_engine(super::EngineKind::Alacritty, size, proxy)?,
            None,
        ))
    })
    .expect("parts");
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    *lock(&parts.hook) = Some(Box::new(move |e| lock(&seen).push(e)));
    PROBE.with(|p| {
        *p.borrow_mut() = Some(Probe {
            input_rx: parts.input_rx,
            title: parts.title,
            events,
        })
    });
    sink.expect("sink")
}

/// The [`Probe`] of this thread's last [`test_sink`].
pub(crate) fn probe() -> Probe {
    PROBE
        .with(|p| p.borrow_mut().take())
        .expect("no test_sink made")
}

/// Row `row` of `s` as text: wide spacers skipped, trailing blanks trimmed.
pub(crate) fn text(s: &Screen, row: u16) -> String {
    let cols = s.size.cols as usize;
    let start = row as usize * cols;
    let t: String = s.cells[start..start + cols]
        .iter()
        .filter(|c| !c.wide_spacer)
        .flat_map(|c| std::iter::once(c.ch).chain(c.zerowidth.iter().copied()))
        .collect();
    t.trim_end().to_owned()
}

/// `"line {i}\r\n"` for `i` in `range`.
pub(crate) fn lines(range: std::ops::Range<usize>) -> Vec<u8> {
    range
        .map(|i| format!("line {i}\r\n"))
        .collect::<String>()
        .into_bytes()
}

/// Run `body` with `TWENTY2ND_SCROLLBACK_LINES=lines`. The scrollback size is read once per
/// process, so `body` runs in a child test process: the test at `path` (`module_path!()` plus
/// its name) run again, alone, with the variable set. The parent passes when the child does.
pub(crate) fn with_scrollback(path: &str, lines: usize, body: impl FnOnce()) {
    const CHILD: &str = "TWENTY2ND_TEST_SCROLLBACK_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert_eq!(crate::scrollback_lines(), lines, "the child's scrollback");
        return body();
    }
    let name = path.split_once("::").map_or(path, |(_, p)| p);
    let out = std::process::Command::new(std::env::current_exe().expect("test exe"))
        .args([
            name,
            "--exact",
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env("TWENTY2ND_SCROLLBACK_LINES", lines.to_string())
        .output()
        .expect("run the child test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Row `line` of `e` as text: trailing blanks trimmed.
pub(crate) fn row_text(e: &dyn super::TermEngine, line: i32) -> String {
    let mut out = Vec::new();
    e.row(line, &mut out);
    let t: String = out.iter().map(|r| r.c).collect();
    t.trim_end().to_owned()
}

/// `engine_conformance!(name, make)` runs every test. An engine still being built can mark
/// groups with attributes (`#[ignore = "…"]`): `snapshot: [..]` for the tests that read
/// [`snapshot`](super::TermEngine::snapshot), `history: [..]` for those that need history,
/// viewport scrolling, `rows_scrolled`, `wraps` or `row` (a test that needs both carries both).
macro_rules! engine_conformance {
    ($name:ident, $make:expr) => {
        $crate::engine::conformance::engine_conformance!($name, $make, snapshot: [], history: []);
    };
    ($name:ident, $make:expr, snapshot: [$(#[$snap:meta])*], history: [$(#[$hist:meta])*]) => {
        $crate::engine::conformance::engine_conformance!(
            $name, $make,
            snapshot: [$(#[$snap])*], history: [$(#[$hist])*], zero_scrollback: []
        );
    };
    (
        $name:ident, $make:expr,
        snapshot: [$(#[$snap:meta])*],
        history: [$(#[$hist:meta])*],
        zero_scrollback: [$(#[$zero:meta])*]
    ) => {
        mod $name {
            #![allow(clippy::bool_assert_comparison)]
            use std::time::Instant;

            use $crate::engine::conformance::{
                lines, probe, row_text, test_sink, text, with_scrollback,
            };
            #[allow(unused_imports)]
            use $crate::engine::*;
            use $crate::screen::{palette, Rgb, Size};
            use $crate::session::TermEvent;

            fn make(cols: u16, rows: u16) -> Box<dyn TermEngine> {
                let f: fn(Size) -> Box<dyn TermEngine> = $make;
                f(Size { cols, rows })
            }

            #[test]
            $(#[$snap])*
            fn write_then_snapshot_text_and_cursor() {
                let mut e = make(20, 5);
                e.write(b"hello\r\nworld");
                let s = e.snapshot();
                assert_eq!(s.size, Size { cols: 20, rows: 5 });
                assert_eq!(e.size(), Size { cols: 20, rows: 5 });
                assert_eq!(s.cells.len(), 100);
                assert_eq!(s.wrapped.len(), 5);
                assert_eq!(text(&s, 0), "hello");
                assert_eq!(text(&s, 1), "world");
                assert_eq!(s.cursor, (5, 1));
                assert!(s.cursor_visible);
                assert_eq!(e.cursor_line(), 1);
                assert_eq!((s.display_offset, s.alt_screen), (0, false));
            }

            #[test]
            $(#[$snap])*
            fn wide_cjk_has_spacer() {
                let mut e = make(10, 2);
                e.write("中a".as_bytes());
                let s = e.snapshot();
                assert_eq!(s.cells[0].ch, '中');
                assert!(s.cells[0].wide && !s.cells[0].wide_spacer);
                assert!(s.cells[1].wide_spacer && !s.cells[1].wide);
                assert_eq!(s.cells[2].ch, 'a');
                assert!(!s.cells[2].wide && !s.cells[2].wide_spacer);
                assert_eq!(s.cursor, (3, 0));
            }

            #[test]
            $(#[$snap])*
            fn sgr_colours_resolve() {
                let mut e = make(10, 2);
                e.write(b"\x1b[31mA\x1b[38;5;208mB\x1b[38;2;10;200;30mC\x1b[0mD\x1b[41mE");
                let s = e.snapshot();
                assert_eq!(s.cells[0].fg, palette::ANSI[1]);
                assert_eq!(s.cells[1].fg, palette::indexed(208));
                assert_eq!(s.cells[2].fg, Rgb(0x0a, 0xc8, 0x1e));
                assert_eq!(s.cells[3].fg, palette::DEFAULT_FG);
                assert_eq!(s.cells[3].bg, palette::DEFAULT_BG);
                assert_eq!(s.cells[4].bg, palette::ANSI[1]);
            }

            #[test]
            $(#[$snap])*
            fn alt_screen_toggles_and_restores_primary() {
                let mut e = make(20, 5);
                e.write(b"primary");
                e.write(b"\x1b[?1049h");
                let s = e.snapshot();
                assert!(s.alt_screen && e.alt_screen());
                assert_eq!(text(&s, 0), "");
                // Entering keeps the cursor where it was.
                assert_eq!(e.snapshot().cursor, (7, 0));
                e.write(b"\x1b[Halt");
                assert_eq!(text(&e.snapshot(), 0), "alt");
                e.write(b"\x1b[?1049l");
                let s = e.snapshot();
                assert!(!s.alt_screen && !e.alt_screen());
                assert_eq!(text(&s, 0), "primary");
                assert_eq!(s.cursor, (7, 0));
            }

            #[test]
            $(#[$snap])*
            fn bracketed_paste_and_app_cursor_modes() {
                let mut e = make(20, 5);
                let s = e.snapshot();
                assert!(!s.bracketed_paste && !s.app_cursor);
                e.write(b"\x1b[?2004h\x1b[?1h");
                let s = e.snapshot();
                assert!(s.bracketed_paste && s.app_cursor);
                e.write(b"\x1b[?2004l\x1b[?1l");
                let s = e.snapshot();
                assert!(!s.bracketed_paste && !s.app_cursor);
            }

            #[test]
            $(#[$hist])*
            fn rows_scrolled_counts_lines() {
                let mut e = make(20, 10);
                assert_eq!(e.rows_scrolled(), 0);
                e.write(&lines(0..100));
                // 101 rows used (the cursor sits on an empty last row) on a 10-row screen.
                assert_eq!(e.rows_scrolled(), 91);
                assert_eq!(e.history_size(), 91);
                // Split writes count the same.
                let mut e = make(20, 10);
                for b in lines(0..100).chunks(7) {
                    e.write(b);
                }
                assert_eq!(e.rows_scrolled(), 91);
            }

            #[test]
            $(#[$hist])*
            fn alt_screen_rows_not_counted() {
                let mut e = make(20, 10);
                e.write(b"\x1b[?1049h");
                e.write(&lines(0..100));
                assert_eq!(e.rows_scrolled(), 0);
                e.write(b"\x1b[?1049l");
                assert_eq!(e.rows_scrolled(), 0);
                assert_eq!(e.history_size(), 0);
                e.write(&lines(0..20));
                assert_eq!(e.rows_scrolled(), 11);
            }

            #[test]
            $(#[$snap])*
            $(#[$hist])*
            fn scroll_display_and_offset() {
                let mut e = make(20, 10);
                e.write(&lines(0..30));
                assert_eq!(e.history_size(), 21);
                assert_eq!(e.display_offset(), 0);
                assert_eq!(text(&e.snapshot(), 0), "line 21");
                e.scroll_display(5);
                assert_eq!(e.display_offset(), 5);
                let s = e.snapshot();
                assert_eq!(s.display_offset, 5);
                assert_eq!(text(&s, 0), "line 16");
                e.scroll_display(-100);
                assert_eq!(e.display_offset(), 0);
                e.scroll_display(1000);
                assert_eq!(e.display_offset(), 21);
                assert_eq!(text(&e.snapshot(), 0), "line 0");
            }

            #[test]
            $(#[$snap])*
            $(#[$hist])*
            fn scroll_to_centres_off_screen_line() {
                let mut e = make(20, 10);
                e.write(&lines(0..30));
                // Live row 0 holds "line 21", so line -15 holds "line 6".
                e.scroll_to(-15);
                let s = e.snapshot();
                assert_eq!(s.display_offset, 20);
                assert_eq!(text(&s, 5), "line 6");
                // Already on screen: nothing moves.
                e.scroll_to(-12);
                assert_eq!(e.display_offset(), 20);
                // Clamped to the top of history.
                e.scroll_to(-21);
                assert_eq!(e.display_offset(), 21);
                // A live line off screen is centred too (row 5 at offset 2).
                e.scroll_to(3);
                assert_eq!(e.display_offset(), 2);
            }

            #[test]
            $(#[$hist])*
            fn wraps_and_row_skip_spacers() {
                let mut e = make(10, 5);
                e.write("0123456789AB中\r\n012345678中\r\ne\u{301}".as_bytes());
                assert!(e.wraps(0));
                assert!(!e.wraps(1));
                // A wide char that did not fit leaves a spacer at the row end and wraps.
                assert!(e.wraps(2));
                assert!(!e.wraps(3));
                assert!(!e.wraps(-1) && !e.wraps(5), "out of range");

                let mut out = Vec::new();
                e.row(1, &mut out);
                let cells: Vec<(char, u16, u16)> = out
                    .iter()
                    .filter(|r| r.c != ' ')
                    .map(|r| (r.c, r.col, r.width))
                    .collect();
                assert_eq!(cells, [('A', 0, 1), ('B', 1, 1), ('中', 2, 2)]);
                assert!(out.iter().all(|r| r.line == 1 && r.first && r.col != 3));
                assert_eq!(out.len(), 9, "10 columns minus one spacer");

                out.clear();
                e.row(2, &mut out);
                assert_eq!(out.len(), 9, "the leading spacer is skipped");
                assert!(out.iter().all(|r| r.col < 9));
                out.clear();
                e.row(3, &mut out);
                assert_eq!((out[0].c, out[0].width), ('中', 2));

                // Appends; a combining mark follows its base, not first.
                e.row(4, &mut out);
                let mark: Vec<(char, u16, bool)> = out
                    .iter()
                    .filter(|r| r.line == 4)
                    .take(2)
                    .map(|r| (r.c, r.col, r.first))
                    .collect();
                assert_eq!(mark, [('e', 0, true), ('\u{301}', 0, false)]);
                assert_eq!(out[0].line, 3);

                let n = out.len();
                e.row(-1, &mut out);
                e.row(5, &mut out);
                assert_eq!(out.len(), n, "out of range appends nothing");
            }

            #[test]
            $(#[$snap])*
            $(#[$hist])*
            fn resize_reflows_and_keeps_cursor_on_text() {
                let mut e = make(10, 5);
                e.write(b"0123456789abcde");
                let s = e.snapshot();
                assert_eq!(
                    (text(&s, 0).as_str(), text(&s, 1).as_str()),
                    ("0123456789", "abcde")
                );
                assert_eq!(s.cursor, (5, 1));
                e.resize(Size { cols: 20, rows: 5 });
                assert_eq!(e.size(), Size { cols: 20, rows: 5 });
                let s = e.snapshot();
                assert_eq!(s.size, Size { cols: 20, rows: 5 });
                assert_eq!(text(&s, 0), "0123456789abcde");
                assert_eq!(s.cursor, (15, 0));
                assert!(!e.wraps(0));
                e.write(b"!");
                assert_eq!(text(&e.snapshot(), 0), "0123456789abcde!");
            }

            #[test]
            fn title_bell_and_replies_reach_sink() {
                let mut e = make(20, 5);
                let p = probe();
                e.write(b"\x1b]2;hello\x07");
                assert_eq!(p.title().as_deref(), Some("hello"));
                e.write(b"\x07");
                e.write(b"\x1b[2;3H\x1b[6n");
                e.write(b"\x1b[H\x1b[6n");
                assert_eq!(
                    p.events(),
                    [TermEvent::Title("hello".into()), TermEvent::Bell]
                );
                assert_eq!(p.replies(), [b"\x1b[2;3R".to_vec(), b"\x1b[1;1R".to_vec()]);
            }

            #[test]
            $(#[$snap])*
            $(#[$hist])*
            fn rows_scrolled_counts_rows_released_by_end_sync() {
                let mut e = make(20, 10);
                e.write(b"\x1b[?2026h");
                e.write(&lines(0..30));
                assert!(e.sync_deadline().is_some());
                e.end_sync();
                assert_eq!(e.sync_deadline(), None);
                assert_eq!(e.rows_scrolled(), 21);
                assert_eq!(text(&e.snapshot(), 0), "line 21");
            }

            #[test]
            $(#[$hist])*
            fn live_coordinates_ignore_the_viewport() {
                let mut e = make(10, 5);
                e.write(b"0123456789AB\r\n");
                e.write(&lines(0..10));
                e.write(b"tail");
                let rows = |e: &dyn TermEngine| {
                    (-8..5)
                        .map(|l| {
                            let mut out = Vec::new();
                            e.row(l, &mut out);
                            let t: String = out.iter().map(|r| r.c).collect();
                            (t.trim_end().to_owned(), e.wraps(l))
                        })
                        .collect::<Vec<_>>()
                };
                let before = (rows(&*e), e.cursor_line());
                assert_eq!(before.1, 4);
                assert_eq!(before.0[0], ("0123456789".to_owned(), true));
                assert_eq!(before.0[12].0, "tail");
                e.scroll_display(5);
                assert_eq!(e.display_offset(), 5);
                assert_eq!((rows(&*e), e.cursor_line()), before);
            }

            /// Review Focus 3: with a small scrollback (which Ghostty trims by whole pages)
            /// the count keeps rising by the true row count, and the rows still in history
            /// are where it says.
            #[test]
            $(#[$hist])*
            fn rows_scrolled_counts_past_full_history() {
                with_scrollback(
                    concat!(module_path!(), "::rows_scrolled_counts_past_full_history"),
                    64,
                    || {
                        // A third of the lines styled (Ghostty pages then hold fewer rows),
                        // some with a wide character.
                        let stream: Vec<u8> = (0..10_000)
                            .map(|i| match i % 3 {
                                0 => format!("\x1b[38;5;{}mline {i}\x1b[0m\r\n", i % 256),
                                1 if i % 7 == 1 => format!("line {i} 中\r\n"),
                                _ => format!("line {i}\r\n"),
                            })
                            .collect::<String>()
                            .into_bytes();
                        let check = |e: &dyn TermEngine, how: &str| {
                            // 10,001 rows used on a 10-row screen.
                            assert_eq!(e.rows_scrolled(), 9_991, "{how}");
                            let history = e.history_size();
                            assert!((1..9_991).contains(&history), "{how}: history {history}");
                            // Live row 0 holds line 9991, so row L holds line 9991 + L.
                            let oldest = -(history as i32);
                            for l in [oldest, oldest + 1, -1, 0, 8] {
                                let want = format!("line {}", 9_991 + l);
                                assert!(
                                    row_text(e, l).starts_with(&want),
                                    "{how}: row {l} {:?}",
                                    row_text(e, l)
                                );
                            }
                            assert_eq!(e.scroll_epoch(), 0, "{how}: the count was exact");
                        };
                        let mut e = make(20, 10);
                        e.write(&stream);
                        check(&*e, "one write");
                        let mut e = make(20, 10);
                        for b in stream.chunks(4093) {
                            e.write(b);
                        }
                        check(&*e, "4093-byte writes");
                        let mut e = make(20, 10);
                        for b in stream.chunks(7) {
                            e.write(b);
                        }
                        check(&*e, "7-byte writes");
                    },
                );
            }

            /// A resize while the alternate screen is up (vim open, window resized) moves
            /// the hidden primary screen's history; leaving counts that change, so an
            /// absolute row (`rows_scrolled` plus the live line) keeps its text, the cursor
            /// its absolute row, and the epoch does not move (prompt marks stay).
            #[test]
            $(#[$hist])*
            fn resize_on_the_alt_screen_is_counted_on_leaving() {
                fn abs_of(e: &dyn TermEngine, want: &str) -> Option<i64> {
                    let rows = i32::from(e.size().rows);
                    (-(e.history_size() as i32)..rows)
                        .find(|&l| row_text(e, l) == want)
                        .map(|l| e.rows_scrolled() as i64 + i64::from(l))
                }
                for (cols, rows) in [(20, 3), (20, 10), (20, 1), (20, 40), (12, 6), (40, 9)] {
                    let mut e = make(20, 6);
                    e.write(&lines(0..30));
                    let line = abs_of(&*e, "line 10").expect("line 10");
                    let cursor = e.rows_scrolled() as i64 + i64::from(e.cursor_line());
                    let epoch = e.scroll_epoch();
                    e.write(b"\x1b[?1049hvim");
                    e.resize(Size { cols, rows });
                    e.write(b"\x1b[?1049l");
                    let how = format!("{cols}x{rows}");
                    assert_eq!(abs_of(&*e, "line 10"), Some(line), "{how}");
                    assert_eq!(
                        e.rows_scrolled() as i64 + i64::from(e.cursor_line()),
                        cursor,
                        "{how}"
                    );
                    assert_eq!(e.scroll_epoch(), epoch, "{how}");
                }
            }

            /// The same with the switches cut across writes, and with a nested entry: the
            /// entry is seen wherever the write ends, and only the outer leave counts.
            #[test]
            $(#[$hist])*
            fn alt_screen_entry_cut_across_writes_or_nested_is_counted_on_leaving() {
                fn abs_of(e: &dyn TermEngine, want: &str) -> Option<i64> {
                    let rows = i32::from(e.size().rows);
                    (-(e.history_size() as i32)..rows)
                        .find(|&l| row_text(e, l) == want)
                        .map(|l| e.rows_scrolled() as i64 + i64::from(l))
                }
                let entries: [&[&[u8]]; 4] = [
                    &[b"\x1b[?104", b"9hvim"],
                    &[b"\x1b[", b"?1049", b"h", b"vim"],
                    &[b"\x1b[?1049hvim\x1b[?1049h"],
                    &[b"\x1b[?1049hvim", b"\x1b[?10", b"49hx"],
                ];
                for (n, entry) in entries.iter().enumerate() {
                    for (cols, rows) in [(20, 3), (20, 40)] {
                        let mut e = make(20, 6);
                        e.write(&lines(0..30));
                        let line = abs_of(&*e, "line 10").expect("line 10");
                        let epoch = e.scroll_epoch();
                        for w in entry.iter() {
                            e.write(w);
                        }
                        assert!(e.alt_screen());
                        e.resize(Size { cols, rows });
                        e.write(b"\x1b[?1049l");
                        assert!(!e.alt_screen());
                        let how = format!("entry {n}, {cols}x{rows}");
                        assert_eq!(abs_of(&*e, "line 10"), Some(line), "{how}");
                        assert_eq!(e.scroll_epoch(), epoch, "{how}");
                    }
                }
            }

            /// Output right after leaving the alternate screen, in the same write as the end
            /// of a leave cut across writes, is counted as on the primary screen, resized
            /// there or not.
            #[test]
            $(#[$hist])*
            fn output_after_a_leave_cut_across_writes_is_counted() {
                for resize in [false, true] {
                    let mut reference = make(20, 6);
                    let mut e = make(20, 6);
                    for e in [&mut reference, &mut e] {
                        e.write(&lines(0..30));
                        e.write(b"\x1b[?1049hvim");
                        if resize {
                            e.resize(Size { cols: 20, rows: 4 });
                            e.resize(Size { cols: 20, rows: 6 });
                        }
                    }
                    let mut tail = b"9l".to_vec();
                    tail.extend_from_slice(&lines(30..40));
                    reference.write(b"\x1b[?1049l");
                    reference.write(&tail[2..]);
                    e.write(b"\x1b[?104");
                    e.write(&tail);
                    let how = format!("resize {resize}");
                    assert_eq!(e.rows_scrolled(), reference.rows_scrolled(), "{how}");
                    assert_eq!(e.history_size(), reference.history_size(), "{how}");
                    assert_eq!(e.scroll_epoch(), reference.scroll_epoch(), "{how}");
                    assert_eq!(row_text(&*e, -1), "line 34", "{how}");
                }
            }

            /// A width change on the alternate screen rewraps the hidden primary screen's
            /// long lines: the history's change is counted, so its oldest row keeps its
            /// absolute row (rows below it shift by the rewrap, the documented drift), and
            /// the epoch does not move.
            #[test]
            $(#[$hist])*
            fn resize_on_the_alt_screen_rewraps_long_lines() {
                for (cols, rows) in [(12, 6), (7, 4), (40, 6)] {
                    let mut e = make(24, 6);
                    let long: Vec<u8> = (0..30)
                        .map(|i| format!("line {i:02} {}\r\n", "x".repeat(i % 3 * 5 + 4)))
                        .collect::<String>()
                        .into_bytes();
                    e.write(&long);
                    let history = e.history_size();
                    let oldest = e.rows_scrolled() as i64 - history as i64;
                    let epoch = e.scroll_epoch();
                    e.write(b"\x1b[?1049hvim");
                    e.resize(Size { cols, rows });
                    e.write(b"\x1b[?1049l");
                    let how = format!("{cols}x{rows}");
                    if cols < 24 {
                        assert!(e.history_size() > history + 6, "{how}: no rewrap");
                    }
                    let first = -(e.history_size() as i32);
                    assert!(row_text(&*e, first).starts_with("line 00"), "{how}");
                    assert_eq!(
                        e.rows_scrolled() as i64 - e.history_size() as i64,
                        oldest,
                        "{how}"
                    );
                    assert_eq!(e.scroll_epoch(), epoch, "{how}");
                }
            }

            /// Review Focus 3: with no scrollback at all, rows scrolled off the top are
            /// still counted.
            #[test]
            $(#[$hist])*
            $(#[$zero])*
            fn rows_scrolled_with_zero_scrollback() {
                with_scrollback(
                    concat!(module_path!(), "::rows_scrolled_with_zero_scrollback"),
                    0,
                    || {
                        let mut e = make(20, 10);
                        e.write(&lines(0..100));
                        assert_eq!(e.history_size(), 0);
                        assert_eq!(e.rows_scrolled(), 91);
                        assert_eq!(row_text(&*e, 0), "line 91");
                        assert_eq!(row_text(&*e, -1), "", "no history");
                        e.scroll_display(5);
                        assert_eq!(e.display_offset(), 0);
                        e.write(&lines(100..103));
                        assert_eq!(e.rows_scrolled(), 94);
                        let mut e = make(20, 10);
                        for b in lines(0..100).chunks(7) {
                            e.write(b);
                        }
                        assert_eq!(e.rows_scrolled(), 91);
                        assert_eq!(row_text(&*e, 8), "line 99");
                    },
                );
            }

            /// The count stays exact on very narrow screens (long wraps, and on Ghostty pages of
            /// many rows), one-row screens and wide ones (pages of few rows), past a full
            /// default scrollback.
            #[test]
            $(#[$hist])*
            fn rows_scrolled_exact_on_narrow_and_wide_screens() {
                for (cols, rows) in [(2u16, 3u16), (10, 1), (80, 24), (300, 50)] {
                    let n = 12_000;
                    // The cursor's empty last row, plus each line's rows.
                    let mut used = 1u64;
                    let mut stream = Vec::new();
                    for i in 0..n {
                        let l = format!("line {i}");
                        used += l.len().div_ceil(cols as usize) as u64;
                        stream.extend_from_slice(l.as_bytes());
                        stream.extend_from_slice(b"\r\n");
                    }
                    let mut e = make(cols, rows);
                    for b in stream.chunks(65_536) {
                        e.write(b);
                    }
                    let how = format!("{cols}x{rows}");
                    assert_eq!(e.rows_scrolled(), used - u64::from(rows), "{how}");
                    assert_eq!(e.scroll_epoch(), 0, "{how}: the count was exact");
                    assert!(e.history_size() > 0, "{how}");
                    // The last line starts right above the cursor's row.
                    let last = format!("line {}", n - 1);
                    let start = e.cursor_line() - last.len().div_ceil(cols as usize) as i32;
                    let head: String = last.chars().take(cols as usize).collect();
                    assert_eq!(row_text(&*e, start), head, "{how}");
                }
            }

            /// Viewport scrolling: positive moves up into history, clamped both ways;
            /// `scroll_to` centres a line that is out of view and leaves one in view alone.
            #[test]
            $(#[$hist])*
            fn scroll_display_and_scroll_to_move_the_offset() {
                let mut e = make(20, 10);
                e.write(&lines(0..30));
                assert_eq!((e.history_size(), e.display_offset()), (21, 0));
                e.scroll_display(5);
                assert_eq!(e.display_offset(), 5);
                e.scroll_display(-2);
                assert_eq!(e.display_offset(), 3);
                e.scroll_display(-100);
                assert_eq!(e.display_offset(), 0);
                e.scroll_display(1000);
                assert_eq!(e.display_offset(), 21);
                e.scroll_display(-1000);
                assert_eq!(e.display_offset(), 0);
                e.scroll_to(-15);
                assert_eq!(e.display_offset(), 20);
                e.scroll_to(-12);
                assert_eq!(e.display_offset(), 20, "in view: nothing moves");
                e.scroll_to(-21);
                assert_eq!(e.display_offset(), 21, "clamped to the top of history");
                e.scroll_to(3);
                assert_eq!(e.display_offset(), 2);
                e.scroll_to(9);
                assert_eq!(e.display_offset(), 0, "clamped to the live screen");
                // The alternate screen has no history to scroll.
                e.write(b"\x1b[?1049h");
                assert_eq!((e.history_size(), e.display_offset()), (0, 0));
                e.scroll_display(3);
                assert_eq!(e.display_offset(), 0);
                e.write(b"\x1b[?1049l");
                assert_eq!(e.history_size(), 21);
            }

            /// A reverse index at the top moves rows down, not into history, and erasing the
            /// scrollback (`CSI 3 J`) drops rows without un-counting them.
            #[test]
            $(#[$hist])*
            fn rows_scrolled_ignores_reverse_index_and_csi_3j() {
                let mut e = make(20, 10);
                e.write(&lines(0..30));
                assert_eq!(e.rows_scrolled(), 21);
                e.write(b"\x1b[H\x1bM\x1bM\x1bM");
                assert_eq!(e.rows_scrolled(), 21, "reverse index");
                assert_eq!(e.history_size(), 21);
                assert_eq!(row_text(&*e, 3), "line 21", "pushed down three rows");
                e.write(b"\x1b[3J");
                assert_eq!(e.history_size(), 0);
                assert_eq!(e.rows_scrolled(), 21, "erased, not un-counted");
                e.write(b"\x1b[10;1H");
                e.write(&lines(30..35));
                assert_eq!(e.rows_scrolled(), 26, "counting goes on from there");
                assert_eq!(e.history_size(), 5);
                assert_eq!(row_text(&*e, -1), "line 22");
                assert_eq!(row_text(&*e, 4), "line 30");
                // Split across writes.
                e.write(b"\x1b");
                e.write(b"M\x1b[");
                e.write(b"3");
                e.write(b"J");
                assert_eq!(e.rows_scrolled(), 26);
            }

            #[test]
            $(#[$snap])*
            fn sync_hold_sets_deadline_and_end_sync_releases() {
                let mut e = make(20, 5);
                assert_eq!(e.sync_deadline(), None);
                let before = Instant::now();
                e.write(b"\x1b[?2026hheld");
                let deadline = e.sync_deadline().expect("held");
                assert!(deadline > before);
                e.end_sync();
                assert_eq!(e.sync_deadline(), None);
                assert_eq!(text(&e.snapshot(), 0), "held");
                // Released by the program itself.
                e.write(b"\x1b[?2026h!\x1b[?2026l");
                assert_eq!(e.sync_deadline(), None);
                assert_eq!(text(&e.snapshot(), 0), "held!");
                // With nothing held, end_sync does nothing.
                e.end_sync();
                assert_eq!(text(&e.snapshot(), 0), "held!");
            }
        }
    };
}
pub(crate) use engine_conformance;

// Through the path, as an instantiation in another module would name it.
crate::engine::conformance::engine_conformance!(
    alacritty,
    |s| Box::new(crate::engine::alacritty::AlacrittyEngine::new(s, test_sink())),
    snapshot: [],
    history: [],
    // With no history alacritty scrolls by rotating its ring of screen rows, which its pointer
    // count cannot tell from a reverse index: the count stays 0 (a known limit of this backend).
    zero_scrollback: [#[ignore = "alacritty does not count rows scrolled with no scrollback"]]
);

#[cfg(all(feature = "ghostty", target_os = "macos"))]
engine_conformance!(
    ghostty,
    |s| Box::new(crate::engine::ghostty::GhosttyEngine::new(s, test_sink()).expect("ghostty")),
    snapshot: [],
    history: []
);
