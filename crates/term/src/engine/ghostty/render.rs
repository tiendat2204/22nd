//! Ghostty `snapshot()` through the render state (GE5).
//!
//! One `ghostty_render_state_update` per snapshot copies the viewport out of the terminal;
//! the row and cell iterators then read that copy. The render state and its iterators are made
//! on the first snapshot and kept, so later updates copy only the rows that changed (this
//! engine is the terminal's only render-state reader, which incremental updates rely on).
//! Every row is read with `ghostty_render_state_row_iterator_next`, never `next_dirty`, so the
//! render state's own dirty flags do not matter and it is never cleaned
//! (`ghostty_render_state_clean`).
//!
//! Mapping (spike section 2), equal to alacritty's snapshot on the GE5 corpus:
//! - text: the cell's code point (none: `' '`); a grapheme's further code points go to
//!   `zerowidth`;
//! - `CELL_DATA_WIDE`: `WIDE` → `wide`; `SPACER_TAIL` and `SPACER_HEAD` → `wide_spacer`
//!   (alacritty reports its leading spacer as a plain blank instead);
//! - `ROW_DATA_WRAP` → `wrapped`;
//! - colours: the style's `NONE` / `PALETTE` / `RGB` tag resolved through the terminal's
//!   `DATA_COLOR_*` (its effective palette and default fg/bg, so OSC 4/10/11 apply); a cell
//!   holding only a background (an erase with a colour set) takes it from its content tag;
//! - `FAINT` → `dim`, `INVISIBLE` → `hidden`, any underline style → `underline`;
//! - the cursor from `DATA_CURSOR_*`, hidden when scrolled out of view (as alacritty);
//! - `app_cursor` and `bracketed_paste` from `DATA_MODE`, `alt_screen` from
//!   `DATA_ACTIVE_SCREEN`, `display_offset` from `DATA_SCROLLBAR`.
//!
//! During a synchronized-update hold the snapshot is the screen as it was when the hold began:
//! the library parses held output at once, and an on-demand read (scroll, attach, jump) must
//! not show a half-drawn frame either. The engine calls [`remember`] at creation, after a
//! resize and just before each hold starts (it splits writes at `CSI ? 2026 h`), so that screen
//! is exact; [`holding`] tells the history code (GE6) when snapshots return it.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;

use twenty2nd_ghostty_vt_sys as ffi;

use super::GhosttyEngine;
use crate::engine::TermEngine;
use crate::screen::{palette, Cell, Rgb, Screen, Size};

/// Code points of one cell's grapheme cluster read without allocating; longer clusters go
/// through a reused buffer.
const GRAPHEME_STACK: usize = 16;

/// What snapshots keep between calls: the render state and the screen for a hold.
/// Single-threaded like the engine that owns it.
#[derive(Default)]
pub(super) struct Render {
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Made on the first snapshot; `None` again after a failed allocation (retried next time).
    handles: Option<Handles>,
    /// The screen when [`remember`] last ran (outside a hold), returned during a hold.
    released: Option<Screen>,
}

/// The render state and the iterators that read it, owned together.
struct Handles {
    state: ffi::GhosttyRenderState,
    rows: ffi::GhosttyRenderStateRowIterator,
    cells: ffi::GhosttyRenderStateRowCells,
}

impl Handles {
    fn new() -> Option<Handles> {
        let mut h = Handles {
            state: ptr::null_mut(),
            rows: ptr::null_mut(),
            cells: ptr::null_mut(),
        };
        // SAFETY: each out pointer is valid; a NULL allocator selects the default one. On any
        // failure `h` drops, freeing what was made (the free functions accept NULL).
        let ok = unsafe {
            ffi::ghostty_render_state_new(ptr::null(), &mut h.state) == ffi::GHOSTTY_SUCCESS
                && ffi::ghostty_render_state_row_iterator_new(ptr::null(), &mut h.rows)
                    == ffi::GHOSTTY_SUCCESS
                && ffi::ghostty_render_state_row_cells_new(ptr::null(), &mut h.cells)
                    == ffi::GHOSTTY_SUCCESS
        };
        (ok && !h.state.is_null() && !h.rows.is_null() && !h.cells.is_null()).then_some(h)
    }
}

