//! Ghostty state for a handover (GE7): a libghostty-vt snapshot plus the title, trimmed to a
//! budget, and its import.
//!
//! The inner bytes of an envelope tagged `libghostty-vt 1.0.2 snapshot v1` (`crate::state`)
//! are a postcard [`Payload`]: the grid size, the title and the bytes of
//! `ghostty_snapshot_encode_buf` (snapshot format v1, which carries both screens with history,
//! cursors, modes, the palette and the parser's unfinished input). The format is outside
//! libghostty-vt's ABI promise, so the engine tag pins the library version.
//!
//! **Trimming.** `snapshot.h` has no way to encode fewer history rows: every encoder writes the
//! complete terminal. So when the whole state is over budget, the snapshot is restored into a
//! scratch terminal and its `SCROLLBACK_MAX_LINES` lowered, which "immediately removes
//! eligible complete historical pages" (`terminal.h`), oldest first, until the encoding fits.
//! The live terminal is never trimmed. History goes in whole pages, so the result can keep
//! somewhat more or less than the limit asked for (5000 lines kept 4793 on the Mac).
//!
//! **Import.** The grid size in the payload is checked against `MAX_COLS`/`MAX_CELLS` before
//! the decoder allocates anything, and against the restored terminal after. The terminal gets
//! the engine's options right after the decoder's READY, before the older history is restored
//! page by page, so our scrollback limit (not the sender's) bounds what is restored. Kitty
//! images are not restored (storage limit 0, as on a live engine).

use std::marker::PhantomData;
use std::ptr;

use anyhow::{bail, ensure, Context};
use serde::{Deserialize, Serialize};
use twenty2nd_ghostty_vt_sys as ffi;

use super::{ptr_of, GhosttyEngine};
use crate::engine::TermEngine;
use crate::session::EventProxy;
use crate::state::{varint_len, MAX_CELLS, MAX_COLS};

/// Largest unfinished sequence (escape sequence or UTF-8 code point) a terminal keeps for its
/// snapshot (`OPT_CONTINUATION_MAX_BYTES`), and the largest a restored snapshot may carry.
/// Without tracking, a terminal whose last write stopped inside a sequence cannot be encoded
/// at all (`snapshot.h`). A sequence that outgrows this (a huge OSC 52 or APC still arriving
/// at freeze time) makes the export fail, and the session is handed over blank.
pub(crate) const CONTINUATION_MAX_BYTES: usize = 1 << 20;

/// The inner state bytes. `snapshot` must stay last: the size of the rest is measured with an
/// empty one.
#[derive(Serialize, Deserialize)]
struct Payload<'a> {
    cols: u16,
    rows: u16,
    #[serde(borrow)]
    title: Option<&'a str>,
    snapshot: &'a [u8],
}

/// Size of the [`Payload`] around a snapshot of `n` bytes.
fn payload_len(cols: u16, rows: u16, title: Option<&str>, n: usize) -> anyhow::Result<usize> {
    let rest = postcard::experimental::serialized_size(&Payload {
        cols,
        rows,
        title,
        snapshot: &[],
    })
    .context("measure terminal state")?;
    // The empty snapshot took one byte (its length).
    Ok(rest - 1 + varint_len(n) + n)
}

fn payload(cols: u16, rows: u16, title: Option<&str>, snapshot: &[u8]) -> anyhow::Result<Vec<u8>> {
    postcard::to_stdvec(&Payload {
        cols,
        rows,
        title,
        snapshot,
    })
    .context("encode terminal state")
}

/// Bytes `ghostty_snapshot_encode_buf` needs for `t`.
///
/// # Safety
/// `t` is a live terminal that nothing else uses during the call.
unsafe fn measure(t: ffi::GhosttyTerminal) -> anyhow::Result<usize> {
    let mut n = 0usize;
    // SAFETY: a NULL buffer of length 0 asks for the size, stored in `n` (`snapshot.h`).
    let r = unsafe { ffi::ghostty_snapshot_encode_buf(t, ptr::null_mut(), 0, &mut n) };
    match r {
        ffi::GHOSTTY_OUT_OF_SPACE | ffi::GHOSTTY_SUCCESS if n > 0 => Ok(n),
        _ => bail!("libghostty-vt: snapshot size query failed ({r}){}", hint(r)),
    }
}

