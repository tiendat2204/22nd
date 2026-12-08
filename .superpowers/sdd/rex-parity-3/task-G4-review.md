# Task G4 review: double-click word and triple-click line selection (rx-g4, 79167c5)

Reviewed: `git diff 7c905f9...rx-g4` (4 files, +469/-12). I read it against `g-batch.md`, research.md §5 G4,
`task-G4-report.md` and the E5 review's mouse paths. I read app-gpui but did not run it. I ran one cargo command:
`cargo test -p twenty2nd-core --lib terminal::selection` (target `22nd-targets/g4`). It passed 27 tests, 12 of them new.
The three new gpui tests are Mac-only and were not run.

## Critical

None.

## Important

None.

## Minor

1. **A drag compares a newer screen against the old frame's `top`.** This bug predates G4 and comes from the BR1
   path. G4's word and line drag inherit it. See `crates/app-gpui/src/terminal/view.rs:914-940` (merged: `:986-1011`)
   and `crates/core/src/terminal/selection.rs:341` (`drag_to`).
   - The cause:
     - `drag_move` passes `self.backend.screen(id)` to `drag_to`. On the daemon backend, that is the mirror, which the
       reader thread updates between frames.
     - `drag_to`'s contract says "the screen last passed to `follow`". `top` and `hashes` come from the last
       `prepare`.
   - Scenario:
     - An agent streams output into the pane.
     - The user double-clicks a word and drags upward over several lines.
     - The mirror scrolls k lines between a frame and a mouse move. The head, and with G4 the unit range under the
       pointer, lands k lines off for that move.
     - `remember` (`selection.rs:440`) caches the newer rows under the stale absolute lines.
     - The next `follow` fixes `top`. The k rows that have since scrolled off keep the wrong cached text.
     - On release, copy on select (or ⌘C) copies a range in which some lines are duplicated or shifted.
   - The press has the same race: `Anchored::by_unit` uses the fresh mirror, so the word picked can differ from the
     one painted under the pointer. The highlight shows what was actually picked, so the user can see it.
   - Fix: in `drag_move`'s `Some(sel)` arm, run `if !sel.follow(&screen) { st.selection = None; return true; }`
     before `sel.drag_to(..)`. `follow` makes no change when the screen is the same one.

2. **A dropped selection turns a word or line drag into a character drag.** `view.rs:932`, merged `:1004`: the arm
   `None if at != press`.
   - Scenario:
     - The user double-clicks a word in shell output, and the command they just started switches to the alt screen, or
       redraws in a way `shift` cannot match. Either way, `follow` returns false in `prepare`.
     - `st.selection` becomes `None` while the button is still down.
     - The rest of the drag takes the plain arm: a character selection from the press cell.
     - Copy on select then copies a partial word on release.
   - A plain drag restarts the same way, so this is consistent but not what the user asked for.
   - Fix: keep the press's unit in the view (`press: Option<(Point, Option<Unit>)>`). In that arm, rebuild with
     `Anchored::by_unit(&screen, press, unit)` before `drag_to`.

3. **No test pins the merged F3 behaviour.** In the merged `on_mouse_down` (`merged view.rs:911-926`), `take_keys` →
   `leave_copy_mode` (`:932`) runs before `Anchored::by_unit`. That order matters: while `st.copy` is `Some`,
   `prepare` draws `copy.selection_points()` instead of `st.selection` (`:595-598`).
   - Scenario:
     - A later refactor moves `leave_copy_mode`, or makes `set_copy_mode(false)` clear `st.selection`.
     - After that, a double-click in a pane in copy mode selects a word that is not drawn, or one that is cleared at
       once.
     - Copy on select still copies it.
   - Fix: after the merge, add to `tests/copy_mode.rs`: `set_copy_mode(true)`, then `h.multi_click(x, y, 2)` on a
     word. Assert that the pane is not copying, and that `selection.text()` is the word.

4. **The 4+ click path is untested.** `view.rs:850` (`n if n >= 3`).
   - Scenario: someone tightens the match to `3 =>`. A fourth click from AppKit (`clickCount` 4) then makes no selection,
     and the line selected on the third click is cleared by `take_keys`.
   - Fix: in `triple_click_selects_the_line`, add `h.multi_click(x, y, 4)` and assert the same line text.

## What was checked and holds

**`word_at` / `line_at`** (`selection.rs:141-245`). I traced each case below by hand, and the core tests pin them.
- **Wide characters, either half.** A click on the right half moves to the left half. `class` gives a tail cell the
  left half's class. A backward run cannot end on a tail. A run that ends on a left half takes its tail (`:222`).
  An emoji (Other) selects both cells.
- **Ghostty spacer head.** `wide_spacer` with a non-wide left neighbour is `Skip`, and runs step over it. Both
  engines map `wide`/`wide_spacer` the same way:
  - alacritty uses `WIDE_CHAR`/`WIDE_CHAR_SPACER` (`term/src/engine/alacritty.rs:600-601`);
  - ghostty uses `WIDE`/`SPACER_TAIL|SPACER_HEAD` (`engine/ghostty/render.rs:379-381`).
- **The alacritty limit.** It is real and documented. Alacritty's `LEADING_WIDE_CHAR_SPACER` arrives as a plain
  `' '`, so the word breaks at that cell. `render/tests.rs:258-261` pins the same difference. Fixing it in term would
  change egui's copy, so leaving it is right under the egui rule.
