//! Ghostty history: viewport scrolling, history size, the rows-scrolled count (plan D3) and the
//! rows search reads (GE6).
//!
//! **The count.** libghostty-vt has no counter of rows pushed into history, and it trims
//! history by whole pages, so a change of the history size says nothing once it is full. So
//! [`write_counted`] parses in pieces and, before each piece on the primary screen, pins two
//! tracked grid refs: `top` on the live screen's first row and `bottom` on its last. After the
//! piece the pins tell how far the screen moved up:
//! - `top` still on the live screen: nothing was pushed (a reverse index or a scroll region
//!   moves rows in place; pins do not follow them);
//! - `top` in history at history row `y`: `history - y` rows were pushed;
//! - `top` gone (its page was trimmed, or `CSI 3 J` erased it): `bottom` tells the same,
//!   `rows - 1` rows lower. It survives every piece that pushes fewer rows than the screen
//!   has (the live screen is never trimmed), and more once history is long enough;
//! - both gone: the piece counts as `history + rows` (the floor of what it pushed, as the
//!   alacritty count's fallback) and the scroll epoch moves, so absolute rows taken earlier
//!   are dropped (`TermEngine::scroll_epoch`).
//!
//! Pieces are sized so the last case does not happen: while history is short of the line limit
//! by more than a piece, nothing can be trimmed; past that, a piece is at most `rows - 1` bytes
//! (the bottom pin stays on the live screen: no control byte scrolls more than one row, except
//! the rare multi-row sequences) or half the least history seen right after a trim (the top pin
//! stays in history), whichever is longer.
//!
//! With no scrollback (`TWENTY2ND_SCROLLBACK_LINES=0`) the library scrolls by erasing the top
//! row in place, which moves the pins below it up one row and leaves a pin on the top row
//! where it is. Only `bottom` is read there, and pieces stay under `rows` bytes.
//!
//! Also cut out as pieces of their own: the final byte of each alternate-screen switch, found
//! across writes (`AltSwitch`), so rows pushed on the primary screen right before or after it
//! are counted and entering is always seen (rows scrolled on the alternate screen are not
//! counted); and the final byte of each `CSI 3 J`, so rows scrolled right before a clear are
//! counted before it erases their pins.
//! A resize on the primary screen keeps the cursor's absolute row: the count moves by the
//! cursor's row change, as alacritty's does.
//!
//! **Resizes on the alternate screen** also resize (and reflow) the hidden primary screen,
//! whose rows no pin follows from there. So entering the alternate screen records the primary
//! history size and pins its oldest row (`Count::alt`); leaving after a resize adds the change
//! of the history size, as alacritty's count does (P3). It is exact unless history was trimmed
//! meanwhile, which the oldest row's pin tells exactly (pages go oldest first): then, or with no
//! scrollback, or when the entry was not seen (a terminal restored onto the alternate screen),
//! the change is still added as a best effort and the scroll epoch moves. A full reset that
//! leaves the alternate screen drops history and moves the epoch itself: nothing is added.
//!
//! **Synchronized updates.** The library parses held output at once, but the session shows the
//! screen from before the hold until it ends (GE4 holds the wakeup, GE5 the snapshot). Writes
//! are cut right before the final byte of each `CSI ? 2026 h` (`SyncStart`, which follows the
//! sequence across writes); there, when no hold is active yet, the engine keeps the screen
//! (`render::remember`) and the count ([`hold_count`]) in one step. While `render::holding` is
//! true [`shown_rows_scrolled`] returns that kept count, so the kept screen and its count pair
//! up as D3 says; the live count again once the hold ends. [`rows_scrolled`] is always the live
//! count, which pairs with the live rows, history, cursor and viewport (branch review M1).

use std::ptr;

use twenty2nd_ghostty_vt_sys as ffi;

use super::{render, GhosttyEngine};
use crate::engine::{Raw, TermEngine};

/// The rows-scrolled count and the pins it is measured with.
pub(super) struct Count {
    /// Rows ever pushed into the primary screen's history (plan D3).
    rows: u64,
    /// Pinned to the live screen's first row before each piece (NULL until first used).
    top: ffi::GhosttyTrackedGridRef,
    /// Pinned to its last row.
    bottom: ffi::GhosttyTrackedGridRef,
    /// The history left right after the latest piece in which history was trimmed (`None`:
    /// none seen since the start, the last full reset, scrollback clear or lost pin). Sizes
    /// the pieces near the line limit.
    trimmed_to: Option<usize>,
    /// [`shown_rows_scrolled`] while a synchronized-update hold is active: the count at its
    /// start.
    held: u64,
    /// The stay on the alternate screen in progress (module docs).
    alt: AltStay,
    /// Pinned to the primary screen's oldest row right before a possible switch to the
    /// alternate screen; still there on leaving unless history was trimmed.
    oldest: ffi::GhosttyTrackedGridRef,
}

