# Review of task BR2c (G31, G32 in crates/term)

Diff: `git -C "D:/bai tap/22nd-rx-br2c" diff rx-br1...rx-br2c`, 2 commits:

- 7536c9b, G32: an alacritty adopt on the alternate screen seeds the count from the primary history
- 52f9a63, G31: a prompt mark inside a `?2026` hold lands on the prompt's row on alacritty

Read-only review. Nothing in the worktree was changed. The probes and mutations below ran in a scratch
`git archive rx-br2c` copy, which was deleted afterwards.

## Commands run here

- `cargo test -p twenty2nd-term` in the worktree at 52f9a63 (target `22nd-targets/review-br2c`, `CARGO_INCREMENTAL=0`).
  - lib: `203 passed; 0 failed; 1 ignored`.
  - windows_session: `6 passed`.
  - The other targets: 0/0 or 1/1.
- `cargo clippy -p twenty2nd-term -- -D warnings`. This is the Windows lib build without tests. Result: clean.
- Ghostty cross-clippy (`--all-targets --features ghostty --target aarch64-apple-darwin -D warnings`, shared
  `mac-check`): `Finished`, clean.
- Mutations: one at a time, each running the 5 relevant tests. The results are below, under "Tests".
- Probes: a scratch alacritty test sent eight hold scenarios through `parse_loop_with` + `OscTracking`.
  - It ran once with the fix.
  - It ran once with alacritty's `holds_unparsed` forced to `false`. That is exactly the old behaviour: the mark is
    recorded at once.
  - The results are in the table under G31.

## G32: checked, correct

- **Callers.** `import_v1` is `pub(crate)`. A grep of `crates/` finds these callers:
  - `import_alacritty`;
  - six state tests, which destructure three values or use `.err()`;
  - `engine/alacritty.rs:663`.

  All of them compile on both hosts. No other crate can see it.
- **Value.** `history` is read from `p.primary` after `update_history(config.scrolling_history)` (`state.rs:518-519`).
  So it is the capped size the restored primary grid really has.
  - Nothing after that changes the primary history. The grid is moved in, `swap_alt` runs, and the mode replay only
    sets modes; none of them scroll.
  - **Not on the alternate screen:** `p.primary` is the active grid. The value is the same as the old
    `term.grid().history_size()`, and `from_term_starts_the_count_at_the_restored_history` asserts this.
  - **On the alternate screen:** the value is the hidden primary's history. After `?1049l` the count equals
    `history_size`, the same as Ghostty.
  - **Alternate-screen resize after an adopt.** `AltStay.entry` is `None` after an import. If a resize happens on the
    alternate screen, `left_alt` bumps `lost` and adds nothing. That was already true before; the only difference is
    that the base is now right.
- **State written by main.** The payload format is unchanged; only a return value was added. `v1_bytes_still_import`
  and the envelope tests pass.

## G31: checked; the fix is right, with one documented limit (Minor 1)

- **`holds_unparsed()`.**
  - On alacritty it is `sync_deadline().is_some()`. While the parser has a sync timeout set, it buffers bytes
    unparsed. The same condition already drives `end_sync`.
  - On Ghostty it is the default, `false`. That is right because the library parses held bytes at once, and since BR1
    `viewport` (live count, history and cursor) matches them.
  - `FailingExport` forwards it.
- **Flush paths:**
  - A hold that ends in the output: `written` runs after each chunk's last write (`session/mod.rs:435`).
  - A hold that ends at its deadline: the Timeout arm calls `end_sync`, then `written` (`:448-449`). The engine lock
    covers both, so the test's poll cannot see the deadline gone before the mark exists.
  - The output stops and the session exits: the Disconnected arm runs `end_sync`, then `written` (`:453-457`). The
    probe "disconnected-in-hold" gives `[(4,"$")]`.
  - A resize during a hold: alacritty's `resize` does not end the hold. The kept mark settles when the hold ends, at
    the cursor after the resize. `resize_counted` keeps that cursor's absolute row true.
  - RIS during a hold: the scanner's `Reset` reaches `Tracked::apply`, and `marks.clear()` drops `held` (`:548-551`).
    The probe "ris-in-hold" gives `[]`, the same as before.
  - Lock order stays engine before tracked.
