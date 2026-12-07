# Task GE3 report: `GhosttyEngine` core

**Status:** DONE. Branch `ge3` (worktree `/Users/admin/WebstormProjects/22nd-ge3`), base `1d1ca43`, **plus a merge of GE4 `1381423`** (see Deviations 1). Commits: `fb2dc5b` (merge of GE4), `e6ffe76` `term: libghostty-vt engine core behind the ghostty feature (macOS)`. Not pushed.

## What I did
- `crates/term/Cargo.toml`: `ghostty = ["dep:twenty2nd-ghostty-vt-sys", "twenty2nd-ghostty-vt-sys/link"]`; the sys crate is an optional `cfg(target_os = "macos")` dependency. It is never in `default`.
- `crates/term/src/engine/ghostty/mod.rs` (cfg `all(feature = "ghostty", target_os = "macos")`):
  - `GhosttyEngine { t: GhosttyTerminal, fx: *mut Effects, clears: ClearScan }`. `new(size, sink) -> anyhow::Result<_>` and `raw()`. A test-only `with_allocator` takes a `'static` `GhosttyAllocator`.
  - Options at creation:
    - `SCROLLBACK_MAX_LINES = scrollback_lines()` and `SCROLLBACK_MAX_BYTES = usize::MAX`.
    - `COLOR_PALETTE` = `palette::indexed(0..=255)`, and `COLOR_FOREGROUND`/`BACKGROUND` = `DEFAULT_FG`/`DEFAULT_BG`.
    - Mode 2027 is left off.
  - Callbacks: `BELL` → `sink.bell()`; `TITLE_CHANGED` + `DATA_TITLE` → `sink.set_title(Some(..))`; `WRITE_PTY` → `sink.pty_write`; `RENDER_HOLD` → hold deadline = now + 150 ms (true) or none (false); `RESET` (RIS) → bumps the scroll epoch. The D2 OSC callbacks are unset.
  - Implemented here:
    - `kind`, `write` (`vt_write`), and `size` (`DATA_COLS`/`ROWS`).
    - `sync_deadline`, plus `end_sync`: it sets mode 2026 off with `OPT_MODE` and clears the hold itself, because `OPT_MODE` never fires the hold callback.
    - `resize`: `ghostty_terminal_resize(cols, rows, 1, 1)`.
    - `cursor_line` (`DATA_CURSOR_Y`), and `alt_screen` from `DATA_ACTIVE_SCREEN` (controller amendment).
    - `scroll_epoch` (see below).
  - FFI safety:
    - Callbacks never unwind into C: each runs inside `catch_unwind`. They take only shared references and `Cell`s, never call a mutating `ghostty_terminal_*`, and copy borrowed bytes at once.
    - Userdata is a `Box::into_raw` pointer, so `&mut self` never claims uniqueness over memory a callback reads. Drop calls `ghostty_terminal_free` first and then frees the box.
    - `unsafe impl Send` with a justification comment; no `Sync`.
    - The callback signatures are checked at compile time against the bindgen `Option<fn>` types.
- `render.rs`, `history.rs` and `state.rs` are stubs that `todo!("GE5/GE6/GE7: …")`, with the exact signatures for those tasks to fill.
- `engine/mod.rs`: `new_engine`'s `Ghostty` arm is cfg-split. `new_engine_makes_the_kind_asked_for` checks the ghostty engine when it is available.
- `engine/conformance.rs`: `engine_conformance!(name, make)` still works, and a second form takes `snapshot: [#[attr]..], history: [#[attr]..]` for whole groups. The ghostty instantiation (cfg) marks them `#[ignore = "GE5"]` / `#[ignore = "GE6"]`. I did not touch `test_sink`, which is GE4's edit.
- `.github/workflows/ci.yml`: the `ghostty` job's last two lines are now Ghostty Gate lines 1–2.
- `crates/ghostty-vt-sys/src/extra.rs`: no appends were needed.

### `scroll_epoch` (controller messages)
GE4 made it a required trait method, and GhosttyEngine implements it. Its counter is bumped by:
- **RIS**: the `OPT_RESET` callback.
- **Scrollback clear `CSI 3 J`**: no callback reports this, so `ClearScan`, a tiny byte scanner (ESC → `[` → params → final), finds it across write boundaries. C0 controls inside a CSI don't end it, CAN/SUB cancel it, and ESC restarts it. `CSI 2J`, `CSI J`, `CSI 13J`, `CSI ?3J` and `CSI 3K` do not bump.
- **Resize to a different size while the alternate screen is up**: the hidden primary screen reflows out of sight.
- **GE6's hook**: `GhosttyEngine::lose_count()` is there for GE6 to call when a pinned row is lost on trim. Its doc and the `scroll_epoch` doc name this.

