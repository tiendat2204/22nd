# Review of task BR1 (branch-review fixes term M1 and M3, minors to KNOWN-GAPS)

Diff: `git -C "D:/bai tap/22nd-rx-br1" diff gpui-port...rx-br1`, 4 commits:

- 5a17cca, M3
- 5b0246a, M1
- 6968536, the `\x1b` fix
- a1aa5c6, docs, the shim and undo_close

Read-only review; nothing in the worktree was changed.

## Commands run here

- `cargo test -p twenty2nd-term` in the worktree (target `22nd-targets/review-br1`, `CARGO_INCREMENTAL=0`).
  - Result: lib `194 passed; 0 failed; 1 ignored`, windows_session `6 passed`, the other targets 0/0 or 1/1.
- Ghostty cross-clippy (`--features ghostty --target aarch64-apple-darwin -D warnings`, shared `mac-check`): `Finished`, clean.
- M3 test proof, in a scratch `git archive rx-br1` copy outside the worktree (deleted afterwards):
  - Both `rows_between` uses put back to `now.wrapping_sub(..).min(i32::MAX/2)`: the test
    `search::tests::alacritty::a_resize_that_lowers_the_count_between_chunks_keeps_older_matches` **FAILED**. Only
    `foo 281`..`foo 299` were found, exactly as the report says.
  - Only `delta` put back (with `pushed` fixed): the test also **FAILED**. So the test pins both halves of the fix.

## M3: checked, correct

`rows_between(from, to)` gives `to - from` as a signed number, clamped to ±`i32::MAX/2` (`search.rs:297-300`). Lines
are live-relative, and negative lines are in history.

- **`pushed = now - prev`:**
  - Count went up by k (output): lines moved up, so `shift(r) = r - k`.
  - Count went down by k (a taller resize): `pushed = -k`, so `shift(r) = r + k`. The lines moved down.
  - Both directions are right.
- **`delta = now - first`:** the absolute row is `now + L_now = first + L_first`, so `L_first = L_now + (now - first)`.
  This is right for both signs.
- **First chunk:** `prev = 0` only meets `e == i32::MAX` and `cut == None`, so `shift` is never applied to anything.
- **`u64 as i64`:** fine, because counts never get near 2^63.
- **Clamping:** the clamp plus `saturating_sub` cannot overflow.
- **Ghostty:** the test runs on Ghostty too. Ghostty pulls rows back out of history on a taller resize, as
  `ghostty/state.rs` `imported_count_follows_resizes_as_alacritty` already shows (`steps[0].1 < 21`). So its
  `now < before` assert should hold on the Mac.

## M1: checked, contract and every caller consistent

The contract follows the rule "a line seen at L when the count was c is at L-(c'-c)":

- `rows_scrolled` is live. It goes with `row`, `wraps`, `history_size`, `cursor_line` and `display_offset`, and the
  library parses held bytes at once.
- `shown_rows_scrolled` goes with `snapshot`. It is held during a hold and live otherwise.
- Every value is used in the coordinates of the rows it was paired with.

Callers audited (all of `crates/{term,daemon,core,client,app,app-gpui}`):