- **Epoch.** `settle_held` records through `record(&view)`, which takes the view at settle time. `trim` first adopts
  that view's `lost` epoch. So the mark is always in the coordinates of the count it is stored with. A mark cannot
  attach to an older epoch, and none leaks: `held` is one bool, cleared on settle, on RIS and on the alternate screen
  (`viewport` is `None` there, so the mark is dropped).
- **Ghostty tests.**
  - With the cursor after "line 9" on row 4, `?2026h\r\n` scrolls one row and `133;A` lands at column 0 on row 4.
    Ghostty records at once from the live count and cursor, so `(4,"$")` is right in every cut. `[(2,"$"),(4,"$")]` is
    right after `\r\nout\r\n`.
  - In the timeout test the loop condition (`sync_deadline().is_some() || no marks`) holds until Ghostty's 150 ms
    `SYNC_TIMEOUT`, which is well under 5 s.
  - These tests pin BR1-M1 (they would fail with a held count: the mark would come out at line 3). They are not
    red/green for this task. That is as BR1-review Minor 2 asked.
  - They type-check under the cross-clippy and are on the Mac list.

Probe results (alacritty, 20x5, cursor after "line 9" on the bottom row; `H` = `?2026h\r\n`, `L` = `?2026l`, `A` =
`133;A`). Each row is one read unless noted.

| Scenario | Before (mark at once) | After (BR2c) | Exact |
|---|---|---|---|
| `H A $ L` (the G31 case) | `(3,"line 9")` | `(4,"$")` | `(4,"$")` |
| a prompt just above, then `H A $ L` (two reads) | `[(3,"$ x")]`: the new prompt is lost | `[(3,"$ x"),(4,"$")]` | same as after |
| `H A $` then EOF | `(3,"line 9")` | `(4,"$")` | `(4,"$")` |
| `H A $ ESC c L` | `[]` | `[]` | `[]` |
| `H A $ L \r\n A $` | `[(2,"line 9"),(4,"$")]` | `[(4,"$")]` | `[(3,"$"),(4,"$")]` |
| `H A $ \r\n A $ L` (two prompts, one hold) | `[(2,"line 9")]` | `[(4,"$")]` | `[(3,"$"),(4,"$")]` |
| `H A $ 133;B L ls\r\n 133;C out1\r\nout2\r\n` | `(0,"line 9")` | `(2,"out1")` | `(1,"$ ls")` |
| `H A $ L ls\r\nout1\r\nout2\r\n` | `(0,"line 9")` | `(4,"")` | `(1,"$ ls")` |
| `H A $ ?1049h L`, then `?1049l` | `(4,"$")` | `[]` | `(4,"$")` |

- **"Lost if another prompt follows in the same read": acceptable, not a regression.**
  - Before, the first mark was always a row too high.
  - In the most common case (a prompt right below the last one), the old mark landed on the previous prompt's row.
    `record` then dropped that row, so one of the two marks was lost there too.
  - After the fix, the common single-hold case is exact, and the old "lost new prompt" case is fixed.

## Findings

### Critical

None.

### Important

None.

### Minor

1. **A kept mark can land several rows below the prompt when output follows the hold's end in the same read.**
   - Where:
     - `crates/term/src/session/mod.rs:511-519` (`settle_held`);
     - its callers `:711` (the next event) and `:727-729` (end of the read);
     - the write loop `:428-435`.
   - Scenario:
     - The user types ahead while a command runs. The shell draws its prompt in a `?2026` hold, then at once reads the
       pending `ls`, echoes it and runs it.
     - The PTY reader is behind, so `…?2026l ls\r\n133;C out1\r\nout2\r\n` arrives in one read.
     - The mark settles at the next event (133;C) or at the end of the read. That puts it on `out1` or on the empty
       row below the output (probe rows 7 and 8). The prompt was at `(1,"$ ls")`.
     - Before, the error was always one row above. Now it can be N rows below and land on an output line.
     - `jump_prompt` then puts command output at the top. The next prompt does not drop the mark, because the next
       prompt is below it.
   - Related: two prompts in one hold keep only the last (`prompt_start` overwrites `held`, `:498-505`), and a prompt
     followed by `?1049h` in the same hold is dropped.
   - These need type-ahead or unusual output, and the common case is now exact. So this is Minor, and it is a
     trade-off, not a regression. But the report's "known limit" undersells it: it says "recorded at the cursor at the
     end of the read" without saying that this can be below the prompt, on another line.
   - Fix (pick one):
     - (a) Small and exact for every uncut ESU. In the chunk arm of `parse_loop_with`, while `engine.holds_unparsed()`,
       find `b"\x1b[?2026l"` in the span about to be written. Write up to its end, call `scan.written(engine)`, then
       write the rest. Do the same for each span before an event. This settles the mark at the hold's end, which fixes
       every row of the table except a multi-line prompt (marked on its last line) and an ESU cut across reads
       (which falls back to the current behaviour). It is about 10 lines and changes nothing on Ghostty or Windows,
       because `holds_unparsed` is false there.
     - (b) Keep the code and have the controller extend G31's KNOWN-GAPS entry when moving it. The entry should say
       "a held mark settles at the end of the read or the next OSC event; output after the hold's end in that read
       (type-ahead) puts it below the prompt; two prompts in one hold keep the last".

