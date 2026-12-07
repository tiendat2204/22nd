# Task GE5 report: Ghostty `snapshot()` via render state

**Status:** WRITTEN, CROSS-CHECKED, NOT VERIFIED. This was written on the Windows machine, per the owner's decision in `.superpowers/sdd/mac-from-windows.md`. None of the ghostty code or tests could run here. GE5 stays unverified until the Mac run listed below passes.

**Branch:** `rx-ge5`, in worktree `D:/bai tap/22nd-rx-ge5`, based on `39d9200` (gpui-port).
**Commit:** `e920529` `term: ghostty snapshot through render state, matching alacritty on the corpus`. Not pushed or merged.

## What I did
- **`crates/term/src/engine/ghostty/render.rs`** now has a body:
  - `snapshot(e)` makes one `ghostty_render_state_update` call. It then walks the render state's row iterator (`ROW_DATA_RAW` → `ghostty_row_get(WRAP)`) and the row-cells iterator for each row.
  - Each cell takes `ROW_CELLS_DATA_RAW` plus `ghostty_cell_get` (WIDE, CONTENT_TAG, CODEPOINT, HAS_STYLING, COLOR_PALETTE/RGB). It reads `ROW_CELLS_DATA_STYLE` only when the cell has styling, and `GRAPHEMES_BUF` only for `CODEPOINT_GRAPHEME` cells: a 16-entry stack buffer first, then a retry at the size `OUT_OF_SPACE` reports.
  - No grid refs are used.
  - The render state and both iterators are created on the first snapshot and then reused, so updates are incremental. They are freed in `Drop`, iterators first.
  - If the library fails (out of memory), the snapshot is a blank screen of the right size instead of a panic, and the handles are made again next time.
