# Task BR1 report: branch-review fixes M1 and M3 (term), minors to KNOWN-GAPS

Branch `rx-br1` (worktree `D:/bai tap/22nd-rx-br1`), base gpui-port 769ca4d. Not pushed.
Status: M3 done and verified on Windows. M1 written and cross-checked; its Ghostty tests are NOT run (Mac).

## Commits

- 5a17cca `term: chunked search survives a taller resize between chunks (signed count deltas; BR1 M3)`
- 5b0246a `term: ghostty rows_scrolled stays live during a hold; shown_rows_scrolled pairs with the kept screen (BR1 M1)`
- 6968536 `term: ghostty hold tests spell ESC as \x1b (BR1 M1)`: my script wrote raw ESC bytes into
  the rewritten Ghostty tests in 5b0246a. This puts back the `\x1b` escapes. Behaviour is the same.
- a1aa5c6 `docs: branch-review minors as G31-G37; drop the stale undo-close scaffold line and the shim's unused _22_on=1 (BR1)`

## M3: the count can go down; chunked search assumed it never did (shared, TDD on Windows)

- Test `search::tests::alacritty::a_resize_that_lowers_the_count_between_chunks_keeps_older_matches`
  is in `search_conformance!`, so it runs on Ghostty too. It feeds 300 lines at 40x10 and searches
  in 10-row chunks. Before the third chunk it resizes to 30 rows. Then it checks two things: the
  count went down, and every match, moved to the count after the resize with `line_now`, reads
  `foo 0`..`foo 299`.
  - Red: only `foo 281`..`foo 299` were found. `wrapping_sub` made `pushed` about 1e9, so the
    search ended early.
  - Green after the fix.
- Fix (`crates/term/src/search.rs`): a new `rows_between(from, to) -> i32` computes the signed
  difference, clamped to ±`i32::MAX/2`. Both `pushed` and `delta` use it.

## M1: Ghostty `rows_scrolled` is live; `shown_rows_scrolled` pairs with the kept screen

Change:
- `TermEngine::shown_rows_scrolled()`: new trait method, default `rows_scrolled()`. The brief allows
  the new trait method. The trait is `pub(crate)`, so no wire or protocol change.
- `rows_scrolled` docs: always live; it pairs with `row`/`wraps`/`history_size`/`cursor_line`/
  `display_offset`.
- Ghostty:
  - `history::rows_scrolled` returns `count.rows`.
  - `history::shown_rows_scrolled` returns `count.held` while `render::holding`, else `count.rows`.
  - `GhosttyEngine` forwards both.
  - Docs updated in `history.rs` (module docs, `Count::held`, `hold_count`), `mod.rs`
    (`remember_released`) and `render.rs` (`holding`).
- alacritty and the test `FailingExport` use the default. Held bytes stay unparsed there, so live
  and shown are the same.

Note: the old `rows_scrolled` value is exactly the new `shown_rows_scrolled`. So the callers moved to
"shown" keep their old behaviour, and the callers left on `rows_scrolled` are the ones that now get
the live count.

### Caller by caller

| Caller | Count | Why |
|---|---|---|
| `Session::screen_counted` (`session/unix.rs`), `PortSession::screen_counted` (`port.rs`) → daemon `Registry::screen_counted` → `conn.rs send_screen` (`ScreenUpdate.scrolled`) | **shown** | It returns the snapshot, which is the kept screen during a hold. The client mirror's `scrolled_rows` must name that screen's rows (Backend docs: "the count the mirrored screen was taken at"). |
| `Session::scrolled_rows`, `PortSession::scrolled_rows` → `InProcessBackend::scrolled_rows` → `find.rs` `apply`/`track_output` | **shown** | The in-process twin of the mirror count. `apply` moves search hits into the coordinates of the screen being drawn (`screen()` = snapshot). `track_output` compares it with the shown screen's offset and hash. |
| `search_chunked_probe` `position` (`search.rs`) → `search_term_until` base | **live** | `copy_chunk` reads `row`/`wraps`/`history_size`, which are live during a hold. The find bar then turns the live base into the shown count (`apply`), and `scroll_to_since` turns it into the live count. Both are exact once the base matches its lines. |
| `search::viewport` → `OscTracking::apply` (prompt marks), `jump_prompt`, `prompt_lines` (tests) | **live** | It pairs the count with `history_size`, `display_offset` and `cursor_line`, which are all live. On Ghostty a mark inside a hold now lands on the live cursor's absolute row (M2 is left only on alacritty: G31). `jump_prompt` scrolls the live viewport. |
| `scroll_to_since` (`session/unix.rs`, `port.rs`) | **live** | `line_now(line, base, now)` aims `term.scroll_to`, which takes live lines. The base may be live (a search) or shown (a mirror count): either is right when it matches its line. |
| `state.rs` `FailingExport` (test wrapper) | default | alacritty only. |