/// The snapshot of `t`, which [`measure`] said takes `n` bytes.
///
/// # Safety
/// As [`measure`].
unsafe fn encode(t: ffi::GhosttyTerminal, n: usize) -> anyhow::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    let mut written = 0usize;
    // SAFETY: `buf` holds `n` writable bytes; `written` is a valid out pointer.
    let r = unsafe { ffi::ghostty_snapshot_encode_buf(t, buf.as_mut_ptr(), n, &mut written) };
    ensure!(
        r == ffi::GHOSTTY_SUCCESS && written <= n,
        "libghostty-vt: snapshot encode failed ({r}, {written} of {n} bytes){}",
        hint(r)
    );
    buf.truncate(written);
    Ok(buf)
}

fn hint(r: ffi::GhosttyResult) -> &'static str {
    if r == ffi::GHOSTTY_INVALID_VALUE {
        " (output stopped inside a sequence longer than the tracked continuation?)"
    } else {
        ""
    }
}

/// `ghostty_terminal_set` on a bare terminal.
///
/// # Safety
/// `t` is live and unused elsewhere; `T` is the input type `terminal.h` documents for `opt`.
unsafe fn set<T>(
    t: ffi::GhosttyTerminal,
    opt: ffi::GhosttyTerminalOption,
    v: &T,
) -> anyhow::Result<()> {
    // SAFETY: per this fn's contract; the library copies the value.
    let r = unsafe { ffi::ghostty_terminal_set(t, opt, ptr_of(v)) };
    ensure!(
        r == ffi::GHOSTTY_SUCCESS,
        "libghostty-vt: set option {opt} failed ({r})"
    );
    Ok(())
}

/// The primary screen's scrollback limits as `t` reports them (`None`: unlimited).
///
/// `terminal.h` documents `DATA_SCROLLBACK_MAX_LINES`/`_BYTES` as "always the primary screen's
/// configured value, including while an alternate screen is active", but says nothing about
/// which screen `OPT_SCROLLBACK_*` reaches while the alternate screen is up (a restored
/// terminal may be on it). So every place that sets them reads them back through these keys:
/// a limit that did not reach the primary screen fails loudly instead of silently losing or
/// keeping history.
///
/// # Safety
/// `t` is live and unused elsewhere.
unsafe fn primary_limits(
    t: ffi::GhosttyTerminal,
) -> anyhow::Result<(Option<usize>, Option<usize>)> {
    let read = |data| {
        let mut v = 0usize;
        // SAFETY: per this fn's contract; both keys output a `size_t`.
        let r = unsafe { ffi::ghostty_terminal_get(t, data, (&mut v as *mut usize).cast()) };
        match r {
            ffi::GHOSTTY_SUCCESS => Ok(Some(v)),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            r => bail!("libghostty-vt: read scrollback limit {data} failed ({r})"),
        }
    };
    Ok((
        read(ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_MAX_LINES)?,
        read(ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_MAX_BYTES)?,
    ))
}

/// Set the scrollback limits of `t` (`usize::MAX`: unlimited) and check that the primary
/// screen has them (see [`primary_limits`]).
///
/// # Safety
/// `t` is live and unused elsewhere.
unsafe fn set_limits(t: ffi::GhosttyTerminal, lines: usize, bytes: usize) -> anyhow::Result<()> {
    // SAFETY: per this fn's contract; both options take a `size_t`.
    unsafe {
        set(t, ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &bytes)?;
        set(t, ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &lines)?;
    }
    let want = |v: usize| (v != usize::MAX).then_some(v);
    // SAFETY: per this fn's contract.
    let got = unsafe { primary_limits(t) }?;
    ensure!(
        got == (want(lines), want(bytes)),
        "libghostty-vt: scrollback limits (lines, bytes) {:?} did not reach the primary \
         screen (it has {got:?})",
        (want(lines), want(bytes))
    );
    Ok(())
}