- **Wrapped rows.** `step` crosses a row end only when `wrapped[row]` is set. A soft wrap on the last screen row stops
  at the grid. `line_at` joins rows in both directions.
- **Blank cells past the text.** These select the blank run to the row end, and `lines_text` trims them to "".
  `copy_selection` skips empty text, so copy on select writes nothing.
- **First and last column, and outside the grid.** These are covered. `index` also refuses a malformed snapshot.
- **A click below the last line, or in the padding.** `cell_at` clamps to the grid (`core/src/terminal/state.rs:35-44`),
  so it lands on the last row or column, never `None`.

**State machine** (`view.rs:840-955`):
- **Click counts.**
  - Count 1: `take_keys` clears the selection, and `press` is set; no change from before.
  - Count 2: clear, then a word.
  - Count 3 or more: clear, then the line.
- **A selection exists before any move**, so `drag_move` always takes `Some(sel) => drag_to`. Jitter inside the press
  cell recomputes the same unit, so a double-click without a drag keeps its word.
- **`drag_to` keeps the first unit.**
  - A pointer before the first unit gives `(last, s)`; otherwise `(first, max(e, last))`.
  - `first` and `last` are absolute, and are converted through `top`.
  - `word_selection_extends_after_new_output` covers follow-then-drag.
- **The unit never leaks into a later plain drag.** Every press clears `st.selection` first.
- **Copy on select:**
  - `press.take()` copies once per press, including a double-click with no drag (tested at
    `double_click_selects_a_word`).
  - A triple-click writes the clipboard twice: the word on the second release, then the line. iTerm2 and Ghostty do
    the same, because the platform cannot know a third click is coming. No change recommended.
- **F3 copy mode, in the merged tree.** A press leaves copy mode before the unit selection is made, so a double-click
  leaves the mode on the first click and selects on the second. Nothing odd happens.
- **Find.** The find bar's root stops left mouse-down (`find_bar.rs:196`, `.occlude()` at `:236`). A double-click in
  the find field never reaches the terminal. A double-click in the terminal calls `terminal_clicked` twice, which is
  harmless.
- **Header and F6 ports chip.** Both stop mouse-down propagation (`shell/header.rs:334,360`).
- **E4 drops.** gpui synthesises only a move and a mouse-up for a file drop, never a mouse-down. `press` stays `None`,
  so `drag_move` and `on_mouse_up` return early. `on_drop_paths` → `take_keys` clears any selection. G1 does not touch
  these paths.

**Rules:**
- **egui.** No file under `crates/app` changed. egui calls only `Anchored::start`, `drag_to` and `visible`
  (`crates/app/src/terminal_view.rs:315,342,406,413`). `start` sets `unit: None`, and `drag_to` with `None` is the old
  code line for line. The test helper's new wide characters (文字😀) appear in no older test.
- **SharedCore.** State is reached only through `with_state`. `backend.screen` is read outside it.
- **Protocol.** It stays 7; `Screen` is unchanged. No settings or Features flag were added. The new tests use a fake
  screen and touch no home directory.
- **Licensing.** No GPL code. The word set is the batch's stated inference.

## Merge with the current gpui-port (cc41218: F3, F5, F5b, F5c)

- gpui-port has moved past the brief's 4d05990/0dbfa26, to F5c.
- `git merge-tree --write-tree gpui-port rx-g4` is clean (tree `dee8a34`), with no conflicts.
- In `view.rs`, the two sides change different code:
  - F3 adds `self.leave_copy_mode(cx)` in `take_keys`, changes the import line next to G4's `Unit`, and changes
    `prepare`'s overlay.
  - G4 changes the body of `on_mouse_down` and two doc comments.
  - The merged import reads `{Anchored, Point, Unit}`, and the merged `on_mouse_down` is correct (see above).
- `tests/support/mod.rs`: `drag` now delegates to `drag_after_clicks(.., 1)`, with the same events. gpui-port's
  `copy_mode.rs` uses `h.click` (`simulate_click`, count 1), not `drag`.
- No other test on the merged tree sends `click_count` above 1.
- After the merge, run the Mac gpui gate: the 3 new `terminal_input` tests, `drag_*`, and `copy_mode`.

## Test quality

- **Core (12 new tests).** They are specific and assert exact ranges as well as text. They cover paths and URLs,
  brackets and quotes, space runs, grid edges, wide pairs from either half, the emoji Other case, soft wraps, the
  ghostty spacer head, logical lines, ⌘C parity with a plain drag, extension forward, backward and back into the first
  word, line extension, and extension after output.
- **gpui (3 new tests).** They assert exact clipboard text, that a single click clears the selection without copying,
  and that no bytes reach the session. They have not been run (Mac).
- **Gaps:** the F3 seam and 4+ clicks (Minor 3 and 4). There is also no test for streaming output during a unit drag,
  which Minor 1 would cover once fixed.

## Verdict

**Ready to merge.**
- Nothing blocks the merge.
- Minor 1 predates G4: it is BR1's drag path, and G4 inherits it. Its fix is one line and worth taking with this
  task or right after.
- Minors 2 to 4 can follow.
- The gpui tests must pass on the Mac before G55 is closed.
