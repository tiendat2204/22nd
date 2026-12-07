//! [`TermEngine`] on libghostty-vt 1.0.2 (macOS, cargo feature `ghostty`): the terminal handle,
//! its options, the callbacks that feed the session's [`EventProxy`], writing, resizing and the
//! synchronized-update hold.
//!
//! Snapshot (`render.rs`, GE5), history and the rows-scrolled count (`history.rs`, GE6) and
//! state export (`state.rs`, GE7) live in the submodules, over [`GhosttyEngine::raw`].
//!
//! FFI rules (plan, Global Constraints): calls on one handle are not thread-safe, so the engine
//! is `Send` but never `Sync` and always sits behind the session's `Mutex`. Callbacks run
//! synchronously inside `ghostty_terminal_vt_write` (and resize/reset): they only read the
//! terminal and queue through the sink, never call back into a mutating `ghostty_terminal_*`,
//! and never unwind into C. The OSC callbacks (plan D2) stay unset: our scanner is the only
//! OSC reader.

use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::time::{Duration, Instant};

use twenty2nd_ghostty_vt_sys as ffi;

use super::sync_scan::SyncStart;
use super::{EngineKind, Raw, TermEngine};
use crate::screen::{palette, Rgb, Screen, Size};
use crate::session::EventProxy;

mod history;
mod render;
mod state;
#[cfg(test)]
mod tests;

/// How long a synchronized update may hold output back (alacritty's `SYNC_UPDATE_TIMEOUT`).
const SYNC_TIMEOUT: Duration = Duration::from_millis(150);

/// Cell size in pixels passed to `ghostty_terminal_resize`. The daemon does not know the
/// client's font, and `terminal.h` does not document 0 as "unknown", so this is 1. No pixel
/// figure reaches a program: the `OPT_SIZE` callback is unset, so XTWINOPS size queries
/// (`CSI 14/16/18/19 t`) and mode 2048 in-band size reports get no reply, and kitty graphics,
/// which place images in pixels, are off (`OPT_KITTY_IMAGE_STORAGE_LIMIT` = 0).
const CELL_PX: u32 = 1;

/// What the callbacks reach through `OPT_USERDATA`. Owned by the engine (a `Box` turned into a
/// raw pointer, so `&mut GhosttyEngine` never asserts uniqueness over it while a callback
/// holds a shared reference) and freed after the terminal.
struct Effects {
    sink: EventProxy,
    /// Deadline of the render hold (DEC 2026) in progress.
    hold: Cell<Option<Instant>>,
    /// [`TermEngine::scroll_epoch`].
    epoch: Cell<u64>,
    /// A full reset (RIS) ran since the write path last looked: options it may have reset
    /// are applied again.
    reset: Cell<bool>,
}

/// A libghostty-vt terminal and its callback state.
pub(crate) struct GhosttyEngine {
    t: ffi::GhosttyTerminal,
    fx: *mut Effects,
    /// Spots `CSI 3 J` (clear the scrollback), which no callback reports.
    clears: ClearScan,
    /// The render state `snapshot` reads through, and the screen kept during a hold.
    render: render::Render,
    /// Spots `CSI ? 2026 h` (a hold starts), so the screen before it can be kept.
    syncs: SyncStart,
    /// The alternate screen was active after the last write piece.
    on_alt: bool,
}

// SAFETY: the handle has no thread affinity: libghostty-vt creates no threads, runs callbacks
// on the calling thread, and only requires that calls on one handle never overlap. The engine
// is not `Sync` and every use goes through `&self`/`&mut self` behind the session's `Mutex`,
// so they cannot. `Effects` holds an `EventProxy` (`Send`) and `Cell`s (`Send`), reached only
// from the thread currently using the engine. The render state (`render`) is plain memory the
// library allocated, likewise used only by the thread holding the engine.
unsafe impl Send for GhosttyEngine {}

impl GhosttyEngine {
    /// An empty terminal of `size` (already normalized), its events going to `sink`.
    pub(crate) fn new(size: Size, sink: EventProxy) -> anyhow::Result<GhosttyEngine> {
        // SAFETY: NULL selects the library's default allocator.
        unsafe { GhosttyEngine::create(size, sink, ptr::null()) }
    }

    /// [`new`](Self::new) on a caller's allocator (tests count its blocks).
    #[cfg(test)]
    pub(crate) fn with_allocator(
        size: Size,
        sink: EventProxy,
        alloc: &'static ffi::GhosttyAllocator,
    ) -> anyhow::Result<GhosttyEngine> {
        // SAFETY: a `'static` allocator outlives the terminal.
        unsafe { GhosttyEngine::create(size, sink, alloc) }
    }

