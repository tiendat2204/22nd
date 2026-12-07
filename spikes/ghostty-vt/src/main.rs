//! Spike: drive libghostty-vt (Ghostty's VT core, MIT) over its C ABI and compare it with
//! alacritty_terminal 0.26, the engine crates/term runs today.
//!
//!   ghostty-vt-spike demo            feed sample bytes, print the cells both engines hold
//!   ghostty-vt-spike bench [MB]      parse throughput on generated mixed output (default 50)
//!   ghostty-vt-spike rss ENGINE N    RSS growth for N lines of scrollback (ghostty|alacritty)
//!
//! Nothing here is product code. Bindings are bindgen output of the installed `ghostty/vt.h`.

#![allow(clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::time::Instant;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, Processor, StdSyncHandler};

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::all
)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/ghostty_vt.rs"));
}

// ---------------------------------------------------------------------------------------------
// A thin safe-ish wrapper over the handful of calls the spike needs.
// ---------------------------------------------------------------------------------------------

/// What the effect callbacks saw; boxed so its address is stable for `userdata`.
#[derive(Default, Debug)]
struct Effects {
    pty_replies: Vec<Vec<u8>>,
    program_status: Vec<String>,
    semantic_prompts: Vec<String>,
    unknown_osc: Vec<String>,
    titles: u32,
    pwd_changes: u32,
}

struct Ghostty {
    t: ffi::GhosttyTerminal,
    fx: Box<Effects>,
}

fn gs(s: &ffi::GhosttyString) -> String {
    if s.ptr.is_null() || s.len == 0 {
        return String::new();
    }
    let b = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    String::from_utf8_lossy(b).into_owned()
}

unsafe fn fx<'a>(ud: *mut c_void) -> &'a mut Effects {
    &mut *(ud as *mut Effects)
}

unsafe extern "C" fn on_write_pty(
    _: ffi::GhosttyTerminal,
    ud: *mut c_void,
    data: *const u8,
    len: usize,
) {
    fx(ud)
        .pty_replies
        .push(std::slice::from_raw_parts(data, len).to_vec());
}

unsafe extern "C" fn on_program_status(
    _: ffi::GhosttyTerminal,
    ud: *mut c_void,
    r: *const ffi::GhosttyTerminalProgramStatus,
) {
    let r = &*r;
    fx(ud).program_status.push(format!(
        "state={} kind={} progress={} id={:?} app={:?} title={:?} msg={:?}",
        r.state,
        r.kind,
        r.progress,
        gs(&r.id),
        gs(&r.app),
        gs(&r.title),
        gs(&r.message)
    ));
}

unsafe extern "C" fn on_semantic_prompt(
    _: ffi::GhosttyTerminal,
    ud: *mut c_void,
    e: *const ffi::GhosttyTerminalSemanticPrompt,
) {
    let e = &*e;
    fx(ud).semantic_prompts.push(format!(
        "kind={} prompt_kind={} exit={:?}",
        e.kind,
        e.prompt_kind,
        e.has_exit_code.then_some(e.exit_code)
    ));
}

unsafe extern "C" fn on_unknown(
    _: ffi::GhosttyTerminal,
    ud: *mut c_void,
    s: *const ffi::GhosttyTerminalUnknownSequence,
) {
    let s = &*s;
    if s.tag == ffi::GHOSTTY_TERMINAL_UNKNOWN_SEQUENCE_OSC {
        let osc = &s.value.osc;
        fx(ud).unknown_osc.push(gs(&osc.content));
    }
}

unsafe extern "C" fn on_title(_: ffi::GhosttyTerminal, ud: *mut c_void) {
    fx(ud).titles += 1;
}

unsafe extern "C" fn on_pwd(_: ffi::GhosttyTerminal, ud: *mut c_void) {
    fx(ud).pwd_changes += 1;
}

/// `GHOSTTY_STYLE_FLAG_BOLD` is a cast macro, which bindgen skips.
const STYLE_FLAG_BOLD: u16 = 1 << 0;

fn ok(r: ffi::GhosttyResult, what: &str) {
    assert_eq!(r, ffi::GHOSTTY_SUCCESS, "{what} failed: {r}");
}