2. **Three of the new flush paths are untested. Mutations survive.**
   - Where:
     - `session/mod.rs:457` (`written` in the Disconnected arm);
     - `:711` (`settle_held` in `apply`);
     - `:550` (`held = false` in `clear`).
   - Each of these was deleted in turn, and all 5 relevant tests still passed. The probes show the behaviour is right
     today, but a refactor could drop any of them silently:
     - Without `:457`, a hold open at EOF loses its mark.
     - Without `:550`, `H A $ ESC c L` leaves a bogus mark at the post-RIS cursor.
   - Fix: add cases to `prompt_hold_conformance!`:
     - `H A $` then drop the sender before the deadline: expect `[(4,"$")]`.
     - `H A $ ESC c L`: expect no marks.
     - `H A $ L 133;C` followed by more output in the same read, for `:711`: expect the mark at the 133;C cursor, not
       at the end of the read. Or, if fix 1(a) is taken, expect `(4,"$")`.

   These cases are valid on both engines.

The other mutations were caught:

- Seeding from the active grid: the G32 test fails.
- alacritty `holds_unparsed` set to `false`: both G31 tests fail.
- No `written` after a chunk: the redraw test fails.
- No `written` at the deadline: the timeout test fails with "no mark" after 5 s.

## The cfg widening: checked, no effect on the egui/Windows binary

- **What the diff changes:**
  - It changes only `cfg(unix)` to `cfg(any(unix, test))` on `Tracked`, `PromptMarks`, `OscTracking`,
    `MAX_SESSION_NOTICES`, `MAX_PROMPTS`, `search::Viewport`/`viewport` and their imports.
  - It drops `cfg(unix)` on test-only items inside `mod tests`.
  - `cfg(test)` is set only when term's own unit tests are built. So every dependent crate (app, core, daemon,
    client) and the Windows binary compile exactly the items they compiled before.
- **Code that does reach Windows non-test builds:**
  - The `Scan::written` default no-op, called from `parse_loop_with`. `port.rs:246` uses it through `PreScan`, which
    keeps the default.
  - The Disconnected arm is restructured to call `written`. It does the same lock, then `end_sync`, then drop.
  - The trait method `holds_unparsed`, which is dead on Windows non-test and has `allow(dead_code)`.

  Behaviour is identical. Lib clippy on Windows is clean.
- **The six newly running tests:**
  - `events_apply_after_the_bytes_before_them`
  - `parse_loop_counts_scrolled_through_engine`
  - `feature_query_queues_only_the_fixed_reply`
  - `prompt_marks_redraw_reset_and_alt_screen`
  - `prompt_ring_caps_and_jump_math`
  - `tracked_gen_counts_changes_only`

  They are pure in-process tests: `Parts::new` with an alacritty engine, or plain structs. They use no PTY, no
  process and no `Parts.replies`. They are platform-neutral and legitimate, and they pass here.
  `replies_are_bounded_while_the_writer_is_stuck` correctly stays `cfg(unix)`.
- **Side effects:** the one Windows-only test side effect is two more threaded tests (`prompt_hold_conformance`). The
  timeout one sleeps about 150 ms. Both are bounded at 5 s.

## Mac-run items (owed, as the report lists)

- `session::tests::ghostty::{a_prompt_redrawn_inside_a_hold_is_marked_on_its_row,
  a_prompt_inside_a_hold_that_times_out_is_marked_on_its_row}`.
