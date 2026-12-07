# Task C7 report: `core::terminal::find`

**Status:** DONE. Commit `22f88a1` "core: find model with explicit frame inputs" on `gp-c7` (base 1cad061), in /Users/admin/WebstormProjects/22nd-gp-c7. Not pushed or merged.

## What changed

- **New `crates/core/src/terminal/find.rs`** (`twenty2nd_core::terminal::find`):
  - The consts `DEBOUNCE = 0.15`, `MAX_WAIT = 1.0`, `CAP = 1000`, and `LOST_RETRY = 1.0`, `LOST_RETRIES = 5` (these two are now `pub`).
  - `Outcome`, `Inflight` (still private, since nothing outside reads it), and `FindBar` with every field and private method of the old one. The bodies are verbatim: `begin_search`, `apply`, `poll`, `rebase`, `step`, `anchor`, `query_stale`, `scroll_to_current`, `counter`.
  - The recent find fixes are kept byte for byte in `track_output`: the protocol-6 rows-scrolled counter (including a count that restarts lower), the `view_hash` re-search on an in-place rewrite while scrolled back with the counter unmoved, the fallback without the counter, and the lost-search retries (NaN stamp, `LOST_RETRIES`).
  - `track_focus(pass, focused)` and `track_output(user_input, backend, id, screen)` take explicit inputs.
  - `pub struct FindFrame { now, pass, focused, nav, close, user_input }` and `pub struct FindUpdate { outcome, repaint_after: Option<Duration> }`.
  - `pub fn update(&mut self, frame, backend, id, screen) -> FindUpdate`. The order is the old one: `track_focus`, return early on `close`, `track_output`, `poll`, `navigate`, NaN stamp, debounce. Both repaint requests (lost retry, debounce) go into `repaint_after` as the smaller of the two, which is what egui did with two `request_repaint_after` calls.
  - Public API: `new`, `on`, `matches`, `current`, `focus_field`, `terminal_clicked`, `terminal_has_keys`, `counter`, `query_mut`, `case_sensitive_mut`, `visible_only_mut`, `want_focus_take`, plus the free functions `counter_text`, `fingerprint`, `view_hash` (now `pub`), `Span`, `spans`, `search_screen`, `fold` (now `pub`).
- **`TerminalState` gets `pub find: Option<FindBar>`**, and `TerminalView` loses its own `find` field. Uses go through `self.state.find` so the borrows stay split.
- **`crates/app/src/find_bar.rs`** keeps:
  - The bar consts `BAR_W` … `COUNTER_W`.
  - `pub use twenty2nd_core::terminal::find::*`, so `find_bar::spans`, `Span` and `FindBar` still resolve.
  - A private `read_frame`, which runs the brief's order exactly: FindPrev/FindNext via `consume_view_key`; then, if the field has the keys, Shift+Enter, Enter, Escape; then `user_input` from what is left (the same `matches!` set, plus `smooth_scroll_delta`, plus `pointer.any_down()`); then pass and time.
  - The free functions `update(bar, ui, backend, id, screen, focused) -> Outcome` (calls `core.update`, then `request_repaint_after` when the result is `Some`) and `show(find, ui, pane, …)`.
  - These are free functions, not methods. An extension-trait `update` would be shadowed by the inherent `FindBar::update`, and app cannot add inherent methods to a core type.
  - Look, keys, IME and the counter are unchanged.

## API additions beyond the brief (needed by `show` / tests)

- `query()` and `case_sensitive()` (getters), `visible_only()`, `platform()`.
- `field_gained_focus()`: clears the terminal-typing flag the way the old `show` did.
- `found_nothing()`: matches empty and the searched query non-empty, for the faint counter colour.
- `navigate` is now `pub`, for the bar's ↑/↓ buttons.
- `output_rev_mut()`, only under `cfg(test)` / `test-util`, for two app frame tests that bump it.
- `query` and `case_sensitive` are now private fields. App tests changed mechanically: `.query` became `.query()`, `case_sensitive = true` became `*case_sensitive_mut() = true`, `output_rev += 1` became `*output_rev_mut() += 1`, and `bar.matches` / `bar.current` became `matches()` / `current()`. No assertion changed.

## Tests

- **Moved 1:1** (app → core, same names and assertions): `counter_text_forms`, `fallback_search_covers_the_visible_screen`, `spans_for_a_known_grid`, `scroll_reports_whether_it_moved`.
  - There are only 4 pure tests in today's find_bar. The brief's "~16" (fold, rebase, debounce) do not exist as pure tests on main.
