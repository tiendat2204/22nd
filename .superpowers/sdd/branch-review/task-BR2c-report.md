# Task BR2c report: G31 and G32 (term)

Branch `rx-br2c` (worktree `D:/bai tap/22nd-rx-br2c`), base a1aa5c6 (BR1 tip, merged into gpui-port as f555b10).
Not pushed. Fixed: **G31, G32**, plus the two BR1-review items the coordinator added.
Status: verified on Windows (alacritty). The Ghostty twins are written and cross-checked but NOT run (Mac).

## Commits

- 7536c9b `term: an alacritty adopt on the alternate screen seeds the count from the primary history (G32)`
- 52f9a63 `term: a prompt mark inside a ?2026 hold lands on the prompt's row on alacritty (G31)`

## G32: an alacritty adopt on the alternate screen started the count at 0

- Fix (`crates/term/src/state.rs`): `import_v1` now returns `(Term, title, primary history)`. The history value is
  `p.primary.history_size()`, read after the payload has been capped to our scrollback.
  `import_alacritty` seeds `AlacrittyEngine::from_term` with it, not with the active (alternate) grid's history.
  The other callers (tests, and `engine/alacritty.rs` `from_term_starts_the_count_at_the_restored_history`) now
  destructure three values. That test also checks that the returned value equals the restored grid's history.
- Test `state::tests::import_on_the_alt_screen_seeds_the_count_from_the_primary_history`:
  - Setup: 100 lines on a 20x5 screen, then `?1049h`, then export through the envelope, then `import`, then `?1049l`.
  - It checks that `history_size` equals the primary history (96) and that `rows_scrolled() >= history_size()`.
  - Red: `count 0 < history 96`. Green after the fix.
- BR1-review item 1: `FailingExport` (state.rs tests) now forwards `shown_rows_scrolled`. It also forwards the new
  `holds_unparsed`.

## G31: a prompt mark inside a `?2026` hold landed a row above the prompt on alacritty

- Cause: alacritty buffers held bytes unparsed, so `OscTracking::apply` read the cursor from before the hold.
- Fix:
  - `TermEngine::holds_unparsed()` is a new `pub(crate)` trait method. The default is `false`; alacritty returns
    `sync_deadline().is_some()`.
  - `PromptMarks::prompt_start(engine)` keeps the mark back (`held`) while the engine holds output unparsed.
    Otherwise it records the mark at the cursor, as before.
  - `PromptMarks::settle_held(engine)` records a kept-back mark at the cursor once the hold has ended.
  - `OscTracking` calls `settle_held` in two places: before each event, and in a new
    `Scan::written(engine)` hook. `parse_loop_with` calls that hook under the engine lock at three points: after each
    chunk, after a hold is released at its deadline, and after the final `end_sync` when output ends.
  - `clear()` (RIS) drops a kept-back mark.
- Ghostty: no queueing, so `holds_unparsed` stays at the default `false`. Since BR1, Ghostty parses held output at
  once, and its live `rows_scrolled`, `cursor_line` and `history_size` agree. So `viewport()` at the mark's offset is
  already the prompt's row. It is also more exact than recording at the hold's end, because it is right for
  multi-line prompts too.
- Known limit (alacritty only):
  - A kept-back mark is recorded at the cursor at the end of the read in which the hold ended, or at the next OSC
    event in that read.
  - A multi-line prompt drawn inside a hold is therefore marked on its last line.
  - If a later prompt follows in the same read, the kept-back mark is recorded on that prompt's row, and the later
    mark replaces it.
  - Being exact here would mean splitting writes at `?2026l`, which is a bigger change than this task asks for.
- Test seam: `Tracked`, `PromptMarks`, `OscTracking`, `search::Viewport` and `viewport` (and their imports) were
  `cfg(unix)`. They are now `cfg(any(unix, test))`, so the tracking builds in Windows tests. Windows non-test builds
  are unchanged.
  - Six existing session tests now also run on Windows and pass:
    - `events_apply_after_the_bytes_before_them`
    - `parse_loop_counts_scrolled_through_engine`
    - `feature_query_queues_only_the_fixed_reply`
    - `prompt_marks_redraw_reset_and_alt_screen`
    - `prompt_ring_caps_and_jump_math`
    - `tracked_gen_counts_changes_only`
  - `replies_are_bounded_while_the_writer_is_stuck` stays `cfg(unix)` because it uses `Parts.replies`.
