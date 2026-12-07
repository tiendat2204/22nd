# Task GE2 report: `TermEngine` trait and `AlacrittyEngine` (not wired)

**Status:** DONE. Branch `ge2` (worktree `/Users/admin/WebstormProjects/22nd-ge2`), base `4b09aca`.
**Commit:** `abbe064 term: TermEngine trait and alacritty backend (not yet wired)` (not pushed).

## What I did
- `crates/term/src/engine/mod.rs`: `EngineKind` (`tag()`, `available()`), `Raw`, `TermEngine` trait (exact Shared-names signatures), `new_engine` (Ghostty → `Err("this build has no libghostty-vt 1.0.2 snapshot v1 engine")` until GE3). Module-level `#![allow(dead_code)]` until GE4.
- `crates/term/src/engine/alacritty.rs`: `AlacrittyEngine { term, parser: Processor<StdSyncHandler>, scrolled: AtomicU64, piece }` with `new(size, sink)` and `from_term(term, history_rows)`. `write` → `search::advance_counted` with piece `scrollback_lines().clamp(64, 4096)`; `end_sync` → `search::count_scrolled(.., stop_sync)` (no-op without a hold); `scroll_to` → `search::scroll_term_to`; `snapshot` → `screen::snapshot`; `export_*` → `state::export_*`. `wraps`/`row` are the per-row loop of `copy_chunk` (duplicated here; GE4 deletes the search.rs copy), bounds-checked (out of range: `false` / nothing appended).
- `crates/term/src/engine/conformance.rs`: `engine_conformance!(name, make)` with all 13 listed tests, instantiated as `engine_conformance!(alacritty, ...)` → `engine::conformance::alacritty::*`. Helpers: `test_sink()` (builds a real `EventProxy` via `session::Parts::new`, hooks events), `probe()` (per-thread: replies, title, events of the last sink), `text()`, `lines()`.
- `session/mod.rs`: only `EventProxy::{bell, set_title, pty_write}`; the `EventListener` impl now calls them (behaviour unchanged).
- `lib.rs`: `mod engine;` only.

## Tests
- Red: `cargo test -p twenty2nd-term engine::` failed to compile (no `alacritty` module). Green: 18 engine tests (13 conformance + 2 in mod.rs + 3 alacritty-specific: `from_term_starts_the_count_at_the_restored_history`, `export_whole_respects_the_cap`, `colour_queries_reply_through_the_sink`).
- Term lib: 176 passed (158 before + 18). All other term test binaries green.
- Main Gate: fmt check OK; clippy `--workspace --all-targets`, `--workspace`, `--workspace --target x86_64-pc-windows-msvc --all-targets` all clean with `-D warnings`; `cargo test --workspace --no-fail-fast` green except one known-style flake `daemon park::tests::seventeenth_park_kills_oldest` (`alive(job_pid)`, code not touched; passed on rerun); `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` green; `check-standalone.sh` ok.
- Extra: `cargo clippy -p twenty2nd-term --features ghostty --all-targets -- -D warnings` clean.

## Deviations
- **`crates/term/Cargo.toml`: added `[features] ghostty = []`.** Not in the brief's file list, but `EngineKind::available()` uses `cfg!(feature = "ghostty")`, and an undeclared feature trips `unexpected_cfgs` under `-D warnings`. GE3 extends it to pull in the sys crate. Never in `default`.
- Two test expectations fixed during green (my first draft was wrong, not the engine): entering 1049 keeps the cursor column (test now homes with `CSI H` before writing), and `scroll_to(3)` from the top of history centres live line 3 (offset 2), per `scroll_term_to`'s rule.
- `title_bell_and_replies_reach_sink` checks both `CSI 2;3H CSI 6n` → `"\x1b[2;3R"` and home → `"\x1b[1;1R"`.

## Concerns / notes for later tasks
- `EngineKind::Alacritty.tag()` is a literal equal to the private `state::ALACRITTY`; nothing ties them yet (state.rs is GE7's). GE7 should make one use the other.
- `Raw` exists twice until GE4 (private one in search.rs, `pub(crate)` one in engine).
- `test_sink`'s probe is thread-local, "last sink made wins": a test that builds two engines must call `probe()` right after the one it watches.
- Session/mod.rs touch is limited to the `EventProxy` impl blocks, so it should merge cleanly with Rex P3.

## Owner hand checks
None (no runtime behaviour change; engine not wired).

## Fix round 1
**Commit:** `abbfd38`.
1. `TermEngine::alt_screen(&self) -> bool` added (alacritty: `TermMode::ALT_SCREEN`); asserted in `alt_screen_toggles_and_restores_primary`. Plan Shared names updated on this branch (`fn alt_screen(&self) -> bool;  // P3 search::viewport; Ghostty: DATA_ACTIVE_SCREEN`).
2. "Held output is not shown yet" moved out of conformance into alacritty-only `held_output_is_not_parsed_until_released`. Trait doc on `sync_deadline` states: what a snapshot shows during a hold is engine-defined; clients never see a held screen because the session skips the wakeup during a hold and runs it after `end_sync` (GE4).
3. `engine::tests::alacritty_tag_names_the_version_in_cargo_lock` (same check as state.rs); comment now says both are pinned by tests.
4. New conformance tests: `live_coordinates_ignore_the_viewport` (`row`/`wraps`/`cursor_line` identical before and after `scroll_display(5)`, including a wrapped history row) and `rows_scrolled_counts_rows_released_by_end_sync` (30 lines held on 10 rows → 21 after `end_sync`). `rows_scrolled` doc: kept by `write` and `end_sync`; resize is not counted, the session adjusts for it.

Tests: engine 22 (was 18), term lib 180. Main Gate green (fmt, 3 clippy lines, workspace tests with no failures this run, light scheme, check-standalone).