- **Core twins** (same names, driving `FindFrame` sequences over a core copy of the `Probe` backend at 20 ms per frame), 21 in all:
  - output_while_scrolled_back…
  - enter_right_after_output… ×2
  - a_search_answer_ahead…
  - off_screen_output…
  - in_place_rewrite_while_scrolled_back…
  - a_counter_that_restarts_lower…
  - a_lost_search…
  - counter_follows_the_query
  - next_and_prev_wrap_around
  - matching_case…
  - escape_closes… (Outcome.close, no search)
  - search_is_debounced…
  - output_while_open…
  - navigating_scrolls…
  - counter_shows_an_ellipsis…
  - a_visible_only_backend…
  - continuous_output…
  - scrolling_does_not_search_again
  - the_current_match_stays…
  - a_pane_that_loses_the_keyboard… (`want_focus_take` across a pass gap and a focus loss)
- **New:**
  - `debounce_reports_repaint_after` (core): typed at 10.0, `repaint_after` is 0.15 s; at 10.1 it is 0.05 s with no search; at 10.2 the search runs and `repaint_after` is None.
  - `repaint_after_is_the_nearer_of_the_debounce_and_the_lost_retry` (core).
  - `consumed_keys_do_not_count_as_user_input` (app): Enter consumed for navigation gives nav `Some(true)` and `user_input` false; with the terminal holding the keys, the same Enter gives nav None and `user_input` true.
- **Mutation check:** disabling the `view_hash` in-place check fails `in_place_rewrite…`, and `max` in place of `min` fails the repaint test. Both were restored before committing.
- **TDD note:** the moved code was put in place before the new tests ran, so there was no separate red run of the new tests. The mutation runs stand in for the red step.
- `cargo test -p twenty2nd-core terminal::find`: 27 passed.
- `cargo test -p twenty2nd find_bar`: 34 passed. That is 31 `find_bar::tests` (34 − 4 moved + 1 new), plus `raster::crc…` and 2 terminal_view tests matching the filter. Before the change the filter matched 37. The brief's "33" did not match either count.
- The unix-only `highlights_stay_on_their_text_at_the_scrollback_cap` (real InProcessBackend, 5400 rows) stays in app only. It has no core twin, because it spawns a shell.

## Gate (all from the worktree, shared target, CARGO_INCREMENTAL=0, touch per R2)

1. clippy `--workspace --all-targets -D warnings`: clean
2. clippy `--workspace -D warnings`: clean
3. clippy `--workspace --target x86_64-pc-windows-msvc --all-targets -D warnings`: clean
4. `cargo fmt --all -- --check`: clean
5. `cargo test --workspace --no-fail-fast`: one failure, `twenty2nd-daemon --test detail::detail_follows_foreground_change` (detail.rs:177, a timing wait on `sleep` processes, code not touched). Rerun once: 5/5 passed. Everything else passed; app 474 passed, 3 ignored.
6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 474 passed, 3 ignored.
7. `cargo tree` egui/eframe/winit/epaint/gpui/unicode-properties check, for core and design: prints nothing.
8. `bash scripts/check-standalone.sh`: ok.
9. Test count (`cargo test --workspace -- --list | grep -c ': test$'`): **1639 before, 1663 after** (+27 core, −4 moved, +1 app).

## Concerns / notes for the controller

- **Existing behaviour, not changed (decision 2):** when a debounced `begin_search` gets `Lost` back in the same frame (a backend that answers synchronously), `lost_at` stays NaN with no repaint asked for on that frame. The retry clock starts only on the next frame from some other source. Today's egui code does the same. With the real daemon, `Lost` arrives on a later poll, which is stamped and repaints, so this is probably harmless. Flagged in case G7 wants to look.
- `crates/app/Cargo.toml` still lists `unicode-normalization`, which app no longer uses directly. The workspace allows unused deps, so it was left as is.
- G2 can draw highlights from `TerminalState.find` with `find.matches()`, `find.current()` and `terminal::find::spans(...)`. G7 drives `FindBar::update(FindFrame, …)` and uses `query_mut`, `case_sensitive_mut`, `want_focus_take`, `field_gained_focus`, `found_nothing`, `counter` and `navigate` for the bar.
