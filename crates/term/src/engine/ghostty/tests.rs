//! GhosttyEngine's own tests: what the conformance suite cannot see (options, the hold's
//! mode, callbacks under load, freeing).

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use twenty2nd_ghostty_vt_sys as ffi;

use super::GhosttyEngine;
use crate::engine::conformance::{probe, test_sink};
use crate::engine::{EngineKind, TermEngine};
use crate::screen::{palette, Size};
use crate::session::TermEvent;

fn make(cols: u16, rows: u16) -> GhosttyEngine {
    GhosttyEngine::new(Size { cols, rows }, test_sink()).expect("ghostty engine")
}

/// `ghostty_terminal_get` of a plain value.
fn get<T: Copy>(e: &GhosttyEngine, data: ffi::GhosttyTerminalData, init: T) -> T {
    let mut v = init;
    // SAFETY: each caller passes the output type `terminal.h` documents for `data`.
    let r = unsafe { ffi::ghostty_terminal_get(e.raw(), data, (&mut v as *mut T).cast()) };
    assert_eq!(r, ffi::GHOSTTY_SUCCESS, "get {data}");
    v
}

fn mode(e: &GhosttyEngine, mode: ffi::GhosttyMode) -> bool {
    get(
        e,
        ffi::GHOSTTY_TERMINAL_DATA_MODE,
        ffi::GhosttyTerminalModeConfig { mode, value: false },
    )
    .value
}

fn rgb(c: ffi::GhosttyColorRgb) -> (u8, u8, u8) {
    (c.r, c.g, c.b)
}

const BLACK: ffi::GhosttyColorRgb = ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 };

#[test]
fn options_set_at_creation() {
    let e = make(20, 5);
    assert_eq!(e.kind(), EngineKind::Ghostty);
    assert_eq!(
        get(&e, ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_MAX_LINES, 0usize),
        crate::scrollback_lines()
    );
    // No byte limit: the library reports "no value" for unlimited.
    let mut bytes = 0usize;
    // SAFETY: SCROLLBACK_MAX_BYTES outputs a `size_t`.
    let r = unsafe {
        ffi::ghostty_terminal_get(
            e.raw(),
            ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_MAX_BYTES,
            (&mut bytes as *mut usize).cast(),
        )
    };
    assert_eq!(r, ffi::GHOSTTY_NO_VALUE);
    let fg = get(
        &e,
        ffi::GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND_DEFAULT,
        BLACK,
    );
    let bg = get(
        &e,
        ffi::GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND_DEFAULT,
        BLACK,
    );
    assert_eq!(
        rgb(fg),
        (
            palette::DEFAULT_FG.0,
            palette::DEFAULT_FG.1,
            palette::DEFAULT_FG.2
        )
    );
    assert_eq!(
        rgb(bg),
        (
            palette::DEFAULT_BG.0,
            palette::DEFAULT_BG.1,
            palette::DEFAULT_BG.2
        )
    );
    let table = get(
        &e,
        ffi::GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT,
        [BLACK; 256],
    );
    for (i, c) in table.iter().enumerate() {
        let want = palette::indexed(i as u8);
        assert_eq!(rgb(*c), (want.0, want.1, want.2), "palette {i}");
    }
    // Grapheme clustering stays off until a program asks for it.
    assert!(!mode(&e, ffi::GHOSTTY_MODE_GRAPHEME_CLUSTER));
}

#[test]
fn size_cursor_line_and_resize() {
    let mut e = make(10, 5);
    assert_eq!(e.size(), Size { cols: 10, rows: 5 });
    assert_eq!(e.cursor_line(), 0);
    e.write(b"0123456789abcde");
    assert_eq!(e.cursor_line(), 1);
    e.write(b"\r\n\r\n");
    assert_eq!(e.cursor_line(), 3);
    e.resize(Size { cols: 20, rows: 8 });
    assert_eq!(e.size(), Size { cols: 20, rows: 8 });
    // The wrapped line reflows onto one row, so the cursor moves up one.
    assert_eq!(e.cursor_line(), 2);
    assert_eq!(get(&e, ffi::GHOSTTY_TERMINAL_DATA_COLS, 0u16), 20);
    assert_eq!(get(&e, ffi::GHOSTTY_TERMINAL_DATA_ROWS, 0u16), 8);
    e.resize(Size { cols: 20, rows: 8 });
    assert_eq!(e.size(), Size { cols: 20, rows: 8 });
}