| Caller | Count | Pairs with | OK |
|---|---|---|---|
| `Session::screen_counted` / `PortSession::screen_counted` → `Registry::screen_counted` → `conn.rs send_screen` (`ScreenUpdate.scrolled`) | shown | `snapshot()` (the held screen) | yes |
| `Session::scrolled_rows` / `PortSession::scrolled_rows` → `InProcessBackend::scrolled_rows` → `find.rs apply` / `track_output` | shown | `screen()` (the snapshot) | yes |
| client `DaemonClient::scrolled_rows` (the mirror's count) → the same `find.rs` | shown, via the wire | the mirrored screen | yes |
| `search_chunked_probe` `position` → `search_until` base → `SearchOutcome::Found` / `InProcessBackend::search_start` | live | `copy_chunk` (`row`, `wraps`, `history_size`), all live | yes |
| `search::viewport` → `OscTracking::apply` (marks), `jump_prompt`, `prompt_lines` | live | live history, offset and cursor | yes |
| `scroll_to_since` (`session/unix.rs:740`, `port.rs:332`) | live `now` | `term.scroll_to` (live lines) | yes |
| `state.rs:792` `FailingExport` | forwards `rows_scrolled` and uses the default `shown` | wraps alacritty only | yes (see Minor 1) |
| `app/src/find_bar.rs`, `app-gpui/tests/find.rs`, `core/src/daemon/link.rs` | mocks or pass-throughs of `Backend::scrolled_rows` | n/a | yes |

**Daemon search hits mapped onto the drawn (held) screen.** Take a hold whose live count is `c_l` and whose shown
count is `c_s < c_l`.

1. The daemon searches live rows with base `c_l`. The client's `apply` (`find.rs:345-354`) computes
   `ahead = c_l - c_s` and moves every hit to `L + (c_l - c_s)`. That is the rule applied with `c' = c_s`.
2. A line that was already in history or on screen before the hold therefore lands on its own row of the held
   screen.
3. `scroll_to_current` sends `(line, c_s)`. `scroll_to_since` turns that into `line - (c_l - c_s)`, which is the
   live line again.
4. When the hold ends, the mirror count jumps to `c_l`, and `track_output` rebases by `c_l - c_s`. Every hit is then
   exact on the released screen.

In-process works the same way. Before BR1 the base was the held count paired with live lines, which put every history
hit `c_l - c_s` rows off for good (until the next search). After BR1 the result is strictly better.

The only remaining imperfection is transient and acceptable. A hit on a row that the hold rewrote in place is drawn
over that row's old text on the held screen until the hold ends. That lasts at most the sync deadline, and it is
corrected on release. No fix is needed.

**alacritty is unchanged.** `shown_rows_scrolled` defaults to `rows_scrolled`, so every caller gets the same value as
before. `FailingExport` wraps alacritty.

**Ghostty test changes.**

- `shown_count_holds_still_during_a_synchronized_update` keeps every old (shown) value: 21, 21, 36, 38, 41, 45, 47.
  It adds the live value at each step, and `rows_scrolled == history_size == 36`.
- `hold_start_across_writes_keeps_screen_and_count_together` keeps 24 and the kept-screen text, and adds live 31.
- Nothing is weakened.
- The new `a_search_during_a_hold_pairs_live_lines_with_the_live_count` would be red on Ghostty without the fix:
  - `base == rows_scrolled` passes either way, because both would read held 21;
  - `history_size(36) <= rows_scrolled(21)` fails;
  - the `line_now` round trip would be 15 rows off.
- It passes on alacritty here.
- `conformance.rs:413` and the session hold tests (`session/mod.rs:855-920`) assert no count during a hold, so the live
  count does not break them.
- Cross-clippy confirms that all of it type-checks.

## Docs and small code changes

- **G31–G37:** all file:line references were checked at rx-br1.
  - `session/mod.rs:669-677`, `state.rs:552`.
  - `undo_close.rs:670`, `843-853`, `569-572`, `614-619`: the review's lines minus 2 for the dropped doc lines.
  - `shell/mod.rs:1199`, `850-857`, `1002`; `pump.rs:174`; `activity_view.rs:308-310`.
  - The descriptions match the review findings. G31's alacritty scenario is accurate (the batch is unparsed, so the
    mark is recorded one row above).
- **Shim (`accounts/src/shim.rs`):** safe.
  - Only the Claude arm reads `_22_on`, and the outer block initialises it.
  - The Codex `if` body still has its `set --`, so the shell stays valid.
  - No test pins the text, and `write_if_changed` rewrites the shim once.
- **`undo_close.rs`:** a doc-only deletion; safe.

## Findings

### Critical

None.

### Important

None.

### Minor

1. **The trait default for `shown_rows_scrolled` is easy to miss in a wrapper.**
   - Where: `crates/term/src/engine/mod.rs:119` with `crates/term/src/state.rs:752-794`.
   - Scenario: `FailingExport` forwards `rows_scrolled` but not `shown_rows_scrolled`. Someone later wraps a Ghostty
     engine in it, or in a similar test wrapper, to test `screen_counted`. That wrapper silently returns the live
     count with the held snapshot. Nothing does this today; `FailingExport` wraps alacritty.
   - Fix: forward `shown_rows_scrolled` in `FailingExport`. Optionally drop the trait default, so a wrapper must decide.
2. **G31 says "Ghostty is exact since BR1", but no test pins it.**
   - Where: `docs/handoff/KNOWN-GAPS.md:168`.
   - Scenario: a Ghostty prompt mark recorded inside a hold. The reasoning holds: `viewport` is all live, and the
     engine has parsed up to the mark. But no test covers it, so a regression would go unseen.
   - Fix: add a Ghostty `OscTracking`/session test that sends `?2026h`, a newline and `133;A` at the bottom row, and
     checks `prompt_lines`. Or mark the claim "by reading; untested" and put it on the Mac list.
3. **Core review minor 3 is only half handled.**
   - Where: `crates/core/src/workspace/focus_history.rs:191`.
   - What: the stale `TODO(N2)` is neither fixed nor logged. The new KNOWN-GAPS subsection says it collects the minors
     from `review-core`, but this one is missing.
   - Fix: add it as G38, or replace the block with `focus_session` and delete the TODO.
4. **Trivial.**
   - `ghostty/render.rs:147` `#[cfg_attr(not(test), allow(dead_code))]` is stale: `holding` is read outside tests. This
     was already so before BR1.
   - `KNOWN-GAPS.md:168` runs to 169 chars, while the lines next to it wrap near 115.
   - Optional to fix.

## Mac-run items (owed, as the report lists)

- The Ghostty gate, which covers the two renamed or changed `engine::ghostty::tests` and
  `search::tests::ghostty::{a_search_during_a_hold_pairs_live_lines_with_the_live_count,
  a_resize_that_lowers_the_count_between_chunks_keeps_older_matches}`.
- `cargo test -p twenty2nd-term` (unix session tests).
- `cargo test -p twenty2nd-accounts`.
- `cargo test -p twenty2nd-daemon`.

## Verdict

**Ready.** There are no Critical or Important findings. The Minors can follow; Minor 3 is a one-line KNOWN-GAPS entry.
The Ghostty half stays "written, cross-checked, NOT verified" until the Mac run.