### Tests (Ghostty: written and cross-checked, NOT run)

- `engine::ghostty::tests::shown_count_holds_still_during_a_synchronized_update` was
  `rows_scrolled_holds_still_during_a_synchronized_update`. It now checks
  `(shown_rows_scrolled, rows_scrolled)` at each step:
  - `(21,21)` before the hold;
  - `(21,31)`, then `(21,36)` during it, with `rows_scrolled == history_size == 36` (the review's
    "count 21 vs history 36");
  - `(36,36)` after `end_sync`;
  - `(38,41)` → `(41,41)`;
  - back-to-back frames `(45,47)` → `(47,47)`.
- `engine::ghostty::tests::hold_start_across_writes_keeps_screen_and_count_together`: the kept
  screen ("line 24") pairs with shown 24. Live is 31, equal to history 31.
- New `search::tests::{alacritty,ghostty}::a_search_during_a_hold_pairs_live_lines_with_the_live_count`.
  It feeds 30 lines, then writes `?2026h` and 15 more lines with the hold left open, and searches
  `foo`. It checks three things:
  - the base equals `rows_scrolled()`;
  - `history_size <= rows_scrolled`;
  - after `end_sync`, every match moved by `line_now` reads `foo 0`..`foo 29`.
- Expected results:
  - Alacritty passes here (it is unaffected).
  - Ghostty without the fix: red at `history_size <= rows_scrolled` (36 > 21), and the anchors would
    be 15 rows off.
  - Ghostty with the fix: expected green, not run.

## Docs and cleanups (a1aa5c6)

- `docs/handoff/KNOWN-GAPS.md` has a new subsection under Open gaps, "Minors left by the branch
  review":
  - G31: term M2. It extends G26 and notes that Ghostty is exact since BR1.
  - G32: term M4.
  - G33: core, the undo hint outlives its window.
  - G34: core, ⇧⌘T while a park is refused.
  - G35: gpui, the badge lags up to 10 s.
  - G36: gpui, ⌘. is stuck while CHANGES, the popover or a menu holds the keys.
  - G37: gpui, Activity rows show the spinner, not the pie.
  - Lines are checked at rx-br1. Some gpui lines differ slightly from the review's: `pump.rs:174`,
    `activity_view.rs:308-310`, `mod.rs:1002`.
- Daemon M1: I deleted `_22_on=1` from the Codex arm of `hook_block` (`crates/accounts/src/shim.rs`).
  I am sure it was unused:
  - the Codex arm never reads it;
  - the rest of the script after `{hooks}` never reads `_22_on`;
  - `git grep _22_on` finds only the Claude arm and the `_22_on=` init;
  - no test pins the shim text.
- `crates/core/src/workspace/undo_close.rs`: I dropped the stale "Scaffold (A0) … no-ops" doc line.
  The entry points are implemented (`poll_undo`, `undo_close`, `expire_undo`, …).
- Not done, because it was not in the brief: the stale `TODO(N2)` in `focus_history.rs:191` (review-core minor 3).

## Gate (Windows host)

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (target `22nd-targets/br1`): `Finished`, no warnings.
- `cargo test -p twenty2nd-term`:
  - `test result: ok. 194 passed; 0 failed; 1 ignored` (lib; the ignored one is the existing
    child-process `rows_scrolled_with_zero_scrollback`);
  - `test result: ok. 6 passed` (windows_session);
  - the other targets are 0/0.
- Ghostty cross-clippy:
  `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
  `Finished`, clean.
- Extra: `cargo clippy -p twenty2nd-accounts --all-targets --target aarch64-apple-darwin -- -D warnings`
  (mac-check dir): clean.
- gpui cross-clippy: not run, because app-gpui was not touched. The trait change is `pub(crate)`
  inside term.

## Run on the Mac

- Ghostty Gate (from the handoff), which covers:
  - `engine::ghostty::tests::shown_count_holds_still_during_a_synchronized_update`
  - `engine::ghostty::tests::hold_start_across_writes_keeps_screen_and_count_together`
  - `search::tests::ghostty::a_search_during_a_hold_pairs_live_lines_with_the_live_count`
  - `search::tests::ghostty::a_resize_that_lowers_the_count_between_chunks_keeps_older_matches`
  - the rest of `search::tests::ghostty::*`, `engine::conformance::ghostty::*` and
    `engine::ghostty::*`, to catch regressions from the live count
- Unix term tests (`cargo test -p twenty2nd-term` on macOS, both engines): the prompt-mark and
  `screen_counted` session tests in `session/unix.rs` and `search.rs`.
- `cargo test -p twenty2nd-accounts` (the shim text changed; Unix-only).
- `cargo test -p twenty2nd-daemon` (`screen_counted` now reads `shown_rows_scrolled`; the values
  are the same as before).