## Conformance on Ghostty
| Test | Status |
|---|---|
| `title_bell_and_replies_reach_sink` | **runs, passes** |
| `write_then_snapshot_text_and_cursor`, `wide_cjk_has_spacer`, `sgr_colours_resolve`, `alt_screen_toggles_and_restores_primary`, `bracketed_paste_and_app_cursor_modes`, `sync_hold_sets_deadline_and_end_sync_releases` | `#[ignore = "GE5"]` (they read `snapshot`) |
| `rows_scrolled_counts_lines`, `alt_screen_rows_not_counted`, `scroll_display_and_offset`, `scroll_to_centres_off_screen_line`, `wraps_and_row_skip_spacers`, `resize_reflows_and_keeps_cursor_on_text`, `rows_scrolled_counts_rows_released_by_end_sync`, `live_coordinates_ignore_the_viewport` | `#[ignore = "GE6"]` (history, `rows_scrolled`, `wraps`/`row`, viewport; several also need GE5's snapshot, which merges before GE6) |

To un-ignore a group, GE5 or GE6 removes its attribute from the `engine_conformance!(ghostty, …)` call at the bottom of `conformance.rs`.

## Tests
- Ghostty-only tests (`engine/ghostty/tests.rs`, 11 in all):
  - `options_set_at_creation`: line limit; byte limit unlimited (the library reports `GHOSTTY_NO_VALUE` for unlimited); default fg/bg; all 256 palette entries; 2027 off.
  - `size_cursor_line_and_resize`: reflow moves the cursor up one row.
  - `alt_screen_reads_the_active_screen`: 1049 and 47.
  - `render_hold_sets_a_150ms_deadline_and_end_sync_clears_mode_2026`:
    - the deadline lies between before and after + 150 ms, and a repeated `2026h` keeps it;
    - after `end_sync`, the mode is off and the program's late `2026l` is harmless;
    - a resize ends the hold, and so does RIS.
  - `scroll_epoch_moves_on_full_reset_and_alt_screen_resize`.
  - `scroll_epoch_moves_on_scrollback_clear`.
  - `title_empty_title_and_replies` (DSR 5).
  - **`callbacks_never_reenter`**: a 300+ KiB single write with 2000 BELs and 100 DSR queries runs on a worker thread with a 30 s timeout as a deadlock guard. All 2000 bells and 100 replies are delivered.
  - **`drop_frees_after_callbacks`**: 1000 terminals on a counting `GhosttyAllocator` (alloc/free via `std::alloc`), each with title, bell, DSR and an active hold, then dropped. **Live blocks are 0 after every drop**. There are at least 1000 allocations, 1000 bells and 1000 replies, and the last title is `t999`.
  - `engine_is_send` and `bad_size_is_an_error_not_a_crash`.
- TDD:
  - Red: Ghostty Gate line 2 failed to compile (`GhosttyEngine` missing).
  - First green run: one test of mine was wrong (it expected `usize::MAX` back for max bytes, but the API reports `NO_VALUE` for unlimited), so I fixed the test.
  - The scrollback-clear test fails with the bump disabled and passes with it.
- **Ghostty Gate:**
  - Line 1 (clippy, sys+term+daemon, `--features twenty2nd-term/ghostty`, `-D warnings`): clean.
  - Line 2: 402 passed, 0 failed, 18 ignored. The 18 are the 14 GE5/GE6 conformance tests plus 4 that were already ignored elsewhere.
- **Main Gate** (default features): see "Gate results" below.

## Deviations
1. **I merged GE4 (`1381423`) into `ge3`.** The controller says GE4 merges first and asked for a real `scroll_epoch`, which exists only on GE4's trait. The merge was clean (GE4 is based on `404e00f`, an ancestor of `1d1ca43`). If GE4's fix round changes the trait (for example, making `scroll_epoch` required), the ge3 → gpui-port merge only has to take GE4's version: my impl already overrides it.
2. **Cell pixel size 1, not 0.** `terminal.h` does not document 0 as "unknown" for `ghostty_terminal_resize`, so I followed the brief's fallback and pass 1 (`CELL_PX`). I checked that neither 0 (a fresh terminal) nor 1 crashes on kitty graphics placements or XTWINOPS queries. A fresh terminal still reports 0 px until its first resize.
3. **Empty title.** `OSC 2;` emits `Title("")`, as alacritty does. RIS sends no title event, also as alacritty does (its `reset_state` clears the title silently).
4. `conformance.rs` was not in the brief's file list. It is where the ghostty instantiation and the ignore groups have to go.
5. `raw()` carries `#[cfg_attr(not(test), allow(dead_code))]` until GE5–GE7 use it.

## Concerns / notes for later tasks
- **Held output on Ghostty is parsed immediately**: the render hold is only a hint. A snapshot during a hold shows the held text, which the trait doc allows ("engine-defined"). The conformance test `sync_hold_sets_deadline_and_end_sync_releases` stays valid, because it reads only after `end_sync`.
- `end_sync` turns mode 2026 off without a callback. A program that keeps writing `2026h` later starts a fresh hold (tested).
- GE6: `write` is still a plain `vt_write` followed by `ClearScan`. When `history::write_counted` replaces the write, keep the `clears.feed` + `lose_count` call, and bump through `lose_count` when the pin dies. Rows that a primary-screen resize pushes or pulls are **not** counted yet (GE6, `rows_scrolled`).
- GE10: no `OPT_XTVERSION` or `OPT_DEVICE_ATTRIBUTES` is set (library defaults). Mode `2048h` produced no in-band size report in a probe, presumably because `OPT_SIZE` is unset.
- `ClearScan` ignores the 8-bit C1 CSI (0x9B). libghostty-vt in UTF-8 mode does not act on it either, as far as the headers say. This was not verified.

## Owner hand checks
None (Ghostty is not selectable for sessions until GE9).

## Gate results
- fmt check: OK.
- Clippy `--workspace --all-targets`, `--workspace` and `--workspace --target x86_64-pc-windows-msvc --all-targets`, all with `-D warnings`: clean. The default build needs no Zig or lib, and Windows is clean.
- `cargo test --workspace --no-fail-fast`:
  - The first run failed in crates I did not touch: `twenty2nd-design`, `twenty2nd-ui`, and doctests with "can't find crate for twenty2nd_proto/term". These are the shared-target path artefacts the rules describe. GE4's gate was running on the same target at the same time.
  - After the rules' touch, one rerun: **88/88 suites ok, 0 failed**.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - An earlier run before the `CSI 3 J` change had 1 failure under load. That code is egui and untouched.
- `check-standalone.sh`: ok.
- Ghostty Gate lines 1–2: clean, and 402 passed / 0 failed / 18 ignored.