/// One cell as both engines are asked to report it.
#[derive(Debug, Clone, PartialEq)]
struct CellView {
    text: String,
    /// 0 narrow, 1 wide, 2 spacer tail, 3 spacer head (Ghostty's numbering).
    wide: u32,
    fg: String,
    bold: bool,
}

impl Ghostty {
    fn new(cols: u16, rows: u16, scrollback_lines: Option<usize>) -> Ghostty {
        let mut t: ffi::GhosttyTerminal = std::ptr::null_mut();
        unsafe {
            ok(
                ffi::ghostty_terminal_new(std::ptr::null(), &mut t, cols, rows),
                "terminal_new",
            )
        };
        let mut g = Ghostty {
            t,
            fx: Box::default(),
        };
        let ud = &mut *g.fx as *mut Effects as *const c_void;
        unsafe {
            // USERDATA takes the pointer value itself.
            ok(
                ffi::ghostty_terminal_set(t, ffi::GHOSTTY_TERMINAL_OPT_USERDATA, ud),
                "userdata",
            );
            let set_fn = |opt, f: *const c_void| ok(ffi::ghostty_terminal_set(t, opt, f), "set fn");
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                on_write_pty as *const c_void,
            );
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS,
                on_program_status as *const c_void,
            );
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_SEMANTIC_PROMPT,
                on_semantic_prompt as *const c_void,
            );
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_UNKNOWN_SEQUENCE,
                on_unknown as *const c_void,
            );
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
                on_title as *const c_void,
            );
            set_fn(
                ffi::GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
                on_pwd as *const c_void,
            );
            let max: usize = 4096;
            ok(
                ffi::ghostty_terminal_set(
                    t,
                    ffi::GHOSTTY_TERMINAL_OPT_UNKNOWN_MAX_BYTES,
                    &max as *const usize as *const c_void,
                ),
                "unknown max",
            );
            if let Some(n) = scrollback_lines {
                // The byte limit defaults to 10,000 bytes (one ~400 KB page in practice) and
                // wins over the line limit; lift it so the line limit governs, as in alacritty.
                let unlimited = usize::MAX;
                ok(
                    ffi::ghostty_terminal_set(
                        t,
                        ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                        &unlimited as *const usize as *const c_void,
                    ),
                    "scrollback bytes",
                );
                ok(
                    ffi::ghostty_terminal_set(
                        t,
                        ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
                        &n as *const usize as *const c_void,
                    ),
                    "scrollback",
                );
            }
        }
        g
    }

    fn write(&mut self, b: &[u8]) {
        unsafe { ffi::ghostty_terminal_vt_write(self.t, b.as_ptr(), b.len()) }
    }

    fn get<T: Default>(&self, data: ffi::GhosttyTerminalData) -> T {
        let mut v = T::default();
        unsafe {
            ok(
                ffi::ghostty_terminal_get(self.t, data, &mut v as *mut T as *mut c_void),
                "get",
            )
        };
        v
    }

    fn mode(&self, value: u16, ansi: bool) -> bool {
        // ghostty_mode_new() is a static inline in modes.h; same packing.
        let mut cfg = ffi::GhosttyTerminalModeConfig {
            mode: (value & 0x7fff) | ((ansi as u16) << 15),
            value: false,
        };
        unsafe {
            ok(
                ffi::ghostty_terminal_get(
                    self.t,
                    ffi::GHOSTTY_TERMINAL_DATA_MODE,
                    &mut cfg as *mut _ as *mut c_void,
                ),
                "mode",
            )
        };
        cfg.value
    }

    fn cell(&self, col: u16, row: u32) -> CellView {
        unsafe {
            let pt = ffi::GhosttyPoint {
                tag: ffi::GHOSTTY_POINT_TAG_ACTIVE,
                value: ffi::GhosttyPointValue {
                    coordinate: ffi::GhosttyPointCoordinate { x: col, y: row },
                },
            };
            let mut r: ffi::GhosttyGridRef = std::mem::zeroed();
            ok(
                ffi::ghostty_terminal_grid_ref(self.t, pt, &mut r),
                "grid_ref",
            );
            let mut cps = [0u32; 16];
            let mut n = 0usize;
            ok(
                ffi::ghostty_grid_ref_graphemes(&r, cps.as_mut_ptr(), cps.len(), &mut n),
                "graphemes",
            );
            let text: String = cps[..n].iter().filter_map(|&c| char::from_u32(c)).collect();
            let mut cell: ffi::GhosttyCell = 0;
            ok(ffi::ghostty_grid_ref_cell(&r, &mut cell), "cell");
            let mut wide: u32 = 0;
            ok(
                ffi::ghostty_cell_get(
                    cell,
                    ffi::GHOSTTY_CELL_DATA_WIDE,
                    &mut wide as *mut u32 as *mut c_void,
                ),
                "wide",
            );
            let mut st: ffi::GhosttyStyle = std::mem::zeroed();
            ok(ffi::ghostty_grid_ref_style(&r, &mut st), "style");
            let fg = match st.fg_color.tag as u32 {
                x if x == ffi::GHOSTTY_STYLE_COLOR_PALETTE => {
                    format!("idx{}", st.fg_color.value.palette)
                }
                x if x == ffi::GHOSTTY_STYLE_COLOR_RGB => {
                    let c = st.fg_color.value.rgb;
                    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
                }
                _ => "default".into(),
            };
            CellView {
                text,
                wide,
                fg,
                bold: st.flags & STYLE_FLAG_BOLD != 0,
            }
        }
    }

    fn row(&self, row: u32, cols: u16) -> Vec<CellView> {
        (0..cols).map(|c| self.cell(c, row)).collect()
    }

    fn memory(&self) -> ffi::GhosttyTerminalMemoryUsage {
        let mut m: ffi::GhosttyTerminalMemoryUsage = unsafe { std::mem::zeroed() };
        m.size = std::mem::size_of::<ffi::GhosttyTerminalMemoryUsage>();
        unsafe {
            ok(
                ffi::ghostty_terminal_get(
                    self.t,
                    ffi::GHOSTTY_TERMINAL_DATA_MEMORY_USAGE,
                    &mut m as *mut _ as *mut c_void,
                ),
                "memory",
            )
        };
        m
    }

    fn compress_full(&mut self) {
        let mut res: ffi::GhosttyTerminalCompressionResult = 0;
        unsafe {
            ok(
                ffi::ghostty_terminal_compress(
                    self.t,
                    ffi::GHOSTTY_TERMINAL_COMPRESSION_MODE_FULL,
                    &mut res,
                ),
                "compress",
            )
        };
    }
}

