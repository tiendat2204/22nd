//! GE5: the Ghostty snapshot against alacritty's on a corpus, grapheme clusters (mode 2027),
//! speed, the screen kept during a hold, and kitty graphics being off.

use std::time::{Duration, Instant};

use twenty2nd_ghostty_vt_sys as ffi;

use super::super::GhosttyEngine;
use crate::engine::alacritty::AlacrittyEngine;
use crate::engine::conformance::{probe, test_sink, text};
use crate::engine::TermEngine;
use crate::screen::{Screen, Size};

fn make(cols: u16, rows: u16) -> GhosttyEngine {
    GhosttyEngine::new(Size { cols, rows }, test_sink()).expect("ghostty engine")
}

fn alacritty(cols: u16, rows: u16) -> AlacrittyEngine {
    AlacrittyEngine::new(Size { cols, rows }, test_sink())
}

/// `g` (ghostty) equals `a` (alacritty) field by field, naming the first cell that differs.
fn assert_same(step: &str, g: &Screen, a: &Screen) {
    assert_eq!(g.size, a.size, "{step}: size");
    assert_eq!(g.cells.len(), a.cells.len(), "{step}: cell count");
    let cols = a.size.cols as usize;
    for (i, (gc, ac)) in g.cells.iter().zip(&a.cells).enumerate() {
        assert_eq!(
            gc,
            ac,
            "{step}: cell at row {} col {} (ghostty left, alacritty right)",
            i / cols,
            i % cols
        );
    }
    assert_eq!(g.wrapped, a.wrapped, "{step}: wrapped");
    assert_eq!(g.cursor, a.cursor, "{step}: cursor");
    assert_eq!(g.cursor_visible, a.cursor_visible, "{step}: cursor_visible");
    assert_eq!(g.app_cursor, a.app_cursor, "{step}: app_cursor");
    assert_eq!(g.alt_screen, a.alt_screen, "{step}: alt_screen");
    assert_eq!(
        g.bracketed_paste, a.bracketed_paste,
        "{step}: bracketed_paste"
    );
    assert_eq!(g.display_offset, a.display_offset, "{step}: display_offset");
    assert_eq!(g, a, "{step}");
}

/// `n` log lines: SGR levels, dim timestamps, CJK on short lines, and every ninth line long
/// enough to wrap at 120 columns (ASCII only, so no wide character meets a row end).
fn log_lines(n: usize) -> Vec<u8> {
    let mut out = String::new();
    for i in 0..n {
        let (level, sgr) = [
            ("INFO", "32"),
            ("WARN", "33"),
            ("ERROR", "1;31"),
            ("DEBUG", "2"),
        ][i % 4];
        out += &format!(
            "\x1b[90m2026-12-07T10:{:02}:{:02}Z\x1b[0m \x1b[{sgr}m{level:<5}\x1b[0m worker[{}] \
             request id={i} path=/api/v1/items/{} took {}ms",
            i / 60 % 60,
            i % 60,
            i % 7,
            i * 31 % 1000,
            i * 13 % 997
        );
        if i % 9 == 0 {
            out += " \x1b[36m";
            out += &"detail ".repeat(20);
        } else if i % 11 == 0 {
            out += " \x1b[35m日本語のログ";
        }
        out += "\x1b[0m\r\n";
    }
    out.into_bytes()
}