/// A snapshot decoder over borrowed bytes, freed on drop.
struct Decoder<'a> {
    d: ffi::GhosttySnapshotDecoder,
    _bytes: PhantomData<&'a [u8]>,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> anyhow::Result<Decoder<'a>> {
        let mut d: ffi::GhosttySnapshotDecoder = ptr::null_mut();
        // SAFETY: NULL selects the default allocator; `d` is a valid out pointer; `bytes`
        // stays valid and unchanged for the decoder's life (its lifetime).
        let r = unsafe {
            ffi::ghostty_snapshot_decoder_new_buf(ptr::null(), &mut d, bytes.as_ptr(), bytes.len())
        };
        ensure!(
            r == ffi::GHOSTTY_SUCCESS && !d.is_null(),
            "libghostty-vt: snapshot decoder failed ({r})"
        );
        let dec = Decoder {
            d,
            _bytes: PhantomData,
        };
        let keep = CONTINUATION_MAX_BYTES;
        dec.set(
            ffi::GHOSTTY_SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES,
            &keep,
        )?;
        // The restored terminal keeps tracking with that limit, so it can be handed over again.
        dec.set(ffi::GHOSTTY_SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION, &true)?;
        // No images (as a live engine). A library built without Kitty graphics does not know
        // the option: nothing to turn off then.
        // SAFETY: live decoder; the option takes a `uint64_t`, copied.
        let r = unsafe {
            ffi::ghostty_snapshot_decoder_set(
                dec.d,
                ffi::GHOSTTY_SNAPSHOT_DECODER_OPT_KITTY_IMAGE_STORAGE_LIMIT,
                ptr_of(&0u64),
            )
        };
        ensure!(
            r == ffi::GHOSTTY_SUCCESS || r == ffi::GHOSTTY_UNSUPPORTED,
            "libghostty-vt: turning kitty graphics off in the decoder failed ({r})"
        );
        Ok(dec)
    }

    /// `T` is the input type `snapshot.h` documents for `opt`.
    fn set<T>(&self, opt: ffi::GhosttySnapshotDecoderOption, v: &T) -> anyhow::Result<()> {
        // SAFETY: live decoder; each caller passes the documented type; the value is copied.
        let r = unsafe { ffi::ghostty_snapshot_decoder_set(self.d, opt, ptr_of(v)) };
        ensure!(
            r == ffi::GHOSTTY_SUCCESS,
            "libghostty-vt: decoder option {opt} failed ({r})"
        );
        Ok(())
    }

    /// Decode through READY: a terminal with the screens, the caller's to free.
    fn ready(&self) -> anyhow::Result<ffi::GhosttyTerminal> {
        let mut t: ffi::GhosttyTerminal = ptr::null_mut();
        // SAFETY: live decoder; `t` is a valid out pointer (set to NULL on error).
        let r = unsafe { ffi::ghostty_snapshot_decoder_ready(self.d, &mut t) };
        ensure!(
            r == ffi::GHOSTTY_SUCCESS && !t.is_null(),
            "libghostty-vt: snapshot did not decode ({r})"
        );
        Ok(t)
    }

    /// The primary screen's history rows the snapshot declares (after READY); `None` when the
    /// decoder does not say.
    fn history_rows(&self) -> Option<u64> {
        let mut v = 0u64;
        // SAFETY: live decoder; HISTORY_ROWS_PRIMARY outputs a `uint64_t`.
        let r = unsafe {
            ffi::ghostty_snapshot_decoder_get(
                self.d,
                ffi::GHOSTTY_SNAPSHOT_DECODER_DATA_HISTORY_ROWS_PRIMARY,
                (&mut v as *mut u64).cast(),
            )
        };
        (r == ffi::GHOSTTY_SUCCESS).then_some(v)
    }

    /// Restore every remaining record (history pages, image pixels) through FINISH.
    fn finish(&self) -> anyhow::Result<()> {
        loop {
            // SAFETY: live decoder; the terminal from READY is still alive (see `restore`).
            match unsafe { ffi::ghostty_snapshot_decoder_next(self.d) } {
                ffi::GHOSTTY_SUCCESS => {}
                ffi::GHOSTTY_NO_VALUE => return Ok(()),
                r => bail!("libghostty-vt: snapshot history did not decode ({r})"),
            }
        }
    }
}

impl Drop for Decoder<'_> {
    fn drop(&mut self) {
        // SAFETY: created in `new`, freed once. It does not free the terminal it restored.
        unsafe { ffi::ghostty_snapshot_decoder_free(self.d) }
    }
}

/// A decoder and the owner of the terminal it restores into. Fields drop in order: the
/// decoder borrows the terminal until it is freed, so it goes first, on every path.
struct Restoring<'a, E> {
    dec: Decoder<'a>,
    owner: Option<E>,
}

