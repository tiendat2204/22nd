# Task GE6 report: Ghostty history, rows-scrolled pin, search rows

**Status: written and cross-checked, NOT verified.** It was written on Windows. No Ghostty code ran here, and the task stays unverified until the Mac run below passes.
Branch `rx-ge6` (worktree `D:/bai tap/22nd-rx-ge6`), base `39d9200`. Commit `643e312` `term: ghostty history and rows-scrolled count via a tracked grid ref`. Not pushed.

## What I did
- **`engine/ghostty/history.rs`** (the GE6 stubs are now filled in):
  - `history_size` reads `DATA_SCROLLBACK_ROWS`.
  - `display_offset` reads `DATA_SCROLLBAR` and computes `total - len - offset`.
  - `scroll_display` uses `scroll_viewport` `DELTA` with the sign flipped, because the library counts up as negative.
  - `scroll_to` uses alacritty's centring rule and moves with `scroll_viewport` `ROW`, where row = history - wanted offset.
  - `wraps` and `row` take a per-cell `ghostty_terminal_grid_ref`, with tag `ACTIVE` for live rows and `HISTORY` for negative lines, so they ignore the viewport.
    - `row` reads `CELL_DATA_WIDE`, `CONTENT_TAG` and `CODEPOINT`.
    - It skips `SPACER_TAIL` and `SPACER_HEAD` cells. A blank cell becomes `' '`.
    - A grapheme cell is read with `ghostty_grid_ref_graphemes`: an 8-slot buffer first, then a heap buffer on `OUT_OF_SPACE`. The first code point gets `first: true`; the rest get `first: false`.
