# Task P3 report: prompt marks and jump in the terminal

**Status:** DONE. Worktree `/Users/admin/WebstormProjects/22nd-rx-p3`, branch `rx-p3` (base a86a29d; HEAD was 3784412, which contains it). Commit `4ddcb25` (`term: OSC 133 prompt marks and jumps`). Files: `crates/term/src/search.rs`, `crates/term/src/session/{mod.rs, unix.rs}`. Not pushed.

## What was done

- **`search.rs` (engine-specific helpers, `cfg(unix)`):**
  - `Viewport { scrolled, history, offset, cursor }` holds plain absolute-row numbers. It has `oldest()`, `top()` and `offset_for(row)`, plus `line_of(row)` (test only).
  - `viewport(term, scrolled)` returns `None` on the alternate screen.
  - `scroll_to_offset(term, offset)`.
  - These are the only places that read alacritty. P3 touches the engine only for the cursor line, the history size and the display offset, and for setting the display offset, so the TermEngine migration only has to port these two fns.
- **`session/mod.rs`:**
  - `MAX_PROMPTS = 1000`.
  - `PromptMarks` is a `VecDeque<u64>` of absolute rows (`scrolled_rows` + cursor line), kept ascending. It stores no engine data.
    - `record(row, oldest)` first pops any marks at or below `row`, which handles a redrawn prompt or a screen cleared without scrolling. It then pushes `row`, caps the ring at 1000 (dropping the oldest) and trims.
    - `trim(oldest)` drops marks that have left the scrollback.
    - `clear()`.
    - `jump(&Viewport, dir) -> Option<offset>`.
  - `Tracked` gains `marks`. RIS (`ScanEvent::Reset`) clears them.
  - `OscTracking::apply` records the cursor row on `Shell(PromptStart)`, using S6's event-at-offset hook. By that point the Term has parsed exactly up to the mark. Nothing is recorded on the alternate screen.
  - Lock order stays term → tracked.
- **`session/unix.rs`:**
  - `Session::jump_prompt(dir)` locks the term, builds the viewport, trims the marks, computes the jump and scrolls. It returns true only when the viewport moved.
  - The test-only accessor `prompt_lines()` returns the marks as live-relative lines.

**Jump semantics (Ghostty-like):**
- **Previous:** the latest mark above the viewport's top whose target offset moves the view.
- **Next:** the first mark below the top. If that mark is on the live screen, the view returns to offset 0.
- **No jump:** `dir == 0`, the alternate screen, or no such mark all return false.

## Tests

All 10 tests matching the brief's filter `cargo test -p twenty2nd-term prompt` pass (6 new, plus 4 that already matched the filter).

- **Brief tests,** in `unix.rs` `tests::prompt`, run in a real PTY with `/bin/sh`, `printf` and `seq`:
  - `prompt_marks_survive_scrolling`: lines [-129, -28, 23], then [-140, -39, 12] after 11 more rows.
  - `jump_prev_then_next`: the top row text is checked after each jump.
  - `no_marks_returns_false`.
  - `marks_trimmed_with_scrollback`: re-execs the test binary with `TWENTY2ND_SCROLLBACK_LINES=64`. The child asserts `history_size == 64`, P1 dropped, P2 still jumpable, and the parent requires "1 passed".
- **Red first:** with the stub, `prompt_marks_survive_scrolling` failed.
- **Extra tests in `mod.rs`,** with no PTY:
  - `prompt_marks_redraw_reset_and_alt_screen`.
  - `prompt_ring_caps_and_jump_math`: the 1000 cap, trim, prev/next between marks, oldest-row clamp, dir 0.

**Main Gate:**
- fmt passed.
- All three clippy runs passed with `-D warnings`, including Windows msvc all-targets.
- `cargo test --workspace --no-fail-fast`: 86 result lines, 2112 passed, 1 failed. The failure was egui `accounts_screen_tests::popover_keeps_keys_from_the_terminal_and_idles` ("repaint after 0ns"), a timing flake in code I did not touch; it passed on rerun.
- `TWENTY2ND_SCHEME=light -p twenty2nd`: 423 passed.
- check-standalone passed.
- `git diff a86a29d -- crates/app crates/ui` is empty.
- The app-gpui gate was not run: app-gpui is not touched and no core API changed.