- The Ghostty gate: `engine::replies_tests::*`, `engine::conformance::ghostty::*`.
- `cargo test -p twenty2nd-term` on macOS (both engines; unix session prompt-mark tests).

## Verdict

**Ready.** There are no Critical or Important findings, so nothing blocks. G32 is exact. G31 fixes the reported case
and the worse old case where the new prompt was lost, and it flushes on every path. Minor 1 should be either fixed
with the small ESU split in 1(a) or written into G31's entry when the controller moves it. Minor 2 is a test-only
follow-up. The Ghostty half stays "written, cross-checked, NOT verified" until the Mac run.

## Re-review round 1 (commit 15f6578)

Diff: `git -C "D:/bai tap/22nd-rx-br2c" diff 52f9a63..15f6578`. It touches `session/mod.rs` and `engine/mod.rs`:

- the new `write_split`;
- five new `prompt_hold_conformance!` tests;
- the `allow(dead_code)` on `holds_unparsed` is dropped.

Read-only review. The probes ran in a scratch `git archive 15f6578` copy, which was deleted afterwards.

### Commands run here

- `cargo test -p twenty2nd-term` in the worktree at 15f6578 (target `review-br2c`, `CARGO_INCREMENTAL=0`), after
  `cargo clean -p twenty2nd-term` (see the note below).
  - lib: `208 passed; 0 failed; 1 ignored`.
  - windows_session: `6 passed`.
  - The other targets: 1/1 or 0/0.
- `cargo clippy -p twenty2nd-term --all-targets -- -D warnings` (host): clean.
- Ghostty cross-clippy (`--all-targets --features ghostty --target aarch64-apple-darwin -D warnings`, `mac-check`):
  clean. It ran after `cargo clean -p twenty2nd-term --target aarch64-apple-darwin`, so the term crate was really
  re-checked.
- Note on the clean: a `git archive` copy keeps commit-time mtimes. A shared target dir can therefore treat a scratch
  build as fresh for the worktree, or the other way round. My first worktree run after the scratch build reused the
  probe binary (209 tests). So I cleaned term and reran: the 208 above is the worktree's own build.
- Mutation: with `scan.written(engine)` removed from `write_split`, `output_after_the_hold_in_the_same_read_leaves_the_mark_on_the_prompt`
  fails, and the other 6 alacritty hold tests pass. That matches the report's mutation table, which I did not rerun in
  full.

### The split (`session/mod.rs:470-487`, called at `:430` and `:434`)

- **Mis-splits: none relative to alacritty.** vte 0.15 ends a hold by matching raw bytes in its sync buffer
  (`ansi.rs` `advance_sync_csi`: `memchr` for ESC, then exactly `ESC[?2026l`). It has no state-machine context, and it
  says it allows only that exact form.
  - So an ESU inside an OSC or DCS payload ends vte's hold at exactly the byte where `write_split` cuts.
  - `?2026;1l`, `?1;2026l` and C1 `CSI` end neither the hold nor the split. The hold then runs to its deadline.
  - `write_split` matches the same 8 bytes, and only while `holds_unparsed()`. Its cut is therefore always the first
    point at which vte, fed byte by byte, would end the hold. A cut inside an OSC payload only means `written`/settle
    runs mid-OSC. That is harmless, because the cursor does not move inside an OSC, and vte itself ended the hold
    there.
- **Same parse result.** vte's `advance_sync` buffers the whole write. It scans backwards for the last ESU, with any
  later BSU, and parses up to that BSU or to the end. Cutting after the first ESU parses the same bytes through the
  same state machine, and a later BSU starts the same new hold. The only difference is the deadline's start instant
  (microseconds).
  - A probe fed the same bytes to two alacritty engines, one whole and one through `write_split`, after
    `lines + ?2026h\r\n`. It compared history, `rows_scrolled`, cursor, hold, alt flag and every row's text.
  - The nine cases were:
    - a plain ESU then output;
    - ESU, then a new BSU left open;
    - ESU, BSU, ESU in one write;
    - an ESU inside an OSC title;
    - an ESU inside a DCS;
    - `?2026;1l` (no split);
    - two ESUs back to back;
    - an ESU at the very end;
    - `?1049h` inside the hold.
  - All nine were identical.
  - The count can only get more exact: smaller pieces for `count_scrolled`.