- **`rows_scrolled` (D3), `write_counted`:**
  - **Pieces.** Writes are parsed in pieces. Each alt-screen switch is its own piece (`AltSwitchSplit`, now `pub(crate)` in `alacritty.rs`). A write is also cut right before each `CSI ? 2026 h`, and right before the final byte of each `CSI 3 J`.
  - **Pins.** Before each piece on the primary screen, two tracked refs are pinned: `top` at active (0,0) and `bottom` at active (0, rows-1). Each is created once and then moved with `ghostty_tracked_grid_ref_set`.
  - **Measuring a piece.**
    - `top` still in `ACTIVE` gives 0.
    - `top` in `HISTORY` at row y gives `history - y`.
    - Otherwise `bottom` in `ACTIVE` at row y gives `rows-1-y`, and `bottom` in `HISTORY` gives `history - y + rows-1`.
    - If neither pin can tell, the piece counts as `history + rows` (D3's fallback) and the scroll epoch moves, at most once per piece.
  - **Zero scrollback.** Only `bottom` is read. I expect the library to erase the top row in place there, which leaves a pin on that row where it is.
  - **Resize.** A primary-screen resize moves the count by the cursor's row change, as alacritty does.
  - **Freeing.** The pins are freed in `Count::drop`, after the terminal. `grid_ref_tracked.h` explicitly allows that order.
- **Controller amendment (`scroll_epoch`).** The epoch moves on every pin loss that falls back to the estimate, and on each `CSI 3 J`; GE3 already moved it on RIS. A piece containing an RIS does not move it a second time, so GE3's `epoch == 1` test still holds.
- **Controller note (GE5 review), synchronized updates.**
  - While a hold is active, `rows_scrolled()` returns the count at the hold's start. Because writes are cut right before `CSI ? 2026 h`, that value is exact. After `end_sync` or the program's `2026l`, it returns the live count.
  - **Merge point for GE5:** `history::hold_begins(e, rows)`.
  - **Mismatch to fix when GE5 and GE6 merge:** GE5's held screen is the last snapshot taken outside a hold, which can be older than the hold's start, so the screen and the count do not quite pair.
  - **Fix:** take GE5's `released` screen in `hold_begins`, or have GE5 record `rows_scrolled` with its cached screen and set `count.held` from it.
  - The count starts at 0, so GE7's `restored +` term adds on top of it.
- **`engine/ghostty/mod.rs`:**
  - A new field `count: history::Count`.
  - `write` delegates to `history::write_counted`.
  - `resize` now calls `count_resize`.
  - `ClearScan::feed` is replaced by `scan`, which returns the offset just past the first `CSI 3 J`.
  - `SCROLLBACK_MAX_BYTES` is set to 0 when `scrollback_lines() == 0`. The line limit alone keeps up to a page of history, while bytes = 0 "disables scrollback" (terminal.h), as alacritty does.
  - Doc and SAFETY comments are updated.

## Tests
**Conformance (`engine/conformance.rs`).**
- GE6's group is un-ignored for Ghostty.
- History tests that also read `snapshot` now carry both attribute lists, so on this branch they stay `#[ignore = "GE5"]` and run once GE5 is merged:
  - `scroll_display_and_offset`
  - `scroll_to_centres_off_screen_line`
  - `resize_reflows_and_keeps_cursor_on_text`
  - `rows_scrolled_counts_rows_released_by_end_sync`
- New tests:
  - `rows_scrolled_counts_past_full_history`: a child process with scrollback 64 and 10,000 lines, a third of them styled and some wide. One write, 4093-byte writes and 7-byte writes must all give exactly 9991. Rows from the oldest kept row to the live screen must be where the count says, and the epoch must stay 0.
  - `rows_scrolled_with_zero_scrollback`: a child process with scrollback 0 (Review Focus 3).
  - `rows_scrolled_ignores_reverse_index_and_csi_3j`.
  - `rows_scrolled_exact_on_narrow_and_wide_screens`: sizes 2x3, 10x1, 80x24 and 300x50, 12,000 lines each, with the default scrollback.
  - `scroll_display_and_scroll_to_move_the_offset`: the same viewport checks without `snapshot`.
- `with_scrollback(path, lines, body)` is a child-process helper in the style of P3's.
- A new macro group `zero_scrollback:` was added. The alacritty instance uses it to carry `#[ignore = "alacritty does not count rows scrolled with no scrollback"]`; see Concerns.

**`search.rs`.**
- The engine-only tests now sit in `search_conformance!(name, EngineKind)`, instantiated for alacritty and, under the cfg, for Ghostty.
- Engine-fed forms of the PTY tests were added:
  - `finds_visible_and_case`
  - `finds_in_history_with_negative_lines_and_scrolls`
  - `scroll_to_since_aims_where_the_line_is_after_more_output`
  - `matches_across_soft_wrap`
  - `unicode_wide_and_combining`
  - **`caps_results_and_is_fast_on_big_history`**
  - `anchors_are_stable_once_scrollback_is_full`
- New: **`search_finds_text_after_cluster`** (Review Focus 5). It runs with mode 2027 on and off, checks the match columns and finds the cluster's rows again from history.
- `engine_viewport_keeps_absolute_rows_over_resizes` (unix) is now in the macro, so it checks Ghostty's resize counting on the Mac.
- The PTY session tests are unchanged and still run on alacritty sessions. Under GE9's gate line 3 they will run on Ghostty.

**Ghostty only (`engine/ghostty/tests.rs`):**
- `clear_scan_stops_right_after_each_clear`
- `rows_a_scrollback_clear_drops_in_the_same_write_are_counted`
- `rows_next_to_an_alt_screen_switch_are_counted` (includes a switch cut across writes)
- `row_reads_a_cluster_as_one_wide_cell_from_history`
- `rows_scrolled_holds_still_during_a_synchronized_update` (controller note)
- GE3's `drop_frees_after_callbacks` now also checks that the pins are freed: its 1000 engines write through `write_counted`, and the counting allocator must show 0 live blocks.

## Commands run here (Windows) and results
- `GHOSTTY_VT_PREFIX=…/ghostty-prefix cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
  - Before the implementation it failed to compile (`ClearScan::scan` was missing). That is the only red possible here; the runtime red is the `todo!()`s.
  - After the implementation: clean.
- The same command with `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty` (Ghostty Gate line 1 packages): clean.
- `cargo fmt --all -- --check`: OK.
- `cargo clippy --workspace --all-targets -- -D warnings` (host x86_64-pc-windows-msvc): clean.
- `cargo test -p twenty2nd-term`: lib 170 passed, 0 failed, 1 ignored (the alacritty zero-scrollback test). The other binaries pass: 1 and 6.

## Run on the Mac
Nothing below has run.
1. Ghostty Gate:
   - `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
   - `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
2. Main Gate per the dispatch rules: fmt, the 3 clippy lines, `cargo test --workspace --no-fail-fast`, light scheme, `check-standalone.sh`.
3. Tests that could not run here:
   - `engine::conformance::ghostty::`:
     - `rows_scrolled_counts_lines`
     - `alt_screen_rows_not_counted`
     - `wraps_and_row_skip_spacers`
     - `live_coordinates_ignore_the_viewport`
     - `rows_scrolled_counts_past_full_history`
     - `rows_scrolled_with_zero_scrollback`
     - `rows_scrolled_ignores_reverse_index_and_csi_3j`
     - `rows_scrolled_exact_on_narrow_and_wide_screens`
     - `scroll_display_and_scroll_to_move_the_offset`
     - after GE5 is merged: `scroll_display_and_offset`, `scroll_to_centres_off_screen_line`, `resize_reflows_and_keeps_cursor_on_text`, `rows_scrolled_counts_rows_released_by_end_sync`
   - `search::tests::ghostty::*` (all 17), especially `caps_results_and_is_fast_on_big_history`, `search_finds_text_after_cluster`, `anchors_are_stable_once_scrollback_is_full` and `engine_viewport_keeps_absolute_rows_over_resizes`.
   - `engine::ghostty::tests::`:
     - the 5 new tests listed under Tests
     - GE3's `scroll_epoch_moves_on_scrollback_clear`, `scroll_epoch_moves_on_full_reset_and_alt_screen_resize` and `drop_frees_after_callbacks`, which now go through `write_counted`
   - The unix-only alacritty tests in `search.rs` (PTY) and `engine_viewport_keeps_absolute_rows_over_resizes` (alacritty instance) are cfg(unix) and did not run on Windows.
4. When merging GE5 (merge order GE5 → GE6), expect a small conflict on the two adjacent lines of the Ghostty `engine_conformance!` call. Resolve it to `snapshot: [], history: []`. Then join the hold contract at `history::hold_begins`, as described above.

## Deviations
1. **Piece size.** D3 says `max(1, history_capacity_rows - rows_per_page)`, but rows per page is not exposed and varies with cols and styles.
   - Pieces are unbounded while history is more than a piece short of the line limit, because nothing can be trimmed yet.
   - After that, a piece is `max(rows-1, least history seen right after a trim / 2)`.
   - A second pin on the bottom row covers what the top pin cannot see.
2. **`rows_scrolled_with_zero_scrollback` is ignored for alacritty.** With no history, alacritty scrolls by rotating its ring of screen rows, which its pointer count cannot tell apart from a reverse index, so its count stays 0. This is an existing alacritty limitation and was not fixed here.
3. **Scrollback 0 sets max bytes to 0** in `configure` (mod.rs, GE3's code).
4. **Files outside GE6's list:**
   - `alacritty.rs`: `AltSwitchSplit` is now `pub(crate)`.
   - `search.rs`: test module only.
   - `conformance.rs`: GE6's tests plus the macro's new group.
   - `mod.rs`: see above.

## Risks I could not check here
- **Assumed library behaviour:**
  - Pins stay put when rows are pushed into scrollback (the page list grows).
  - Pins do not follow insert-line or delete-line moves inside scroll regions.
  - With no scrollback, the top row is erased in place, which moves the pins below it up one row.
  - Trimming happens only once history reaches the line limit.
  - Trimmed pins report `NO_VALUE`.
  - If any of these is wrong, the count tests fail, or `epoch == 0` fails if a pin is lost.
- **Zero scrollback with a scroll region whose top margin is above 0 but whose bottom is the last row:** if the library's delete-lines moves pins, the bottom pin over-counts.
- **Multi-row sequences** (`CSI n S`, ED 2's scroll-clear, more than `rows` rows in a few bytes) near the line limit can lose both pins. The count then falls back and the epoch moves.
- **Search speed:** each cell takes about 5 FFI calls through `grid_ref` with the `HISTORY` tag (O(pages) per lookup). `caps_results_and_is_fast_on_big_history` (under 500 ms in a debug build) is the test that settles this.
- **Synchronized updates:** during a hold, search, `scroll_to_since` and prompt marks read live rows but the frozen count. Matches found during a hold can be off by the held rows until it ends, which is at most 150 ms.
- **Alt-screen exit cut across writes** (`ESC[?10` then `49l…`): rows scrolled on the primary screen in that piece are not counted. alacritty has the same limit.
- **One-row screens with zero scrollback** cannot be counted.