## Deviations

- **"-1 from the live screen goes to the latest prompt above the cursor":** a prompt still on the live screen cannot be scrolled to the top, so going back from the live screen skips on-screen marks and goes to the latest mark above the screen's top. Taking the brief literally would return false, or loop, whenever the previous prompt is still visible.
- The 4 brief tests sit in a `prompt` submodule so the brief's `prompt` filter selects them all.
- Trimming happens when a mark is recorded and when the session jumps. The ring is bounded at 1000 regardless.

## Concerns

- **Resize reflow** is not counted in `scrolled_rows`, the same limitation S6's search anchors have. After a width change that rewraps history, marks can be off by the reflow difference until new prompts are recorded. Not fixed: it would need engine support, or clearing marks on resize.
- **Synchronized updates:** a mark that arrives inside CSI ?2026 sees the cursor before the buffered update is applied. S6 already flagged this. zsh does not wrap its prompt in a sync update.
- **`CSI 3J`** (erase scrollback) trims marks lazily, at the next record or jump, through `oldest()`. This is correct, just deferred.
- **Takeover:** marks are not handed over, per the plan. They rebuild from the next prompts.
- `jump_prompt` does not wake anyone. P4 must broadcast `Dirty` when it returns true, which is in its brief.

## Owner hand checks

- In a gpui build with P4 and R7 merged, in zsh with marks on (S3): run a few commands with long output, then:
  - Press ⌘↑ repeatedly. Each earlier prompt should land at the top, and the presses should stop at the oldest prompt still in the scrollback.
  - Press ⌘↓. It should walk forward, and the last press should return to the live screen.
  - Run `printf '\ec'`. Afterwards ⌘↑ should do nothing.
  - Inside vim (the alternate screen), ⌘↑ should do nothing.

## Fix round 1

I merged `gpui-port` first, which already contained `4ddcb25`; the merge was clean and brought in P4. The fixes are in commit `733e224` (`term: count resizes and alt-screen switches in scrolled rows; enable P4 jump tests`).

1. **Important: resizes now update the rows-scrolled count.**
   - The new `search::resize_counted(term, scrolled, dims)` is used by `Session::resize` on Unix, and by `PortSession::resize` so Windows behaves the same. It runs under the term lock.
   - It does not wrap the resize in `count_scrolled` as suggested. A width change reflows the rows and moves their storage, so the row-pointer tracking could miscount badly.
   - Instead it uses alacritty's own bookkeeping. A height shrink pushes `cursor.line + 1 − rows` rows into history and moves the cursor up by that many. A grow pulls `min(history, Δ)` rows back and moves the cursor down by that many. So `scrolled += line_before − line_after` (saturating), and the cursor keeps its absolute row. For a pure height change this equals "count the pushed rows, subtract the pulled ones".
   - Documented drift, left for the Ghostty migration:
     - A width rewrap shifts history rows above the cursor's row.
     - A resize while the alternate screen is up changes the primary screen's history, which cannot be seen because alacritty does not expose that grid.
   - New tests:
     - `prompt::resize_shrink_then_jump`: 24 → 10 rows; marks at [-143, -42, 9]; jumps land on P2, P1, P2.
     - `prompt::resize_grow_then_jump`: 24 → 40 rows; marks at [-113, -12, 39]. Before the fix, P1 was deleted.
     - `prompt::repeated_resizes_do_not_drift`: 5 rounds of 10 / 37 / 3 / 24 rows.
     - `prompt::resize_and_resent_mark_keep_earlier_marks`: shrink to 5 rows, then the shell redraws its prompt with a fresh 133;A.
     - `search::resize_keeps_absolute_rows`: a pure Term test; an absolute row keeps its text across 8 resizes.
   - Four of the five failed before the fix. `repeated_resizes_do_not_drift` passed even before it, because its size changes cancel out.
   - **This also fixes S6's search anchors** (`search_until` base, `scroll_to_since`), which were off by the rows a resize moved.