impl Drop for Handles {
    fn drop(&mut self) {
        // SAFETY: made by `Handles::new` (or NULL) and freed once; the iterators before the
        // state they read. None of them refers to the terminal after an update.
        unsafe {
            ffi::ghostty_render_state_row_cells_free(self.cells);
            ffi::ghostty_render_state_row_iterator_free(self.rows);
            ffi::ghostty_render_state_free(self.state);
        }
    }
}

/// The colours a snapshot resolves against, from the terminal's `DATA_COLOR_*`.
struct Colors {
    fg: Rgb,
    bg: Rgb,
    palette: [Rgb; 256],
}

impl Colors {
    fn resolve(&self, c: &ffi::GhosttyStyleColor, default: Rgb) -> Rgb {
        match u32::from(c.tag) {
            // SAFETY (both arms): the tag says which union field is set (style.h).
            ffi::GHOSTTY_STYLE_COLOR_PALETTE => {
                self.palette[usize::from(unsafe { c.value.palette })]
            }
            ffi::GHOSTTY_STYLE_COLOR_RGB => rgb(unsafe { c.value.rgb }),
            _ => default,
        }
    }

    fn blank(&self) -> Cell {
        blank(self.fg, self.bg)
    }
}

pub(super) fn snapshot(e: &GhosttyEngine) -> Screen {
    if e.sync_deadline().is_some() {
        if let Some(s) = &e.render.inner.borrow().released {
            return s.clone();
        }
    }
    let mut inner = e.render.inner.borrow_mut();
    capture(&mut inner.handles, e)
}

/// Keep the screen as it is now for snapshots during the next hold. Called while no hold is
/// active: at creation, after a resize, and just before a hold starts.
pub(super) fn remember(e: &GhosttyEngine) {
    let mut inner = e.render.inner.borrow_mut();
    let s = capture(&mut inner.handles, e);
    inner.released = Some(s);
}

/// Snapshots return the screen [`remember`] kept (a hold is active), not the live one.
///
/// The hook for the history code (GE6): while this is true, `shown_rows_scrolled` reports the
/// count from when the hold began, so `screen_counted()` pairs the kept screen with its own
/// count (`rows_scrolled` stays live). That count is recorded in
/// `GhosttyEngine::remember_released`, which runs right before every hold.
#[cfg_attr(not(test), allow(dead_code))] // read by GE6's shown_rows_scrolled
pub(super) fn holding(e: &GhosttyEngine) -> bool {
    e.sync_deadline().is_some() && e.render.inner.borrow().released.is_some()
}

