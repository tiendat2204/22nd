# Task G2 report: terminal element

Worktree `/Users/admin/WebstormProjects/22nd-gp-g2`, branch `gp-g2`, base `1cad061`.
Commits, not pushed or merged:
- `774f710 app-gpui: terminal element over core terminal state`
- `a88ac11` merges `gpui-port` (C7, C8, C9b, C11); it merged cleanly with no conflicts.
- `8011966 app-gpui: terminal find highlights from core::terminal::find`

## Status

DONE, including the find highlights. C7 merged while I was working, so the C7 section below is
now finished.

## What was done

### Main workspace (the `blink_visible` move)
- `crates/core/src/terminal/mod.rs`: `pub fn blink_visible(focused_for: Duration, period_ms: u64) -> bool`,
  moved verbatim from `crates/ui/src/widgets.rs`. Its test `blink_visible_steps` moved with it, out of
  `crates/ui/tests/widgets.rs`.
- `crates/ui/src/widgets.rs`: now `pub use twenty2nd_core::terminal::blink_visible;`. The egui
  call sites (`widgets::field`, `app/terminal_view.rs`) are unchanged.
- `crates/ui/Cargo.toml`: new dependency `twenty2nd-core` (path), needed for the re-export the brief
  asks for. This is the only manifest change. `Cargo.lock` gets one line.
- `crates/core/src/lib.rs` is untouched: no new `pub mod`.

### app-gpui (`crates/app-gpui/src/terminal/`)
- `metrics.rs`:
  - `CellMetrics { w, h, baseline }` and `measure_cell(window, font_size)`.
  - `w` is the advance of `m` in Plex Mono Regular.
  - `h` is `TermLook::line_height()`: `FONT_TERM_LINE` scaled with the font size.
  - `baseline` is gpui's own centred baseline.
  - `term_font(bold)` gives Regular, or Plex Mono Bold.
- `paint.rs` (pure):
  - `RowPaint { bgs, runs, wide, … }` and `plan_rows(screen, theme, look, dim, selection, find, contrast)`,
    built only on core's `screen_colors_with` and `row_glyphs_with`. It does no colour maths.
  - `plan_cursor(screen, theme, style, active, visible) -> Option<CursorPaint>`.