- Tests: the new `prompt_hold_conformance!(name, kind)` in `session/mod.rs` tests runs on alacritty here, and on
  Ghostty under `cfg(all(feature = "ghostty", target_os = "macos"))`. This is BR1-review item 2. Each test runs the
  real `parse_loop_with` + `OscTracking` on its own thread, on a 20x5 engine whose cursor is after "line 9" on the
  bottom row.
  - `a_prompt_redrawn_inside_a_hold_is_marked_on_its_row`:
    - The output is `?2026h \r\n 133;A $ ?2026l`.
    - It runs three ways: whole, with the hold cut across reads, and with the `l` in its own read.
    - It checks that the mark is `(line 4, "$")` and that line 3 is "line 9".
    - It then sends one more prompt and checks that the marks are `[(2,"$"), (4,"$")]`.
  - `a_prompt_inside_a_hold_that_times_out_is_marked_on_its_row`:
    - The hold is never ended in the output, and the sender stays connected, so only the deadline can release it.
    - The test waits until the hold is released and the mark exists, then checks that the mark is `(4, "$")`.
  - Red, before the fix: `[(3, "line 9")]` against `[(4, "$")]` in both tests. After the fix I checked red again by
    making alacritty's `holds_unparsed` return `false` for a moment: both tests failed the same way, then I put it back.
  - Green after the fix.
- `engine/replies_tests.rs` (Mac): its corpus has no prompt inside a hold. Its tracked-state comparison resets `marks`
  (and so `held`) first, so the result does not change.

## Gate (Windows host, target `D:/bai tap/22nd-targets/br2c`)

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no warnings.
- `cargo test -p twenty2nd-term`:
  - lib: `test result: ok. 203 passed; 0 failed; 1 ignored`. That is 194 before, +1 G32, +2 G31, +6 session tests
    newly on Windows.
  - windows_session: `test result: ok. 6 passed`.
  - The other targets: `test result: ok. 1 passed` and `0 passed`.