    /// # Safety
    /// `alloc` is NULL or an allocator that stays valid until the terminal is freed.
    unsafe fn create(
        size: Size,
        sink: EventProxy,
        alloc: *const ffi::GhosttyAllocator,
    ) -> anyhow::Result<GhosttyEngine> {
        let mut t: ffi::GhosttyTerminal = ptr::null_mut();
        // SAFETY: `t` is a valid out pointer; `alloc` per this function's contract.
        let r = unsafe { ffi::ghostty_terminal_new(alloc, &mut t, size.cols, size.rows) };
        if r != ffi::GHOSTTY_SUCCESS || t.is_null() {
            anyhow::bail!(
                "libghostty-vt: terminal_new {}x{} failed ({r})",
                size.cols,
                size.rows
            );
        }
        let fx = Box::into_raw(Box::new(Effects {
            sink,
            hold: Cell::new(None),
            epoch: Cell::new(0),
            reset: Cell::new(false),
        }));
        // From here on Drop frees both, also when an option below fails.
        let engine = GhosttyEngine {
            t,
            fx,
            clears: ClearScan::default(),
            render: render::Render::default(),
            syncs: SyncStart::default(),
            on_alt: false,
        };
        engine.configure()?;
        // A program may start with a hold before any snapshot: keep the empty screen.
        engine.remember_released();
        Ok(engine)
    }

    /// The options every terminal gets (plan, Global Constraints) and the callbacks.
    fn configure(&self) -> anyhow::Result<()> {
        // USERDATA and callbacks take the pointer value itself.
        self.set(ffi::GHOSTTY_TERMINAL_OPT_USERDATA, self.fx as *const c_void)?;
        self.set(ffi::GHOSTTY_TERMINAL_OPT_BELL, on_bell as *const c_void)?;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
            on_title as *const c_void,
        )?;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_WRITE_PTY,
            on_write_pty as *const c_void,
        )?;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
            on_render_hold as *const c_void,
        )?;
        self.set(ffi::GHOSTTY_TERMINAL_OPT_RESET, on_reset as *const c_void)?;

        // Values go by pointer; the library copies them.
        let lines: usize = crate::scrollback_lines();
        // Its 10,000-byte default would otherwise win over the line limit.
        let bytes: usize = usize::MAX;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
            ptr_of(&lines),
        )?;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
            ptr_of(&bytes),
        )?;
        let table: [ffi::GhosttyColorRgb; 256] =
            std::array::from_fn(|i| color(palette::indexed(i as u8)));
        self.set(ffi::GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, ptr_of(&table))?;
        let fg = color(palette::DEFAULT_FG);
        let bg = color(palette::DEFAULT_BG);
        self.set(ffi::GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, ptr_of(&fg))?;
        self.set(ffi::GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, ptr_of(&bg))?;

        // The limit below reaches "all initialized screens" (terminal.h), so make the
        // alternate screen now: mode 47 switches screens without clearing or touching the saved
        // cursor, and nothing has been written yet. `write` applies it again after a RIS or on
        // entering the alternate screen, in case either one makes a fresh screen.
        let alt = b"\x1b[?47h\x1b[?47l";
        // SAFETY: live handle, valid slice, parser at ground; no callback fires for this.
        unsafe { ffi::ghostty_terminal_vt_write(self.t, alt.as_ptr(), alt.len()) }
        self.images_off()
    }

    /// No kitty graphics: `Screen` carries no images and alacritty never answers `a=q`. A zero
    /// storage limit turns the protocol off on every initialized screen (no replies, no image
    /// memory). A build without kitty graphics refuses the option: off all the same.
    fn images_off(&self) -> anyhow::Result<()> {
        let images: u64 = 0;
        // SAFETY: live handle; KITTY_IMAGE_STORAGE_LIMIT takes a `uint64_t*`, read in the call.
        let r = unsafe {
            ffi::ghostty_terminal_set(
                self.t,
                ffi::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT,
                ptr_of(&images),
            )
        };
        anyhow::ensure!(
            r == ffi::GHOSTTY_SUCCESS || r == ffi::GHOSTTY_UNSUPPORTED,
            "libghostty-vt: turning kitty graphics off failed ({r})"
        );
        Ok(())
    }

    /// Keep the screen as it is now for snapshots during the next hold (`render.rs`). Runs
    /// while no hold is active: at creation, after a resize, and right before each hold.
    ///
    /// GE6 hook: record the rows-scrolled count here too, and have `rows_scrolled` return it
    /// while `render::holding(self)` is true, so `screen_counted()` pairs the kept screen with
    /// the count it was taken at.
    fn remember_released(&self) {
        render::remember(self);
    }

    /// Parse one piece of output. `write` cuts the pieces so that a hold can only start at a
    /// piece's last byte.
    fn vt_write(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        // SAFETY: live handle, valid slice; callbacks only queue (module docs).
        unsafe { ffi::ghostty_terminal_vt_write(self.t, bytes.as_ptr(), bytes.len()) }
        if self.clears.feed(bytes) {
            // The history the count's rows lived in is gone.
            self.lose_count();
        }
        let alt = self.alt_screen();
        if self.effects().reset.take() || (alt && !self.on_alt) {
            // A RIS may have reset the option or dropped the alternate screen, and a screen
            // made after `configure` may carry the library's default limit. Failure is
            // impossible here (the option was accepted at creation); kitty stays off either way.
            let _ = self.images_off();
        }
        self.on_alt = alt;
    }

    fn set(&self, option: ffi::GhosttyTerminalOption, value: *const c_void) -> anyhow::Result<()> {
        // SAFETY: `self.t` is live; every caller passes the input type `terminal.h` documents
        // for `option`, pointing at data that outlives the call.
        let r = unsafe { ffi::ghostty_terminal_set(self.t, option, value) };
        anyhow::ensure!(
            r == ffi::GHOSTTY_SUCCESS,
            "libghostty-vt: set option {option} failed ({r})"
        );
        Ok(())
    }

    /// The terminal handle, for the submodules. Valid while `self` is; calls on it must not
    /// overlap with other calls on this engine.
    pub(crate) fn raw(&self) -> ffi::GhosttyTerminal {
        self.t
    }

    fn effects(&self) -> &Effects {
        // SAFETY: `fx` is live until Drop and only ever shared (see `Effects`).
        unsafe { &*self.fx }
    }

    /// Absolute rows taken before now no longer name the same rows (see
    /// [`TermEngine::scroll_epoch`]); for the history code when its count breaks.
    pub(crate) fn lose_count(&self) {
        let fx = self.effects();
        fx.epoch.set(fx.epoch.get().wrapping_add(1));
    }

    /// `ghostty_terminal_get` of a plain value; `init` when the library refuses.
    ///
    /// # Safety
    /// `T` is the output type `terminal.h` documents for `data`.
    unsafe fn get<T: Copy>(&self, data: ffi::GhosttyTerminalData, init: T) -> T {
        let mut v = init;
        // SAFETY: `self.t` is live; `v` has the documented type per this fn's contract.
        let r = unsafe { ffi::ghostty_terminal_get(self.t, data, (&mut v as *mut T).cast()) };
        if r == ffi::GHOSTTY_SUCCESS {
            v
        } else {
            init
        }
    }
}