/// Restore `snapshot`: `own` takes the terminal right after READY, then `prepare` sets its
/// options before the decoder restores the older history into it. Returns the owner and the
/// primary screen's history rows the snapshot declares (`None`: unknown).
fn restore<E>(
    snapshot: &[u8],
    own: impl FnOnce(ffi::GhosttyTerminal) -> E,
    prepare: impl FnOnce(&E) -> anyhow::Result<()>,
) -> anyhow::Result<(E, Option<u64>)> {
    let mut r = Restoring {
        dec: Decoder::new(snapshot)?,
        owner: None,
    };
    let t = r.dec.ready()?;
    let history = r.dec.history_rows();
    let owner = r.owner.insert(own(t));
    prepare(owner)?;
    r.dec.finish()?;
    let Restoring { dec, owner } = r;
    drop(dec);
    Ok((owner.context("restored terminal")?, history))
}

/// A bare terminal (no options, no callbacks) for trimming; freed on drop.
struct Scratch(ffi::GhosttyTerminal);

impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: the decoder handed it over; freed once, after the decoder (see `Restoring`).
        unsafe { ffi::ghostty_terminal_free(self.0) }
    }
}

/// The engine's state: the whole snapshot when it fits `budget` (or there is none), else a
/// copy with the oldest history dropped until it fits; also says whether anything was
/// dropped. With no history left it is returned as is: export never fails for size.
pub(super) fn export_within(
    e: &mut GhosttyEngine,
    title: Option<&str>,
    budget: Option<usize>,
) -> anyhow::Result<(Vec<u8>, bool)> {
    let size = e.size();
    let (cols, rows) = (size.cols, size.rows);
    // SAFETY (all FFI on `e.raw()` below): `e` is borrowed mutably, so nothing else uses the
    // terminal meanwhile.
    let n = unsafe { measure(e.raw()) }?;
    let len = payload_len(cols, rows, title, n)?;
    let Some(budget) = budget.filter(|&b| len > b) else {
        let snapshot = unsafe { encode(e.raw(), n) }?;
        return Ok((payload(cols, rows, title, &snapshot)?, false));
    };
    // Over budget: trim a scratch copy, so the live session keeps its history.
    let whole = unsafe { encode(e.raw(), n) }?;
    let (scratch, history) = restore(&whole, Scratch, |s| {
        // Keep every restored page: the decoder's terminal has the library's default limits.
        // SAFETY: the scratch terminal is ours alone.
        unsafe { set_limits(s.0, usize::MAX, usize::MAX) }
    })?;
    drop(whole);
    // Unknown history: start from "no limit"; halving still ends (in at most 64 rounds).
    let history = history.map_or(usize::MAX, |h| usize::try_from(h).unwrap_or(usize::MAX));
    trim(&scratch, history, cols, rows, title, budget).map(|bytes| (bytes, true))
}

/// Lower the scratch terminal's history limit (from `history` rows) until its payload fits
/// `budget`, then encode it. The limit goes on the primary screen, also while the alternate
/// screen is active (checked by [`set_limits`]).
fn trim(
    s: &Scratch,
    history: usize,
    cols: u16,
    rows: u16,
    title: Option<&str>,
    budget: usize,
) -> anyhow::Result<Vec<u8>> {
    let mut limit = history;
    loop {
        // SAFETY (all FFI here): the scratch terminal is ours alone; the options take `size_t`.
        let n = unsafe { measure(s.0) }?;
        let len = payload_len(cols, rows, title, n)?;
        if len <= budget || limit == 0 {
            let snapshot = unsafe { encode(s.0, n) }?;
            return payload(cols, rows, title, &snapshot);
        }
        // Scale history to the budget (with 10% slack), and at least halve it, so this ends.
        let scaled = (limit as u128 * budget as u128 * 9 / 10 / len as u128) as usize;
        limit = scaled.min(limit / 2);
        // Pages go whole: at 0 lines, a byte limit of 0 too, documented to erase all history.
        let bytes = if limit == 0 { 0 } else { usize::MAX };
        unsafe { set_limits(s.0, limit, bytes) }?;
    }
}

/// The whole state, if it is at most `cap` bytes (measured first: nothing over `cap` is
/// encoded).
pub(super) fn export_whole(
    e: &mut GhosttyEngine,
    title: Option<&str>,
    cap: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let size = e.size();
    // SAFETY: as in `export_within`.
    let n = unsafe { measure(e.raw()) }?;
    if payload_len(size.cols, size.rows, title, n)? > cap {
        return Ok(None);
    }
    let snapshot = unsafe { encode(e.raw(), n) }?;
    payload(size.cols, size.rows, title, &snapshot).map(Some)
}