/// What a resize while the alternate screen is up needs to be counted on leaving it.
#[derive(Default)]
struct AltStay {
    /// The primary history size on entry, when the entry was seen with [`Count::oldest`] set.
    entry: Option<usize>,
    /// The terminal was resized since.
    resized: bool,
}

impl Default for Count {
    fn default() -> Count {
        Count {
            rows: 0,
            top: ptr::null_mut(),
            bottom: ptr::null_mut(),
            trimmed_to: None,
            held: 0,
            alt: AltStay::default(),
            oldest: ptr::null_mut(),
        }
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        // SAFETY: each is NULL (a no-op) or a tracked ref from `ghostty_terminal_grid_ref_track`
        // freed only here. `grid_ref_tracked.h`: "A tracked reference may be freed after the
        // terminal that created it is freed" (the engine frees the terminal first).
        unsafe {
            ffi::ghostty_tracked_grid_ref_free(self.top);
            ffi::ghostty_tracked_grid_ref_free(self.bottom);
            ffi::ghostty_tracked_grid_ref_free(self.oldest);
        }
    }
}

/// [`TermEngine::write`]: parse `bytes`, keeping the rows-scrolled count.
pub(super) fn write_counted(e: &mut GhosttyEngine, bytes: &[u8]) {
    let mut rest = bytes;
    while !rest.is_empty() {
        match e.clears.scan(rest) {
            Some(end) => {
                // `rest[end - 1]` is the final byte of a `CSI 3 J`.
                write_split(e, &rest[..end - 1]);
                let clear = &rest[end - 1..end];
                // Keeps the scanners in step; a `J` never starts a hold or switches screens.
                let hit = e.syncs.find(clear).or(e.switches.find(clear));
                debug_assert!(hit.is_none());
                write_piece(e, clear, Piece::Erase);
                // The history absolute rows lived in is gone; trims are measured afresh.
                e.lose_count();
                e.count.trimmed_to = None;
                rest = &rest[end..];
            }
            None => {
                write_split(e, rest);
                break;
            }
        }
    }
}

/// `bytes` in pieces: the final byte of each alternate-screen switch on its own, the rest as
/// [`write_holds`] cuts it.
fn write_split(e: &mut GhosttyEngine, bytes: &[u8]) {
    let mut rest = bytes;
    while let Some(i) = e.switches.find(rest) {
        write_holds(e, &rest[..i]);
        let switch = &rest[i..=i];
        // It may start a hold too (`CSI ? 1049 ; 2026 h`).
        if e.syncs.find(switch).is_some() && e.sync_deadline().is_none() {
            e.remember_released();
        }
        write_piece(e, switch, Piece::Switch);
        rest = &rest[i + 1..];
    }
    write_holds(e, rest);
}

/// `bytes` in pieces: a cut before the final byte of each hold start (the screen and count are
/// kept there), the rest sized by [`piece_len`].
fn write_holds(e: &mut GhosttyEngine, bytes: &[u8]) {
    let mut rest = bytes;
    while let Some(i) = e.syncs.find(rest) {
        write_sized(e, &rest[..i]);
        if e.sync_deadline().is_none() {
            // Everything before the final byte is output from before the hold.
            e.remember_released();
        }
        write_piece(e, &rest[i..=i], Piece::Plain);
        rest = &rest[i + 1..];
    }
    write_sized(e, rest);
}

/// `bytes` in pieces of at most [`piece_len`].
fn write_sized(e: &mut GhosttyEngine, bytes: &[u8]) {
    let mut rest = bytes;
    while !rest.is_empty() {
        let n = piece_len(e).clamp(1, rest.len());
        write_piece(e, &rest[..n], Piece::Plain);
        rest = &rest[n..];
    }
}

/// Keep the count as it is now for [`shown_rows_scrolled`] during the next hold. Part of
/// `GhosttyEngine::remember_released`, which keeps the screen with it.
pub(super) fn hold_count(e: &mut GhosttyEngine) {
    e.count.held = e.count.rows;
}