impl Drop for GhosttyEngine {
    fn drop(&mut self) {
        // SAFETY: both were created in `create` and are freed exactly once, the terminal
        // first, so no callback can run once `Effects` is gone.
        unsafe {
            ffi::ghostty_terminal_free(self.t);
            drop(Box::from_raw(self.fx));
        }
    }
}

impl TermEngine for GhosttyEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Ghostty
    }

    /// Split at each `CSI ? 2026 h`: everything before its final byte is output from before
    /// the hold, so the screen is kept there (when no hold is active yet) and the rest follows.
    /// The parser sits inside that CSI while the screen is read, which changes nothing on it.
    fn write(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some(i) = self.syncs.find(rest) {
            self.vt_write(&rest[..i]);
            if self.effects().hold.get().is_none() {
                self.remember_released();
            }
            self.vt_write(&rest[i..=i]);
            rest = &rest[i + 1..];
        }
        self.vt_write(rest);
    }

    /// libghostty-vt parses held output right away (the hold is only a hint to a renderer),
    /// so a snapshot during a hold returns the last one taken outside it (`render.rs`); the
    /// session holds the wakeup too.
    fn sync_deadline(&self) -> Option<Instant> {
        self.effects().hold.get()
    }

    fn end_sync(&mut self) {
        if self.effects().hold.get().is_none() {
            return;
        }
        let off = ffi::GhosttyTerminalModeConfig {
            mode: ffi::GHOSTTY_MODE_SYNCHRONIZED_OUTPUT,
            value: false,
        };
        // Setting the mode ourselves never calls the render-hold callback: end it here.
        // Failure is impossible for this known mode; the hold ends either way.
        let _ = self.set(ffi::GHOSTTY_TERMINAL_OPT_MODE, ptr_of(&off));
        self.effects().hold.set(None);
    }

    fn resize(&mut self, size: Size) {
        let moved = size != self.size();
        let alt = self.alt_screen();
        // SAFETY: live handle. A zero size (never passed: sizes are normalized) is refused
        // with an error code and changes nothing.
        unsafe { ffi::ghostty_terminal_resize(self.t, size.cols, size.rows, CELL_PX, CELL_PX) };
        if moved && alt {
            // The hidden primary screen reflowed out of sight: its rows cannot be counted.
            self.lose_count();
        }
        // A resize ends a hold; the kept screen must have the new size if one starts next.
        if self.effects().hold.get().is_none() {
            self.remember_released();
        }
    }

    fn size(&self) -> Size {
        // SAFETY: COLS and ROWS are `uint16_t`.
        unsafe {
            Size {
                cols: self.get(ffi::GHOSTTY_TERMINAL_DATA_COLS, 0u16),
                rows: self.get(ffi::GHOSTTY_TERMINAL_DATA_ROWS, 0u16),
            }
        }
    }

    fn snapshot(&self) -> Screen {
        render::snapshot(self)
    }

    fn alt_screen(&self) -> bool {
        // SAFETY: ACTIVE_SCREEN is a `GhosttyTerminalScreen`.
        let screen = unsafe {
            self.get(
                ffi::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN,
                ffi::GHOSTTY_TERMINAL_SCREEN_PRIMARY,
            )
        };
        screen == ffi::GHOSTTY_TERMINAL_SCREEN_ALTERNATE
    }

    fn cursor_line(&self) -> i32 {
        // SAFETY: CURSOR_Y is a `uint16_t`, the row within the active area.
        i32::from(unsafe { self.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_Y, 0u16) })
    }

    fn history_size(&self) -> usize {
        history::history_size(self)
    }

    fn display_offset(&self) -> usize {
        history::display_offset(self)
    }

    fn scroll_display(&mut self, delta: i32) {
        history::scroll_display(self, delta)
    }

    fn scroll_to(&mut self, line: i32) {
        history::scroll_to(self, line)
    }

    fn rows_scrolled(&self) -> u64 {
        history::rows_scrolled(self)
    }

    /// Bumped by a full reset (RIS) and a scrollback clear (`CSI 3 J`), which drop history,
    /// and by a resize on the alternate screen (the hidden primary screen reflows out of
    /// sight). GE6's count adds its own losses (a pinned row trimmed away) through
    /// [`GhosttyEngine::lose_count`].
    fn scroll_epoch(&self) -> u64 {
        self.effects().epoch.get()
    }

    fn wraps(&self, line: i32) -> bool {
        history::wraps(self, line)
    }

    fn row(&self, line: i32, out: &mut Vec<Raw>) {
        history::row(self, line, out)
    }

    fn export_within(
        &mut self,
        title: Option<&str>,
        budget: Option<usize>,
    ) -> anyhow::Result<(Vec<u8>, bool)> {
        state::export_within(self, title, budget)
    }

    fn export_whole(&mut self, title: Option<&str>, cap: usize) -> anyhow::Result<Option<Vec<u8>>> {
        state::export_whole(self, title, cap)
    }
}