/// A fresh snapshot: the grid from the render state, the rest from the terminal.
fn capture(handles: &mut Option<Handles>, e: &GhosttyEngine) -> Screen {
    if handles.is_none() {
        *handles = Handles::new();
    }
    let grid = handles.as_mut().and_then(|h| grid(h, e));
    let (size, cells, wrapped) = grid.unwrap_or_else(|| {
        // Out of memory in the library: a blank screen of the right size, not a crash.
        *handles = None;
        let size = e.size();
        let n = usize::from(size.cols) * usize::from(size.rows);
        let cell = blank(palette::DEFAULT_FG, palette::DEFAULT_BG);
        (size, vec![cell; n], vec![false; usize::from(size.rows)])
    });

    // SAFETY (all `get`s below): each output has the type `terminal.h` documents for its key:
    // SCROLLBAR a `GhosttyTerminalScrollbar`, CURSOR_X/Y `uint16_t`, CURSOR_VISIBLE `bool`.
    let bar = unsafe {
        e.get(
            ffi::GHOSTTY_TERMINAL_DATA_SCROLLBAR,
            ffi::GhosttyTerminalScrollbar {
                total: 0,
                offset: 0,
                len: 0,
            },
        )
    };
    // `offset` counts from the top of the scrollback; ours from the bottom.
    let display_offset = bar.total.saturating_sub(bar.offset).saturating_sub(bar.len);
    let display_offset = usize::try_from(display_offset).unwrap_or(usize::MAX);
    let x: u16 = unsafe { e.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_X, 0u16) };
    let y: u16 = unsafe { e.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_Y, 0u16) };
    let shown: bool = unsafe { e.get(ffi::GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE, true) };
    // CURSOR_Y is in the active area; the viewport sits `display_offset` rows above it.
    let row = u64::from(y).saturating_add(display_offset as u64);
    let rows = u64::from(size.rows);
    let in_view = row < rows;

    Screen {
        size,
        cells,
        wrapped,
        cursor: (x, row.min(rows.saturating_sub(1)) as u16),
        cursor_visible: in_view && shown,
        app_cursor: mode(e, ffi::GHOSTTY_MODE_CURSOR_KEYS),
        alt_screen: e.alt_screen(),
        bracketed_paste: mode(e, ffi::GHOSTTY_MODE_BRACKETED_PASTE),
        display_offset,
    }
}

/// Update the render state from the terminal and read its rows: (size, cells, wrapped).
/// `None` when the library fails (out of memory).
fn grid(h: &mut Handles, e: &GhosttyEngine) -> Option<(Size, Vec<Cell>, Vec<bool>)> {
    // SAFETY: both handles are live; the update reads the terminal (and consumes its dirty
    // state, which only this render state reads) and writes only render-state memory. No
    // other call on the terminal runs meanwhile (`&GhosttyEngine`, not `Sync`).
    if unsafe { ffi::ghostty_render_state_update(h.state, e.raw()) } != ffi::GHOSTTY_SUCCESS {
        return None;
    }
    // SAFETY (both gets): COLS and ROWS are `uint16_t` (render.h).
    let cols: u16 = unsafe { state_get(h.state, ffi::GHOSTTY_RENDER_STATE_DATA_COLS, 0u16)? };
    let rows: u16 = unsafe { state_get(h.state, ffi::GHOSTTY_RENDER_STATE_DATA_ROWS, 0u16)? };
    let colors = colors(e);

    // SAFETY: ROW_ITERATOR fills the pre-allocated iterator that `out` points at (the handle
    // variable, as for every typed output); it reads this render state until its next update.
    let r = unsafe {
        ffi::ghostty_render_state_get(
            h.state,
            ffi::GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
            (&mut h.rows as *mut ffi::GhosttyRenderStateRowIterator).cast(),
        )
    };
    if r != ffi::GHOSTTY_SUCCESS {
        return None;
    }

    let (cols_n, rows_n) = (usize::from(cols), usize::from(rows));
    let mut cells = Vec::with_capacity(cols_n * rows_n);
    let mut wrapped = Vec::with_capacity(rows_n);
    let mut graphemes = Vec::new();
    // SAFETY (the loop): `h.rows` was just filled; each row and cell read follows a `next`
    // that returned true, with the output type render.h / screen.h document for the key.
    unsafe {
        while wrapped.len() < rows_n && ffi::ghostty_render_state_row_iterator_next(h.rows) {
            let mut raw: ffi::GhosttyRow = 0;
            let wrap = row_get(h.rows, ffi::GHOSTTY_RENDER_STATE_ROW_DATA_RAW, &mut raw)
                && row_flag(raw, ffi::GHOSTTY_ROW_DATA_WRAP);
            wrapped.push(wrap);

            let end = cells.len() + cols_n;
            if row_get(
                h.rows,
                ffi::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                &mut h.cells,
            ) {
                while cells.len() < end && ffi::ghostty_render_state_row_cells_next(h.cells) {
                    cells.push(read_cell(h.cells, &colors, &mut graphemes));
                }
            }
            // A short row (never seen) is padded so `cells` stays rows x cols.
            cells.resize_with(end, || colors.blank());
        }
    }
    wrapped.resize(rows_n, false);
    cells.resize_with(cols_n * rows_n, || colors.blank());
    Some((Size { cols, rows }, cells, wrapped))
}

