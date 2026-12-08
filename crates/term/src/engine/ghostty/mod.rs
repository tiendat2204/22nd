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

use super::sync_scan::{AltSwitch, SyncStart};
use super::{EngineKind, Raw, TermEngine};
use crate::screen::{palette, Rgb, Screen, Size};
use crate::session::EventProxy;

mod history;
mod render;
pub(crate) mod state;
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
    /// The rows-scrolled count and its tracked pins (`history.rs`).
    count: history::Count,
    /// The render state `snapshot` reads through, and the screen kept during a hold.
    render: render::Render,
    /// Spots `CSI ? 2026 h` (a hold starts), so the screen and count before it can be kept.
    syncs: SyncStart,
    /// Spots alternate-screen switches, each parsed as a piece of its own (`history.rs`).
    switches: AltSwitch,
    /// The alternate screen was active after the last write piece.
    on_alt: bool,
}

// SAFETY: the handle has no thread affinity: libghostty-vt creates no threads, runs callbacks
// on the calling thread, and only requires that calls on one handle never overlap. The engine
// is not `Sync` and every use goes through `&self`/`&mut self` behind the session's `Mutex`,
// so they cannot. `Effects` holds an `EventProxy` (`Send`) and `Cell`s (`Send`), reached only
// from the thread currently using the engine. The render state (`render`) and the count's
// tracked grid refs are memory the library allocated, likewise used only by the thread holding
// the engine.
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
        // SAFETY: `t` was just created and is used by nothing else.
        let mut engine = unsafe { GhosttyEngine::wrap(t, sink) };
        // From here on Drop frees both, also when an option below fails.
        engine.configure(true)?;
        // A program may start with a hold before any snapshot: keep the empty screen.
        engine.remember_released();
        Ok(engine)
    }

    /// Take ownership of the terminal `t` (a new one, or one a snapshot decoder restored),
    /// with no options set yet: [`configure`](Self::configure) gives it those and the
    /// callbacks. Dropping the engine frees `t`.
    ///
    /// # Safety
    /// `t` is a live terminal that nothing else frees or uses while the engine does.
    unsafe fn wrap(t: ffi::GhosttyTerminal, sink: EventProxy) -> GhosttyEngine {
        let fx = Box::into_raw(Box::new(Effects {
            sink,
            hold: Cell::new(None),
            epoch: Cell::new(0),
            reset: Cell::new(false),
        }));
        GhosttyEngine {
            t,
            fx,
            clears: ClearScan::default(),
            count: history::Count::default(),
            render: render::Render::default(),
            syncs: SyncStart::default(),
            switches: AltSwitch::default(),
            on_alt: false,
        }
    }

    /// The options every terminal gets (plan, Global Constraints) and the callbacks. `fresh`:
    /// a new terminal (nothing written yet), not one a snapshot decoder restored.
    fn configure(&self, fresh: bool) -> anyhow::Result<()> {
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
        // Replies a program gets back match alacritty's (engine/replies_tests.rs pins each one
        // and the differences left).
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_DEVICE_ATTRIBUTES,
            on_device_attributes as *const c_void,
        )?;
        self.set(
            ffi::GHOSTTY_TERMINAL_OPT_XTVERSION,
            on_xtversion as *const c_void,
        )?;

        // Values go by pointer; the library copies them.
        let lines: usize = crate::scrollback_lines();
        // Its 10,000-byte default would otherwise win over the line limit. With no lines
        // asked for, 0 bytes: the line limit alone still keeps up to a page of history, while
        // 0 bytes "disables scrollback" (terminal.h), as alacritty does.
        let bytes: usize = if lines == 0 { 0 } else { usize::MAX };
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
        // The cursor colour only answers OSC 12 (`Screen` carries none): alacritty's answer
        // is the default foreground (`alacritty::default_color`).
        self.set(ffi::GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, ptr_of(&fg))?;

        if fresh {
            // The limit below reaches "all initialized screens" (terminal.h), so make the
            // alternate screen now: mode 47 switches screens without clearing or touching the
            // saved cursor, and nothing has been written yet. `write` applies it again after a
            // RIS or on entering the alternate screen, in case either one makes a fresh screen.
            // Not on a restored terminal: it may be on the alternate screen (`?47l` would
            // leave it) or inside an unfinished sequence the bytes would land in. The decoder
            // applied a zero image limit to every screen it restored, and `write` covers a
            // screen made later.
            let alt = b"\x1b[?47h\x1b[?47l";
            // SAFETY: live handle, valid slice, parser at ground; no callback fires for this.
            unsafe { ffi::ghostty_terminal_vt_write(self.t, alt.as_ptr(), alt.len()) }
        }
        self.images_off()?;
        // A snapshot (state.rs) of a terminal whose last write stopped inside a sequence needs
        // that sequence's bytes, which are kept only while tracking is on. A restored terminal
        // already tracks with this limit (the decoder retains its continuation); setting it
        // again might drop the restored one, so only a terminal without it sets it.
        let keep = state::CONTINUATION_MAX_BYTES;
        // SAFETY: CONTINUATION_MAX_BYTES outputs a `size_t`.
        if unsafe { self.get(ffi::GHOSTTY_TERMINAL_DATA_CONTINUATION_MAX_BYTES, 0usize) } != keep {
            self.set(
                ffi::GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES,
                ptr_of(&keep),
            )?;
        }
        Ok(())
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

    /// Keep the screen as it is now for snapshots during the next hold (`render.rs`), and the
    /// rows-scrolled count with it, which `shown_rows_scrolled` returns while `render::holding`
    /// is true: `screen_counted()` pairs the kept screen with the count it was taken at. Runs
    /// while no hold is active: at creation, after a resize, and right before each hold
    /// (`history::write_counted`).
    fn remember_released(&mut self) {
        render::remember(self);
        history::hold_count(self);
    }

    /// After each piece of output (`history::vt_write`): a RIS may have reset the kitty option
    /// or dropped the alternate screen, and a screen made after `configure` may carry the
    /// library's default limit, so turn kitty graphics off again then.
    fn after_piece(&mut self) {
        let alt = self.alt_screen();
        if self.effects().reset.take() || (alt && !self.on_alt) {
            // Failure is impossible here (the option was accepted at creation); kitty stays
            // off either way.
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

    /// Parses in counted pieces (`history.rs`), which also moves the scroll epoch on each
    /// scrollback clear, and keeps the screen and count right before each hold starts (cut
    /// before the final byte of each `CSI ? 2026 h`; the parser sits inside that CSI while the
    /// screen is read, which changes nothing on it).
    fn write(&mut self, bytes: &[u8]) {
        history::write_counted(self, bytes);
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
        let line = self.cursor_line();
        // SAFETY: live handle. A zero size (never passed: sizes are normalized) is refused
        // with an error code and changes nothing.
        unsafe { ffi::ghostty_terminal_resize(self.t, size.cols, size.rows, CELL_PX, CELL_PX) };
        if moved && alt {
            // The hidden primary screen reflowed out of sight: counted on leaving
            // (`history.rs`).
            history::resized_in_alt(self);
        } else if moved {
            // Rows pushed into history or pulled back out of it are counted.
            history::count_resize(self, line);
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

    fn shown_rows_scrolled(&self) -> u64 {
        history::shown_rows_scrolled(self)
    }

    /// Bumped by a full reset (RIS) and a scrollback clear (`CSI 3 J`), which drop history,
    /// on leaving the alternate screen after a resize there that cannot be measured (history
    /// trimmed meanwhile, or the entry not seen), and when both of the count's pins were
    /// trimmed away within one piece (`history.rs`).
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
    /// Advance over `bytes` up to the end of the first `CSI 3 J` they finish: the offset just
    /// past its final byte (`None`: none finished, all of `bytes` consumed).
    fn scan(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == Scan::Ground {
                i += bytes[i..].iter().position(|&b| b == 0x1b)?;
            }
            let b = bytes[i];
            i += 1;
            let mut hit = false;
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
                    hit = b == b'J' && !other && len == 1 && params == u32::from(b'3');
                    Scan::Ground
                }
                (state @ Scan::Csi { .. }, _) => state,
                _ => Scan::Ground,
            };
            if hit {
                return Some(i);
            }
        }
        None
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
const _: ffi::GhosttyTerminalDeviceAttributesFn = Some(on_device_attributes);
const _: ffi::GhosttyTerminalXtversionFn = Some(on_xtversion);

/// DA2's firmware version: alacritty_terminal's own version as a number (0.26.0 is 2600,
/// `version_number` in its term/mod.rs). replies_tests compares with a live alacritty reply,
/// so an alacritty upgrade that changes it fails there.
const DA2_FIRMWARE: u16 = 2600;

/// What XTVERSION (`CSI > q`) reports. alacritty does not answer it, but libghostty-vt always
/// does (an empty string reports "libghostty", terminal.h), so it names this app.
const XTVERSION: &[u8] = b"22nd";

/// DA1 and DA2 as alacritty_terminal 0.26 sends them (term/mod.rs `identify_terminal`):
/// `CSI ? 6 c` (a VT102, no feature codes) and `CSI > 0 ; 2600 ; 1 c`. DA3 (`CSI = c`), which
/// alacritty leaves unanswered, cannot be silenced here: it reports unit ID 0.
unsafe extern "C" fn on_device_attributes(
    _: ffi::GhosttyTerminal,
    _: *mut c_void,
    out: *mut ffi::GhosttyDeviceAttributes,
) -> bool {
    // SAFETY: the library passes its own (zeroed) struct, valid for this call.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    out.primary.conformance_level = ffi::GHOSTTY_DA_CONFORMANCE_VT102 as u16;
    out.primary.num_features = 0;
    out.secondary = ffi::GhosttyDeviceAttributesSecondary {
        device_type: ffi::GHOSTTY_DA_DEVICE_TYPE_VT100 as u16,
        firmware_version: DA2_FIRMWARE,
        rom_cartridge: 1,
    };
    out.tertiary.unit_id = 0;
    true
}

unsafe extern "C" fn on_xtversion(_: ffi::GhosttyTerminal, _: *mut c_void) -> ffi::GhosttyString {
    // Static bytes: valid well past the callback's return, as the library requires.
    ffi::GhosttyString {
        ptr: XTVERSION.as_ptr(),
        len: XTVERSION.len(),
    }
}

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
            let bytes = std::slice::from_raw_parts(data, len);
            // alacritty does not announce the kitty keyboard protocol; neither do we here.
            let kept = super::kitty_reply::drop_kitty_keyboard_reports(bytes);
            if !kept.is_empty() {
                fx.sink.pty_write(kept.into_owned())
            }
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
