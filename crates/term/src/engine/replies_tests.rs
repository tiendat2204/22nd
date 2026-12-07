//! What a program gets back, and what our OSC scanner makes of its output, must not depend on
//! the engine (plan D2, GE10). Each test runs the same bytes through a session's parse loop
//! (`parse_loop_with` + `OscTracking`, as `session/unix.rs` wires it) on alacritty and on
//! Ghostty, and compares the writer queue and the tracked state.
//!
//! Engines are made with `new_engine` directly, so these tests do not depend on how a session
//! picks its engine (`TWENTY2ND_ENGINE`, GE9).
//!
//! Sources for every expected reply: alacritty_terminal 0.26.0 `src/term/mod.rs` and vte 0.15.0
//! `src/ansi.rs` (the parser alacritty uses), and the libghostty-vt 1.0.2 headers
//! (`include/ghostty/vt/terminal.h`, `device.h`, `osc.h`, `modes.h`).

use std::sync::{mpsc, Arc, Mutex};

use super::{new_engine, EngineKind};
use crate::program::QUERY_REPLY;
use crate::screen::{palette, Rgb, Size};
use crate::search;
use crate::session::{lock, parse_loop_with, OscTracking, Parts, Tracked};
use crate::OscScanner;

const SIZE: Size = Size { cols: 80, rows: 24 };

/// What one run of the parse loop left behind.
struct Run {
    /// Every reply queued for the writer, in order (the engine's and the 7501 one).
    replies: Vec<Vec<u8>>,
    tracked: Tracked,
    /// The engine's primary-screen viewport at the end (`None`: on the alternate screen).
    view: Option<search::Viewport>,
}

impl Run {
    /// The replies as the program reads them: one byte stream. An engine may hand one reply
    /// over in several writes, so the split is not compared.
    fn bytes(&self) -> Vec<u8> {
        self.replies.concat()
    }

    /// The prompt marks as rows relative to the live screen (negative: history). Absolute
    /// rows hang on each engine's rows-scrolled count, which may legitimately jump by
    /// different amounts where rows are lost (RIS), so marks are compared where they point.
    fn marks(&self) -> Vec<i32> {
        let view = self.view.expect("the run ends on the primary screen");
        self.tracked.marks.rows().map(|r| view.line_of(r)).collect()
    }
}

/// `chunks` through a session's parse loop on a fresh `kind` engine of `size`, as the PTY
/// reader would hand them over.
fn run(kind: EngineKind, size: Size, chunks: &[&[u8]]) -> Run {
    let parts = Parts::new(|proxy| Ok((new_engine(kind, size, proxy)?, None))).expect("engine");
    let tracked = Arc::new(Mutex::new(Tracked::default()));
    let scan = OscTracking {
        scanner: OscScanner::new(),
        tracked: Arc::clone(&tracked),
        replies: parts.replies.clone(),
    };
    let (tx, rx) = mpsc::sync_channel(chunks.len().max(1));
    for c in chunks {
        tx.send(c.to_vec()).expect("queue a chunk");
    }
    drop(tx);
    parse_loop_with(
        rx,
        Arc::clone(&parts.term),
        Arc::new(Mutex::new(None)),
        scan,
    );
    let replies = parts
        .input_rx
        .try_iter()
        .filter_map(|m| m.bytes().map(<[u8]>::to_vec))
        .collect();
    let tracked = std::mem::take(&mut *lock(&tracked));
    let view = search::viewport(&**lock(&parts.term));
    Run {
        replies,
        tracked,
        view,
    }
}

/// `input` in one chunk on both engines: (alacritty's reply bytes, Ghostty's).
fn both(input: &[u8]) -> (Vec<u8>, Vec<u8>) {
    (
        run(EngineKind::Alacritty, SIZE, &[input]).bytes(),
        run(EngineKind::Ghostty, SIZE, &[input]).bytes(),
    )
}

/// How many times `needle` occurs in `hay`.
fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// Bytes as Rust would escape them, for failure messages.
fn show(b: &[u8]) -> String {
    b.escape_ascii().to_string()
}