- `view.rs`: `TerminalView` (entity). It has every method the brief names (`new`, `state`,
  `state_mut`, `set_focused`, `set_pane`, `set_look`, `set_font_size`), plus `prepare` (the frame
  plan), `frame()` (what the last frame showed, for tests), `render_count`, `cell`, `origin`,
  `waker` and `restart_blink` (for G3's typing). On each frame it:
  - measures the cell once per font size;
  - fits the grid and calls `backend.resize` only when `grid_size` changes (spike 1's rule);
    a resize clears the selection;
  - follows or drops the anchored selection;
  - draws the placeholder `connecting…` when there is no screen;
  - shows the exit line from `exit_message`.

  Wheel input goes through core's `translate` (`InputEvent::MouseWheel`); fractions carry over
  in `scroll_acc`, and `backend.scroll` gets the scrollback lines. The parser wakeup is
  `backend.set_wakeup` → the view's `waker_for` → `cx.notify()`.
- `element.rs`: `TerminalElement::new(view)`, a clean-room custom `Element` following the spike's
  layout.
  - prepaint calls `view.prepare`, then shapes each run with `shape_line(…, Some(cell_w))` and
    each wide cell on its own, centred over its two columns.
  - Paint order:
    1. backgrounds
    2. find plates
    3. selection
    4. the current match's 1.5 px outline
    5. text and underlines
    6. cursor: a focused block is filled, then its glyph is redrawn in `term_bg`
    7. IME preedit (plate, text, underline)
    8. exit line or placeholder
- `palette::contrast_pairs` (append only) gets 6 terminal pairs: text, placeholder (`faint`), exit
  line (`dim`), preedit, block-cursor glyph, and selected text. All are at least 4.5:1 in Dark
  and Light.
- `tests/support/mod.rs` (the Harness) gets three methods, appended: `update_entity`,
  `resize(w, h)` and `set_window_active(bool)`.
- `running.rs` (G1's placeholder, which G5a replaces) gets a developer hook. With
  `TWENTY2ND_GPUI_DEMO=<cmd>` set, the main area shows one in-app terminal on a login shell, and
  `<cmd>` is typed into it once. This exists for the hand checks only: there is no keyboard
  input before G3. Unset, nothing changes, and the smoke tests are unaffected.

### Decisions and deviations (please review)
1. **Paint order differs from the brief's list.** The brief lists "selection, then find matches".
   I kept the egui order instead: find plates go *under* the selection, and the current match's
   outline goes over it. Core's `row_glyphs_with` colours text on the assumption that the
   selection is painted over the match plate, so the brief's order would leave the colours
   wrong. The outline keeps the current match visible, as the brief wants.
2. **`RowPaint` has three fields beyond the brief's.** The brief's `bgs`, `runs` and `wide` keep
   their exact types. The extras are:
   - `underlines`: underlined cells that no run carries. Core trims trailing spaces and draws
     wide cells apart, so these cells would otherwise lose their underline.
   - `selected`.
   - `matches`.

   Runs are split where an underline starts or stops, so a run's `underline` bool means the
   whole run is underlined; gpui draws that line through `TextRun.underline`. The `bgs` and
   `selected` ranges are half-open `(start, end)`.
3. **The cursor is planned apart, not passed through `row_glyphs_with`.** `plan_rows` has the
   brief's signature, which carries no cursor or focus. The CARRY item (cursor shape and colour)
   is therefore implemented in gpui as the pure `plan_cursor`, with tests. Its rules:
   - Focused block: filled in `term_fg`, with its glyph in `term_bg`.
   - Unfocused block: **hollow** in `faint`, per the brief. egui draws a flat `surface` plate
     here instead.
   - Bar and underline: 2 px, in `term_fg` when focused and `faint` when not.
   - An inactive pane's dimming never applies to the cursor.
   - The cursor is hidden while a preedit shows or the blink is off.
4. **How the pane surface reaches `plan_rows`.** The view passes `Dim { level: text_level,
   surface }` whenever a pane surface is set, even at level 1.0, where `dim_toward` is the
   identity. This way "improve contrast" lifts text on the pane surface, as egui does, without
   adding a parameter to `plan_rows`.
5. **When the cursor blinks.** It blinks only when all three hold: `look.blink`, the caller's
   `set_focused(true)`, and the window is key. The view observes window activation. The timer is
   a `cx.spawn` loop of `CURSOR_BLINK_MS` timers, kept only while those three hold, and dropped
   otherwise. `blink_since` (core state) counts seconds from a view-held executor clock. Caution:
   gpui's test window opens *inactive*, so the blink tests call `h.set_window_active(true)`.
6. **Italic is not modelled** (core's `RunStyle` is colour + bold), as noted; nothing was added.
   Wide cells are drawn without bold, because the brief's `wide` tuple has no bold field.

### C7 (find): done after the merge
- `paint::Span` is now `pub use twenty2nd_core::terminal::find::Span`. The stand-in is gone, and
  no `TODO(C7)` remains.
- `TerminalView` owns `find: Option<FindBar>`, with `find()`, `find_mut()` and `set_find()`.
- `prepare` draws `find::spans(f.matches(), f.current(), display_offset, rows, cols)`: the
  `match_tint` plates, the current match's solid `waiting` plate under the selection, and its
  1.5 px outline over the selection.
- Driving the bar (field, debounce, `update`, navigation) is left to G7.
- `plan_rows_current_match_over_selection` now runs on core's `Span`.

## Tests (TDD)
- Unit tests:
  - `paint.rs`: `plan_rows_merges_backgrounds_and_isolates_wide_cells`, `plan_rows_hidden_cells_paint_nothing`,
    `plan_rows_inverse_and_dim_follow_core`, `plan_rows_current_match_over_selection`, plus
    `plan_rows_splits_runs_at_underlines_and_keeps_bold` and `cursor_shapes_and_focus`.
  - `metrics.rs`: `measure_cell_uses_m_advance`, over the real CoreText system with the bundled
    fonts. It checks the cell is 8.4 × 22 at 14 pt, monospaced, and scales.
- Harness tests in `tests/terminal.rs`:
  - `resize_sent_once_per_change`: a 40-step × 3 px sweep gives exactly one resize per distinct
    column count, and a redraw at the same size sends nothing.
  - `font_size_changes_cell_and_resizes_once`: also checks the size is clamped to `FONT_MAX`.
  - `missing_screen_draws_placeholder`: no screen, then a screen, then `restart_daemon`, with no
    panic.
  - `exit_message_shown_on_exit`.
  - `blink_off_requests_no_frames`.
  - `blink_on_frames_only_while_focused`: 4–5 frames in 2 s when focused, with the cursor on and
    off; flat when unfocused; flat when unfocused again; flat when focused in an inactive window.
- The moved core test is `terminal::tests::blink_visible_steps`.
- Red check: the code was written before I ran the tests. To confirm the tests can fail, I broke
  the resize rule and the blink focus check: 3 of the 6 harness tests failed, then the code was
  restored.

## Gates (all clean)
- **GPUI Gate** (`crates/app-gpui`, via `scripts/cargo.sh`, shared target `22nd-gpui-target`):
  - `fmt --all -- --check`: ok.
  - `clippy --all-targets -D warnings`: ok.
  - `test`: lib 17, harness 1, smoke 10, terminal 6, all pass.
  - `build --release`: ok.
  - Both `tree` greps print nothing.
- **Main Gate** (shared target `22nd/target`): all ok.
  - fmt ok; clippy ok all three ways (`--workspace --all-targets`, `--workspace`, and Windows
    `--all-targets`).
  - `cargo test --workspace --no-fail-fast`: 1631 passed before the merge (unchanged: one test
    moved from ui to core); 1670 passed, 0 failed after it.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 477 passed before the merge, 437 after.
    The difference comes from the merged branch: G2 changes no egui test.
  - `scripts/check-standalone.sh`: ok.
  - The core `cargo tree` has no egui or gpui.
- Gates were re-run after the merge, and all are clean.
- One shared-target race after the merge: the test `twenty2nd-term`
  `header_names_the_alacritty_version_in_cargo_lock` failed because its `Cargo.lock` path pointed
  at another worktree. After touching `term` and rerunning it passed.

## Run checks done here (release build, in-process, temp `TWENTY2ND_HOME`)
I ran `22nd-gpui --in-process` directly with `TWENTY2ND_GPUI_DEMO` set and captured its window.
- **Render**: `ls -la --color`, bold red, underline, inverse, dim, `世界`, `tiếng việt`, the 16
  ANSI backgrounds and the block cursor all draw correctly. Shot: `task-G2-shot-render.png`
  (next to this report).
- **Throughput**:
  - Ran `yes | head -n 200000`, a 300k-line shell loop and `cat /usr/share/dict/words` (235k lines).
  - Everything finished well within 15 s, with no stall. The app's total CPU time was 0.58 s,
    including startup.
  - Shot: `task-G2-shot-throughput.png`.
- **Idle**:
  - 20 s after the output settled, the app used 0.01 s of CPU (about 0.05 %).
  - RSS was about 120 MB *in-process* (the PTY and parser are in the app; there is no daemon).
- **Frame time**: the p95 frame time was **not** measured. The spike's frame-stat logging was not
  carried over; G11's probes own the budget measurement. The render path is the spike's (one
  `shape_line` per run, gpui's line cache), plus core's colour and glyph passes per frame.

## Hand checks for the owner
Before G3 there is no keyboard input. Start the app with
`TWENTY2ND_GPUI_DEMO='<cmd>' scripts/run.sh -- --in-process` from `crates/app-gpui`. run.sh uses
a temp home and also builds the release daemon.

1. `TWENTY2ND_GPUI_DEMO='ls -la --color'`: the colours match egui. Then shrink and grow the window:
   the text reflows, and the shell gets one SIGWINCH per column change. To count them, use
   `TWENTY2ND_GPUI_DEMO='trap "echo WINCH \$COLUMNS" WINCH'`.
2. `TWENTY2ND_GPUI_DEMO='top'`: the alt screen draws cleanly. Quit by closing the window.
3. A 256-colour script, e.g. `TWENTY2ND_GPUI_DEMO='for i in $(seq 0 255); do printf "\e[48;5;%sm%4s" $i $i; done; echo'`.
4. `TWENTY2ND_GPUI_DEMO='yes | head -n 200000'`: no stall, and the prompt comes back at once.
5. The wheel scrolls the scrollback after (4).
6. Switch to another app and back: the cursor stays solid; there is no blink (the setting is off
   by default). Blink-on cannot be switched on by hand until the settings are wired (G5a/G9a);
   the harness test covers it.
7. Light scheme (`TWENTY2ND_SCHEME=light`): the terminal follows the light theme's colours.

## Concerns
- **The wakeup is not per view.** `TerminalView::new` calls `backend.set_wakeup`, as the brief asks.
  The backend has a single wakeup slot, so each new view replaces the previous one. G5a should
  route the wakeup through `WorkspaceCore`'s pump and drop this line, or pass the view's
  `waker()` on.
- **G7 must use the view's find slot.** It adds the find bar UI on top of
  `TerminalView::{find, find_mut, set_find}`; the matches are already drawn from it.
- **The dev hook stays until G5a.** `TWENTY2ND_GPUI_DEMO` in `running.rs` goes when G5a replaces
  the placeholder.
- **One extra line in app-gpui's `Cargo.lock`.** It now lists `unicode-normalization` and
  `windows-sys` for core. They came in with C6, but the lock had not been regenerated. Other
  worktrees will likely make the same one-line change; keep either side.
- **New `ui → core` dependency.** `ui` now depends on `core`, which brings core's dependency tree
  into the egui UI crate. The brief asks for the re-export, but if that edge is unwanted,
  `blink_visible` could live in `design` instead.

## Fix round 1

Commit: `app-gpui: terminal fix round 1 (wakeup owner, blink phase timing, cursor overlays)`, on
`gp-g2`. Only app-gpui files changed.

1. **(Important) The view no longer touches the backend's wakeup.**
   - `TerminalView::new` does not call `set_wakeup`. Its doc says so and points to `waker()`.
   - The owner now installs the wakeup: `demo_terminal` calls `backend.set_wakeup(view.waker())`,
     and G5a's shell will fan out.
   - New test `view_leaves_the_backend_wakeup_alone` wraps the fake in a backend that counts
     `set_wakeup` calls, and asserts the count is 0. It also checks that `waker().wake()`
     repaints the view.
2. **The blink timer no longer drifts.** Each wait runs from now to the next phase change
   counted from `blink_since` (`until_next_phase`, the same idea as egui's
   `period - into`). New test `blink_frames_land_on_phase_changes`: no frame at +499 ms, one
   frame at +500 ms, three cycles in a row.
3. **Current-match outline over the cursor.** The outline is now its own list, painted after
   the cursor quads and before the cursor glyph (egui's order). It stays visible over a focused
   block cursor.
4. **Underline under a focused block cursor.** `CursorPaint` has a new `underline: bool`, set for
   a focused block over an underlined cell that is not hidden. The element redraws that
   underline in `term_bg` over the fill. Covered in `cursor_shapes_and_focus`.
8. **`CellMetrics::baseline`** is documented as informational: gpui centres glyphs from the line
   height itself, and that puts the baseline there.
9. **`set_look` and `set_font_size`** now say the caller must `cx.notify()`. The next frame
   applies the change and starts or stops the blink timer.
10. **`demo_terminal` refuses without `--in-process`.** It prints a note and spawns nothing, so
    no demo session can outlive the app in the real daemon. The doc comment says so.

Not changed (carried, as directed): #5 the hollow unfocused cursor, #6 the paint order, #7 the
preedit on the pane surface.

Gates, all clean:
- GPUI Gate: fmt; clippy, rechecked after a touch; tests 36 (lib 17, harness 1, smoke 10,
  terminal 8); release build; both tree greps empty.
- Main Gate: fmt; clippy all three ways; workspace tests 1670 passed, 0 failed; light scheme 437
  passed; `check-standalone` OK.