impl Drop for Ghostty {
    fn drop(&mut self) {
        unsafe { ffi::ghostty_terminal_free(self.t) }
    }
}

// ---------------------------------------------------------------------------------------------
// alacritty_terminal side (same calls crates/term makes).
// ---------------------------------------------------------------------------------------------

struct Dims(usize, usize);
impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.1
    }
    fn screen_lines(&self) -> usize {
        self.1
    }
    fn columns(&self) -> usize {
        self.0
    }
}

fn alacritty(cols: usize, rows: usize, scrollback: usize) -> Term<VoidListener> {
    let cfg = Config {
        scrolling_history: scrollback,
        ..Default::default()
    };
    Term::new(cfg, &Dims(cols, rows), VoidListener)
}

fn alac_row(t: &Term<VoidListener>, row: i32) -> Vec<CellView> {
    let line = &t.grid()[Line(row)];
    (0..t.grid().columns())
        .map(|c| {
            let cell = &line[Column(c)];
            let mut text = String::new();
            if cell.c != ' ' || cell.zerowidth().is_some() {
                text.push(cell.c);
                text.extend(cell.zerowidth().unwrap_or_default());
            }
            let f = cell.flags;
            let wide = if f.contains(Flags::WIDE_CHAR) {
                1
            } else if f.contains(Flags::WIDE_CHAR_SPACER) {
                2
            } else if f.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                3
            } else {
                0
            };
            let fg = match cell.fg {
                Color::Spec(c) => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
                Color::Indexed(i) => format!("idx{i}"),
                Color::Named(n) if (n as usize) < 16 => format!("idx{}", n as usize),
                Color::Named(_) => "default".into(),
            };
            CellView {
                text,
                wide,
                fg,
                bold: f.contains(Flags::BOLD),
            }
        })
        .collect()
}