- Ghostty cross-clippy: `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
  `Finished`, clean.
- Extra: the same command without `--features ghostty` (the macOS alacritty build): clean.
- app-gpui was not touched. The trait change is `pub(crate)` inside term.

## Run on the Mac

- `session::tests::ghostty::a_prompt_redrawn_inside_a_hold_is_marked_on_its_row`
- `session::tests::ghostty::a_prompt_inside_a_hold_that_times_out_is_marked_on_its_row`
- The Ghostty gate from the handoff, to catch regressions: `engine::replies_tests::*` and `engine::conformance::ghostty::*`.
- `cargo test -p twenty2nd-term` on macOS, both engines. This covers the Unix session prompt-mark tests in
  `session/unix.rs` (`prompt_marks_*`, resize and alt-screen marks) and `replies_are_bounded_while_the_writer_is_stuck`.

## Fix round 1 (review `task-BR2c-review.md`, Minors 1 and 2)

Commit 15f6578 `term: a held prompt mark settles where the hold ends, not after output in the same read (G31, fix round 1)`.

### Minor 1: settle at the hold's end (fix 1(a))

- `parse_loop_with` now writes each span through the new `write_split`, both the span before each event and the tail of
  the read.
  - While `engine.holds_unparsed()`, `write_split` cuts the span just after the first exact `ESC[?2026l`, writes up to
    that point, calls `scan.written(engine)`, and then goes on with the rest.
  - That byte sequence is the only one that ends a hold in vte 0.15 (`advance_sync_csi` matches it exactly). So a kept
    mark now settles at the cursor as the hold left it, before any output that follows in the same read, such as
    type-ahead or command output.
- Ghostty: `holds_unparsed` is always `false`, so nothing changes there.
- Windows (PreScan): only the extra cut at the ESU, which `written` ignores (no-op). Alacritty's parse is the same
  either way.
- `holds_unparsed` is now called on every platform, so its `allow(dead_code)` is gone.

### Minor 2: the three untested flush paths

All of these are new cases in `prompt_hold_conformance!`, so they run on alacritty here and on Ghostty on the Mac.

| Test | What it checks |
|---|---|
| `output_after_the_hold_in_the_same_read_leaves_the_mark_on_the_prompt` | `H A $ L ls\r\nout1\r\nout2\r\n` and `H A $ B L ls\r\n C out1\r\nout2\r\n` (one read each) give `(1,"$ ls")`. Two held frames in one read give `[(0,"$ ls"),(4,"$")]`. **Red before the fix:** `[(4,"")]`. |
| `two_prompts_in_one_hold` | `H A $\r\n A $ L`. Ghostty gives `[(3,"$"),(4,"$")]`. alacritty gives `[(4,"$")]` and the test pins that limit. |
| `a_hold_open_when_the_output_ends_keeps_the_mark` | `H A $`, then the output ends, gives `[(4,"$")]`. This is the flush in the Disconnected arm. |
| `a_reset_inside_the_hold_drops_the_kept_mark` | `H A $ ESC c L` gives `[]`. This is `held = false` in `clear`. |
| `a_hold_ended_across_reads_settles_at_the_next_event` | `H A $ ESC[?20` and then `26l B ls\r\nout1\r\nout2\r\n` give `(1,"$ ls")`. This is `settle_held` in `apply`. The ESU cut across reads is not split, so the next event is where the mark settles. |

Mutation check:
- Where it ran: a scratch `git archive` copy of 15f6578 in the session scratchpad, with target `22nd-targets/br2c-mut`.
  Both were deleted afterwards.
- Each mutation was applied on its own, and then `session::tests::alacritty` ran.
- Unmutated: 7/7 pass. Each mutation fails exactly its test:

| Mutation | Failing test |
|---|---|
| no `written` on exit | `a_hold_open_when_the_output_ends_keeps_the_mark` |
| no `settle_held` in `apply` | `a_hold_ended_across_reads_settles_at_the_next_event` |
| no `held = false` in `clear` | `a_reset_inside_the_hold_drops_the_kept_mark` |
| no `written` at the split | `output_after_the_hold_in_the_same_read_leaves_the_mark_on_the_prompt` |

### Gate (fix round 1)

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, clean.
- `cargo test -p twenty2nd-term`:
  - lib: `test result: ok. 208 passed; 0 failed; 1 ignored` (+5 new tests);
  - windows_session: `ok. 6 passed`;
  - the others: 1/1 or 0/0.
- Ghostty cross-clippy (`--features ghostty --target aarch64-apple-darwin`, `mac-check`): clean. The macOS build
  without ghostty: clean.

### Limits left for G31 (alacritty only; Ghostty is exact)

- **Two prompts inside one hold:** only the last is marked. alacritty has parsed neither prompt when the second
  arrives. Fixing it would mean ending the hold at a held mark (`end_sync`). Inside one read that is invisible, but a
  frame cut across reads would tear, so it was not done.
- **A multi-line prompt drawn inside a hold:** it is marked on its last line, because that is where the cursor is when
  the hold ends.
- **A hold not ended by the exact `ESC[?2026l` within one span:** this covers an ESU cut across reads, the deadline,
  a full buffer, and the session exiting. The mark settles at the next OSC event in that read, or at the end of the
  read. Output between the hold's real end and that point moves it below the prompt.
- **A prompt followed by `?1049h` in the same hold:** the hold ends on the alternate screen, so the mark is dropped.

### Run on the Mac (added)

`session::tests::ghostty::{output_after_the_hold_in_the_same_read_leaves_the_mark_on_the_prompt, two_prompts_in_one_hold, a_hold_open_when_the_output_ends_keeps_the_mark, a_reset_inside_the_hold_drops_the_kept_mark, a_hold_ended_across_reads_settles_at_the_next_event}`