/// A tiny VT scanner that finds `CSI 3 J` (erase saved lines) across write boundaries. It
/// follows the parser's rules only as far as needed: C0 controls inside a CSI are executed and
/// do not end it, CAN/SUB cancel it, ESC restarts.
#[derive(Default)]
struct ClearScan {
    state: Scan,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Scan {
    #[default]
    Ground,
    Esc,
    /// Inside a CSI; `params` packs up to 4 parameter bytes (0 = none), `other` marks
    /// anything that rules out a plain `3 J`.
    Csi {
        params: u32,
        len: u8,
        other: bool,
    },
}

impl ClearScan {
    /// Feed `bytes`; true if they finish at least one `CSI 3 J`.
    fn feed(&mut self, bytes: &[u8]) -> bool {
        let mut hit = false;
        let mut rest = bytes;
        while !rest.is_empty() {
            if self.state == Scan::Ground {
                match rest.iter().position(|&b| b == 0x1b) {
                    Some(i) => rest = &rest[i..],
                    None => break,
                }
            }
            let b = rest[0];
            rest = &rest[1..];
            self.state = match (self.state, b) {
                (_, 0x1b) => Scan::Esc,
                (_, 0x18 | 0x1a) => Scan::Ground,
                (Scan::Esc, b'[') => Scan::Csi {
                    params: 0,
                    len: 0,
                    other: false,
                },
                (Scan::Csi { params, len, other }, 0x30..=0x3f) => Scan::Csi {
                    params: (params << 8) | u32::from(b),
                    len: len.saturating_add(1),
                    other,
                },
                (Scan::Csi { params, len, .. }, 0x20..=0x2f) => Scan::Csi {
                    params,
                    len,
                    other: true,
                },
                (Scan::Csi { params, len, other }, 0x40..=0x7e) => {
                    hit |= b == b'J' && !other && len == 1 && params == u32::from(b'3');
                    Scan::Ground
                }
                (state @ Scan::Csi { .. }, _) => state,
                _ => Scan::Ground,
            };
        }
        hit
    }
}

fn color(c: Rgb) -> ffi::GhosttyColorRgb {
    ffi::GhosttyColorRgb {
        r: c.0,
        g: c.1,
        b: c.2,
    }
}

fn ptr_of<T>(v: &T) -> *const c_void {
    (v as *const T).cast()
}

// --- callbacks ------------------------------------------------------------------------------
//
// Each runs on the thread inside the `ghostty_terminal_*` call that triggered it. They take
// only shared references to `Effects`, read the terminal at most, queue through the sink, and
// catch any panic (from the event hook, say) so nothing unwinds into C.

// The callbacks have exactly the types the options take.
const _: ffi::GhosttyTerminalBellFn = Some(on_bell);
const _: ffi::GhosttyTerminalTitleChangedFn = Some(on_title);
const _: ffi::GhosttyTerminalWritePtyFn = Some(on_write_pty);
const _: ffi::GhosttyTerminalRenderHoldFn = Some(on_render_hold);
const _: ffi::GhosttyTerminalResetFn = Some(on_reset);

/// Run `f` with the callback state, swallowing a panic.
///
/// # Safety
/// `ud` is NULL or the `Effects` pointer set as `OPT_USERDATA`.
unsafe fn with_effects(ud: *mut c_void, f: impl FnOnce(&Effects)) {
    // SAFETY: per this fn's contract; `Effects` outlives the terminal.
    let Some(fx) = (unsafe { (ud as *const Effects).as_ref() }) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| f(fx)));
}