fn show(label: &str, cells: &[CellView]) {
    let text: String = cells
        .iter()
        .map(|c| match (c.wide, c.text.is_empty()) {
            (2, _) => String::new(),
            (_, true) => ".".into(),
            _ => c.text.clone(),
        })
        .collect();
    let notable: Vec<String> = cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.wide != 0 || c.fg != "default" || c.bold || c.text.chars().count() > 1)
        .take(6)
        .map(|(i, c)| {
            let cps: Vec<String> = c
                .text
                .chars()
                .map(|ch| format!("{:X}", ch as u32))
                .collect();
            format!(
                "[{i}] {:?} cps={} wide={} fg={}{}",
                c.text,
                cps.join("+"),
                c.wide,
                c.fg,
                if c.bold { " bold" } else { "" }
            )
        })
        .collect();
    println!("  {label:<9} |{text}|");
    for n in notable {
        println!("  {:<9}   {n}", "");
    }
}

// ---------------------------------------------------------------------------------------------
// demo
// ---------------------------------------------------------------------------------------------

fn demo() {
    const COLS: u16 = 24;
    const ROWS: u16 = 8;
    let input: &[(&str, &[u8])] = &[
        ("plain", b"plain text\r\n"),
        ("cjk", "CJK \u{6F22}\u{5B57}!\r\n".as_bytes()),
        (
            "zwj",
            "ZWJ \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}|\r\n".as_bytes(),
        ),
        // Mode 2027: grapheme clustering (Ghostty turns it on per program request).
        (
            "zwj+2027",
            "\x1b[?2027hZWJ \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}|\x1b[?2027l\r\n".as_bytes(),
        ),
        (
            "sgr",
            b"\x1b[1;31mred\x1b[0m \x1b[38;5;208mo\x1b[0m \x1b[38;2;10;200;30mrgb\x1b[0m\r\n",
        ),
        (
            "osc",
            b"\x1b]7501;state=working:app=cargo:progress=40:msg=YnVpbGRpbmc=\x07\
              \x1b]7501;?\x1b\\\
              \x1b]133;A\x07$ \x1b]133;B\x07ls\x1b]133;C\x07\r\n\x1b]133;D;0\x07\
              \x1b]7;file://host/tmp\x07\x1b]2;title\x07\x1b]7400;custom=1\x07",
        ),
    ];

    let mut g = Ghostty::new(COLS, ROWS, Some(5000));
    let mut a = alacritty(COLS as usize, ROWS as usize, 5000);
    let mut p: Processor<StdSyncHandler> = Processor::new();
    for (_, bytes) in input {
        g.write(bytes);
        p.advance(&mut a, bytes);
    }

    println!("libghostty-vt {} vs alacritty_terminal 0.26", unsafe {
        std::ffi::CStr::from_ptr(ffi::ghostty_version()).to_string_lossy()
    });
    for (row, (label, _)) in input.iter().enumerate().take(5) {
        println!("row {row} ({label})");
        show("ghostty", &g.row(row as u32, COLS));
        show("alacritty", &alac_row(&a, row as i32));
    }

    let cx: u16 = g.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_X);
    let cy: u16 = g.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_Y);
    let ac = a.grid().cursor.point;
    println!(
        "cursor: ghostty=({cx},{cy}) alacritty=({},{})",
        ac.column.0, ac.line.0
    );

    println!("effects (ghostty callbacks):");
    for s in &g.fx.program_status {
        println!("  OSC 7501 report: {s}");
    }
    for r in &g.fx.pty_replies {
        println!("  pty reply: {:?}", String::from_utf8_lossy(r));
    }
    for s in &g.fx.semantic_prompts {
        println!("  OSC 133: {s}");
    }
    println!(
        "  title changes: {}, pwd changes: {}",
        g.fx.titles, g.fx.pwd_changes
    );
    for s in &g.fx.unknown_osc {
        println!("  unknown OSC passed through: {s:?}");
    }

    // Alternate screen.
    g.write(b"\x1b[?1049h\x1b[2J\x1b[HALT SCREEN\x1b[?2004h\x1b[?1000h\x1b[?1006h\x1b[>1u");
    p.advance(
        &mut a,
        b"\x1b[?1049h\x1b[2J\x1b[HALT SCREEN\x1b[?2004h\x1b[?1000h\x1b[?1006h\x1b[>1u",
    );
    let screen: u32 = g.get(ffi::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN);
    let kitty: u8 = g.get(ffi::GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS);
    println!(
        "alt screen on: ghostty screen={} (1=alternate) bracketed_paste={} mouse1000={} sgr1006={} kitty_flags={} | alacritty ALT_SCREEN={} BRACKETED_PASTE={} SGR_MOUSE={}",
        screen,
        g.mode(2004, false),
        g.mode(1000, false),
        g.mode(1006, false),
        kitty,
        a.mode().contains(TermMode::ALT_SCREEN),
        a.mode().contains(TermMode::BRACKETED_PASTE),
        a.mode().contains(TermMode::SGR_MOUSE),
    );
    show("ghostty", &g.row(0, COLS));
    g.write(b"\x1b[?1049l");
    p.advance(&mut a, b"\x1b[?1049l");
    let screen: u32 = g.get(ffi::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN);
    println!("alt screen off: ghostty screen={screen}; row 0 is back:");
    show("ghostty", &g.row(0, COLS));
}