#[test]
fn alt_screen_reads_the_active_screen() {
    let mut e = make(20, 5);
    assert!(!e.alt_screen());
    e.write(b"\x1b[?1049h");
    assert!(e.alt_screen());
    e.write(b"\x1b[?1049l");
    assert!(!e.alt_screen());
    e.write(b"\x1b[?47h");
    assert!(e.alt_screen());
}

#[test]
fn render_hold_sets_a_150ms_deadline_and_end_sync_clears_mode_2026() {
    let mut e = make(20, 5);
    assert_eq!(e.sync_deadline(), None);
    let before = Instant::now();
    e.write(b"\x1b[?2026h");
    let after = Instant::now();
    let deadline = e.sync_deadline().expect("held");
    assert!(deadline >= before + Duration::from_millis(150));
    assert!(deadline <= after + Duration::from_millis(150));
    assert!(mode(&e, ffi::GHOSTTY_MODE_SYNCHRONIZED_OUTPUT));
    // Setting it again while held keeps the first deadline.
    e.write(b"\x1b[?2026h");
    assert_eq!(e.sync_deadline(), Some(deadline));

    e.end_sync();
    assert_eq!(e.sync_deadline(), None);
    assert!(!mode(&e, ffi::GHOSTTY_MODE_SYNCHRONIZED_OUTPUT));
    // The program's late reset finds no hold; a new set starts one.
    e.write(b"\x1b[?2026l");
    assert_eq!(e.sync_deadline(), None);
    e.write(b"\x1b[?2026h");
    assert!(e.sync_deadline().is_some());
    e.write(b"\x1b[?2026l");
    assert_eq!(e.sync_deadline(), None);

    // A resize and a full reset end a hold too.
    e.write(b"\x1b[?2026h");
    e.resize(Size { cols: 30, rows: 5 });
    assert_eq!(e.sync_deadline(), None);
    e.write(b"\x1b[?2026h\x1bc");
    assert_eq!(e.sync_deadline(), None);
    // With nothing held, end_sync does nothing.
    e.end_sync();
    assert_eq!(e.sync_deadline(), None);
}

#[test]
fn scroll_epoch_moves_on_full_reset_and_alt_screen_resize() {
    let mut e = make(20, 5);
    assert_eq!(e.scroll_epoch(), 0);
    e.write(b"text\r\n\x1b[?2004h");
    e.resize(Size { cols: 30, rows: 6 });
    assert_eq!(
        e.scroll_epoch(),
        0,
        "a primary-screen resize is counted, not lost"
    );
    e.write(b"\x1bc");
    assert_eq!(e.scroll_epoch(), 1);
    assert!(!mode(&e, ffi::GHOSTTY_MODE_BRACKETED_PASTE), "RIS ran");
    e.write(b"\x1b[?1049h");
    e.resize(Size { cols: 30, rows: 6 });
    assert_eq!(e.scroll_epoch(), 1, "same size: nothing moved");
    e.resize(Size { cols: 30, rows: 4 });
    assert_eq!(e.scroll_epoch(), 2);
}

#[test]
fn scroll_epoch_moves_on_scrollback_clear() {
    let mut e = make(20, 5);
    e.write(&crate::engine::conformance::lines(0..20));
    e.write(b"\x1b[2J\x1b[J\x1b[13J\x1b[?3J\x1b[3K");
    assert_eq!(e.scroll_epoch(), 0, "screen erases keep history");
    e.write(b"\x1b[3J");
    assert_eq!(e.scroll_epoch(), 1);
    // Split across writes, with a C0 control inside.
    e.write(b"x\x1b");
    e.write(b"[");
    e.write(b"3\x07");
    assert_eq!(e.scroll_epoch(), 1);
    e.write(b"J");
    assert_eq!(e.scroll_epoch(), 2);
    // Cancelled, or restarted by ESC.
    e.write(b"\x1b[3\x18J\x1b[3\x1b[1J");
    assert_eq!(e.scroll_epoch(), 2);
    // Two clears in one write: the epoch only has to move.
    e.write(b"\x1b[3J\x1b[3J");
    assert!(e.scroll_epoch() > 2);
}

#[test]
fn title_empty_title_and_replies() {
    let mut e = make(20, 5);
    let p = probe();
    e.write(b"\x1b]0;one\x07\x1b]2;\x07");
    e.write(b"\x1b[5n");
    assert_eq!(
        p.events(),
        [
            TermEvent::Title("one".into()),
            TermEvent::Title(String::new())
        ]
    );
    assert_eq!(p.title().as_deref(), Some(""));
    assert_eq!(p.replies(), [b"\x1b[0n".to_vec()]);
}