unsafe extern "C" fn on_bell(_: ffi::GhosttyTerminal, ud: *mut c_void) {
    // SAFETY: `ud` is our USERDATA.
    unsafe { with_effects(ud, |fx| fx.sink.bell()) }
}

unsafe extern "C" fn on_title(t: ffi::GhosttyTerminal, ud: *mut c_void) {
    // SAFETY: `ud` is our USERDATA; `t` is live for the call, and DATA_TITLE only reads.
    unsafe {
        with_effects(ud, |fx| {
            let mut s = ffi::GhosttyString {
                ptr: ptr::null(),
                len: 0,
            };
            let r = ffi::ghostty_terminal_get(
                t,
                ffi::GHOSTTY_TERMINAL_DATA_TITLE,
                (&mut s as *mut ffi::GhosttyString).cast(),
            );
            let title = if r == ffi::GHOSTTY_SUCCESS && !s.ptr.is_null() && s.len > 0 {
                // The borrowed bytes are valid until the next mutating call; copied now.
                String::from_utf8_lossy(std::slice::from_raw_parts(s.ptr, s.len)).into_owned()
            } else {
                String::new()
            };
            // As alacritty: OSC 0/2 always names a title, possibly empty.
            fx.sink.set_title(Some(title));
        })
    }
}

unsafe extern "C" fn on_write_pty(
    _: ffi::GhosttyTerminal,
    ud: *mut c_void,
    data: *const u8,
    len: usize,
) {
    if data.is_null() || len == 0 {
        return;
    }
    // SAFETY: `ud` is our USERDATA; `data[..len]` is valid for this call and copied.
    unsafe {
        with_effects(ud, |fx| {
            fx.sink
                .pty_write(std::slice::from_raw_parts(data, len).to_vec())
        })
    }
}

unsafe extern "C" fn on_render_hold(_: ffi::GhosttyTerminal, ud: *mut c_void, held: bool) {
    // SAFETY: `ud` is our USERDATA.
    unsafe {
        with_effects(ud, |fx| {
            fx.hold.set(held.then(|| Instant::now() + SYNC_TIMEOUT));
        })
    }
}

unsafe extern "C" fn on_reset(_: ffi::GhosttyTerminal, ud: *mut c_void) {
    // SAFETY: `ud` is our USERDATA.
    unsafe {
        with_effects(ud, |fx| {
            // History is gone: absolute rows from before name nothing now. The title is left
            // to the session, as alacritty sends no event on RIS.
            fx.epoch.set(fx.epoch.get().wrapping_add(1));
            // Options are applied again by the write path (a callback must not set them).
            fx.reset.set(true);
        })
    }
}