/// A colour query's answer as alacritty formats it (term/mod.rs:1675-1689, `dynamic_color_
/// sequence`): each 8-bit channel doubled into 16 bits, the request's terminator.
fn colour(prefix: &str, c: Rgb, end: &str) -> Vec<u8> {
    let Rgb(r, g, b) = c;
    format!("\x1b]{prefix};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}{end}").into_bytes()
}

/// D2: Ghostty's own OSC 7501 handling stays off (`OPT_PROGRAM_STATUS` unset; while it is
/// NULL "the query gets no reply", terminal.h:2637-2644), so the feature query is answered once,
/// by our scanner. Ghostty's reply would be byte-for-byte `QUERY_REPLY` (terminal.h:2632-2634),
/// so a second answer would show up as a second copy.
#[test]
fn osc7501_query_gets_one_reply_on_ghostty() {
    let one = run(EngineKind::Ghostty, SIZE, &[b"\x1b]7501;?\x07"]);
    assert_eq!(one.replies, [QUERY_REPLY.to_vec()]);
    assert_eq!(count(&one.bytes(), b"7501"), 1, "{}", show(&one.bytes()));

    // ST-terminated, cut across chunks, next to a report (which records, never replies) and
    // a cursor report (answered by the engine, in order).
    let chunks: [&[u8]; 4] = [
        b"\x1b]7501;state=working\x07\x1b]75",
        b"01;?\x1b",
        b"\\\x1b[6n",
        b"\x1b]7501;?\x07",
    ];
    let ghostty = run(EngineKind::Ghostty, SIZE, &chunks);
    let bytes = ghostty.bytes();
    assert_eq!(count(&bytes, QUERY_REPLY), 2, "{}", show(&bytes));
    assert_eq!(count(&bytes, b"7501"), 2, "{}", show(&bytes));
    assert_eq!(bytes, run(EngineKind::Alacritty, SIZE, &chunks).bytes());
    assert_eq!(
        bytes,
        [QUERY_REPLY, b"\x1b[1;1R", QUERY_REPLY].concat(),
        "{}",
        show(&bytes)
    );
}

/// Base64 without padding, enough for the corpus's `msg=` values.
fn b64(s: &str) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in s.as_bytes().chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| (n << 8) | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