/// The terminal's effective colours: OSC 4/10/11 overrides where a program set them, else the
/// palette and default fg/bg set at creation (terminal.h, `DATA_COLOR_*`).
fn colors(e: &GhosttyEngine) -> Colors {
    let ours: [ffi::GhosttyColorRgb; 256] =
        std::array::from_fn(|i| super::color(palette::indexed(i as u8)));
    // SAFETY: COLOR_FOREGROUND and COLOR_BACKGROUND output a `GhosttyColorRgb`, COLOR_PALETTE
    // a `GhosttyColorRgb[256]`. Each keeps our own value if the library has none.
    let (fg, bg, table) = unsafe {
        (
            e.get(
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND,
                super::color(palette::DEFAULT_FG),
            ),
            e.get(
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND,
                super::color(palette::DEFAULT_BG),
            ),
            e.get(ffi::GHOSTTY_TERMINAL_DATA_COLOR_PALETTE, ours),
        )
    };
    Colors {
        fg: rgb(fg),
        bg: rgb(bg),
        palette: table.map(rgb),
    }
}

/// One cell at the row-cells iterator's position.
///
/// # Safety
/// `cells` is positioned on a cell of a render state that has not been updated since.
unsafe fn read_cell(
    cells: ffi::GhosttyRenderStateRowCells,
    colors: &Colors,
    graphemes: &mut Vec<u32>,
) -> Cell {
    let mut raw: ffi::GhosttyCell = 0;
    // SAFETY: per this fn's contract; ROW_CELLS_DATA_RAW outputs a `GhosttyCell`.
    if !unsafe {
        cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
            &mut raw,
        )
    } {
        return colors.blank();
    }
    // SAFETY (the `cell_get`s): `raw` is a cell value, and each output has the type screen.h
    // documents: WIDE a `GhosttyCellWide`, CONTENT_TAG a `GhosttyCellContentTag`, CODEPOINT a
    // `uint32_t`, HAS_STYLING a `bool`, COLOR_PALETTE a `GhosttyColorPaletteIndex`, COLOR_RGB
    // a `GhosttyColorRgb`.
    let wide = unsafe {
        cell_get(
            raw,
            ffi::GHOSTTY_CELL_DATA_WIDE,
            ffi::GHOSTTY_CELL_WIDE_NARROW,
        )
    };
    let tag = unsafe {
        cell_get(
            raw,
            ffi::GHOSTTY_CELL_DATA_CONTENT_TAG,
            ffi::GHOSTTY_CELL_CONTENT_CODEPOINT,
        )
    };
    let styled = unsafe { cell_get(raw, ffi::GHOSTTY_CELL_DATA_HAS_STYLING, false) };

    // The default style is all zero bytes (style.h): no colours, no flags.
    // SAFETY: `GhosttyStyle` is plain C data for which all-zero is valid.
    let mut style: ffi::GhosttyStyle = unsafe { std::mem::zeroed() };
    if styled {
        // SAFETY: per this fn's contract; ROW_CELLS_DATA_STYLE outputs a `GhosttyStyle`.
        // On failure `style` keeps its default.
        unsafe {
            cells_get(
                cells,
                ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
                &mut style,
            )
        };
    }

    let (ch, zerowidth) = if tag == ffi::GHOSTTY_CELL_CONTENT_CODEPOINT_GRAPHEME {
        // SAFETY: per this fn's contract.
        unsafe { read_graphemes(cells, graphemes) }
    } else {
        let cp = unsafe { cell_get(raw, ffi::GHOSTTY_CELL_DATA_CODEPOINT, 0u32) };
        (char_of(cp), Vec::new())
    };

    let bg = match tag {
        ffi::GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE => {
            let i: ffi::GhosttyColorPaletteIndex =
                unsafe { cell_get(raw, ffi::GHOSTTY_CELL_DATA_COLOR_PALETTE, 0u8) };
            colors.palette[usize::from(i)]
        }
        ffi::GHOSTTY_CELL_CONTENT_BG_COLOR_RGB => rgb(unsafe {
            cell_get(
                raw,
                ffi::GHOSTTY_CELL_DATA_COLOR_RGB,
                ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 },
            )
        }),
        _ => colors.resolve(&style.bg_color, colors.bg),
    };
    let flag = |f: ffi::GhosttyStyleFlags| style.flags & f != 0;
    Cell {
        ch,
        zerowidth,
        fg: colors.resolve(&style.fg_color, colors.fg),
        bg,
        bold: flag(ffi::GHOSTTY_STYLE_FLAG_BOLD),
        italic: flag(ffi::GHOSTTY_STYLE_FLAG_ITALIC),
        underline: ffi::ghostty_style_underline(&style) != 0,
        inverse: flag(ffi::GHOSTTY_STYLE_FLAG_INVERSE),
        dim: flag(ffi::GHOSTTY_STYLE_FLAG_FAINT),
        hidden: flag(ffi::GHOSTTY_STYLE_FLAG_INVISIBLE),
        wide: wide == ffi::GHOSTTY_CELL_WIDE_WIDE,
        wide_spacer: wide == ffi::GHOSTTY_CELL_WIDE_SPACER_TAIL
            || wide == ffi::GHOSTTY_CELL_WIDE_SPACER_HEAD,
    }
}