- **Mapping.** Each item follows the brief or spike section 2:
  - Text: code point 0 becomes `' '`, and an invalid code point becomes U+FFFD. The extra code points of a grapheme go to `zerowidth`.
  - Width: `WIDE` → `wide`. `SPACER_TAIL` and `SPACER_HEAD` → `wide_spacer`.
  - `ROW_DATA_WRAP` → `wrapped`.
  - Colours: the style tag `NONE`/`PALETTE`/`RGB` is resolved through the terminal's `DATA_COLOR_FOREGROUND`/`BACKGROUND`/`PALETTE`. terminal.h documents these as the effective values, override or default, so OSC 4/10/11 apply. Cells that hold only a background (`BG_COLOR_PALETTE`/`BG_COLOR_RGB`, i.e. an erase with a colour set) take their bg from the content tag.
  - Flags: `FAINT` → `dim`, `INVISIBLE` → `hidden`, any non-zero underline style → `underline`.
  - Cursor: from `DATA_CURSOR_X`/`_Y`/`_VISIBLE`. The row is `y + display_offset`, clamped, and hidden when out of view, the same rule as alacritty.
  - `app_cursor` / `bracketed_paste` come from `DATA_MODE`, and `alt_screen` from `DATA_ACTIVE_SCREEN` (GE3's `alt_screen()`).
  - `display_offset` = `total - offset - len` from `DATA_SCROLLBAR`, saturating. render.rs computes it itself and does not call GE6's `history::display_offset`.
- **Controller amendment (a):** `configure()` sets `OPT_KITTY_IMAGE_STORAGE_LIMIT = 0` (a `uint64_t*`, terminal.h:2176-2188). `GHOSTTY_UNSUPPORTED` is accepted, because a build without kitty graphics is off anyway.
- **Controller amendment (b):** `Render` keeps the last snapshot taken while no hold was active.
  - During a hold (`sync_deadline().is_some()`), `snapshot()` returns that cached screen. This covers `Session::screen()`/`screen_counted()`, which call `engine.snapshot()` under the lock, so on-demand reads never get a half-drawn frame.
  - If there is no cached screen yet, it falls back to a fresh capture.
  - I updated the trait doc (`engine/mod.rs`) and GE3's `sync_deadline` doc to match.
- **Controller amendment (c):** the `CELL_PX` comment now says that no pixel figure reaches a program. `OPT_SIZE` is unset, so XTWINOPS 14/16/18/19 t and mode-2048 reports get no reply (terminal.h:2086-2092 and 1862), and kitty graphics are off.
- **`mod.rs` (GE3's file):** I made only these small edits:
  - the `render: render::Render` field and its init;
  - the kitty option;
  - the comments above;
  - removed the now-stale `#[cfg_attr(not(test), allow(dead_code))]` on `raw()`.
  - I did not touch `write` (GE6) or history.rs/state.rs.
- **`conformance.rs`:** I only changed the ghostty instantiation, from `snapshot: [#[ignore = "GE5"]]` to `snapshot: []`, and fixed its comment.
- **`crates/ghostty-vt-sys/src/extra.rs`:** no change needed. It already has the style flags, `ghostty_style_underline`, the mode constants and `ghostty_init_sized!`.

## FFI check against the headers (prefix `include/ghostty/vt`, `bindings.rs`)
Every call was checked against the header text and the bindgen signature. Out types:
- **Render state:** `render_state_get(COLS/ROWS)` → `uint16_t`. `ROW_ITERATOR` gets a pointer to the pre-allocated handle variable (the "Output type: X *" convention; kitty_graphics.h:53-58 spells it out for its own iterator).
- **Row reads:** `row_get(RAW)` → `GhosttyRow` (u64), and `ROW_DATA_CELLS` gets a pointer to the row-cells handle. `ghostty_row_get(WRAP)` → `bool`.
- **Cell reads:** `row_cells_get(RAW)` → `GhosttyCell` (u64), `STYLE` → `GhosttyStyle` (16 bytes, no size field, all-zero is the default per style.h), and `GRAPHEMES_BUF` → `GhosttyCodepointBuffer{ptr,cap,len}`.
- **`ghostty_cell_get`:** `WIDE`/`CONTENT_TAG` → 4-byte enums (`GHOSTTY_ENUM_TYPED` is `int`), `CODEPOINT` → `uint32_t`, `HAS_STYLING` → `bool`, `COLOR_PALETTE` → `uint8_t`, `COLOR_RGB` → `GhosttyColorRgb`.
- **`ghostty_terminal_get`:** `SCROLLBAR` → `GhosttyTerminalScrollbar{total,offset,len}` (u64s), `CURSOR_X/Y` → `uint16_t`, `CURSOR_VISIBLE` → `bool`, `MODE` → `GhosttyTerminalModeConfig` (in/out), `COLOR_FOREGROUND/BACKGROUND` → `GhosttyColorRgb`, `COLOR_PALETTE` → `GhosttyColorRgb[256]`.
- **Union reads:** `GhosttyStyleColor.tag` is a `uint8_t`, compared with `u32::from(tag)`. The union field is read only under its tag.
- **Lifecycle:** each iterator is advanced with `next` before it is read, as render.h:912 and :1153 require. The free functions accept NULL.

## Tests (all written, none run here)
New file `crates/term/src/engine/ghostty/render/tests.rs`. It is a child of render.rs, so it stays clear of GE3's `tests.rs`, which GE6/GE7 may also edit.
- **`snapshot_matches_alacritty_on_corpus`**: the same bytes go into both engines, and the `Screen`s are compared field by field after every step, with the first differing cell named. The cases:
  - CJK + Hangul + kana + tabs + coloured CJK;
  - ZWJ family with 2027 off;
  - SGR attributes (bold, italic, underline, `4:3` curly, `21` double, inverse, dim, hidden, strike);
  - 16/256/RGB fg and bg, default resets, an erase with a bg (bg-only cells), and a combined attribute set that is partly reset;
  - OSC 4/10/11 overrides, before and after;
  - alt screen on (with bracketed paste, app cursor, hidden cursor) and off;
  - an OSC 8 link;
  - combining marks;
  - wrap and pending wrap;
  - 300 log lines at 120x40 (SGR, dim, CJK on short lines, long lines that wrap).
- **`mode_2027_cluster_is_one_wide_cell`** (Review Focus 5): checks `ch` = 👨, `zerowidth` = [ZWJ, 👩, ZWJ, 👧], wide plus one spacer, then `x`, cursor (3,0). It also writes a 21-code-point cluster to exercise the >16 retry path.
- **`wide_char_at_row_end_leaves_a_head_spacer`**: see Deviation 1. It asserts that the only difference from alacritty is that cell's `wide_spacer`.
- **`snapshot_120x80_is_fast`**: a full screen where every row is dirty, averaged over 30 snapshots. It asserts under 20 ms and prints the number with `eprintln!`. **Release number: not measured** (it cannot run here). Run it on the Mac and record the result.
- **`snapshot_during_a_hold_is_the_last_released_screen`** (amendment b): covers end_sync, a release by the program itself, and a resize that ends the hold.
- **`kitty_graphics_query_gets_no_reply`** (amendment a): the storage limit is 0 on both the primary and the alternate screen. A kitty `a=q` query gets no reply, and a DSR after it gets exactly its own reply.
- **Un-ignored conformance tests on ghostty (6):** `write_then_snapshot_text_and_cursor`, `wide_cjk_has_spacer`, `sgr_colours_resolve`, `alt_screen_toggles_and_restores_primary`, `bracketed_paste_and_app_cursor_modes`, `sync_hold_sets_deadline_and_end_sync_releases`.

## Commands run here (Windows) and results
- `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
  - on the baseline: clean;
  - with the tests on the `todo!` stub: compiled clean (the closest thing to a red phase that can be shown here);
  - with the implementation: clean.
- The same with `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty` (Ghostty Gate line 1 packages, cross): clean.
- `cargo fmt --all -- --check`: OK, after one `cargo fmt --all`. rustfmt walks the cfg'd ghostty files too.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge5" cargo clippy -p twenty2nd-term --all-targets -- -D warnings` (host): clean.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge5" cargo test -p twenty2nd-term` (host, alacritty side): all `test result: ok`. The lib has 158 passed, 0 failed. The other binaries pass (1 + 6) or have no tests on Windows.
- I did not run the workspace-wide Main Gate, because only the term crate changed and the brief named only these commands.

## Run on the Mac (owed)
Tests added or changed that could not run here:
- `engine::ghostty::render::tests::snapshot_matches_alacritty_on_corpus`
- `engine::ghostty::render::tests::mode_2027_cluster_is_one_wide_cell`
- `engine::ghostty::render::tests::wide_char_at_row_end_leaves_a_head_spacer`
- `engine::ghostty::render::tests::snapshot_120x80_is_fast`: also run it with `--release` and record the printed figure here:
  `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-term --features ghostty --release snapshot_120x80_is_fast -- --nocapture`
- `engine::ghostty::render::tests::snapshot_during_a_hold_is_the_last_released_screen`
- `engine::ghostty::render::tests::kitty_graphics_query_gets_no_reply`
- `engine::conformance::ghostty::{write_then_snapshot_text_and_cursor, wide_cjk_has_spacer, sgr_colours_resolve, alt_screen_toggles_and_restores_primary, bracketed_paste_and_app_cursor_modes, sync_hold_sets_deadline_and_end_sync_releases}` (now un-ignored)
- All of GE3's `engine::ghostty::tests::*`, because `configure()` changed (kitty option) and the engine gained a field.

Gate commands owed (`P=${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`):
1. `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
2. `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
3. Main Gate per dispatch-rules, on merge.

## Deviations
1. **`SPACER_HEAD` → `wide_spacer`, as the brief says, which alacritty does not do.**
   - alacritty marks a wide character's leading spacer at a row end with `LEADING_WIDE_CHAR_SPACER` (alacritty_terminal 0.26, `term/mod.rs:1110`). Its snapshot reports that cell as a plain blank (`wide_spacer: false`).
   - So the corpus keeps wide characters away from row ends, and `wide_char_at_row_end_leaves_a_head_spacer` pins the difference instead.
   - Ghostty's behaviour is the better one: copy no longer gains a stray space before a wrapped wide character.
2. **Colours come from terminal `DATA_COLOR_*` (as the brief says), not from render-state `DATA_COLORS`.** The header documents only the terminal keys as "effective (override or default)".
3. **The GE5 tests live in `render/tests.rs`**, not in `conformance.rs` or GE3's `tests.rs`. This keeps the edits clear of GE6/GE7. The amendment tests (kitty, held screen) are there too.

## Risks I could not verify (nothing ran)
- **Render-state semantics only known from the docs:**
  - that `ROW_ITERATOR`/`ROW_DATA_CELLS` fill through a pointer to the handle (strongly implied, but not shown in a C example in these headers);
  - that the cell iterator yields exactly `cols` cells (I pad defensively if it yields fewer);
  - that the viewport, when scrolled, is what gets captured.
- **Incremental updates assume this render state is the only consumer of the terminal's dirty flags.** If GE6/GE7 ever add a second render state on the same terminal, both would miss rows. The fix would then be one render state per snapshot.
- **Corpus equality depends on details that only the Mac run can confirm:**
  - BCE on `CSI K` (does Ghostty store a bg-only content tag or a styled blank? Both map the same, unless it keeps other style flags);
  - the style on wide spacers (alacritty copies the template; I expect Ghostty copies the cursor style);
  - `SGR 21` being a double underline in both;
  - the ZWJ attach with 2027 off (the spike says identical);
  - OSC 10/11 reaching `DATA_COLOR_FOREGROUND/BACKGROUND`.
  - Any mismatch fails with the first differing cell named.
- **Kitty graphics:**
  - with limit 0 the header says the protocol is "disabled entirely". I am relying on that meaning "no reply to `a=q`" (as I recall Ghostty's executor, it returns no response when storage is disabled).
  - The header says the option applies "to all initialized screens". If the alternate screen is created later with the 10 MB default, the alt-screen half of `kitty_graphics_query_gets_no_reply` will fail. The fix would be to re-set the option after an alt-screen switch.
- **Held screen (amendment b):**
  - `screen_counted()` pairs the cached screen with the current `rows_scrolled()`. During a hold that scrolled, the count runs ahead of the screen by the held rows, for up to 150 ms. GE6 owns `rows_scrolled`, so it could report the count captured with the cached screen while a hold is active. I flag this for the controller rather than touch history.rs.
  - A user scroll during a hold shows the cached viewport until the hold ends.
  - A hold that starts before any snapshot was ever taken shows the held text, because nothing is cached yet.
- **Mode 2027:** I assume the library does not cap a cluster below 21 code points (the long-cluster part of the test).
- **Memory:** each Ghostty engine now keeps one render-state copy of the viewport plus one cached `Screen`, roughly 0.2–0.5 MB at 120x40–120x80.
- **Perf:** about 5–7 FFI calls per cell (≈60k for 120x80). I expect this to be far below 20 ms in debug, but it has not been measured.

## Merge notes
- `conformance.rs`: GE6 changes the adjacent `history:` line of the same macro call, so git may flag it as a conflict. Resolve it as `snapshot: [], history: []`, or keep GE6's history state.
- `ghostty/mod.rs`: GE6 also edits this file (`write`). My edits are the struct field and init, the `configure` tail, and comments, so any conflict should be textual only.

## Owner hand checks
None. Ghostty is not selectable for sessions until GE9.

## Fix round 1
**Commit:** `d891567` `term: ghostty snapshot fix round 1 (exact held screen, tabs out of the corpus, kitty off after RIS)`, on top of `e920529`. Not amended, not pushed. The status is still **written, cross-checked, NOT verified** until the Mac run.

1. **Critical: tabs.** I confirmed this in `alacritty_terminal-0.26.0/src/term/mod.rs:1376-1380`. `put_tab` stores `'\t'` in the tab-start cell when that cell holds `' '`, and alacritty's snapshot copies `c.c`. Ghostty leaves a blank.
   - The tabs are removed from the corpus's `cjk / text` step.
   - New test `tab_cells_differ_only_in_the_tab_char` writes `\tTab\tstop\r\nab\tc` at 24 columns. It asserts that alacritty has `'\t'` exactly at cells 0, 11 and 26, that Ghostty has `' '` there, and that the screens are equal once Ghostty's copy is patched to `'\t'`.
   - **Parity note:** alacritty sessions send literal `'\t'` cells to clients (renderers and copy see a tab char). Ghostty sends blanks.
2. **Important: the held-screen cache is now exact.**
   - `released` is no longer refreshed on every snapshot. `GhosttyEngine::remember_released()` (→ `render::remember`) takes it at three points:
     - at the end of `GhosttyEngine::new`, after `configure`;
     - at the end of `resize`, when no hold is active (a resize ends a hold);
     - inside `write`, just before each hold starts.
   - **How `write` finds a hold start.** New module `engine/sync_scan.rs` (`SyncStart`) finds `CSI ? … 2026 … h`, including 2026 among other modes. It keeps its state across writes, as `ClearScan` does. `write` then:
     - writes everything up to (but not including) the final `h`, so the parser sits inside that CSI and the screen is the pre-hold one;
     - calls `remember_released()` if no hold is active yet;
     - writes the `h` and continues.
   - The old `write` body is now `vt_write(&mut self, piece)`.
   - `sync_scan.rs` builds on every target (allowed dead code off macOS), so its 3 tests ran on this host.
   - New ghostty test `hold_screen_is_exact_without_a_snapshot_before_it` covers:
     - a TUI that opens with `?2026h` before any snapshot (its half frame never shows);
     - output before the hold in the same write;
     - the sequence split across writes;
     - a resize with no snapshot after it, then a hold (the kept screen has the new size);
     - `?25;2026h`, and a repeated set inside a hold, which keeps the first screen.
3. **Important: pairing with `screen_counted`.** I do not call `rows_scrolled` anywhere. The hook for GE6:
   - `render::holding(e) -> bool` is true while a hold is active and a kept screen exists, i.e. exactly when `snapshot()` returns the kept screen. The held-screen test asserts it is false/true/false around a hold.
   - `GhosttyEngine::remember_released(&self)` in `mod.rs` is the one place that runs right before every hold (also at creation and after a resize). Its doc says: "GE6 hook: record the rows-scrolled count here too, and have `rows_scrolled` return it while `render::holding(self)` is true".
   - So GE6 adds one line in `remember_released` (save the count) and one branch in `rows_scrolled` (`if render::holding(self) { return saved }`).
4. **Minor: no clone per snapshot.** A snapshot outside a hold is no longer cloned into the cache. The cache is filled only at the three `remember` points, and a clone happens only when a snapshot is taken during a hold. I kept a plain `Screen` rather than `Arc<Screen>`, because the trait returns `Screen` by value, so a held read clones either way.
5. **Minor: kitty off after RIS and on the alternate screen.** I used both measures, for these reasons:
   - **Pre-initialize** the alternate screen in `configure`: write `ESC[?47h ESC[?47l` to the fresh terminal (parser at ground, nothing written yet), then set the limit.
     - I chose mode 47 because it switches screens without clearing and without touching the DECSC slot that 1049 uses.
     - This is exact whenever an initialized screen stays initialized, which is what terminal.h:2178 "all initialized screens" implies.
   - **Reapply** (`images_off`) after any write piece in which a RIS happened (the `OPT_RESET` callback sets `Effects.reset`; a callback must not set options itself), or in which the terminal entered the alternate screen.
     - This covers a RIS that resets the option or drops the alternate screen, and a screen re-created later with the default limit.
     - The cost is one `DATA_ACTIVE_SCREEN` read per write piece.
   - **Remaining gap:** a kitty query in the same write piece right after a RIS or an alt-screen entry that made a fresh screen. Bytes cannot be injected mid-stream safely, because the parser may be inside a sequence.
   - `kitty_graphics_query_gets_no_reply` now also sends RIS (`ESC c`). After it, the limit is 0 on both screens and a query gets no reply.
6. **Minor: docs.**
   - The render.rs module doc now says every row is read with `row_iterator_next`, never `next_dirty`, so the render state is never cleaned (`ghostty_render_state_clean`).
   - The trait doc (`engine/mod.rs`, `sync_deadline`) now says that on Ghostty a `scroll_display` during a hold shows only once the hold ends (snapshots keep the pre-hold viewport), while alacritty shows it at once.

### Commands (fix round 1)
- Ghostty cross-clippy, sys + term + daemon, `--features twenty2nd-term/ghostty --target aarch64-apple-darwin -D warnings`: clean.
- `cargo fmt --all -- --check`: OK.
- Host `cargo clippy -p twenty2nd-term --all-targets -- -D warnings`: clean.
- Host `cargo test -p twenty2nd-term`: lib 161 passed (158 + the 3 `sync_scan` tests), and every other binary is ok.

### Run on the Mac: added in fix round 1
- `engine::ghostty::render::tests::hold_screen_is_exact_without_a_snapshot_before_it` (new)
- `engine::ghostty::render::tests::tab_cells_differ_only_in_the_tab_char` (new)
- `engine::ghostty::render::tests::snapshot_during_a_hold_is_the_last_released_screen` (now asserts `holding`)
- `engine::ghostty::render::tests::kitty_graphics_query_gets_no_reply` (now with RIS)
- `engine::ghostty::render::tests::snapshot_matches_alacritty_on_corpus` (tabs removed)
- All of GE3's `engine::ghostty::tests::*` and the ghostty conformance tests, because `write`, `resize`, `new` and `configure` changed. Watch `drop_frees_after_callbacks`: every engine now takes one snapshot at creation, on the default allocator, not the counting one.

### New risks (fix round 1)
- **Mode 47 pre-init.** I assume `ESC[?47h ESC[?47l` makes the library initialize the alternate screen and leaves the primary screen and cursor untouched. The ghostty conformance and GE3 tests would catch a side effect.
- **Reading the screen mid-CSI.** The screen is read while the parser sits inside the BSU CSI. I expect a render-state update not to touch the parser, but this is unverified.
- **Holds from other sources.** A hold that starts by any path other than `CSI ? 2026 h` would show the screen from the last `remember` point. One example would be a GE7 import that restores mode 2026 on.
- **Merge with GE6.** GE6 now has to route its `write_counted` through `write`/`vt_write` and keep the split: the hold split lives in `write`, and the count piece logic belongs in `vt_write`.