/// The most bytes the next piece may hold for its rows to be counted exactly (see the module
/// docs).
fn piece_len(e: &GhosttyEngine) -> usize {
    if e.alt_screen() {
        return usize::MAX;
    }
    let rows = usize::from(e.size().rows);
    let short = rows.saturating_sub(1).max(1);
    let lines = crate::scrollback_lines();
    if lines == 0 {
        return short;
    }
    // History cannot be trimmed before it reaches the line limit.
    let room = lines.saturating_sub(rows).saturating_sub(history_size(e));
    let after_trim = e.count.trimmed_to.map_or(0, |h| h / 2);
    short.max(room).max(after_trim)
}

/// What a piece is, for [`count_piece`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    Plain,
    /// The final byte of a `CSI 3 J`: its history drop is no trim.
    Erase,
    /// The final byte of an alternate-screen switch.
    Switch,
}

/// Parse one piece and add the rows it pushed into history (see [`count_piece`]).
fn write_piece(e: &mut GhosttyEngine, piece: &[u8], kind: Piece) {
    let held = e.sync_deadline().is_some();
    let rows = e.count.rows;
    count_piece(e, piece, kind);
    if !held && e.sync_deadline().is_some() {
        // A hold the scanner missed (it is cut at its final byte otherwise, with the count kept
        // right before): keep the count from before this piece at least. The kept screen is
        // then the last one taken, which can be older.
        e.count.held = rows;
    }
}

/// Parse one piece and add the rows it pushed into history.
fn count_piece(e: &mut GhosttyEngine, piece: &[u8], kind: Piece) {
    if e.alt_screen() {
        // Rows scrolled on the alternate screen are not counted.
        let epoch = e.scroll_epoch();
        vt_write(e, piece);
        if !e.alt_screen() {
            left_alt(e, e.scroll_epoch() != epoch);
        }
        return;
    }
    let rows = e.size().rows;
    let pinned = pin(e, false, 0) & pin(e, true, rows.saturating_sub(1));
    // Entering is seen on a switch's final byte (an entry another way, not seen, loses the
    // count if the terminal is resized before leaving).
    let oldest = kind == Piece::Switch && pin_oldest(e);
    let before = history_size(e);
    let epoch = e.scroll_epoch();
    vt_write(e, piece);
    let primary = !e.alt_screen();
    if !primary {
        e.count.alt = AltStay {
            entry: oldest.then_some(before),
            resized: false,
        };
    }
    let after = if primary { history_size(e) } else { 0 };
    let measured = if pinned {
        measure(e, rows, primary, after)
    } else {
        None
    };
    let reset = e.scroll_epoch() != epoch;
    match measured {
        Some(k) => {
            e.count.rows = e.count.rows.wrapping_add(k as u64);
            if reset {
                // A full reset dropped history: trims are measured afresh.
                e.count.trimmed_to = None;
            } else if primary && kind != Piece::Erase && after < before + k {
                // History shorter than the rows pushed onto it: the oldest pages were trimmed.
                e.count.trimmed_to = Some(after);
            }
        }
        None => {
            if primary {
                // Both pins were trimmed away: at least everything still above was pushed.
                e.count.rows = e
                    .count
                    .rows
                    .wrapping_add((after + usize::from(rows)) as u64);
            }
            // Short pieces (the bottom pin's) until the next trim is seen.
            e.count.trimmed_to = None;
            // Once per piece: a full reset in it moved the epoch already.
            if !reset {
                e.lose_count();
            }
        }
    }
}

/// How many rows the piece just written pushed into history, from the pins set before it
/// (`None`: neither pin can tell). `history` is the primary screen's history size now
/// (meaningful only when `primary`, the primary screen being active).
fn measure(e: &GhosttyEngine, rows: u16, primary: bool, history: usize) -> Option<usize> {
    let last = usize::from(rows.saturating_sub(1));
    // With no scrollback the top pin stays on the top row as rows scroll through it.
    if crate::scrollback_lines() != 0 {
        if tracked_y(e.count.top, ffi::GHOSTTY_POINT_TAG_ACTIVE).is_some() {
            return Some(0);
        }
        if primary {
            if let Some(y) = tracked_y(e.count.top, ffi::GHOSTTY_POINT_TAG_HISTORY) {
                return Some(history.saturating_sub(y));
            }
        }
    }
    if let Some(y) = tracked_y(e.count.bottom, ffi::GHOSTTY_POINT_TAG_ACTIVE) {
        return Some(last.saturating_sub(y));
    }
    if primary {
        if let Some(y) = tracked_y(e.count.bottom, ffi::GHOSTTY_POINT_TAG_HISTORY) {
            return Some(history.saturating_sub(y) + last);
        }
    }
    None
}

