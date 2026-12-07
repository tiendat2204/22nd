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

/// `engine_conformance!(name, make)` runs every test. An engine still being built can mark
/// groups with attributes (`#[ignore = "…"]`): `snapshot: [..]` for the tests that read
/// [`snapshot`](super::TermEngine::snapshot) only, `history: [..]` for those that also need
/// history, viewport scrolling, `rows_scrolled`, `wraps` or `row`.
macro_rules! engine_conformance {
    ($name:ident, $make:expr) => {
        $crate::engine::conformance::engine_conformance!($name, $make, snapshot: [], history: []);
    };
    ($name:ident, $make:expr, snapshot: [$(#[$snap:meta])*], history: [$(#[$hist:meta])*]) => {
        mod $name {
            #![allow(clippy::bool_assert_comparison)]
            use std::time::Instant;

            use $crate::engine::conformance::{lines, probe, test_sink, text};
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

engine_conformance!(alacritty, |s| Box::new(
    crate::engine::alacritty::AlacrittyEngine::new(s, test_sink())
));

// Snapshot comes with GE5, history (viewport, rows scrolled, rows for search) with GE6.
#[cfg(all(feature = "ghostty", target_os = "macos"))]
engine_conformance!(
    ghostty,
    |s| Box::new(crate::engine::ghostty::GhosttyEngine::new(s, test_sink()).expect("ghostty")),
    snapshot: [#[ignore = "GE5"]],
    history: [#[ignore = "GE6"]]
);