// ---------------------------------------------------------------------------------------------
// bench
// ---------------------------------------------------------------------------------------------

/// Deterministic mixed output: plain log lines, SGR-heavy lines (ls --color, compilers), CJK,
/// emoji, cursor motion and erase (progress bars, prompts), and OSC 133/7501 markers.
fn corpus(bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes + 4096);
    let mut i: u64 = 0;
    while out.len() < bytes {
        i += 1;
        match i % 10 {
            0..=3 => out.extend_from_slice(
                format!(
                    "2026-12-07T10:{:02}:{:02}Z INFO request id={i} path=/api/v1/items/{} status=200 took={}ms\r\n",
                    i % 60, (i * 7) % 60, i * 31 % 9973, i % 450
                )
                .as_bytes(),
            ),
            4 | 5 => out.extend_from_slice(
                format!(
                    "\x1b[0m\x1b[01;34mdir{i}\x1b[0m  \x1b[01;32mrun.sh\x1b[0m  \x1b[38;5;{}mfile_{i}.rs\x1b[0m  \x1b[1;31merror\x1b[0m[E0{:03}]: \x1b[38;2;{};{};200mmismatched types\x1b[0m\r\n",
                    i % 256, i % 1000, i % 256, (i * 3) % 256
                )
                .as_bytes(),
            ),
            6 => out.extend_from_slice(
                "\u{6F22}\u{5B57}\u{306E}\u{30C6}\u{30B9}\u{30C8} \u{D55C}\u{AD6D}\u{C5B4} Ti\u{1EBF}ng Vi\u{1EC7}t \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{1F680}\u{2728}\r\n"
                    .as_bytes(),
            ),
            7 => {
                for pct in (0..=100).step_by(25) {
                    out.extend_from_slice(
                        format!("\r\x1b[2K[{:<20}] {pct}%", "#".repeat(pct / 5)).as_bytes(),
                    );
                }
                out.extend_from_slice(b"\r\n");
            }
            8 => out.extend_from_slice(
                format!("\x1b]133;A\x07\x1b[1;32muser@host\x1b[0m:\x1b[1;34m~/src\x1b[0m$ \x1b]133;B\x07cargo build\x1b]133;C\x07\r\n\x1b]7501;state=working:progress={}\x07", i % 100)
                    .as_bytes(),
            ),
            _ => out.extend_from_slice(
                format!("\x1b[s\x1b[1;1H\x1b[7m status {i} \x1b[0m\x1b[u    Compiling crate-{i} v0.{}.0\r\n", i % 50)
                    .as_bytes(),
            ),
        }
    }
    out
}