/// Pin the top (`bottom` false) or bottom ref to column 0 of live row `y`, creating it on
/// first use; false when the library refuses (then the piece is not measured).
fn pin(e: &mut GhosttyEngine, bottom: bool, y: u16) -> bool {
    let t = e.raw();
    let at = point(ffi::GHOSTTY_POINT_TAG_ACTIVE, 0, u32::from(y));
    let slot = if bottom {
        &mut e.count.bottom
    } else {
        &mut e.count.top
    };
    if !slot.is_null() {
        // SAFETY: `*slot` is a tracked ref this terminal created; `t` is live.
        if unsafe { ffi::ghostty_tracked_grid_ref_set(*slot, t, at) } == ffi::GHOSTTY_SUCCESS {
            return true;
        }
        // Left unchanged on failure: start over with a new one.
        // SAFETY: freed once; the slot is cleared right after.
        unsafe { ffi::ghostty_tracked_grid_ref_free(*slot) };
        *slot = ptr::null_mut();
    }
    let mut r: ffi::GhosttyTrackedGridRef = ptr::null_mut();
    // SAFETY: `t` is live and `r` a valid out pointer; the ref is freed by `Count`'s drop.
    let ok = unsafe { ffi::ghostty_terminal_grid_ref_track(t, at, &mut r) } == ffi::GHOSTTY_SUCCESS;
    if ok && !r.is_null() {
        *slot = r;
        true
    } else {
        false
    }
}

/// Pin [`Count::oldest`] to the primary screen's oldest row (the active screen's: call on the
/// primary one); false when the library refuses.
fn pin_oldest(e: &mut GhosttyEngine) -> bool {
    let t = e.raw();
    let at = point(ffi::GHOSTTY_POINT_TAG_SCREEN, 0, 0);
    let slot = &mut e.count.oldest;
    if !slot.is_null() {
        // SAFETY: `*slot` is a tracked ref this terminal created; `t` is live.
        if unsafe { ffi::ghostty_tracked_grid_ref_set(*slot, t, at) } == ffi::GHOSTTY_SUCCESS {
            return true;
        }
        // SAFETY: freed once; the slot is cleared right after.
        unsafe { ffi::ghostty_tracked_grid_ref_free(*slot) };
        *slot = ptr::null_mut();
    }
    let mut r: ffi::GhosttyTrackedGridRef = ptr::null_mut();
    // SAFETY: `t` is live and `r` a valid out pointer; the ref is freed by `Count`'s drop.
    let ok = unsafe { ffi::ghostty_terminal_grid_ref_track(t, at, &mut r) } == ffi::GHOSTTY_SUCCESS;
    if ok && !r.is_null() {
        *slot = r;
        true
    } else {
        false
    }
}

/// A resize while the alternate screen is up (`GhosttyEngine::resize`): counted on leaving.
pub(super) fn resized_in_alt(e: &mut GhosttyEngine) {
    e.count.alt.resized = true;
}

/// Back on the primary screen: rows the resizes on the alternate screen pushed into its
/// history (or pulled out of it) are the history size's change, unless that cannot be measured
/// (module docs). `reset`: the epoch moved in the piece that left (a full reset, which also
/// dropped history): nothing to add, and the epoch moved once already.
fn left_alt(e: &mut GhosttyEngine, reset: bool) {
    let stay = std::mem::take(&mut e.count.alt);
    if !stay.resized || reset {
        return;
    }
    let now = history_size(e);
    // The oldest row is gone only when a page was trimmed (or history erased).
    let kept = !e.count.oldest.is_null()
        // SAFETY: a live tracked ref (NULL-checked).
        && unsafe { ffi::ghostty_tracked_grid_ref_has_value(e.count.oldest) };
    if let Some(entry) = stay.entry {
        let moved = now as i64 - entry as i64;
        e.count.rows = if moved >= 0 {
            e.count.rows.wrapping_add(moved as u64)
        } else {
            e.count.rows.saturating_sub(moved.unsigned_abs())
        };
    }
    if stay.entry.is_none() || !kept || crate::scrollback_lines() == 0 {
        e.count.trimmed_to = None;
        e.lose_count();
    }
}

