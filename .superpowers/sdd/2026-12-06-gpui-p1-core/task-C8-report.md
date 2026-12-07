# Task C8 report: core::launcher

Status: DONE. Branch gp-c8, one commit "core: launcher scoring, rows and key handling".

## What
- New `crates/core/src/launcher.rs`: Quick, Target, Pick, Outcome, Section (pub `title`), Entry, Input, Row, score, score_entry, command_entries, quick_entries (pub), rows, best, pick_of, WIDTH/PER_SECTION/QUICK_PENALTY, `LauncherKey`, `Launcher` (new(geom::Rect), query/set_query/selected/submenu_open, anchor, reveal_take, set_rects/popup/sub_rect, sub_selected, `key`).
- Extra model methods the drawing needs (beyond the brief): `sub_row`, `select`, `close_sub`, `set_sub_selected`, `rank` (re-rank on query change + clamp), `accept` (Enter), `pick_sub` (submenu click), `open_sub` (pub).
- `crates/app/src/launcher.rs`: `Launcher` is now a thin egui wrapper around `core::Launcher`; keeps field_id, caret_at_end, ui, sub_ui, caption, header, paint_row_bg, row_ui, footer; `pub use core::launcher::*` so workspace_view is untouched. Core Rects converted at the egui edge via ToCore/ToEgui. `PickerRow::detail_color` still converted with `c32` at the edge.
- `keys(ctx)` consumes egui keys in the original order and forwards each to `Launcher::key`. Both Down and Up in one frame: Down wins (as before), only one forwarded.
- Tests: 11 in-file tests moved 1:1 (same assertions); 5 new core tests (4 twins named as in launcher_tests: `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it`, plus arrows_wrap, right-at-caret-end/left-closes, enter/rerank). launcher_tests.rs untouched.

## Checks
clippy x3 (-D warnings) clean, fmt clean, check-standalone ok, `cargo test --workspace --no-fail-fast` 1630 passed / 8 ignored, `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` 467 passed.
Flake: first full run had `workspace_view::tests::delete_band_focuses_cancel` fail under load; passes alone and on rerun.

## Concerns
- The search field now edits a per-frame copy of the query (`set_query` on `changed()`); behaviour and IME tests (Telex commit) pass unchanged.