2. **Minor: rows scrolled next to an alternate-screen switch are now counted.**
   - `advance_counted` now cuts its input around each `CSI ? 47 / 1047 / 1049 h|l` (the `AltSwitchSplit` iterator) as well as at piece size. Rows scrolled on the primary screen in the same read as a switch are therefore counted.
   - A switch whose bytes are split across two reads is still missed, as before. This is documented.
   - Tests:
     - `rows_scrolled_next_to_an_alt_screen_switch_are_counted`: a `cat` of 30 lines, then `?1049h`, in one read gives 25. Leaving the alt screen and printing 10 more lines in one read gives 35, equal to `history_size`. Before the fix it gave 0.
     - `alt_switch_split_cuts_around_screen_switches_only`.
3. **P4's two tests are un-ignored and pass:** `in_process_jump_prompt_moves_to_the_prompt_above` (client) and `jump_prompt_moves_viewport_end_to_end` (daemon).

**Gate:**
- fmt passed.
- All three clippy runs passed with `-D warnings`, including Windows msvc all-targets.
- `cargo test --workspace --no-fail-fast`: 85 result lines, 2173 passed, 0 failed.
- Light scheme: 423 passed.
- check-standalone passed.
- `git diff a86a29d -- crates/app crates/ui` is empty.
- The app-gpui gate was not run: app-gpui is not touched and no core API changed.

The concerns section above is updated as follows: the resize concern now covers only width rewrap and resizes on the alternate screen, both documented on `resize_counted`.

## Fix round 2

Commit `0b8a8b1` (`term: count alt-screen resizes on leaving; drop marks when unmeasurable`) on rx-p3.

- **Resizes while the alternate screen is up are now counted.**
  - The new `search::ScrollCount` replaces the bare `AtomicU64` behind `scrolled`. It derefs to the count, so the readers are unchanged. Besides the count it holds:
    - the scrollback cap;
    - an `AltStay { entry, resized, shrunk }`;
    - a `lost` epoch.
  - Every update happens under the term lock.
  - `count_scrolled` watches the mode flip; the switch is its own piece since round 1:
    - On entering the alt screen, it records the primary history size.
    - `resize_counted` on the alt screen only notes `resized` and how many rows the height shrank.
    - On leaving, if there was a resize, it adds `history_now − history_at_entry` to the count.
  - The change is not measurable if the history may have hit the cap (`entry + shrunk ≥ cap`, or history at the cap on leaving), or if entry was never seen (for example a session restored onto the alt screen). Then the count still takes the delta as a best effort, and the `lost` epoch is bumped.
  - `Viewport` carries `lost`. `PromptMarks::{record, trim}` now take the `Viewport` and clear all marks when the epoch changed, so the marks are cleared rather than left on the wrong rows.
  - An alt-screen session with no resize never touches the epoch, even with full scrollback.
  - The resize doc now names width rewrap as the only remaining drift.
- **Tests:**
  - `prompt::alt_screen_shrink_then_exit_then_jump`: 24 → 10 rows inside the alt screen; marks at [-143, -42, 9]; jumps reach P2, then P1.
  - `prompt::alt_screen_grow_then_exit_then_jump`: 24 → 40 rows; marks at [-113, -12, 39].
  - `prompt::alt_screen_resize_with_full_scrollback_clears_marks`: a child process with scrollback 64; no marks are left and the jump returns false.
  - `prompt::alt_screen_without_resize_keeps_marks`: scrollback 64, alt screen in and out with no resize; the marks are kept.
  - Pure Term tests: `search::resize_on_the_alt_screen_is_counted_on_leaving` (rows 3 / 10 / 1 / 40; absolute rows keep their text) and `resize_on_the_alt_screen_at_the_cap_is_lost`.
  - The child-process helper is now shared: `with_scrollback_64(name, body)`.
  - Red check: with the leave-side accounting stubbed out, 5 of these tests failed.
- **Gate:**
  - fmt passed.
  - All three clippy runs passed with `-D warnings`, including Windows msvc all-targets.
  - `cargo test --workspace --no-fail-fast`: 86 result lines, 2179 passed, 0 failed.
  - Light scheme: 423 passed.
  - check-standalone passed.
  - `git diff a86a29d -- crates/app crates/ui` is empty.
- **Files:** `search.rs`, `session/{mod.rs, unix.rs}`, and `port.rs`, where only the type of `scrolled` changed.