/// Row of tracked ref `r` in the coordinate space `tag` (`None`: no ref, trimmed or erased,
/// or not in that space).
fn tracked_y(r: ffi::GhosttyTrackedGridRef, tag: ffi::GhosttyPointTag) -> Option<usize> {
    // SAFETY (both calls): `r` is NULL-checked and a live tracked ref; `c` is a valid out
    // pointer. `has_value` is false once the pinned row was trimmed or erased.
    if r.is_null() || !unsafe { ffi::ghostty_tracked_grid_ref_has_value(r) } {
        return None;
    }
    let mut c = ffi::GhosttyPointCoordinate { x: 0, y: 0 };
    // SAFETY: `r` is a live tracked ref; `c` is a valid out pointer.
    let res = unsafe { ffi::ghostty_tracked_grid_ref_point(r, tag, &mut c) };
    (res == ffi::GHOSTTY_SUCCESS).then_some(c.y as usize)
}

fn point(tag: ffi::GhosttyPointTag, x: u16, y: u32) -> ffi::GhosttyPoint {
    let mut value = ffi::GhosttyPointValue { _padding: [0; 2] };
    value.coordinate = ffi::GhosttyPointCoordinate { x, y };
    ffi::GhosttyPoint { tag, value }
}

fn vt_write(e: &mut GhosttyEngine, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    // SAFETY: live handle, valid slice; callbacks only queue (module docs of `ghostty`).
    unsafe { ffi::ghostty_terminal_vt_write(e.raw(), bytes.as_ptr(), bytes.len()) }
    e.after_piece();
}

/// A resize on the primary screen moved the cursor from live row `line_before`: rows pushed
/// into history (or pulled back out of it) move it by as many rows, so the count moves by the
/// change and the cursor keeps its absolute row.
pub(super) fn count_resize(e: &mut GhosttyEngine, line_before: i32) {
    let moved = i64::from(line_before) - i64::from(e.cursor_line());
    e.count.rows = if moved >= 0 {
        e.count.rows.wrapping_add(moved as u64)
    } else {
        e.count.rows.saturating_sub(moved.unsigned_abs())
    };
}

pub(super) fn history_size(e: &GhosttyEngine) -> usize {
    // SAFETY: SCROLLBACK_ROWS is a `size_t`.
    unsafe { e.get(ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS, 0usize) }
}

fn scrollbar(e: &GhosttyEngine) -> ffi::GhosttyTerminalScrollbar {
    let none = ffi::GhosttyTerminalScrollbar {
        total: 0,
        offset: 0,
        len: 0,
    };
    // SAFETY: SCROLLBAR is a `GhosttyTerminalScrollbar`.
    unsafe { e.get(ffi::GHOSTTY_TERMINAL_DATA_SCROLLBAR, none) }
}

/// Rows the viewport is scrolled back from the live screen. The scrollbar's `offset` counts
/// from the top of history, so this is what is left below it.
pub(super) fn display_offset(e: &GhosttyEngine) -> usize {
    let s = scrollbar(e);
    s.total.saturating_sub(s.len).saturating_sub(s.offset) as usize
}

pub(super) fn scroll_display(e: &mut GhosttyEngine, delta: i32) {
    if delta == 0 {
        return;
    }
    let mut value = ffi::GhosttyTerminalScrollViewportValue { _padding: [0; 2] };
    // Up into history is negative for the library, positive for us.
    value.delta = -(delta as isize);
    scroll(e, ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA, value);
}

/// Scroll so `line` is in view; when it was not, put it in the middle row (as alacritty's
/// `scroll_term_to`).
pub(super) fn scroll_to(e: &mut GhosttyEngine, line: i32) {
    let s = scrollbar(e);
    let rows = i64::from(e.size().rows);
    let history = s.total.saturating_sub(s.len) as i64;
    let cur = history - (s.offset as i64).min(history);
    let row = i64::from(line) + cur;
    if (0..rows).contains(&row) {
        return;
    }
    let want = (rows / 2 - i64::from(line)).clamp(0, history);
    let mut value = ffi::GhosttyTerminalScrollViewportValue { _padding: [0; 2] };
    // The row that becomes the first visible one, counted from the top of history.
    value.row = (history - want) as usize;
    scroll(e, ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_ROW, value);
}