/// The current cell's grapheme cluster: the base code point and the rest.
///
/// # Safety
/// As [`read_cell`].
unsafe fn read_graphemes(
    cells: ffi::GhosttyRenderStateRowCells,
    buf: &mut Vec<u32>,
) -> (char, Vec<char>) {
    let mut stack = [0u32; GRAPHEME_STACK];
    let mut out = ffi::GhosttyCodepointBuffer {
        ptr: stack.as_mut_ptr(),
        cap: stack.len(),
        len: 0,
    };
    // SAFETY: per this fn's contract; GRAPHEMES_BUF writes at most `cap` code points to `ptr`
    // and sets `len` to the total (render.h).
    let mut r = unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
            (&mut out as *mut ffi::GhosttyCodepointBuffer).cast(),
        )
    };
    let cps: &[u32] = if r == ffi::GHOSTTY_OUT_OF_SPACE && out.len > stack.len() {
        // Longer than the stack buffer: again into one of the reported size.
        buf.clear();
        buf.resize(out.len, 0);
        out = ffi::GhosttyCodepointBuffer {
            ptr: buf.as_mut_ptr(),
            cap: buf.len(),
            len: 0,
        };
        // SAFETY: as above, with `buf` holding `cap` code points.
        r = unsafe {
            ffi::ghostty_render_state_row_cells_get(
                cells,
                ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
                (&mut out as *mut ffi::GhosttyCodepointBuffer).cast(),
            )
        };
        &buf[..out.len.min(buf.len())]
    } else {
        &stack[..out.len.min(stack.len())]
    };
    if r != ffi::GHOSTTY_SUCCESS && r != ffi::GHOSTTY_OUT_OF_SPACE {
        return (' ', Vec::new());
    }
    match cps.split_first() {
        Some((&first, rest)) => (char_of(first), rest.iter().map(|&c| char_of(c)).collect()),
        None => (' ', Vec::new()),
    }
}