/// Output that exercises everything `osc.rs` and `program.rs` read (their test inputs: shell
/// marks, cwd, 7501 reports and rejects, 9;4 progress, OSC 9 / 777 notices, the feature query,
/// oversized and cancelled payloads, other OSCs, RIS), among enough text to scroll prompts
/// into history, an alternate-screen prompt that must leave no mark, and queries the engine
/// answers (so the order of its replies and ours is compared too). Every `133;A` starts at
/// column 0, so a fresh-line on prompt start (if Ghostty does one) changes nothing.
fn corpus() -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut put = |b: &[u8]| out.extend_from_slice(b);
    let prompt = |cwd: &str, cmd: &str| -> Vec<u8> {
        format!(
            "\x1b]7;file://localhost{cwd}\x07\x1b]133;A\x07{cwd} $ \x1b]133;B\x07{cmd}\r\n\x1b]133;C\x07"
        )
        .into_bytes()
    };
    let lines = |from: usize, n: usize| -> Vec<u8> {
        (from..from + n)
            .map(|i| format!("output line {i}\r\n"))
            .collect::<String>()
            .into_bytes()
    };

    // Before a full reset: records, progress, the query and a cursor report (row 24: the
    // screen has scrolled).
    put(&prompt("/home/u/proj", "make"));
    put(b"\x1b]7501;state=working:progress=40\x07");
    put(&lines(0, 30));
    put(b"\x1b]9;4;1;40\x07\x1b]9;4;4\x07");
    put(format!(
        "\x1b]7501;state=blocked:kind=permission:msg={}\x1b\\",
        b64("Allow pnpm db:migrate?")
    )
    .as_bytes());
    put(b"\x1b]7501;?\x07\x1b[6n");
    put(b"\x1b]7501;state=done:id=build/web:app=vite\x07");
    put(b"\x1b]7501;state=working:app=brew:msg=SW5zdGFsbGluZyB1cGRhdGVz\x07");
    put(b"\x1b]7501;state=nonsense:id=a//b\x07\x1b]7501\x07\x1b]7501;\x07");
    // `msg` decodes to `ESC [ 6 n`: rejected, and never reaches the engine as a query.
    put(b"\x1b]7501;state=working:msg=G1s2bg==\x07");
    put(b"\x1b]133;D;0\x07");
    // RIS: records and marks go.
    put(b"\x1b]9;4;1;40\x07\x1bc");

    put(&prompt("/home/u/proj", "cargo test"));
    put(&lines(30, 40));
    put(b"\x1b]9;Build finished\x07\x1b]9;a;b c\x1b\\\x1b]9;a\tb\x07\x1b]9;1\x07");
    put(b"\x1b]777;notify;Claude;Needs input; now\x07\x1b]777;notify;;body only\x1b\\");
    put(b"\x1b]777;preexec;x\x07\x1b]9;4;2;70\x1b\\\x1b]9;4;3\x07\x1b]9;4;0\x07");
    put(b"\x1b]133;D;1\x07");
    // Other OSCs are not ours; a title and a link the engines act on.
    put(b"\x1b]0;title\x07\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\\r\n");
    // A prompt on the alternate screen leaves no mark.
    put(b"\x1b[?1049h\x1b]133;A\x07alt\x1b[?1049l");
    put(&prompt("/tmp/x y", "ls"));
    put(b"\x1b]9;9;\"/tmp/z\"\x07");
    // An oversized payload is dropped whole; the scanner resyncs on the next sequence.
    put(b"\x1b]7;file://localhost/");
    put(&[b'a'; 5000]);
    put(b"\x07\x1b]133;A\x07$ ");
    // Cancelled by CAN, and by ESC starting something else.
    put(b"\x1b]9;cancelled\x18\x1b]9;also\x1b[m\x1b]133;B\x07\r\n");
    put(&lines(70, 10));
    put(b"\x1b]7501;state=blocked:kind=question:id=a/b:title=VGl0bGU\x07\x1b[5n");
    put(b"\x1b]7501;state=clear:id=us-east\x07\x1b]7501;?\x1b\\");
    // Done and error records outlive prompts and the exit; live ones do not.
    put(b"\x1b]7501;state=done:id=build/web:app=vite:msg=SGVhbHRoeQ\x07");
    put(b"\x1b]7501;state=error:id=build/api:title=VGl0bGU\x1b\\");
    put(&prompt("/home/u", "vim"));
    put(&lines(80, 5));
    put(b"\x1b]133;D\x07");
    put(&prompt("/home/u", ""));
    out
}

/// `bytes` cut into pieces of `n` (the last one shorter).
fn pieces(bytes: &[u8], n: usize) -> Vec<&[u8]> {
    bytes.chunks(n).collect()
}

/// D2: our scanner is the only OSC reader on either engine, so the same output, cut the same
/// way, leaves the same tracked state (shell, records, notices, prompt marks) and the same
/// replies. Several cuts, because the engines see each event's bytes split differently.
#[test]
fn osc_events_identical_across_engines() {
    let corpus = corpus();
    let cuts: [(&str, Vec<&[u8]>); 4] = [
        ("whole", vec![&corpus[..]]),
        ("bytes", pieces(&corpus, 1)),
        ("7", pieces(&corpus, 7)),
        ("61", pieces(&corpus, 61)),
    ];
    for (cut, chunks) in &cuts {
        let mut a = run(EngineKind::Alacritty, SIZE, chunks);
        let mut g = run(EngineKind::Ghostty, SIZE, chunks);

        let replies = a.bytes();
        assert_eq!(
            show(&g.bytes()),
            show(&replies),
            "{cut}: replies (ghostty, then alacritty)"
        );
        assert_eq!(
            show(&replies),
            show(&[QUERY_REPLY, b"\x1b[24;1R", b"\x1b[0n", QUERY_REPLY].concat()),
            "{cut}: the corpus's replies"
        );

        let marks = a.marks();
        assert_eq!(g.marks(), marks, "{cut}: prompt marks, live-relative");
        assert!(
            marks.len() >= 4 && marks[0] < 0,
            "{cut}: the corpus leaves marks, one in history: {marks:?}"
        );

        let (at, gt) = (&mut a.tracked, &mut g.tracked);
        assert_eq!(gt.shell, at.shell, "{cut}: shell state");
        assert_eq!(gt.view(), at.view(), "{cut}: program view");
        assert!(at.view().is_some(), "{cut}: the corpus leaves a record");
        assert_eq!(gt.gen(), at.gen(), "{cut}: generation");
        let notices = at.take_notices();
        assert_eq!(gt.take_notices(), notices, "{cut}: notices");
        assert_eq!(notices.len(), 4, "{cut}: the corpus's notices");
        // Everything else Tracked holds (records, sequence, flags). The marks' absolute rows
        // and epoch are each engine's own (compared above, live-relative).
        at.marks = Default::default();
        gt.marks = Default::default();
        assert_eq!(format!("{gt:?}"), format!("{at:?}"), "{cut}: tracked state");
    }
}