/// An engine from [`export_within`]'s bytes, its events going to `sink`, and the saved title.
/// The rows-scrolled count starts at the restored history (plan D3).
pub(crate) fn import(
    bytes: &[u8],
    sink: EventProxy,
) -> anyhow::Result<(GhosttyEngine, Option<String>)> {
    let p: Payload<'_> = postcard::from_bytes(bytes).context("decode terminal state")?;
    let (cols, rows) = (usize::from(p.cols), usize::from(p.rows));
    if cols < 2 || rows < 1 || cols > MAX_COLS || cols * rows > MAX_CELLS {
        bail!("terminal state: invalid size {cols}x{rows}");
    }
    let (mut e, history) = restore(
        p.snapshot,
        // SAFETY: the decoder hands the terminal over; only the engine frees it.
        |t| unsafe { GhosttyEngine::wrap(t, sink) },
        |e| {
            e.configure(false)?;
            // The terminal may be on the alternate screen: check our limits reached the
            // primary one, whose history the decoder restores next (see `primary_limits`).
            // As `configure` sets them: no lines asked for means 0 bytes too.
            let lines = crate::scrollback_lines();
            let want = (Some(lines), (lines == 0).then_some(0));
            // SAFETY: the engine is ours alone until `restore` returns it.
            let got = unsafe { primary_limits(e.raw()) }?;
            ensure!(
                got == want,
                "libghostty-vt: scrollback limits {want:?} did not reach the primary screen \
                 (it has {got:?})"
            );
            Ok(())
        },
    )?;
    let size = e.size();
    if (size.cols, size.rows) != (p.cols, p.rows) {
        bail!(
            "terminal state: snapshot is {}x{}, expected {cols}x{rows}",
            size.cols,
            size.rows
        );
    }
    let alt = e.alt_screen();
    let restored = if alt {
        // SCROLLBACK_ROWS reads the active screen: take the primary's from the snapshot.
        history.unwrap_or(0)
    } else {
        e.history_size() as u64
    };
    super::history::seed(&mut e, restored);
    e.on_alt = alt;
    // The restored screen is the released one until the program starts a hold.
    e.remember_released();
    Ok((e, p.title.map(str::to_owned)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::conformance::{lines, test_sink, text};
    use crate::engine::EngineKind;
    use crate::screen::Size;
    use crate::state as envelope;

    fn make(cols: u16, rows: u16) -> GhosttyEngine {
        GhosttyEngine::new(Size { cols, rows }, test_sink()).expect("ghostty engine")
    }

    fn mode(e: &GhosttyEngine, mode: ffi::GhosttyMode) -> bool {
        let mut v = ffi::GhosttyTerminalModeConfig { mode, value: false };
        // SAFETY: DATA_MODE takes and fills a `GhosttyTerminalModeConfig`.
        let r = unsafe {
            ffi::ghostty_terminal_get(
                e.raw(),
                ffi::GHOSTTY_TERMINAL_DATA_MODE,
                (&mut v as *mut ffi::GhosttyTerminalModeConfig).cast(),
            )
        };
        assert_eq!(r, ffi::GHOSTTY_SUCCESS, "mode {mode}");
        v.value
    }

    /// Review Focus 4: an alt-screen program across a takeover. The alt screen, the primary
    /// screen with its history and cursor, the modes and the title come back.
    #[test]
    fn ghostty_alt_screen_round_trip() {
        let mut e = make(40, 10);
        e.write(&lines(0..30));
        e.write(b"\x1b[3;5Hprimary");
        e.write(b"\x1b[?1049h\x1b[2;3HALT\x1b[?2004h\x1b[?1h\x1b[?1002h\x1b[?1006h\x1b[?25l");
        let (state, trimmed) =
            envelope::export_within(&mut e, Some("vim"), Some(envelope::MAX_STATE_BYTES))
                .expect("export");
        assert!(!trimmed);
        assert_eq!(envelope::engine_of(&state), Some(EngineKind::Ghostty));
        let (mut back, title) = envelope::import(&state, test_sink()).expect("import");
        assert_eq!(back.kind(), EngineKind::Ghostty);
        assert_eq!(title.as_deref(), Some("vim"));
        assert!(back.alt_screen());
        assert_eq!(back.snapshot(), e.snapshot());

        let (inner, _) = e.export_within(Some("vim"), None).expect("inner");
        let (g, _) = import(&inner, test_sink()).expect("import inner");
        for m in [
            ffi::GHOSTTY_MODE_BRACKETED_PASTE,
            ffi::GHOSTTY_MODE_CURSOR_KEYS,
            ffi::GHOSTTY_MODE_MOUSE_EVENT_BUTTON,
            ffi::GHOSTTY_MODE_MOUSE_FORMAT_SGR,
        ] {
            assert!(mode(&g, m), "mode {m} lost");
        }
        assert!(!mode(&g, ffi::GHOSTTY_MODE_CURSOR_VISIBLE));

        // Leaving the alt screen shows the primary screen, its cursor and its history.
        e.write(b"\x1b[?1049l");
        back.write(b"\x1b[?1049l");
        assert!(!back.alt_screen());
        assert_eq!(back.snapshot(), e.snapshot());
        assert_eq!(text(&back.snapshot(), 2), text(&e.snapshot(), 2));
        assert_eq!(back.history_size(), e.history_size());
        assert!(back.history_size() > 0);
        e.scroll_display(1000);
        back.scroll_display(1000);
        assert_eq!(back.snapshot(), e.snapshot());
        assert_eq!(text(&back.snapshot(), 0), "line 0");
    }

    /// The budget bounds the envelope; the newest output survives, the oldest history goes,
    /// and the live terminal keeps all of its own.
    #[test]
    fn ghostty_state_fits_budget() {
        let mut e = make(250, 24);
        coloured_lines(&mut e, 10_000);
        let history = e.history_size();
        assert!(history >= 1000, "history {history}");
        let whole = envelope::export_whole(&mut e, None, usize::MAX)
            .expect("export")
            .expect("fits");
        assert_eq!(
            envelope::export_whole(&mut e, None, whole.len()).expect("export"),
            Some(whole.clone())
        );
        assert_eq!(
            envelope::export_whole(&mut e, None, whole.len() - 1).expect("export"),
            None
        );
        let budget = whole.len() / 4;
        let (state, trimmed) = envelope::export_within(&mut e, None, Some(budget)).expect("export");
        assert!(trimmed);
        assert!(state.len() <= budget, "{} > {budget}", state.len());
        assert_eq!(e.history_size(), history, "the live terminal was trimmed");
        let (back, _) = envelope::import(&state, test_sink()).expect("import");
        let last = back.size().rows - 2;
        assert!(text(&back.snapshot(), last).starts_with("09999"));
        assert!(
            back.history_size() > 0,
            "more history than needed was dropped"
        );
        assert!(back.history_size() < history);
    }

    /// A snapshot from another libghostty-vt is not read; the error names both sides.
    #[test]
    fn ghostty_version_mismatch_rejected() {
        let mut e = make(20, 5);
        e.write(b"x");
        let (state, _) = envelope::export_within(&mut e, None, None).expect("export");
        let (version, _, inner): (u32, &str, &[u8]) =
            postcard::from_bytes(&state).expect("envelope");
        let other = "libghostty-vt 1.0.1 snapshot v1";
        let forged = postcard::to_stdvec(&(version, other, inner)).expect("encode");
        let err = envelope::import(&forged, test_sink())
            .err()
            .expect("must fail");
        assert_eq!(
            format!("{err:#}"),
            "terminal state from libghostty-vt 1.0.1 snapshot v1, this build runs \
             alacritty_terminal 0.26.0, libghostty-vt 1.0.2 snapshot v1"
        );
        assert_eq!(envelope::engine_of(&forged), None);
        assert!(envelope::legacy_v1(&forged).is_empty());
        assert!(
            envelope::legacy_v1(&state).is_empty(),
            "v3 peers get no ghostty state"
        );
    }

    /// Sizes are checked before the decoder allocates, and against what it restored.
    #[test]
    fn import_checks_the_grid_size() {
        let junk = b"not a snapshot";
        for (cols, rows) in [(1001u16, 1u16), (1000, 501), (1, 5), (20, 0)] {
            let bytes = payload(cols, rows, None, junk).expect("encode");
            let err = import(&bytes, test_sink()).err().expect("must fail");
            assert!(format!("{err:#}").contains("invalid size"), "{err:#}");
        }
        let mut e = make(20, 5);
        let (inner, _) = e.export_within(None, None).expect("export");
        let p: Payload<'_> = postcard::from_bytes(&inner).expect("payload");
        let lie = payload(30, 5, None, p.snapshot).expect("encode");
        let err = import(&lie, test_sink()).err().expect("must fail");
        assert!(format!("{err:#}").contains("expected 30x5"), "{err:#}");
        let err = import(&payload(20, 5, None, junk).unwrap(), test_sink())
            .err()
            .expect("must fail");
        assert!(format!("{err:#}").contains("libghostty-vt"), "{err:#}");
    }

    /// Output that stopped inside a sequence can be handed over (the continuation is tracked)
    /// and the sequence finishes on the new side, also after a second handover.
    #[test]
    fn unfinished_sequence_survives_handoff() {
        let mut e = make(20, 5);
        e.write(b"a\x1b[3");
        let (inner, _) = e.export_within(None, None).expect("export inside a CSI");
        let (mut g, _) = import(&inner, test_sink()).expect("import");
        e.write(b"1mX\x1b[4");
        g.write(b"1mX\x1b[4");
        assert_eq!(g.snapshot(), e.snapshot());
        let (inner, _) = g.export_within(None, None).expect("export again");
        let (mut h, _) = import(&inner, test_sink()).expect("import again");
        e.write(b"mY");
        h.write(b"mY");
        assert_eq!(h.snapshot(), e.snapshot());
        assert_eq!(text(&h.snapshot(), 0), "aXY");
    }

    /// The rows-scrolled count of an imported engine starts at its restored history.
    #[test]
    fn imported_count_starts_at_history() {
        let mut e = make(20, 10);
        e.write(&lines(0..30));
        let (inner, _) = e.export_within(None, None).expect("export");
        let (mut g, _) = import(&inner, test_sink()).expect("import");
        assert_eq!(g.history_size(), e.history_size());
        assert_eq!(g.rows_scrolled(), g.history_size() as u64);
        let before = g.rows_scrolled();
        g.write(&lines(30..35));
        assert_eq!(g.rows_scrolled(), before + 5);
    }

    /// Fix round 2: the count of an imported terminal is GE6's own counter, seeded at the
    /// restored history, so a taller resize (rows pulled back out of history) subtracts from
    /// it exactly as on alacritty, which an offset added on top of a counter starting at 0
    /// could not (it saturates at 0 and overcounts). Both engines go through a handover.
    #[test]
    fn imported_count_follows_resizes_as_alacritty() {
        use crate::engine::alacritty::AlacrittyEngine;
        let size = Size { cols: 20, rows: 10 };
        let mut a = AlacrittyEngine::new(size, test_sink());
        let mut g = make(size.cols, size.rows);
        a.write(&lines(0..30));
        g.write(&lines(0..30));
        let (a_state, _) = envelope::export_within(&mut a, None, None).expect("alacritty");
        let (g_state, _) = envelope::export_within(&mut g, None, None).expect("ghostty");
        let (mut a, _) = envelope::import(&a_state, test_sink()).expect("alacritty import");
        let (mut g, _) = envelope::import(&g_state, test_sink()).expect("ghostty import");
        assert_eq!(g.kind(), EngineKind::Ghostty);
        assert_eq!(g.rows_scrolled(), a.rows_scrolled());
        assert_eq!(a.rows_scrolled(), 21);
        let mut steps = vec![];
        for rows in [15u16, 24, 6, 12] {
            a.resize(Size { cols: 20, rows });
            g.resize(Size { cols: 20, rows });
            steps.push((rows, a.rows_scrolled(), g.rows_scrolled()));
        }
        a.write(&lines(30..40));
        g.write(&lines(30..40));
        steps.push((0, a.rows_scrolled(), g.rows_scrolled()));
        assert!(
            steps.iter().all(|&(_, a, g)| a == g),
            "(rows, alacritty, ghostty): {steps:?}"
        );
        // The taller resize pulled rows back: the count went down.
        assert!(steps[0].1 < 21, "{steps:?}");
        assert_eq!(text(&g.snapshot(), 0), text(&a.snapshot(), 0));
    }

    /// A terminal restored onto the alternate screen never saw the entry: a resize before
    /// leaving cannot be measured (the epoch moves on leaving); no resize loses nothing.
    #[test]
    fn restored_on_alt_resize_loses_the_count_on_leaving() {
        let mut e = make(20, 10);
        e.write(&lines(0..30));
        e.write(b"\x1b[?1049hvim");
        let (inner, _) = e.export_within(None, None).expect("export");
        let (mut g, _) = import(&inner, test_sink()).expect("import");
        assert!(g.alt_screen());
        g.write(b"\x1b[?1049l");
        assert_eq!(g.scroll_epoch(), 0, "no resize");
        let (mut g, _) = import(&inner, test_sink()).expect("import");
        g.resize(Size { cols: 20, rows: 4 });
        assert_eq!(g.scroll_epoch(), 0, "known only on leaving");
        g.write(b"\x1b[?1049l");
        assert_eq!(g.scroll_epoch(), 1);
    }

    /// `n` lines `{i:05}` + 240 letters, each in its own RGB colour, on a 250-column engine.
    fn coloured_lines(e: &mut GhosttyEngine, n: u32) {
        for i in 0..n {
            let text: String = (0..240)
                .map(|j| char::from(b'a' + ((i + j) % 26) as u8))
                .collect();
            e.write(
                format!(
                    "\x1b[38;2;{};80;{}m{i:05}{text}\r\n",
                    i % 256,
                    (i * 7) % 256
                )
                .as_bytes(),
            );
        }
    }

    /// Fix round 1: the scrollback limits reach the primary screen while the alternate one is
    /// active (what `set_limits` checks on a restored or scratch terminal).
    #[test]
    fn scrollback_limits_reach_the_primary_screen_on_alt() {
        let mut e = make(20, 5);
        e.write(&lines(0..50));
        e.write(b"\x1b[?1049h");
        assert!(e.alt_screen());
        // SAFETY: the engine is ours alone.
        unsafe {
            set_limits(e.raw(), 1000, usize::MAX).expect("on the alt screen");
            assert_eq!(primary_limits(e.raw()).unwrap(), (Some(1000), None));
            set_limits(e.raw(), usize::MAX, usize::MAX).expect("unlimited");
            assert_eq!(primary_limits(e.raw()).unwrap(), (None, None));
        }
        e.write(b"\x1b[?1049l");
        assert_eq!(e.history_size(), 46, "the primary history is intact");
    }

    /// Fix round 1, Review Focus 4 at full size: more history than the scrollback limit, the
    /// alternate screen active at the handover. The primary screen comes back with all of the
    /// history the old side had (the import sets our limits on the primary screen before the
    /// decoder restores it, also with the alternate screen up).
    #[test]
    fn ghostty_alt_screen_long_history_round_trip() {
        let mut e = make(80, 24);
        e.write(&lines(0..(crate::scrollback_lines() + 1000)));
        let history = e.history_size();
        assert!(
            history >= crate::scrollback_lines() * 4 / 5,
            "history {history}"
        );
        e.write(b"\x1b[?1049h\x1b[HALT");
        let (state, trimmed) =
            envelope::export_within(&mut e, None, Some(envelope::MAX_STATE_BYTES)).expect("export");
        assert!(!trimmed, "{} bytes", state.len());
        let (mut back, _) = envelope::import(&state, test_sink()).expect("import");
        assert!(back.alt_screen());
        assert_eq!(back.snapshot(), e.snapshot());
        e.write(b"\x1b[?1049l");
        back.write(b"\x1b[?1049l");
        assert_eq!(back.history_size(), history);
        assert_eq!(back.snapshot(), e.snapshot());
        e.scroll_display(1_000_000);
        back.scroll_display(1_000_000);
        assert_eq!(back.snapshot(), e.snapshot(), "the oldest rows differ");
    }

    /// Fix round 1: [`ghostty_state_fits_budget`] with the alternate screen active, so the trim
    /// has to reach the primary screen's history from behind the alternate one.
    #[test]
    fn ghostty_alt_screen_state_fits_budget() {
        let mut e = make(250, 24);
        coloured_lines(&mut e, 10_000);
        let history = e.history_size();
        e.write(b"\x1b[?1049h\x1b[HALT");
        let whole = envelope::export_whole(&mut e, None, usize::MAX)
            .expect("export")
            .expect("fits");
        let budget = whole.len() / 4;
        let (state, trimmed) = envelope::export_within(&mut e, None, Some(budget)).expect("export");
        assert!(trimmed);
        assert!(state.len() <= budget, "{} > {budget}", state.len());
        let (mut back, _) = envelope::import(&state, test_sink()).expect("import");
        assert!(back.alt_screen());
        assert_eq!(text(&back.snapshot(), 0), "ALT");
        back.write(b"\x1b[?1049l");
        e.write(b"\x1b[?1049l");
        assert_eq!(e.history_size(), history, "the live terminal was trimmed");
        let last = back.size().rows - 2;
        assert!(text(&back.snapshot(), last).starts_with("09999"));
        assert!(
            back.history_size() > 0,
            "more history than needed was dropped"
        );
        assert!(back.history_size() < history);
    }
}