- **Cost with no hold.** It is one `holds_unparsed()` call per span: on alacritty, one `Option<Instant>` read; on
  Ghostty, the trait default. Then a plain `engine.write`. The 8-byte window scan runs only while alacritty holds, once
  per span. After the cut the hold is over, so the loop exits.
- **Ghostty untouched.** `holds_unparsed()` is always `false`, so `write_split` is exactly `engine.write(bytes)`.
- **Windows (egui).** The port loop now cuts its alacritty writes at an ESU while holding. The parse is the same, as
  shown above, and `PreScan`'s `written` is the no-op default. No behaviour change. Dropping the `allow(dead_code)` is
  right, because `holds_unparsed` is now called on every platform.

### New tests

All five are checked, and each pins its path.

- My round-0 Minor 2 mutations correspond to `a_hold_open_when_the_output_ends_keeps_the_mark`,
  `a_hold_ended_across_reads_settles_at_the_next_event` and `a_reset_inside_the_hold_drops_the_kept_mark`. The report's
  mutation table shows each failing exactly its test.
- **Expected values, alacritty** (I checked them by hand against the 20x5 screen):
  - `(1,"$ ls")` for type-ahead.
  - `[(0,"$ ls"),(4,"$")]` for two frames in one read. Without the split this case also loses the first mark: the
    second BSU keeps vte holding, so `prompt_start` overwrites `held`.
- **Expected values, Ghostty:** `two_prompts_in_one_hold` expects `[(3,"$"),(4,"$")]`, which follows from the live
  cursor. The other four are engine-neutral.
- They pass here on alacritty. The Ghostty twins type-check and are owed on the Mac, as the report lists.

### The G31 limits in the report

I ran probes for these. Three of the four are accurate:

- Two prompts in one hold keep the last. Pinned.
- A multi-line prompt is marked on its last line.
- `?1049h` after the prompt in the same hold drops the mark. The round-0 probe showed this, and the split changes
  nothing here.

Two corrections for the wording the controller moves into KNOWN-GAPS:

1. **The third limit lists the wrong cases, and the right general statement is missing.**
   - The deadline and the session exiting are not "settles at the next event or end of read". Both release and settle
     at once (`:448-449`, `:456-457`). The mark is the cursor where the hold left it, with nothing after.
   - The general rule is: "the mark is the cursor where the hold ends. Anything drawn after the prompt inside the same
     hold moves it."
   - Probe: `H A $ ESC[?2026;1l ls\r\nout\r\n` then EOF gives `(4,"")`. `?2026;1l` is not an ESU, so the output stays
     in the hold.
   - Only an ESU cut across reads, or a full 2 MiB buffer, lets output after the hold's real end move it. That is the
     case for the "next OSC event or end of read" wording.
2. **Missing: a kept mark is lost** when the hold's ESU is cut across reads and the next read starts a new held frame
   with its own prompt before any event settles the old one.
   - `prompt_start` (`:517-524`) overwrites `held`.
   - Probe: `H A $ ESC[?20` then `26l ls\r\nout1\r\n H A $ L` gives `[(4,"$")]`. The first prompt is gone.
   - The same cut followed by a new hold without a prompt settles the first mark at the second hold's end. Probe:
     `(4,"")`. That is the "moves it below" case.
   - Both need an ESU split across PTY reads, so they are rare. A doc line is enough.

   An optional one-line code guard: in `prompt_start`, when `self.held` is already set and the engine still holds,
   keep the earlier mark rather than overwrite it. That changes which prompt survives in "two prompts in one hold".
   Not recommended unless the owner prefers the first prompt.

### Findings (round 1)

- **Critical:** none.
- **Important:** none.
- **Minor:**
  1. The G31 limit wording. Two corrections, as above:
     - deadline and exit are exact, and the real rule is "anything after the prompt inside the hold";
     - add the lost-mark case for a cut ESU followed by a new held prompt.

     This is for the controller's KNOWN-GAPS entry. There is no code change.

Round-0 Minor 1 is fixed by fix 1(a). Round-0 Minor 2 is fixed by the three new flush-path tests.

### Verdict (round 1)

**Ready.** The split is exact relative to vte, keeps alacritty's parse identical, costs nothing outside a hold, and
does not affect Ghostty or Windows behaviour. The only remaining item is the G31 limit wording above, for the
KNOWN-GAPS move. The Ghostty half stays "written, cross-checked, NOT verified" until the Mac run.