fn scroll(
    e: &mut GhosttyEngine,
    tag: ffi::GhosttyTerminalScrollViewportTag,
    value: ffi::GhosttyTerminalScrollViewportValue,
) {
    let behavior = ffi::GhosttyTerminalScrollViewport { tag, value };
    // SAFETY: live handle; a known tag with its value field set. On failure the viewport
    // does not move.
    let _ = unsafe { ffi::ghostty_terminal_scroll_viewport(e.raw(), behavior) };
}

/// Start the count of a terminal a snapshot decoder restored at `rows`, the history it came
/// back with (plan D3: "on import at the restored history size", as alacritty's import does),
/// so rows pulled back out of history by a later resize are subtracted from it as on alacritty.
/// The held count goes with it (`GhosttyEngine::remember_released` keeps the screen next). The
/// pins are re-made against the restored screen by the next piece (`pin` sets both before every
/// piece); no trim has been seen on this terminal yet.
pub(super) fn seed(e: &mut GhosttyEngine, rows: u64) {
    e.count.rows = rows;
    e.count.held = rows;
    e.count.trimmed_to = None;
}

/// The count (plan D3), live also during a hold. Starts at 0, or where [`seed`] put it for an
/// imported terminal (GE7).
pub(super) fn rows_scrolled(e: &GhosttyEngine) -> u64 {
    e.count.rows
}

/// The count that pairs with the snapshot: while a hold keeps the screen (`render::holding`),
/// the count kept with it (module docs); the live count otherwise.
pub(super) fn shown_rows_scrolled(e: &GhosttyEngine) -> u64 {
    if render::holding(e) {
        e.count.held
    } else {
        e.count.rows
    }
}

/// Where live-relative `line` is: `(tag, y)` in the active area (`line >= 0`) or in history
/// (`line < 0`); `None` out of range. Neither depends on the viewport.
fn locate(e: &GhosttyEngine, line: i32) -> Option<(ffi::GhosttyPointTag, u32)> {
    let rows = i64::from(e.size().rows);
    let history = history_size(e) as i64;
    let line = i64::from(line);
    if line >= rows || line < -history {
        return None;
    }
    Some(if line >= 0 {
        (ffi::GHOSTTY_POINT_TAG_ACTIVE, line as u32)
    } else {
        (ffi::GHOSTTY_POINT_TAG_HISTORY, (history + line) as u32)
    })
}

/// The (untracked) grid ref of the cell at `x`, `(tag, y)`; valid until the terminal changes.
fn cell_ref(
    e: &GhosttyEngine,
    tag: ffi::GhosttyPointTag,
    x: u16,
    y: u32,
) -> Option<ffi::GhosttyGridRef> {
    let mut r = ffi::GhosttyGridRef {
        node: ptr::null_mut(),
        x: 0,
        y: 0,
    };
    // SAFETY: live handle; `r` is a valid out pointer.
    let res = unsafe { ffi::ghostty_terminal_grid_ref(e.raw(), point(tag, x, y), &mut r) };
    (res == ffi::GHOSTTY_SUCCESS && !r.node.is_null()).then_some(r)
}

pub(super) fn wraps(e: &GhosttyEngine, line: i32) -> bool {
    let Some((tag, y)) = locate(e, line) else {
        return false;
    };
    let Some(r) = cell_ref(e, tag, 0, y) else {
        return false;
    };
    let mut row: ffi::GhosttyRow = 0;
    let mut wrap = false;
    // SAFETY: `r` was just resolved and nothing changed the terminal since; ROW_DATA_WRAP
    // outputs a `bool`.
    unsafe {
        ffi::ghostty_grid_ref_row(&r, &mut row) == ffi::GHOSTTY_SUCCESS
            && ffi::ghostty_row_get(
                row,
                ffi::GHOSTTY_ROW_DATA_WRAP,
                (&mut wrap as *mut bool).cast(),
            ) == ffi::GHOSTTY_SUCCESS
            && wrap
    }
}