/// One corpus case: a size and the writes after each of which both screens must agree.
struct Case {
    name: &'static str,
    cols: u16,
    rows: u16,
    steps: Vec<(&'static str, Vec<u8>)>,
}

fn corpus() -> Vec<Case> {
    let b = |s: &str| s.as_bytes().to_vec();
    vec![
        Case {
            name: "cjk",
            cols: 24,
            rows: 8,
            steps: vec![
                // No tabs here: see `tab_cells_differ_only_in_the_tab_char`.
                ("text", b("漢字 \x1b[31m中文\x1b[0m mixed\r\n   No  tab")),
                ("more", b("\r\n한국어 かな カナ")),
            ],
        },
        Case {
            name: "zwj with 2027 off",
            cols: 24,
            rows: 4,
            steps: vec![("family", b("👨\u{200d}👩\u{200d}👧 family\r\nnext"))],
        },
        Case {
            name: "sgr",
            cols: 60,
            rows: 8,
            steps: vec![
                (
                    "attributes",
                    b("\x1b[1mbold\x1b[0m \x1b[3mital\x1b[0m \x1b[4mul\x1b[0m \x1b[4:3mcurl\x1b[0m \
                       \x1b[4:2mdbl\x1b[0m \x1b[7minv\x1b[0m \x1b[2mdim\x1b[0m \x1b[8mhid\x1b[0m \
                       \x1b[9mstrike\x1b[0m\r\n"),
                ),
                (
                    "colours",
                    b("\x1b[31mr\x1b[32mg\x1b[33my\x1b[34mb\x1b[35mm\x1b[36mc\x1b[37mw\x1b[90mK\
                       \x1b[91mR\x1b[97mW\x1b[0m \x1b[38;5;208mo\x1b[38;5;240mg\
                       \x1b[38;2;10;200;30mt\x1b[48;2;1;2;3mu\x1b[0m \x1b[42;30mbg\x1b[49mx\
                       \x1b[39my\x1b[0m\r\n"),
                ),
                ("erase with a background", b("\x1b[44m\x1b[K\x1b[0m\r\n")),
                (
                    "combined and partly reset",
                    b("\x1b[1;4;31;43mall\x1b[22;24mnot\x1b[0m \x1b[45m  \x1b[0m end"),
                ),
            ],
        },
        Case {
            name: "osc colour overrides",
            cols: 20,
            rows: 3,
            steps: vec![
                ("plain", b("\x1b[31mR\x1b[0mD\x1b[41mB\x1b[0m")),
                (
                    "osc 4, 10, 11",
                    b("\x1b]4;1;rgb:12/34/56\x07\x1b]10;rgb:aa/bb/cc\x07\x1b]11;rgb:01/02/03\x07"),
                ),
                ("after", b("\r\n\x1b[31mR\x1b[0mD\x1b[41mB\x1b[0m")),
            ],
        },
        Case {
            name: "alt screen",
            cols: 30,
            rows: 6,
            steps: vec![
                ("primary", b("primary\r\nline two")),
                (
                    "alt on",
                    b("\x1b[?1049h\x1b[Halt \x1b[1;33mscreen\x1b[0m\x1b[?2004h\x1b[?1h\x1b[?25l"),
                ),
                ("alt off", b("\x1b[?1049l\x1b[?2004l\x1b[?1l\x1b[?25h")),
            ],
        },
        Case {
            name: "osc 8 link",
            cols: 30,
            rows: 3,
            steps: vec![(
                "link",
                b("\x1b]8;;https://example.com/a\x1b\\link\x1b]8;;\x1b\\ plain"),
            )],
        },
        Case {
            name: "combining marks",
            cols: 20,
            rows: 3,
            steps: vec![(
                "marks",
                b("e\u{301}cole n\u{303} a\u{308}\u{323}\r\nZ\u{335}a\u{336}"),
            )],
        },
        Case {
            name: "wrap and pending wrap",
            cols: 10,
            rows: 4,
            steps: vec![
                ("wrapped", b("0123456789abcdef\r\n")),
                ("pending", b("ABCDEFGHIJ")),
            ],
        },
        Case {
            name: "120x40 log",
            cols: 120,
            rows: 40,
            steps: vec![
                ("lines", log_lines(300)),
                ("tail", b("$ \x1b[1mprompt\x1b[0m")),
            ],
        },
    ]
}

#[test]
fn snapshot_matches_alacritty_on_corpus() {
    for case in corpus() {
        let mut g = make(case.cols, case.rows);
        let mut a = alacritty(case.cols, case.rows);
        for (step, bytes) in &case.steps {
            g.write(bytes);
            a.write(bytes);
            assert_same(
                &format!("{} / {step}", case.name),
                &g.snapshot(),
                &a.snapshot(),
            );
        }
    }
}

/// Review Focus 5: with mode 2027 on, a ZWJ family is one wide cell (first code point in `ch`,
/// the rest in `zerowidth`) followed by one spacer.
#[test]
fn mode_2027_cluster_is_one_wide_cell() {
    let mut e = make(10, 3);
    e.write("\x1b[?2027h👨\u{200d}👩\u{200d}👧x".as_bytes());
    let s = e.snapshot();
    let c = &s.cells[0];
    assert_eq!(c.ch, '👨');
    assert_eq!(c.zerowidth, ['\u{200d}', '👩', '\u{200d}', '👧']);
    assert!(c.wide && !c.wide_spacer);
    assert!(s.cells[1].wide_spacer && !s.cells[1].wide);
    assert_eq!(s.cells[2].ch, 'x');
    assert!(!s.cells[2].wide && !s.cells[2].wide_spacer);
    assert_eq!(s.cursor, (3, 0));
    assert_eq!(text(&s, 0), "👨\u{200d}👩\u{200d}👧x");
    // A cluster too long for the stack buffer is read whole too.
    let long: String = std::iter::once('a')
        .chain(std::iter::repeat_n('\u{301}', 20))
        .collect();
    e.write(format!("\r\n{long}").as_bytes());
    let s = e.snapshot();
    assert_eq!(s.cells[10].ch, 'a');
    assert_eq!(s.cells[10].zerowidth, ['\u{301}'; 20]);
}

/// The brief maps `SPACER_HEAD` (a wide character that did not fit at a row end) to
/// `wide_spacer`. alacritty marks that cell `LEADING_WIDE_CHAR_SPACER`, which its snapshot
/// does not report, so this is the one place the two screens differ on purpose.
#[test]
fn wide_char_at_row_end_leaves_a_head_spacer() {
    let bytes = "012345678中".as_bytes();
    let mut e = make(10, 3);
    e.write(bytes);
    let s = e.snapshot();
    assert!(s.cells[9].wide_spacer && !s.cells[9].wide);
    assert_eq!(s.cells[9].ch, ' ');
    assert!(s.wrapped[0] && !s.wrapped[1]);
    assert_eq!(s.cells[10].ch, '中');
    assert!(s.cells[10].wide);
    assert!(s.cells[11].wide_spacer);
    assert_eq!(text(&s, 0), "012345678");
    assert_eq!(s.cursor, (2, 1));

    let mut a = alacritty(10, 3);
    a.write(bytes);
    let mut expected = a.snapshot();
    expected.cells[9].wide_spacer = true;
    assert_same("head spacer", &s, &expected);
}

/// Debug build: under 20 ms per snapshot of a full 120x80 screen that scrolled since the last
/// one (every row dirty). The figure is printed for the report.
#[test]
fn snapshot_120x80_is_fast() {
    let mut e = make(120, 80);
    e.write(&log_lines(400));
    assert_eq!(e.snapshot().cells.len(), 120 * 80);
    let n = 30u32;
    let mut total = Duration::ZERO;
    for i in 0..n {
        let line = format!(
            "\x1b[3{}mframe {i} {}\x1b[0m\r\n",
            i % 8,
            "漢字 text ".repeat(8)
        );
        e.write(line.as_bytes());
        let t = Instant::now();
        let s = e.snapshot();
        total += t.elapsed();
        assert_eq!(s.cells.len(), 120 * 80);
        assert!(text(&s, 78).starts_with(&format!("frame {i} ")));
    }
    let per = total / n;
    eprintln!(
        "snapshot 120x80: {per:?} per snapshot ({} build)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    assert!(per < Duration::from_millis(20), "{per:?} per snapshot");
}

/// Controller amendment (b): during a hold an on-demand read (`Session::screen`, scroll,
/// attach) gets the last screen shown before it, never a half-drawn frame.
#[test]
fn snapshot_during_a_hold_is_the_last_released_screen() {
    let mut e = make(20, 3);
    e.write(b"a");
    let before = e.snapshot();
    assert_eq!(text(&before, 0), "a");

    assert!(!super::holding(&e));
    e.write(b"\x1b[?2026hb\r\nhalf");
    assert!(e.sync_deadline().is_some());
    assert!(super::holding(&e), "the GE6 hook sees the hold");
    assert_eq!(e.snapshot(), before);
    e.end_sync();
    assert!(!super::holding(&e));
    let s = e.snapshot();
    assert_eq!((text(&s, 0).as_str(), text(&s, 1).as_str()), ("ab", "half"));

    // Released by the program itself.
    e.write(b"\x1b[?2026h!");
    assert_eq!(e.snapshot(), s);
    e.write(b"\x1b[?2026l");
    assert_eq!(text(&e.snapshot(), 1), "half!");

    // A resize ends the hold: the screen is current again, at the new size.
    e.write(b"\x1b[?2026h?");
    assert_eq!(text(&e.snapshot(), 1), "half!");
    e.resize(Size { cols: 30, rows: 3 });
    assert_eq!(e.sync_deadline(), None);
    let s = e.snapshot();
    assert_eq!(s.size, Size { cols: 30, rows: 3 });
    assert_eq!(text(&s, 1), "half!?");
}

/// The kept screen is exact without any snapshot before the hold: a program that opens with a
/// hold, output before the hold in the same write or a hold split across writes, a resize just
/// before a hold, and 2026 set together with other modes.
#[test]
fn hold_screen_is_exact_without_a_snapshot_before_it() {
    // A TUI whose first bytes start a hold never shows its half frame.
    let mut e = make(20, 3);
    e.write(b"\x1b[?2026h\x1b[2J\x1b[Hhalf frame");
    let s = e.snapshot();
    assert_eq!((text(&s, 0).as_str(), s.cursor), ("", (0, 0)));
    assert_eq!(s.size, Size { cols: 20, rows: 3 });
    e.end_sync();
    assert_eq!(text(&e.snapshot(), 0), "half frame");

    // Output before the hold in the same write is shown; the held part is not.
    let mut e = make(20, 3);
    e.write(b"pre");
    e.write(b"more\x1b[?2026hhalf");
    let s = e.snapshot();
    assert_eq!((text(&s, 0).as_str(), s.cursor), ("premore", (7, 0)));
    e.end_sync();
    assert_eq!(text(&e.snapshot(), 0), "premorehalf");

    // The sequence split across writes.
    let mut e = make(20, 3);
    e.write(b"x\x1b[?20");
    e.write(b"26hheld");
    assert!(e.sync_deadline().is_some());
    assert_eq!(text(&e.snapshot(), 0), "x");

    // A resize with no snapshot after it, then a hold: the kept screen has the new size.
    let mut e = make(20, 3);
    e.write(b"abc");
    e.resize(Size { cols: 30, rows: 4 });
    e.write(b"\x1b[?2026hX");
    let s = e.snapshot();
    assert_eq!(s.size, Size { cols: 30, rows: 4 });
    assert_eq!(text(&s, 0), "abc");

    // 2026 among other modes; a repeated set inside the hold keeps the first screen.
    let mut e = make(20, 3);
    e.write(b"one\x1b[?25;2026htwo\x1b[?2026hthree");
    assert_eq!(text(&e.snapshot(), 0), "one");
    e.end_sync();
    assert_eq!(text(&e.snapshot(), 0), "onetwothree");
}

/// alacritty 0.26's `put_tab` stores `'\t'` in the blank cell where a tab starts and its
/// snapshot copies it, where Ghostty leaves a blank. That is the only difference, so tabs stay
/// out of the corpus; this pins it.
#[test]
fn tab_cells_differ_only_in_the_tab_char() {
    let bytes = b"\tTab\tstop\r\nab\tc";
    let mut g = make(24, 3);
    let mut a = alacritty(24, 3);
    g.write(bytes);
    a.write(bytes);
    let (gs, al) = (g.snapshot(), a.snapshot());
    let tabs: Vec<usize> = al
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.ch == '\t')
        .map(|(i, _)| i)
        .collect();
    assert_eq!(tabs, [0, 11, 24 + 2]);
    let mut patched = gs.clone();
    for &i in &tabs {
        assert_eq!(gs.cells[i].ch, ' ');
        patched.cells[i].ch = '\t';
    }
    assert_same("tabs", &patched, &al);
}

/// The kitty image storage limit of the active screen; 0 (off) for a build without kitty
/// graphics, which has no limit to report.
fn kitty_limit(e: &GhosttyEngine) -> u64 {
    let mut v = u64::MAX;
    // SAFETY: KITTY_IMAGE_STORAGE_LIMIT outputs a `uint64_t`.
    let r = unsafe {
        ffi::ghostty_terminal_get(
            e.raw(),
            ffi::GHOSTTY_TERMINAL_DATA_KITTY_IMAGE_STORAGE_LIMIT,
            (&mut v as *mut u64).cast(),
        )
    };
    if r == ffi::GHOSTTY_UNSUPPORTED {
        return 0;
    }
    assert_eq!(r, ffi::GHOSTTY_SUCCESS, "kitty storage limit");
    v
}

/// Controller amendment (a): kitty graphics are off on both screens, so a query (`a=q`) gets
/// no reply (alacritty never answers one) and no image memory is held.
#[test]
fn kitty_graphics_query_gets_no_reply() {
    const QUERY: &[u8] = b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\";
    const DSR: &[u8] = b"\x1b[6n";
    const AT_HOME: &[u8] = b"\x1b[1;1R";
    let mut e = make(20, 5);
    let p = probe();
    assert_eq!(kitty_limit(&e), 0, "primary screen");
    // The DSR after each query shows the sink works and is the only reply.
    e.write(QUERY);
    e.write(DSR);
    assert_eq!(p.replies(), [AT_HOME.to_vec()]);

    e.write(b"\x1b[?1049h");
    assert!(e.alt_screen());
    assert_eq!(kitty_limit(&e), 0, "alternate screen");
    e.write(QUERY);
    e.write(DSR);
    assert_eq!(p.replies(), [AT_HOME.to_vec()]);

    // A full reset (RIS) leaves it off on both screens.
    e.write(b"\x1bc");
    assert!(!e.alt_screen());
    assert_eq!(kitty_limit(&e), 0, "primary screen after RIS");
    e.write(QUERY);
    e.write(DSR);
    assert_eq!(p.replies(), [AT_HOME.to_vec()]);
    e.write(b"\x1b[?1049h");
    assert_eq!(kitty_limit(&e), 0, "alternate screen after RIS");
    e.write(QUERY);
    e.write(DSR);
    assert_eq!(p.replies(), [AT_HOME.to_vec()]);
}