/// A query the engines answer differently: (name, input, alacritty's reply, Ghostty's).
type Difference = (&'static str, Vec<u8>, Vec<u8>, Vec<u8>);

/// What a program gets back for a query on Ghostty equals what it gets on alacritty
/// (`expected`, alacritty_terminal 0.26 as cited per case). Each case runs on fresh engines.
#[test]
fn query_replies_match_alacritty() {
    let fg = palette::DEFAULT_FG;
    let bg = palette::DEFAULT_BG;
    let wrap = [&[b'x'; 80][..], b"\x1b[6n"].concat();
    let cases: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        // DA1/DA2: term/mod.rs:1257-1272 (`identify_terminal`), vte ansi.rs:1572-1574; the
        // version is `version_number("0.26.0")` = 2600 (term/mod.rs:2297-2311). Ghostty's
        // defaults (`CSI ? 62 ; 22 c`, `CSI > 1 ; 0 ; 0 c`, terminal.h:2105-2116) are replaced
        // by `on_device_attributes` (device.h:82-147 for the fields).
        ("DA1", b"\x1b[c".to_vec(), b"\x1b[?6c".to_vec()),
        ("DA1 0", b"\x1b[0c".to_vec(), b"\x1b[?6c".to_vec()),
        ("DA2", b"\x1b[>c".to_vec(), b"\x1b[>0;2600;1c".to_vec()),
        ("DA2 0", b"\x1b[>0c".to_vec(), b"\x1b[>0;2600;1c".to_vec()),
        // DSR: term/mod.rs:1332-1345 (`device_status`); vte ansi.rs:1701.
        ("DSR 5", b"\x1b[5n".to_vec(), b"\x1b[0n".to_vec()),
        ("DSR 6 home", b"\x1b[6n".to_vec(), b"\x1b[1;1R".to_vec()),
        (
            "DSR 6 after text",
            b"ab\r\ncde\x1b[6n".to_vec(),
            b"\x1b[2;4R".to_vec(),
        ),
        (
            "DSR 6 addressed",
            b"\x1b[5;10H\x1b[6n".to_vec(),
            b"\x1b[5;10R".to_vec(),
        ),
        // A full row leaves the cursor on the last column, wrap pending (term/mod.rs:1133-1137).
        ("DSR 6 pending wrap", wrap, b"\x1b[1;80R".to_vec()),
        // DECRQM private modes: term/mod.rs:2045-2094 (`report_private_mode`), states from
        // `ModeState` (0 unknown, 1 set, 2 reset; term/mod.rs:2277-2284); vte ansi.rs:1707-1710.
        // 2026 is always "reset" on alacritty (term/mod.rs:2084); Ghostty reports it reset
        // outside a hold too (see the hold difference below).
        (
            "?2026",
            b"\x1b[?2026$p".to_vec(),
            b"\x1b[?2026;2$y".to_vec(),
        ),
        (
            "?2004 off",
            b"\x1b[?2004$p".to_vec(),
            b"\x1b[?2004;2$y".to_vec(),
        ),
        (
            "?2004 on",
            b"\x1b[?2004h\x1b[?2004$p".to_vec(),
            b"\x1b[?2004;1$y".to_vec(),
        ),
        (
            "?2004 on then off",
            b"\x1b[?2004h\x1b[?2004l\x1b[?2004$p".to_vec(),
            b"\x1b[?2004;2$y".to_vec(),
        ),
        ("?1", b"\x1b[?1h\x1b[?1$p".to_vec(), b"\x1b[?1;1$y".to_vec()),
        // LINE_WRAP and SHOW_CURSOR are on by default (TermMode default, term/mod.rs:113-120).
        ("?7", b"\x1b[?7$p".to_vec(), b"\x1b[?7;1$y".to_vec()),
        ("?25", b"\x1b[?25$p".to_vec(), b"\x1b[?25;1$y".to_vec()),
        (
            "?1049 off",
            b"\x1b[?1049$p".to_vec(),
            b"\x1b[?1049;2$y".to_vec(),
        ),
        (
            "?1049 on",
            b"\x1b[?1049h\x1b[?1049$p".to_vec(),
            b"\x1b[?1049;1$y".to_vec(),
        ),
        // An unknown private mode: `PrivateMode::Unknown` → 0 (term/mod.rs:2086).
        (
            "?9999",
            b"\x1b[?9999$p".to_vec(),
            b"\x1b[?9999;0$y".to_vec(),
        ),
        // DECRQM ANSI mode (IRM): term/mod.rs:2135-2151; vte ansi.rs:1703-1706.
        ("4", b"\x1b[4$p".to_vec(), b"\x1b[4;2$y".to_vec()),
        // Colour queries: vte ansi.rs:1366-1388 (OSC 4) and 1422-1450 (OSC 10/11/12) call
        // `dynamic_color_sequence`; our EventProxy answers with `alacritty::default_color`
        // (engine/alacritty.rs:87-94): the palette, DEFAULT_FG for 10 and 12, DEFAULT_BG for
        // 11. The reply ends as the query did (vte ansi.rs:1330; osc.h:357-360 for Ghostty).
        // Ghostty answers from the colours `configure` set (palette, fg, bg, cursor).
        (
            "OSC 10 BEL",
            b"\x1b]10;?\x07".to_vec(),
            colour("10", fg, "\x07"),
        ),
        (
            "OSC 10 ST",
            b"\x1b]10;?\x1b\\".to_vec(),
            colour("10", fg, "\x1b\\"),
        ),
        (
            "OSC 11 BEL",
            b"\x1b]11;?\x07".to_vec(),
            colour("11", bg, "\x07"),
        ),
        (
            "OSC 11 ST",
            b"\x1b]11;?\x1b\\".to_vec(),
            colour("11", bg, "\x1b\\"),
        ),
        (
            "OSC 12",
            b"\x1b]12;?\x07".to_vec(),
            colour("12", fg, "\x07"),
        ),
        (
            "OSC 4;1",
            b"\x1b]4;1;?\x07".to_vec(),
            colour("4;1", palette::indexed(1), "\x07"),
        ),
        (
            "OSC 4;200",
            b"\x1b]4;200;?\x1b\\".to_vec(),
            colour("4;200", palette::indexed(200), "\x1b\\"),
        ),
        // Our palette, not the library's built-in one, after a full reset too.
        (
            "OSC 4;1 after RIS",
            b"\x1bc\x1b]4;1;?\x07".to_vec(),
            colour("4;1", palette::indexed(1), "\x07"),
        ),
        (
            "OSC 12 after RIS",
            b"\x1bc\x1b]12;?\x07".to_vec(),
            colour("12", fg, "\x07"),
        ),
        // Queries neither answers:
        // ENQ: vte ansi.rs:1306 (unhandled); OPT_ENQUIRY unset (terminal.h:2061-2067).
        ("ENQ", b"\x05".to_vec(), Vec::new()),
        // Colour scheme: vte ansi.rs:1768 (`?` + `n` unhandled); OPT_COLOR_SCHEME unset
        // (terminal.h:2094-2102).
        ("?996n", b"\x1b[?996n".to_vec(), Vec::new()),
        // Text area in pixels: alacritty asks its listener (term/mod.rs:2259-2265), ours drops
        // it (engine/alacritty.rs:95); OPT_SIZE unset (terminal.h:2086-2092).
        ("14t", b"\x1b[14t".to_vec(), Vec::new()),
        // Title report: vte ansi.rs:1739-1745 (unhandled); OPT_TITLE_REPORT off by default
        // (terminal.h:2412-2423).
        ("21t", b"\x1b]2;secret\x07\x1b[21t".to_vec(), Vec::new()),
        // Clipboard read: refused by alacritty's default `Osc52::OnlyCopy` (term/mod.rs:
        // 1726-1730, 369-380); OPT_CLIPBOARD_READ unset (terminal.h:2499-2507).
        ("OSC 52 read", b"\x1b]52;c;?\x07".to_vec(), Vec::new()),
        // Kitty keyboard query: alacritty answers only with `kitty_keyboard` on
        // (term/mod.rs:1275-1285), off in our config (default false, term/mod.rs:356-367).
        // libghostty-vt implements the protocol with no option to turn it off (terminal.h
        // only reads its flags, 2719-2723) and answers `CSI ? <flags> u`; `on_write_pty`
        // drops that answer (`kitty_reply`), also after a push and among other replies.
        ("CSI ? u", b"\x1b[?u".to_vec(), Vec::new()),
        (
            "CSI ? u after a push",
            b"\x1b[>1u\x1b[?u".to_vec(),
            Vec::new(),
        ),
        (
            "CSI ? u among others",
            b"\x1b[c\x1b[?u\x1b[5n".to_vec(),
            b"\x1b[?6c\x1b[0n".to_vec(),
        ),
        // XTGETTCAP for `TN`: alacritty answers no DCS request (vte ansi.rs:1311-1326, `hook`
        // unhandled); with OPT_TERMINFO_NAME unset Ghostty "[doesn't] report anything for an
        // XTGETTCAP TN query" (terminal.h:2483-2496).
        ("XTGETTCAP TN", b"\x1bP+q544E\x1b\\".to_vec(), Vec::new()),
    ];
    for (name, input, expected) in &cases {
        let (a, g) = both(input);
        assert_eq!(
            show(&a),
            show(expected),
            "{name}: alacritty's reply is not the one cited"
        );
        assert_eq!(show(&g), show(&a), "{name}: ghostty differs from alacritty");
    }

    // XTVERSION (`CSI > q`): alacritty sends nothing (vte ansi.rs:1711, 1768: only `CSI SP q`
    // is handled), and Ghostty cannot (a NULL callback or an empty string report
    // "libghostty", terminal.h:1977-1991 and 2068-2075), so it names us.
    for input in [&b"\x1b[>q"[..], b"\x1b[>0q"] {
        let (a, g) = both(input);
        assert_eq!(show(&a), "", "XTVERSION on alacritty");
        assert_eq!(show(&g), show(b"\x1bP>|22nd\x1b\\"), "XTVERSION on ghostty");
    }

    // The differences left, each with its reason. Ghostty's side is pinned so a library
    // change shows up here.
    let differences: Vec<Difference> = vec![
        // DA3: alacritty ignores `CSI = c` (term/mod.rs:1270). Ghostty always answers DA3:
        // the callback returning false selects the default reply and true a reply from the
        // struct (terminal.h:1766-1772, 2105-2116), here unit ID 0 as 8 hex digits
        // (device.h:124-132).
        (
            "DA3",
            b"\x1b[=c".to_vec(),
            Vec::new(),
            b"\x1bP!|00000000\x1b\\".to_vec(),
        ),
        // Text area in cells: alacritty answers 18t (term/mod.rs:2268-2271, vte
        // ansi.rs:1739-1745). Ghostty's OPT_SIZE callback would answer 14/16/18/19t and
        // mode 2048 together, in pixels too (terminal.h:1829-1869, 2086-2092), and we know no
        // pixel sizes (`CELL_PX`), so it stays unset and 18t goes unanswered.
        (
            "18t",
            b"\x1b[18t".to_vec(),
            b"\x1b[8;24;80t".to_vec(),
            Vec::new(),
        ),
        // Mode 2027 (grapheme clusters): unknown to alacritty (term/mod.rs:2086, 0);
        // Ghostty implements it (modes.h:90, GE5), off by default (2).
        (
            "?2027",
            b"\x1b[?2027$p".to_vec(),
            b"\x1b[?2027;0$y".to_vec(),
            b"\x1b[?2027;2$y".to_vec(),
        ),
        // Pinned on purpose: a program that sets ?2027h gets grapheme-cluster widths on
        // Ghostty only. alacritty ignores the mode and lays the ZWJ family out as three wide
        // characters (each ZWJ joins the cell before it, term/mod.rs:1069-1086), so the cursor
        // ends at column 7; Ghostty puts the cluster in one wide cell (GE5's
        // `mode_2027_cluster_is_one_wide_cell`), column 3.
        (
            "?2027h cluster width",
            "\x1b[?2027h\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\x1b[6n"
                .as_bytes()
                .to_vec(),
            b"\x1b[1;7R".to_vec(),
            b"\x1b[1;3R".to_vec(),
        ),
        // Cursor report in origin mode: alacritty reports the absolute row (term/mod.rs:1339-1341
        // reads the grid cursor; `goto` added the region's top, 1161-1168). Ghostty reports
        // it relative to the scrolling region, as xterm does.
        (
            "DSR 6 origin",
            b"\x1b[5;20r\x1b[?6h\x1b[2;3H\x1b[6n".to_vec(),
            b"\x1b[6;3R".to_vec(),
            b"\x1b[2;3R".to_vec(),
        ),
        // A colour the program set: the Term's override never reaches our listener, which
        // answers with the default (engine/alacritty.rs:87-94). Ghostty answers with the
        // effective colour (override or default, terminal.h:2818-2838).
        (
            "OSC 11 after set",
            b"\x1b]11;rgb:12/34/56\x07\x1b]11;?\x07".to_vec(),
            colour("11", bg, "\x07"),
            colour("11", Rgb(0x12, 0x34, 0x56), "\x07"),
        ),
        // Queries inside a synchronized update: vte holds the bytes back until the update
        // ends (ansi.rs:298-311, 327-357, 370-385), and then 2026 reads "reset" as always
        // (term/mod.rs:2084). Ghostty parses held output at once (`render_hold` is only a
        // hint), so it answers right away and reads 2026 as set.
        (
            "?2026 held",
            b"\x1b[?2026h\x1b[?2026$p\x1b[6n".to_vec(),
            b"\x1b[?2026;2$y\x1b[1;1R".to_vec(),
            b"\x1b[?2026;1$y\x1b[1;1R".to_vec(),
        ),
    ];
    for (name, input, alacritty, ghostty) in &differences {
        let (a, g) = both(input);
        assert_eq!(show(&a), show(alacritty), "{name}: on alacritty");
        assert_eq!(show(&g), show(ghostty), "{name}: on ghostty");
    }

    // DECRQSS for SGR (`DCS $ q m ST`): alacritty answers no DCS request (vte
    // ansi.rs:1311-1326). The 1.0.2 headers do not say what Ghostty answers (xterm's form
    // would be `DCS 1 $ r 0 m ST`). CAPTURE ON THE MAC: this fails with Ghostty's actual
    // bytes; pin them in DECRQSS_ON_GHOSTTY (or filter them, if they must match alacritty)
    // and update the GE10 report. Last in the test, so every row above has run first.
    const DECRQSS_ON_GHOSTTY: Option<&[u8]> = None;
    let (a, g) = both(b"\x1bP$qm\x1b\\");
    assert_eq!(show(&a), "", "DECRQSS on alacritty");
    match DECRQSS_ON_GHOSTTY {
        Some(want) => assert_eq!(show(&g), show(want), "DECRQSS on ghostty"),
        None => panic!(
            "DECRQSS on ghostty: capture on the Mac and pin in DECRQSS_ON_GHOSTTY: \"{}\"",
            show(&g)
        ),
    }
}