/// A cell's width, content tag and code point in one `ghostty_cell_get_multi` call. A key the
/// library refuses (and every key after it) keeps its default: narrow, plain code point, 0.
fn cell_fields(cell: ffi::GhosttyCell) -> (ffi::GhosttyCellWide, ffi::GhosttyCellContentTag, u32) {
    let mut wide = ffi::GHOSTTY_CELL_WIDE_NARROW;
    let mut content = ffi::GHOSTTY_CELL_CONTENT_CODEPOINT;
    let mut cp = 0u32;
    let keys = [
        ffi::GHOSTTY_CELL_DATA_WIDE,
        ffi::GHOSTTY_CELL_DATA_CONTENT_TAG,
        ffi::GHOSTTY_CELL_DATA_CODEPOINT,
    ];
    let mut values: [*mut std::ffi::c_void; 3] = [
        (&mut wide as *mut ffi::GhosttyCellWide).cast(),
        (&mut content as *mut ffi::GhosttyCellContentTag).cast(),
        (&mut cp as *mut u32).cast(),
    ];
    // SAFETY: 3 keys and 3 output pointers, each of the type screen.h documents for its key
    // (WIDE a `GhosttyCellWide`, CONTENT_TAG a `GhosttyCellContentTag`, CODEPOINT a
    // `uint32_t`); `out_written` may be NULL. Processing stops at a failing key, leaving the
    // rest at their defaults.
    let _ = unsafe {
        ffi::ghostty_cell_get_multi(
            cell,
            keys.len(),
            keys.as_ptr(),
            values.as_mut_ptr(),
            ptr::null_mut(),
        )
    };
    (wide, content, cp)
}

/// Append row `line`'s cells to `out` (see [`TermEngine::row`]): a blank cell is `' '`, a
/// grapheme cluster is its first code point then the rest (`first: false`), wide-character
/// spacers (tail, and the head left at a row end) are skipped.
pub(super) fn row(e: &GhosttyEngine, line: i32, out: &mut Vec<Raw>) {
    let Some((tag, y)) = locate(e, line) else {
        return;
    };
    let cols = e.size().cols;
    let mut cluster: Vec<u32> = Vec::new();
    for x in 0..cols {
        let Some(r) = cell_ref(e, tag, x, y) else {
            continue;
        };
        let mut cell: ffi::GhosttyCell = 0;
        // SAFETY: `r` was just resolved; `cell` is a valid out pointer.
        if unsafe { ffi::ghostty_grid_ref_cell(&r, &mut cell) } != ffi::GHOSTTY_SUCCESS {
            continue;
        }
        let (wide, content, cp) = cell_fields(cell);
        if wide == ffi::GHOSTTY_CELL_WIDE_SPACER_TAIL || wide == ffi::GHOSTTY_CELL_WIDE_SPACER_HEAD
        {
            continue;
        }
        let width = if wide == ffi::GHOSTTY_CELL_WIDE_WIDE {
            2
        } else {
            1
        };
        cluster.clear();
        if content == ffi::GHOSTTY_CELL_CONTENT_CODEPOINT_GRAPHEME {
            graphemes(&r, &mut cluster);
        }
        if cluster.is_empty() {
            cluster.push(cp);
        }
        for (i, &c) in cluster.iter().enumerate() {
            let c = match char::from_u32(c) {
                Some('\0') | None if i == 0 => ' ',
                Some(c) => c,
                None => char::REPLACEMENT_CHARACTER,
            };
            out.push(Raw {
                c,
                line,
                col: x,
                width,
                first: i == 0,
            });
        }
    }
}

/// The code points of the cluster at `r` (primary first) into `out`; empty when the library
/// has none or refuses.
fn graphemes(r: &ffi::GhosttyGridRef, out: &mut Vec<u32>) {
    let mut buf = [0u32; 8];
    let mut n = 0usize;
    // SAFETY: `r` was just resolved; `buf` holds 8 elements; `n` is a valid out pointer.
    let res = unsafe { ffi::ghostty_grid_ref_graphemes(r, buf.as_mut_ptr(), buf.len(), &mut n) };
    if res == ffi::GHOSTTY_SUCCESS {
        out.extend_from_slice(&buf[..n.min(buf.len())]);
    } else if res == ffi::GHOSTTY_OUT_OF_SPACE && n > 0 {
        let mut big = vec![0u32; n];
        // SAFETY: as above, with `big` holding `n` elements.
        let res =
            unsafe { ffi::ghostty_grid_ref_graphemes(r, big.as_mut_ptr(), big.len(), &mut n) };
        if res == ffi::GHOSTTY_SUCCESS {
            big.truncate(n);
            out.extend_from_slice(&big);
        }
    }
}