/// `ghostty_render_state_get` of a plain value; `None` when the library refuses.
///
/// # Safety
/// `state` is live and `T` is the output type render.h documents for `data`.
unsafe fn state_get<T: Copy>(
    state: ffi::GhosttyRenderState,
    data: ffi::GhosttyRenderStateData,
    init: T,
) -> Option<T> {
    let mut v = init;
    // SAFETY: per this fn's contract.
    let r = unsafe { ffi::ghostty_render_state_get(state, data, (&mut v as *mut T).cast()) };
    (r == ffi::GHOSTTY_SUCCESS).then_some(v)
}

/// `ghostty_render_state_row_get` into `out`; whether it succeeded.
///
/// # Safety
/// `rows` is positioned on a row and `T` is the output type render.h documents for `data`.
unsafe fn row_get<T>(
    rows: ffi::GhosttyRenderStateRowIterator,
    data: ffi::GhosttyRenderStateRowData,
    out: &mut T,
) -> bool {
    // SAFETY: per this fn's contract.
    let r =
        unsafe { ffi::ghostty_render_state_row_get(rows, data, (out as *mut T).cast::<c_void>()) };
    r == ffi::GHOSTTY_SUCCESS
}

/// `ghostty_render_state_row_cells_get` into `out`; whether it succeeded.
///
/// # Safety
/// `cells` is positioned on a cell and `T` is the output type render.h documents for `data`.
unsafe fn cells_get<T>(
    cells: ffi::GhosttyRenderStateRowCells,
    data: ffi::GhosttyRenderStateRowCellsData,
    out: &mut T,
) -> bool {
    // SAFETY: per this fn's contract.
    let r = unsafe {
        ffi::ghostty_render_state_row_cells_get(cells, data, (out as *mut T).cast::<c_void>())
    };
    r == ffi::GHOSTTY_SUCCESS
}

/// `ghostty_cell_get` of a plain value; `init` when the library refuses.
///
/// # Safety
/// `T` is the output type screen.h documents for `data`.
unsafe fn cell_get<T: Copy>(cell: ffi::GhosttyCell, data: ffi::GhosttyCellData, init: T) -> T {
    let mut v = init;
    // SAFETY: per this fn's contract.
    let r = unsafe { ffi::ghostty_cell_get(cell, data, (&mut v as *mut T).cast()) };
    if r == ffi::GHOSTTY_SUCCESS {
        v
    } else {
        init
    }
}

/// A row flag (`bool` output) of a raw row; false when the library refuses.
fn row_flag(row: ffi::GhosttyRow, data: ffi::GhosttyRowData) -> bool {
    let mut v = false;
    // SAFETY: `data` is one of the row keys whose output type is `bool` (screen.h).
    let r = unsafe { ffi::ghostty_row_get(row, data, (&mut v as *mut bool).cast()) };
    r == ffi::GHOSTTY_SUCCESS && v
}

/// A DEC or ANSI mode's current value.
fn mode(e: &GhosttyEngine, mode: ffi::GhosttyMode) -> bool {
    // SAFETY: DATA_MODE takes and fills a `GhosttyTerminalModeConfig` whose `mode` is set.
    unsafe {
        e.get(
            ffi::GHOSTTY_TERMINAL_DATA_MODE,
            ffi::GhosttyTerminalModeConfig { mode, value: false },
        )
    }
    .value
}

/// A cell's code point as a char: 0 (no text) is a blank, an invalid one U+FFFD.
fn char_of(cp: u32) -> char {
    match cp {
        0 => ' ',
        _ => char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER),
    }
}

fn rgb(c: ffi::GhosttyColorRgb) -> Rgb {
    Rgb(c.r, c.g, c.b)
}

fn blank(fg: Rgb, bg: Rgb) -> Cell {
    Cell {
        ch: ' ',
        zerowidth: Vec::new(),
        fg,
        bg,
        bold: false,
        italic: false,
        underline: false,
        inverse: false,
        dim: false,
        hidden: false,
        wide: false,
        wide_spacer: false,
    }
}

#[cfg(test)]
mod tests;
