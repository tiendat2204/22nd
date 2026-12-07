# Task GE4 report: sessions, search and port over `Box<dyn TermEngine>`

**Status:** DONE. Branch `ge4` (worktree `/Users/admin/WebstormProjects/22nd-ge4`), base `404e00f`.
**Commit:** `1381423` `term: sessions, search and port run on TermEngine; rows-scrolled count owned by the engine` (not pushed).

## What I did
- `session/mod.rs`: `Parts.term: Arc<Mutex<Box<dyn TermEngine>>>`; `Parts::new`'s closure returns `(Box<dyn TermEngine>, Option<String>)`. `Scan::apply(&mut self, event, engine: &dyn TermEngine)`. `parse_loop_with(chunks, term, wakeup, scan)`: no `scrolled`, no parser of its own; it calls `engine.write` per event piece, reads `sync_deadline()` under the lock and calls `end_sync()` on timeout or disconnect. **Hold contract:** when a hold is still active after a chunk, the wakeup is skipped. It runs after `end_sync` at the deadline, or after the chunk that ends the hold. `OscTracking` prompt marks use `search::viewport(engine)`, built from the trait's `alt_screen`, `rows_scrolled`, `cursor_line`, `history_size`, `display_offset` and `scroll_epoch`. The `EventListener` impl and `Dims` moved to `engine/alacritty.rs`.
- `session/unix.rs`, `port.rs`: the `scrolled: Arc<ScrollCount>` field is gone. `scrolled_rows`, `screen_counted`, `scroll_to_since`, `history_size`, `scroll_to`, `resize`, `screen`, `scroll` and `jump_prompt` go through the engine under its lock. Spawn and blank adopt use `new_engine(EngineKind::Alacritty, …)`. Restore uses the new `state::import_engine`. Freeze uses `engine.export_within` / `export_whole`. New `Session::engine()` / `PortSession::engine() -> EngineKind`.
- `search.rs`: `copy_chunk` runs over `wraps`/`row`; `search_term` / `search_term_until(&Mutex<Box<dyn TermEngine>>, query, opts, cancelled)` take their base from `rows_scrolled()` (a `SharedEngine` alias); the private `Raw` is gone (uses `engine::Raw`). `viewport(&dyn TermEngine)` and `scroll_to_offset(&mut dyn TermEngine, …)` stay here. `line_now` stays. `ScrollCount`, `advance_counted`, `AltSwitchSplit`, `resize_counted`, `count_scrolled`, `top_row`, the pointer-tracking count (renamed `scrolled_since`) and `scroll_term_to` moved to `engine/alacritty.rs`, along with their 6 tests (`viewport` there is a test-only helper over a bare `Term`).
- `screen.rs`: `snapshot` and `resolve` moved to `engine/alacritty.rs`. `palette`, `default_color` and the types stay. `default_color` names alacritty's `NamedColor` indices by number; the new test `default_color_indices_are_alacrittys` pins them.
- `state.rs`: v1 bodies unchanged; uses `engine::alacritty::{term_config, Dims}`; new `import_engine(bytes, sink) -> (Box<dyn TermEngine>, title)` = `import` + `AlacrittyEngine::from_term(term, history)` (the count starts at the restored history, as before).
- `lib.rs`: `term_config` moved to `engine/alacritty.rs`; `pub use engine::EngineKind`.
- `engine/mod.rs`: `#![allow(dead_code)]` removed; see deviation 1.
- `engine/conformance.rs`: `test_sink()` builds its `Parts` with `new_engine`.
- Grep check: `grep -rn alacritty_terminal crates/term/src | grep -v 'engine/alacritty.rs\|state.rs'` finds only comments, the tag string and the Cargo.lock test in `engine/mod.rs`. There are no imports.

## Tests
- Red: `parse_loop_counts_scrolled_through_engine` did not compile (no `rows_scrolled` on `Term`). Green: == 177.
- New: `wakeup_waits_for_a_held_update_to_end` (chunks `a`, `?2026h b`, `c`, `?2026l d`: 3 wakeups, none held, the second shows `abcd`); `wakeup_runs_when_a_hold_times_out` (an unterminated hold wakes once after ≥100 ms, not held, screen shows the held text). With the skip removed, both fail; with it in place, both pass.
- Term lib: 199 before → 203 after (+1 brief test, +2 hold tests, +1 colour-index pin). The other term binaries are unchanged (api_parity 1, contract 5, handoff 18, session 23). Every P3/P4/S6 test is green: prompt marks, jump, resize/alt-screen counting and the search anchors.
- Main Gate: fmt check OK; clippy `--workspace --all-targets`, `--workspace`, `--workspace --target x86_64-pc-windows-msvc --all-targets` clean with `-D warnings`; `cargo test --workspace --no-fail-fast` green (86 binaries, 0 failures, no flakes this run); `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` green (423); `check-standalone.sh` ok.
- app-gpui gate: `cargo fmt --check` OK, `cargo clippy --all-targets -- -D warnings` clean, `cargo test` green (all binaries, 0 failures).

