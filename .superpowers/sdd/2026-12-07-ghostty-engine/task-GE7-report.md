# Task GE7 report: state v2 (engine-tagged envelope), Ghostty snapshot export and import

**Status:** written and cross-checked on Windows; **NOT verified** until the Mac run below.
Branch `rx-ge7` (worktree `D:/bai tap/22nd-rx-ge7`), base `39d9200`. Commit `63b98d4`
`term: state v2 envelope tagged by engine; ghostty snapshot handoff`. Not pushed.
`PROTOCOL_VERSION` is still 7 and `HANDOFF_VERSION` still 3 (GE8 moves it).

## What I did
- **`state.rs`**
  - `STATE_VERSION = 2`. The new `V1_VERSION = 1` is the alacritty payload's own version, and the whole format before the envelope.
  - `Envelope<'a> { version, engine: &str, bytes: &[u8] }` (postcard, decoded zero-copy). For alacritty, `bytes` is exactly the v1 payload.
  - New `state::export_within(&mut dyn TermEngine, title, budget)` and `export_whole(.., cap)` wrap the engine's inner bytes:
    - The budget and cap apply to the whole envelope. The inner budget is `budget - overhead(tag, budget)`, where the overhead counts the version, the tag and the varint length of the bytes.
    - `MAX_STATE_BYTES` and `MAX_ROLLBACK_STATE_BYTES` are unchanged.
  - `import(bytes, sink) -> (Box<dyn TermEngine>, title)` (Shared name):
    - It reads the first `u32`. `1` is a v1 alacritty payload (today's checks).
    - `2` is an envelope. A tag equal to an *available* engine's `tag()` goes to that engine. Any other tag fails with `terminal state from {tag}, this build runs {available tags joined by ", "}`.
    - Other versions fail with `unsupported terminal state version N (expected 1 or 2)`.
  - `pub fn engine_of(state) -> Option<EngineKind>`: v1 → Alacritty. An envelope → the kind whose tag matches exactly, whether or not this build has it. An unknown tag → `None`.
  - `pub fn legacy_v1(envelope) -> Vec<u8>`: an alacritty envelope gives its inner bytes, and v1 bytes pass through. A Ghostty envelope, an unknown tag or version, or empty input gives empty bytes.
  - New `pub(crate) fn is_blank(state)`: empty, or an envelope with empty bytes. GE8's "too large" fallback sends exactly that.
  - The v1 functions are renamed `export_v1_within`, `export_v1_whole` and `import_v1`. `import_engine` is now the private `import_alacritty`.
- **`session/unix.rs`**
  - `freeze` exports through `state::export_within` / `export_whole`, so both states are envelopes.
  - `adopt_with`:
    - The blank engine is `engine_of(state)` if `available()`, else alacritty (and alacritty again if creating the tagged engine fails).
    - `is_blank` states start blank with no restore error.
    - A failed import starts blank on that engine with `state_restore_error` set.
  - New `pub(crate) Session::spawn_on(cmd, size, kind)`, which `spawn` calls with Alacritty. It is needed for the ghostty handoff test, and GE9 can use it.
- **`engine/ghostty/state.rs`** (filled):
  - Inner bytes are a postcard `Payload { cols: u16, rows: u16, title: Option<&str>, snapshot: &[u8] }`.
  - Export measures with `ghostty_snapshot_encode_buf(t, NULL, 0, &n)` (`OUT_OF_SPACE` + required size), then encodes into an exact `n`-byte buffer.
  - `export_whole` measures first, so nothing over `cap` is encoded.
- **`engine/ghostty/mod.rs`** (small edits, see the merge notes):
  - `create` is split into `unsafe fn wrap(t, sink)` (infallible: takes ownership) plus `configure()`.
  - `configure` turns on continuation tracking (`OPT_CONTINUATION_MAX_BYTES = 1 MiB`), unless the terminal already tracks with that limit.
  - New field `restored: u64`. `rows_scrolled()` = `restored + history::rows_scrolled(self)`.
  - `mod state` is now `pub(crate)`.
- `engine/alacritty.rs`: calls the renamed v1 functions (3 lines).

## Encode/trim route chosen (from `snapshot.h`)
**Scratch terminal, not re-encoding.** `snapshot.h` has three encoders (`ghostty_snapshot_encode`, `_encode_buf`, `_encode_alloc`), and none takes a history limit. Each "encodes a complete terminal snapshot". So when the whole state is over budget:
1. Encode the live terminal once.
2. Restore it into a scratch terminal with the incremental decoder:
   - `decoder_new_buf`, then `ready`.
   - Set `SCROLLBACK_MAX_BYTES` and `SCROLLBACK_MAX_LINES` to `SIZE_MAX` before the pages arrive, because the decoder's terminal has the library's default 10 KB byte limit.
   - Then call `next` until `NO_VALUE`.
3. Lower `OPT_SCROLLBACK_MAX_LINES` on the scratch terminal. `terminal.h` says this "immediately removes eligible complete historical pages", oldest first.
   - Start from the primary history the snapshot declares (`DECODER_DATA_HISTORY_ROWS_PRIMARY`). This also works while the alt screen is active, where `DATA_SCROLLBACK_ROWS` would read the alt screen.
   - Each round scales the limit to the budget (with 10% slack) and at least halves it, as alacritty does.
   - At limit 0, also set `SCROLLBACK_MAX_BYTES = 0`, which is documented to erase all history (pages are trimmed whole). The loop always ends.
4. Encode the scratch terminal.

The live terminal is never trimmed (a test checks this). Ghostty has no "strip cell extras" step: with no history left, the state goes out as is ("export never fails for size", as on alacritty).

**Import:**
- The payload's `cols`/`rows` are checked against `2..=MAX_COLS` and `MAX_CELLS` before the decoder runs.
- Decoder options: `MAX_CONTINUATION_BYTES = 1 MiB`, `RETAIN_CONTINUATION = true` (the restored terminal can be handed over again mid-sequence), and `KITTY_IMAGE_STORAGE_LIMIT = 0`.
- After `ready`, the terminal is wrapped and `configure()`d *before* `next` restores history, so our `scrollback_lines()` bounds what is restored.
- The restored size must then equal the payload's size.
- The count base is `DATA_SCROLLBACK_ROWS`, or the declared primary history when the alt screen is active.
- Drop order: a `Restoring { dec, owner }` struct frees the decoder before the terminal on every error path. `snapshot.h`: "keep the returned terminal alive until FINISH validates or the decoder is freed".

## Tests
Added or changed:
- `state.rs` (host, default features): `envelope_round_trip_alacritty`, `envelope_fits_the_budget`, `v1_bytes_still_import`, `legacy_v1_unwraps_alacritty_and_blanks_ghostty`, `empty_envelope_is_blank`, `ghostty_state_without_ghostty_starts_blank` (cfg: not ghostty), `unknown_engine_is_rejected_by_name`, `rejects_unknown_version`.
  - `header_names_the_alacritty_version_in_cargo_lock` now also reads the tag from a real envelope and the layout name at its new offset: the start of the inner bytes, after the v1 version.
  - `rejects_mismatched_grid` and `rejects_other_alacritty_layout` use `V1_VERSION`.
- `tests/handoff.rs` (Unix): `ghostty_state_without_ghostty_starts_blank` (Review Focus 2: child kept, restore error names the tag, blank engine is alacritty without the feature and Ghostty with it), `other_ghostty_version_starts_blank_on_alacritty`, `empty_envelope_starts_blank_on_its_engine`, `frozen_state_is_an_engine_tagged_envelope`. `adopt_with_state` now also returns the engine.
- `session/unix.rs` (ghostty cfg): `adopted_session_keeps_engine`.
- `engine/ghostty/state.rs` (ghostty cfg): `ghostty_alt_screen_round_trip` (Review Focus 4), `ghostty_state_fits_budget`, `ghostty_version_mismatch_rejected`, `import_checks_the_grid_size`, `unfinished_sequence_survives_handoff`, `imported_count_starts_at_history`.

TDD note:
- I wrote the host tests in the same edit pass as `state.rs`, not in a separate red run.
- Red evidence instead comes from a mutation run: with the alacritty tag filter in `legacy_v1`, the alacritty dispatch in `import` and the version byte in `overhead` removed, `envelope_round_trip_alacritty`, `legacy_v1_unwraps_alacritty_and_blanks_ghostty` and `envelope_fits_the_budget` fail (3 failed, 14 passed). Restored afterwards.
- The first green run caught a bad fixture: with 300 lines, alacritty keeps up to 1000 freed rows cached (`Storage::shrink_lines`, `MAX_CACHE_SIZE`), and those still serialize, so a short history cannot shrink. The test now uses a 250-column history of 3000 lines.

## Commands run here (Windows) and results
Run with Git Bash, `PATH=/c/Users/Admin/.cargo/bin:$PATH` and `CARGO_INCREMENTAL=0`.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge7" cargo fmt --all -- --check`: OK.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge7" cargo clippy --workspace --all-targets -- -D warnings`: clean. The host is x86_64-pc-windows-msvc.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge7" cargo test -p twenty2nd-term`: lib **166 passed, 0 failed**; api_parity 1, contract 6, others 0 (handoff.rs and session.rs are Unix-only and not built here).
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --target aarch64-apple-darwin -- -D warnings`: clean. A deliberate type error appended to `tests/handoff.rs` was reported, which proves the Unix files are type-checked. Then reverted.
- `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`: clean. Same sanity check with a type error in `engine/ghostty/state.rs`: reported, then reverted.
- The same prefix with `cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets --target aarch64-apple-darwin -- -D warnings` (Ghostty Gate line 1, cross): clean.
- FFI cross-read against `bindings.rs` and `include/ghostty/vt/{snapshot.h,terminal.h}`:
  - `encode_buf(t, *mut u8, usize, *mut usize)`.
  - `decoder_new_buf(*const Allocator, *mut Decoder, *const u8, usize)`.
  - `decoder_set(.., *const c_void)` with `size_t*` / `bool*` / `uint64_t*`.
  - `decoder_ready(.., *mut GhosttyTerminal)`, `decoder_next` → `SUCCESS` / `NO_VALUE`, `decoder_get(HISTORY_ROWS_PRIMARY → uint64_t*)`, `decoder_free`.
  - Terminal options `SCROLLBACK_MAX_LINES` / `_BYTES` / `CONTINUATION_MAX_BYTES` take `size_t*`. Data keys `CONTINUATION_MAX_BYTES` and `SCROLLBACK_ROWS` output `size_t*`; `MODE` takes `GhosttyTerminalModeConfig*`.
  - Result codes: `OUT_OF_SPACE = -3`, `NO_VALUE = -4`, `INVALID_VALUE = -2`.
- Not run here: the workspace-wide test run and the other dispatch-rules gate lines (light scheme, check-standalone). This task touched only `crates/term`.

## Run on the Mac (owed)
Merge order: **GE5 and GE6 first.** Several GE7 ghostty tests call `snapshot()` (GE5) and `history_size` / `scroll_display` / `rows_scrolled` (GE6), which are `todo!()` on `rx-ge7` alone.
1. Main Gate (dispatch rules), especially `cargo test -p twenty2nd-term --test handoff` and `cargo test -p twenty2nd-term --lib session::unix`. New or changed tests that only run on Unix:
   - `ghostty_state_without_ghostty_starts_blank`, `other_ghostty_version_starts_blank_on_alacritty`, `empty_envelope_starts_blank_on_its_engine`, `frozen_state_is_an_engine_tagged_envelope`, plus the changed `state_rejects_unknown_version` and `adopt_with_bad_state_keeps_child`.
   - All older handoff tests, which now go through the envelope (`adopt_restores_*`, `local_readopt_keeps_history_the_wire_state_trimmed`, `rollback_copy_of_a_huge_linked_scrollback_is_bounded`).
2. Ghostty Gate:
   - `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
   - `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
   - Ghostty-only tests never run anywhere yet: `engine::ghostty::state::tests::{ghostty_alt_screen_round_trip, ghostty_state_fits_budget, ghostty_version_mismatch_rejected, import_checks_the_grid_size, unfinished_sequence_survives_handoff, imported_count_starts_at_history}`, `session::unix::tests::adopted_session_keeps_engine`, and `tests/handoff.rs::ghostty_state_without_ghostty_starts_blank` in its ghostty branch.
   - Also re-run GE3's `engine::ghostty::tests::*`: `configure` now sets continuation tracking and `create` goes through `wrap`.

## Merge notes (GE5/GE6 run in parallel)
- `engine/ghostty/mod.rs`:
  - The struct literal moved from `create` into `wrap` and gained `restored: 0`. GE5's or GE6's new fields go there (a trivial textual conflict).
  - GE5's `KITTY_IMAGE_STORAGE_LIMIT = 0` in `configure` applies to imported terminals too.
- **GE6:**
  - `rows_scrolled()` adds `self.restored` to `history::rows_scrolled(self)`. GE6's count must therefore start at 0 for every engine, and must not count history pages the decoder prepends (they are not writes).
  - If GE6 changes that delegation line, keep the `restored +`. `imported_count_starts_at_history` pins it.

## Risks I could not verify
- **Whole behaviour of the snapshot API:** nothing ran. In particular:
  - Whether `encode_buf(NULL, 0)` really returns `OUT_OF_SPACE` with the exact size. Code handles `written < n`, and fails on `written > n`.
  - Whether setting options between `ready` and `next` is accepted. The header only says the terminal "may be rendered, resized, and fed live PTY input between calls".
  - Whether `MAX_LINES` lowering on a scratch terminal trims as documented while the alt screen is active.
- **The size check before allocation is ours, not the decoder's.** A forged snapshot with an honest-looking header but a huge internal size would still make `ready` allocate before the size comparison. States come only from our own previous daemon over the private handoff socket.
- **Continuation over 1 MiB at freeze time** (an OSC 52 or APC still arriving): encode fails with `INVALID_VALUE`, and the session is handed over blank with the child kept. The error text carries a hint.
- **Snapshot restores mode 2026 but not our hold deadline:** a program caught mid-synchronized-update is shown without waiting for its end. alacritty does not carry the hold either.
- **Pre-existing, alacritty, not changed:** `export_v1_within` cannot shrink the serialized size of histories whose dropped rows stay in alacritty's row cache (up to 1000 rows). For very wide grids near the caps this can leave the v1 state over budget. Noticed while fixing my fixture; out of scope.
- **The Ghostty export costs about two full encodes** (measure, then encode). Trimming adds a decode plus about one encode per round, typically one or two rounds.

## Fix round 1
**Commit:** `8875f30` on `rx-ge7` (new commit on top of `63b98d4`, no amend).

1. **A failed export no longer turns the session into an alacritty one (Important).**
   - New `pub fn state::blank_state(kind) -> Vec<u8>`: an envelope with `kind.tag()` and empty bytes, which `is_blank` accepts. GE8 can use it for its "too large" fallback.
   - The freeze logic moved into `state::handover(&mut dyn TermEngine, title) -> Handover { state, local_state, error }`, which can be tested on any host. On an export error it hands over `blank_state(engine.kind())` and keeps `format!("{e:#}")`. The errors name the failing call and its code, never any state bytes.
   - `Frozen` gains `pub state_error: Option<String>`.
   - Daemon:
     - `registry::freeze_all` logs it: `freeze id={id}: screen not saved, handing over a blank one: {e}`. That is the same `log` as the existing `freeze id=… failed` line.
     - `receive_sessions` builds `Frozen` with `state_error: None`.
   - Tests (host): `blank_state_is_blank_and_names_its_engine`, and `failed_export_hands_over_a_blank_state_and_the_error`. The latter uses a test engine whose export always fails, for both kinds. It checks the blank state of the same engine, that the error is kept, and that no screen text leaks into it.
2. **Alt-screen tests, plus scrollback limits checked on the primary screen (Important).**
   - What the headers say:
     - `terminal.h` documents `DATA_SCROLLBACK_MAX_LINES`/`_BYTES` as "always the primary screen's configured value, including while an alternate screen is active".
     - It says nothing about which screen `OPT_SCROLLBACK_*` reaches when set with the alternate screen up. A restored terminal can be on it at READY, and the scratch terminal for trimming can too.
   - How it is made robust: every place that sets the limits on a terminal that may be on the alt screen now reads them back through those DATA keys, which always report the primary's value. A mismatch fails loudly instead of losing or keeping history silently.
     - In `set_limits` (scratch setup, and every trim round).
     - In the import's prepare step (after `configure()`, before the decoder restores history).
     - The failure lands as an export error (blank state of the same engine, logged) or a restore error.
     - Nothing can switch screens without mutating the terminal, so a hard failure is the honest outcome if the library ever does not apply the limit to the primary screen.
   - New ghostty tests:
     - `ghostty_alt_screen_long_history_round_trip`: `scrollback_lines() + 1000` lines, enter 1049, export/import, leave 1049 on both sides. `history_size` is equal, and the snapshots are equal at the bottom and at the top of the history.
     - `ghostty_alt_screen_state_fits_budget`: the budget test with 1049 active. It checks `≤ budget` and that the live terminal is untouched; after leaving alt, the newest line is on screen and `0 < history < original`.
     - `scrollback_limits_reach_the_primary_screen_on_alt`: `set_limits` on a terminal on the alt screen. The read-back shows the primary has them, and the primary history is intact after leaving.
   - Watch on the Mac: the long-history round trip asserts *equal* `history_size`. If the decoder skips a page because history is trimmed by whole pages, that assert is where it will show.
3. **`history_rows()` returns `Option<u64>` (Minor).** Trimming starts from `usize::MAX` when the decoder does not say; halving still ends, in at most 64 rounds. The import's alt-screen count base uses `unwrap_or(0)`.
4. **Decoder `KITTY_IMAGE_STORAGE_LIMIT` accepts `GHOSTTY_UNSUPPORTED` (Minor)**, as GE5 does for the terminal option.
5. **Freeze comment (Minor):** it now says alacritty never holds a buffer over its cap. A Ghostty session over budget briefly holds about twice its full state: one full encode plus the scratch terminal, one session at a time.
6. **`adopt_with_bad_state_keeps_child` (Minor)** now runs a corrupt envelope (v2) and a corrupt bare v1 payload. Both start blank on alacritty with an error.
7. **Daemon `handoff.rs` comment (Minor)** reworded: on alacritty, extras are dropped after the history. On Ghostty nothing is dropped past the history (it goes out as is, with up to 1 MiB of unfinished input), so the `MAX_FRAME` check is its only backstop.

Commands (Windows) after the fixes:
- `cargo fmt --all -- --check`: OK.
- Host `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Host `cargo test -p twenty2nd-term`: lib **168 passed** (+2), contract 6, api_parity 1, 0 failed.
- Cross `cargo clippy -p twenty2nd-term -p twenty2nd-daemon --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
- Cross Ghostty Gate line 1 (`-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty`, prefix): clean.

Added to "Run on the Mac":
- `engine::ghostty::state::tests::{ghostty_alt_screen_long_history_round_trip, ghostty_alt_screen_state_fits_budget, scrollback_limits_reach_the_primary_screen_on_alt}`.
- The changed `tests/handoff.rs::adopt_with_bad_state_keeps_child`.
- Daemon handoff tests (`Frozen` changed shape; the registry logs `state_error`).

Noted for later (controller): after GE5 and GE6 merge, rebase onto gpui-port, resolve `mod.rs`, and replace `restored` by seeding GE6's counter in `state::import` (plus an import-then-grow-rows test against alacritty).

## Fix round 2

Head: `e472988` on `rx-ge7`. It is a merge commit with gpui-port (`037a09f`, GE5 and GE6) as its second parent, carrying the trailer. I merged rather than rebased, as asked. `git diff 037a09f e472988` touches only GE7's nine crate files.

1. **Conflict in `engine/ghostty/mod.rs`.** Resolved by hand.
   - `wrap(t, sink)` is still infallible. It builds the full struct: `t`, `fx`, `clears`, GE6's `count`, GE5's `render`, `syncs`, `on_alt`. The `restored` field is gone.
   - `create` runs `wrap`, then `configure(true)?`, then `remember_released()`.
   - `configure(fresh)` does: callbacks, then GE6's scrollback limits (bytes 0 when lines is 0), then palette and colours. Next comes GE5's mode-47 pre-init, but only when `fresh`. Then GE5's `images_off()` (kitty limit), then GE7's continuation block.
   - Why import skips the pre-init: a restored terminal may be on the alternate screen, and `?47l` would drop it there. A restored terminal may also be inside an unfinished sequence, which the pre-init bytes would land in. The restored snapshot already carries both screens.
   - `GhosttyEngine::write` is only `history::write_counted`, with no second path.
2. **Seeding GE6's count on import.** I added `history::seed(e, rows)` to `history.rs`, as allowed:
   - It sets `count.rows = count.held = rows` and clears `trimmed_to`.
   - The pins need no seeding, since each piece re-sets them before it writes.
   - `state::import` seeds with the restored history: `history_size()` on the primary screen, or the decoder's `HISTORY_ROWS_PRIMARY` (or 0) when the alt screen is up. It then sets `on_alt` and calls `remember_released()`, so the restored screen counts as held.
   - The doc comment on `history.rs` now says the count starts at 0 or where `seed` put it.
3. **Tests.**
   - `imported_count_starts_at_history` is unchanged and still holds.
   - New `imported_count_follows_resizes_as_alacritty`. Alacritty and Ghostty both run at 20x10 with 30 lines, then export and import through the envelope; both counts equal 21. Both then resize through rows 15, 24 (taller, which pulls rows back from history), 6 and 12, then write 10 more lines.
   - It checks the counts are equal at every step, that the taller resize brought the count below 21, and that row 0's text matches.
4. **Leftover stubs.** `grep -rn "todo!(" crates/term/src/engine/ghostty/` finds nothing. I found no Ghostty test written against stub assumptions: the GE7 tests call `rows_scrolled`, `history_size` and `alt_screen` only through the real GE5/GE6 code now merged in.

Commands (Windows, target dir `D:/bai tap/22nd-targets/ge7`) on the merged tree:
- `cargo fmt --all -- --check`: OK.
- Ghostty cross-clippy: `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
- Default-features mac cross-clippy: `cargo clippy -p twenty2nd-term -p twenty2nd-daemon --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
- Host `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Host `cargo test -p twenty2nd-term`: lib **187 passed**, 0 failed, 1 ignored. The other test binaries in the crate pass.

Added to "Run on the Mac":
- `engine::ghostty::state::tests::imported_count_follows_resizes_as_alacritty`.
- All of `engine::ghostty::state::tests`, which now runs against the real GE5 render and GE6 count rather than stubs. This matters most for `imported_count_starts_at_history` and the alt-screen tests, which read `rows_scrolled`.
- `engine::ghostty::history` tests, to confirm `seed` leaves GE6's own cases unchanged; it is only called from import.
- `cargo test -p twenty2nd-term --features ghostty` and `cargo test -p twenty2nd-daemon --features twenty2nd-term/ghostty` in full.

Risk: when the alt screen is up at import, the seed is the decoder's primary history count. If the decoder reports nothing, the seed falls back to 0. In that case `rows_scrolled` under-counts by the restored primary history until the next resize, the same way a fresh engine would. Only the Mac can show whether 1.0.2 reports it.