fn bench(mb: usize) {
    let data = corpus(mb * 1024 * 1024);
    let size = data.len() as f64 / (1024.0 * 1024.0);
    println!("corpus: {size:.1} MiB, 120x40, scrollback 5000 lines, 64 KiB chunks, best of 3");
    let chunks: Vec<&[u8]> = data.chunks(64 * 1024).collect();

    let mut best_g = f64::MAX;
    let mut best_a = f64::MAX;
    for _ in 0..3 {
        let mut g = Ghostty::new(120, 40, Some(5000));
        let t = Instant::now();
        for c in &chunks {
            g.write(c);
        }
        best_g = best_g.min(t.elapsed().as_secs_f64());
        let g_hist: usize = g.get(ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS);
        let g_last: String = g.row(38, 40).iter().map(|c| c.text.clone()).collect();
        drop(g);

        let mut a = alacritty(120, 40, 5000);
        let mut p: Processor<StdSyncHandler> = Processor::new();
        let t = Instant::now();
        for c in &chunks {
            p.advance(&mut a, c);
        }
        best_a = best_a.min(t.elapsed().as_secs_f64());
        let a_last: String = alac_row(&a, 38)[..40]
            .iter()
            .map(|c| c.text.clone())
            .collect();
        println!(
            "  sanity: scrollback ghostty={g_hist} alacritty={}; row 38 ghostty={g_last:?} alacritty={a_last:?}",
            a.grid().history_size()
        );
    }
    println!(
        "  libghostty-vt      {:>7.1} ms  {:>7.1} MiB/s",
        best_g * 1e3,
        size / best_g
    );
    println!(
        "  alacritty_terminal {:>7.1} ms  {:>7.1} MiB/s",
        best_a * 1e3,
        size / best_a
    );
    println!(
        "  ratio ghostty/alacritty throughput: {:.2}x",
        best_a / best_g
    );
}

// ---------------------------------------------------------------------------------------------
// rss
// ---------------------------------------------------------------------------------------------

/// Resident set size of this process in KiB (via ps, good enough for a spike).
fn rss_kib() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

fn rss(engine: &str, lines: usize) {
    // 100-column lines, a third of them styled, at 120x40; the limit is above `lines`.
    let mut data = Vec::new();
    for i in 0..lines + 40 {
        if i % 3 == 0 {
            data.extend_from_slice(
                format!(
                    "\x1b[1;3{}m{:<96}\x1b[0m{:04}\r\n",
                    i % 8,
                    "styled line text",
                    i % 10000
                )
                .as_bytes(),
            );
        } else {
            data.extend_from_slice(
                format!("{:<96}{:04}\r\n", "plain line text", i % 10000).as_bytes(),
            );
        }
    }
    let before = rss_kib();
    match engine {
        "ghostty" => {
            let mut g = Ghostty::new(120, 40, Some(lines + 100));
            g.write(&data);
            let after = rss_kib();
            let m = g.memory();
            println!(
                "ghostty   {lines} lines: RSS +{} KiB; library says primary resident {} KiB in {} pages",
                after - before,
                m.primary_resident_bytes / 1024,
                m.primary_pages
            );
            g.compress_full();
            let m = g.memory();
            println!(
                "ghostty   after ghostty_terminal_compress(FULL): resident {} KiB, compressed {} pages / {} KiB (RSS now +{} KiB)",
                m.primary_resident_bytes / 1024,
                m.primary_compressed_pages,
                m.primary_compressed_bytes / 1024,
                rss_kib().saturating_sub(before)
            );
        }
        _ => {
            let mut a = alacritty(120, 40, lines + 100);
            let mut p: Processor<StdSyncHandler> = Processor::new();
            p.advance(&mut a, &data);
            let after = rss_kib();
            println!(
                "alacritty {lines} lines: RSS +{} KiB (history {})",
                after - before,
                a.grid().history_size()
            );
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("bench") => bench(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(50)),
        Some("rss") => rss(
            args.get(2).map(String::as_str).unwrap_or("ghostty"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10_000),
        ),
        _ => demo(),
    }
}