## Deviations
1. **`TermEngine::scroll_epoch(&self) -> u64` (provided method, default 0)** added to the trait. P3's `Viewport.lost` (marks are dropped when the count's `lost` epoch moves) needs it, and the Shared names have no equivalent. AlacrittyEngine returns `ScrollCount::lost()`. It is a default method, so GE3's ghostty impl does not break. Ghostty can override it if it ever loses count. Plan Shared names should list it.
2. `#[cfg_attr(not(unix), allow(dead_code))]` on the trait methods used only by Unix prompt marks / handoff (`alt_screen`, `cursor_line`, `display_offset`, `scroll_epoch`, `export_*`) and on `ScrollCount::lost`. Without them, Windows clippy fails.
3. `tests/api_parity.rs` (not in the file list) gains `Session::engine`, keeping the cross-platform signature check complete.
4. `Session::search` (no base) now shifts between chunks by `rows_scrolled` instead of `history_size`. That is more exact once the scrollback is full. The results are otherwise the same.
5. `CursorAt` test scan reads the cursor column via `engine.snapshot().cursor.0` (the trait has no cursor column).
6. The search tests' `feed()` builds an alacritty engine with `term_config()` (5000 rows) instead of `Config::default()` (10000). All fixtures fit.

## Concerns / notes
- `scrolled_rows()` now takes the engine lock (was an atomic). Nothing calls it from an event hook, which runs under that lock, and the hook contract already forbids calling back.
- GE3 merge points: `engine/mod.rs` (trait gets `scroll_epoch` and the cfg_attrs; `#![allow(dead_code)]` removed) and `engine/alacritty.rs` (much larger now). GE3 works in `engine/ghostty*`, so conflicts should be small.
- `EngineKind` is now public API (`twenty2nd_term::EngineKind`).

## Owner hand checks
- With a TUI that uses synchronized updates (e.g. Claude Code, or `nvim` with `termsync`), check that redraws show no tearing and no extra latency. Frames now wait for the end of the hold, up to 150 ms.

## Fix round 1
**Commit:** `bf9649a` (after `git merge gpui-port` → `070c59e`, a clean merge that brought in G4, G7, G9 and GE1).
1. **Back-to-back sync frames stalled wakeups (Important).** `parse_loop_with` now skips the wakeup only when one and the same hold was active at the start and the end of the chunk (`before.is_some() && deadline == before`). A changed deadline means a frame was released (ESU…BSU in one chunk; each BSU moves the deadline), so it wakes. A chunk that opens a hold also wakes: the alacritty snapshot then shows the pre-hold screen, not held bytes. Safety net: `MAX_HELD_WAKEUP` = 150 ms, so it wakes anyway when the last wakeup is that old. The timeout branch wakes as before.
   - New test `back_to_back_sync_frames_keep_waking` sends `BSU f0`, then 29× `ESU BSU f{i}`, and asserts that every released frame f0..f28 is shown in order. It fails with the old rule ("skip while held") and passes now. `wakeup_waits_for_a_held_update_to_end` and `wakeup_runs_when_a_hold_times_out` were updated: the hold-opening chunk wakes too, showing the pre-hold screen with `held = true`.
2. The chunk-end deadline is carried into the next iteration. The engine is locked for it only once before the loop, and again after `end_sync`.
3. `TermEngine::scroll_epoch()` is now required (no default) and has been added to the plan's Shared names. The hook docs (`Session` / `PortSession::set_event_hook`) now say not to call anything that reads the engine (`screen`, `scrolled_rows`, …).
4. New `search::tests::engine_viewport_keeps_absolute_rows_over_resizes`: `search::viewport(&dyn TermEngine)` over an alacritty engine. It covers resizes 3/10/2/6/40/6/1/6 (the cursor's absolute row and the text at absolute row 11 are kept) and checks that the alt screen gives `None`.
5. Optional items, both done: `default_color` (with its `NamedColor` branch) moved whole into `engine/alacritty.rs`, so screen.rs keeps only the types and the palette and the colour-index pin test is gone. `Session` / `PortSession` store `engine: EngineKind` at build time, so `engine()` takes no lock.

Tests: term lib 204 (203 + 2 new − 1 dropped pin test). Gates: fmt OK; 3 clippy lines (incl. Windows) clean; workspace tests: 87 ok, one target (`twenty2nd-usage --test service`) "never executed" because the pruner deleted its binary; after a touch + rerun it shows 18 passed; light 423 ok; check-standalone ok; app-gpui fmt/clippy/test green.