/// Callbacks run inside `vt_write`: they only queue (no re-entry), so a long write full of
/// bells and queries finishes with every event delivered.
#[test]
fn callbacks_never_reenter() {
    let mut e = make(80, 24);
    let p = probe();
    let mut bytes = Vec::new();
    for i in 0..2000 {
        bytes.extend_from_slice(format!("line {i} ").repeat(20).as_bytes());
        bytes.push(0x07);
        if i % 20 == 0 {
            bytes.extend_from_slice(b"\x1b[6n");
        }
        bytes.extend_from_slice(b"\r\n");
    }
    assert!(bytes.len() > 256 * 1024);
    let (done_tx, done_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        e.write(&bytes);
        done_tx.send(()).ok();
        e
    });
    done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("write finished (no deadlock)");
    let e = worker.join().expect("no panic");
    let bells = p
        .events()
        .iter()
        .filter(|ev| **ev == TermEvent::Bell)
        .count();
    assert_eq!(bells, 2000);
    assert_eq!(p.replies().len(), 100);
    assert_eq!(e.cursor_line(), 23);
}

/// Live blocks of a counting allocator handed to libghostty-vt.
struct Counts {
    allocs: AtomicUsize,
    live: AtomicUsize,
}

fn layout(len: usize, alignment: u8) -> std::alloc::Layout {
    std::alloc::Layout::from_size_align(len.max(1), 1usize << alignment).expect("layout")
}

unsafe extern "C" fn count_alloc(
    ctx: *mut c_void,
    len: usize,
    alignment: u8,
    _: usize,
) -> *mut c_void {
    // SAFETY: ctx is the leaked `Counts` below; the layout has a non-zero size.
    let counts = unsafe { &*(ctx as *const Counts) };
    let p = unsafe { std::alloc::alloc(layout(len, alignment)) };
    if !p.is_null() {
        counts.allocs.fetch_add(1, Ordering::Relaxed);
        counts.live.fetch_add(1, Ordering::Relaxed);
    }
    p.cast()
}

unsafe extern "C" fn count_free(
    ctx: *mut c_void,
    memory: *mut c_void,
    len: usize,
    alignment: u8,
    _: usize,
) {
    // SAFETY: `memory` came from `count_alloc` with this length and alignment.
    let counts = unsafe { &*(ctx as *const Counts) };
    unsafe { std::alloc::dealloc(memory.cast(), layout(len, alignment)) };
    counts.live.fetch_sub(1, Ordering::Relaxed);
}

#[test]
fn drop_frees_after_callbacks() {
    let counts: &'static Counts = Box::leak(Box::new(Counts {
        allocs: AtomicUsize::new(0),
        live: AtomicUsize::new(0),
    }));
    let vtable: &'static ffi::GhosttyAllocatorVtable =
        Box::leak(Box::new(ffi::GhosttyAllocatorVtable {
            alloc: Some(count_alloc),
            resize: None,
            remap: None,
            free: Some(count_free),
            reserved: [std::ptr::null_mut(); 4],
        }));
    let alloc: &'static ffi::GhosttyAllocator = Box::leak(Box::new(ffi::GhosttyAllocator {
        ctx: (counts as *const Counts).cast_mut().cast(),
        vtable,
    }));
    let sink = test_sink();
    let p = probe();
    for i in 0..1000 {
        let mut e = GhosttyEngine::with_allocator(Size { cols: 40, rows: 10 }, sink.clone(), alloc)
            .expect("engine");
        e.write(format!("\x1b]2;t{i}\x07\x07\x1b[6n\x1b[?2026hheld").as_bytes());
        assert!(e.sync_deadline().is_some());
        drop(e);
        assert_eq!(
            counts.live.load(Ordering::Relaxed),
            0,
            "terminal {i} leaked"
        );
    }
    assert!(counts.allocs.load(Ordering::Relaxed) >= 1000);
    let bells = p
        .events()
        .iter()
        .filter(|ev| **ev == TermEvent::Bell)
        .count();
    assert_eq!(bells, 1000);
    assert_eq!(p.replies().len(), 1000);
    assert_eq!(p.title().as_deref(), Some("t999"));
}

#[test]
fn engine_is_send() {
    fn send<T: Send>() {}
    send::<GhosttyEngine>();
}

#[test]
fn bad_size_is_an_error_not_a_crash() {
    assert!(GhosttyEngine::new(Size { cols: 0, rows: 5 }, test_sink()).is_err());
}
