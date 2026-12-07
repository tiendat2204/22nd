# Task G4: double-click word and triple-click line selection (Rex parity row 4, closes G55)

Branch `rx-g4` (worktree `D:/bai tap/22nd-rx-g4`), base gpui-port 7c905f9. Not rebased.

## Design

Follows research.md section 5 G4. Rex's docs say nothing about multi-click selection. The behaviour is an
**inference** from libghostty-based apps and macOS terminals. Rex does document copy on select, and this task wires
into it.

**Core** (`crates/core/src/terminal/selection.rs`). The code works on the shared `Screen` snapshot, which both engines
fill in (alacritty and ghostty), so it needs no engine-specific code.

- `word_at(screen, p) -> Option<(Point, Point)>` returns the run around `p`, in reading order.
  - Word characters are alphanumerics plus `-_./~:@%+=#?&` (inference). Paths like `~/src/a-b_c.rs:12`, URLs and
    `user@host` select whole.
  - **Clicking a space selects the run of spaces** (iTerm2 and Terminal.app do the same). I chose this over selecting
    nothing because a selection always exists afterwards, so a drag from a double-click always extends by words.
    Blank cells past the end of the text copy as nothing, because the existing copy trims trailing spaces.
  - Any other character (`( ) , " [ ] '`, emoji, CJK punctuation) is selected on its own.
  - A trailing `.` or `:` is a word character, so `see /tmp/foo.` takes the `.` too. That follows from the agreed set.
- **Wide characters** select the whole cell pair:
  - clicking either half selects the character;
  - a run that ends on a left half takes its spacer;
  - CJK letters are alphanumeric, so a CJK run is one word.
- **Soft wraps.** Word and space runs carry on across soft-wrapped rows, so a wrapped URL selects whole.
  - A ghostty spacer head is a `wide_spacer` at the row end whose left neighbour is not wide. The run steps over it.
  - alacritty does not report its `LEADING_WIDE_CHAR_SPACER`, so there that cell is a plain space and the word breaks
    there. This is a known difference between the engines, the same one `render/tests.rs` pins.
- `line_at(screen, p)` returns the logical line: from column 0 of its first row to the last column of its last row,
  with soft-wrapped rows joined.
  - Both functions return `None` when `p` is outside the grid.
- `Unit { Word, Line }` names the granularity, and `Unit::range` dispatches to the two functions.
- `Anchored::by_unit(screen, at, unit)` starts such a selection. It keeps the first unit in absolute lines
  (`unit: Option<(Unit, Pos, Pos)>`).
  - `drag_to` then extends by whole units. Before the first unit, the selection runs from the start of the unit under
    the pointer to the first unit's end. Otherwise it runs from the first unit's start to the later of the two ends.
  - The text comes from the same `lines_text` and cache, so what ⌘C copies is what a drag over the same cells copies.
- `Anchored::start` and the plain `drag_to` behave as before (`unit` is `None`).

**gpui** (`crates/app-gpui/src/terminal/view.rs` `on_mouse_down`):

- `take_keys` still clears the selection first, so a single click clears as before.
- `ev.click_count` decides what is selected: 2 selects a word, and 3 or more selects a line, through
  `Anchored::by_unit`.
- `press` is set as for a drag, so:
  - `drag_move` hits its `Some(sel) => sel.drag_to(..)` branch and extends by unit;
  - `on_mouse_up`'s `press.take()` runs E5's copy on select once. A double-click with no drag copies too.
- State is reached only through `with_state`, so the SharedCore rule holds. Nothing else changed:
  - find never touches `st.selection`;
  - plain drag selection is unchanged.
- F3 copy mode is not on gpui-port, so nothing here depends on it.

**egui:** unchanged. It shares `Anchored`, but it calls only `start` and `drag_to`, which behave exactly as before when
`unit` is `None`. Nothing in `crates/app` changed.

Protocol stays 7. No settings, commands or Features flag were added.

## Commits

- `79167c5`: terminal: double-click selects a word, triple-click a line (G4, G55)

## Tests: red to green

- **Red.** I added the core tests first. `cargo test -p twenty2nd-core --lib terminal::selection` failed to compile with
  38 errors: no `word_at`, `line_at`, `Unit` or `Anchored::by_unit`.
- **Green.** Selection tests: 27 passed, 12 of them new, in `terminal::selection::tests`:

| Test | What it checks |
|---|---|
| `word_at_takes_paths_and_urls_whole` | `~/src/a-b_c.rs:12`, `https://x.io/a?b=1&c=%20#f`, `me@host`, `+x=y` |
| `word_at_stops_at_brackets_quotes_and_commas` | `(src/main.rs:12)`, `"a,b"`, `[x]`, `it's`; a lone punctuation character |
| `word_at_on_spaces_takes_the_run_of_spaces` | a gap between words; the blank tail of a row, which copies as "" |
| `word_at_edges_of_the_grid` | first and last column; a hard line end; `None` outside the grid |
| `word_at_takes_wide_characters_as_cell_pairs` | 中文字 from either half; 😀 alone and both cells; a wide letter next to `,` |
| `word_at_joins_soft_wrapped_rows` | a URL wrapped over 3 rows, clicked on any row; a hard end stops it |
| `word_at_crosses_a_wide_character_pushed_to_the_next_row` | the ghostty spacer head |
| `line_at_takes_the_logical_line` | wrapped rows joined (text "one two three 中"); a single row; a blank line |
| `word_selection_copies_what_a_drag_over_it_copies` | `Anchored::text`, which ⌘C's `copy_selection` writes, equals a plain drag over the same cells; a line too |
| `word_selection_extends_by_words` | a drag forward, onto the next row, backward, and back inside the first word |
| `line_selection_extends_by_lines` | with a wrapped line |
| `word_selection_extends_after_new_output` | extension still right after the screen scrolled under the selection |

- **gpui tests.** These are written and cross-clippy'd, not run. They are in `crates/app-gpui/tests/terminal_input.rs`:
  - `double_click_selects_a_word`:
    - a path, copied with ⌘C;
    - a URL inside parentheses, copied on release with copy on select;
    - a later single click clears the selection and leaves the clipboard alone;
    - no bytes reach the session.
  - `triple_click_selects_the_line`: an 80-column wrapped line plus its continuation, copied on release.
  - `drag_after_a_double_click_extends_by_words`: a drag forward onto row 2, a drag backward, then a triple-click
    drag that covers 2 lines.
  - Harness, in `tests/support/mod.rs`:
    - `multi_click(x, y, n)` sends n press/release pairs with `click_count` 1..n;
    - `drag_after_clicks(from, to, n)` drags from the n-th click;
    - `drag` now calls `drag_after_clicks(.., 1)`, so its behaviour is the same.

## Gate (Windows, `CARGO_BUILD_JOBS=4`, target `D:/bai tap/22nd-targets/g4`)

- `cargo fmt --all -- --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings.
- `cargo test -p twenty2nd-core --no-fail-fast`, with a temp `TWENTY2ND_HOME`/`HOME`/`USERPROFILE`: 886 passed, 8
  failed. The 8 are exactly the known G30 failures: `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`,
  `lock_refuses_second_holder`, `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `settings_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`, `layout_fixture_round_trips_bytes`,
  `plan_covers_every_leaf_in_order`.
  - Setting a temp `HOME` makes rustup look for its toolchain there, so `RUSTUP_HOME` and `CARGO_HOME` must point at the
    real ones.
- `cargo test -p twenty2nd-term --no-fail-fast`: all pass (210 + 1 + 6).
  - On the first run, `terminate_kills_child_tree` failed once. That suite took 31.8 s, which points to load.
  - It passed alone twice, and then the whole term suite passed. G4 does not touch term.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`, shared `gpui-mac-check` dir): Finished, no warnings.
- Ghostty cross-clippy was not needed, because term is untouched.

## Run on the Mac

```
cd crates/app-gpui
cargo test --test terminal_input double_click_selects_a_word
cargo test --test terminal_input triple_click_selects_the_line
cargo test --test terminal_input drag_after_a_double_click_extends_by_words
cargo test --test terminal_input drag_     # the existing drag tests still pass with the changed harness `drag`
```

Then run the usual GPUI gate and Ghostty gate from the handoff. Core has nothing Mac-specific left to run.

### Hand check: once on the alacritty build and once with `--features ghostty`

1. Run `echo ~/src/a-b_c.rs:12 https://example.com/a?b=1&c=%20#frag`. Double-click inside the path: exactly
   `~/src/a-b_c.rs:12` highlights, and ⌘C then ⌘V pastes it. Double-click the URL: the whole URL highlights.
2. Turn on Settings → Terminal → Selection → Copy on selection. Double-click a word: it is on the clipboard at once
   (⌘V in another pane). A single click clears the highlight and leaves the clipboard alone.
3. Shrink the pane, or print a long line, so that a line soft-wraps over 2 or more rows. Triple-click any of its rows:
   all of the wrapped rows highlight, and the paste is one line with no newline inside.
4. Double-click a word and, without releasing, drag right then left: the highlight grows and shrinks by whole words
   and always keeps the first word. Do the same after a triple-click: it grows by whole lines.
5. Double-click inside `(src/main.rs:12)`: the parentheses are not selected. Double-click on CJK text
   (`echo 中文字 test`): both halves of each character highlight, and the paste is `中文字`.
6. Check that nothing else changed:
   - a plain drag still selects by character;
   - ⌘F find still works after a double-click;
   - with `vim` open, a double-click does not send bytes.
7. Ghostty build only: print a line where a wide character wraps at the row end, for example 79 `x` followed by `中`
   in an 80-column pane. A double-click selects across the wrap. On alacritty the word stops at the row end
   (expected, see Design).
8. Check the macOS double-click timing. gpui takes `click_count` from AppKit, so the system double-click speed applies.

## Later

- A word or line that runs beyond the viewport is cut at the viewport edge: in scrollback above or below the screen,
  or a wrapped line taller than the screen. `word_at`/`line_at` see only the snapshot. Fixing this needs the backend's
  history rows.
- alacritty's leading wide-char spacer is not in the `Screen` snapshot, so a word stops at that cell on alacritty only.
  Fixing this needs a `Screen` field or a change to the term snapshot.
- The word characters are a constant. Rex and Ghostty-style terminals let the user set them (Ghostty has
  `selection-word-chars`). A setting could come later.
- Trailing `.`, `:` and `?` stay part of a word, for example at the end of a sentence. G3's link trimming does not
  apply here.
- Shift-click to extend a selection, and a quadruple click, are not part of this task. Four or more clicks act as a
  triple-click.
- egui has no multi-click selection (out of scope; egui stays unchanged).
- KNOWN-GAPS G55 can be closed by the controller once this is merged and passes on the Mac.

## Fix round 1 (review `task-G4-review.md`, verdict Ready; Minors 1 to 4)

Commits:
- `dd21df5` merges gpui-port 93ff073 into rx-g4 (no rebase).
  - Git hit one conflict, against the review's expectation. It was the import lines in `view.rs`: G1 added
    `translate_with` and G4 added `Unit`, on neighbouring lines.
  - I resolved it by keeping both: `{dropped_paths_text, translate, translate_with}` and `{Anchored, Point, Unit}`.
- `14ffcdb`: G4 fix round 1: drag follows the newest screen, keeps its unit.

What changed (`crates/app-gpui/src/terminal/view.rs`):
- **M1.** This bug predates G4; it comes from BR1's drag path.
  - `drag_move` now runs `follow(&screen)` on the newest backend screen before `drag_to`. If `follow` returns false,
    the selection is dropped, as `prepare` does.
  - `follow` changes nothing when the screen is the one from the last frame.
- **M2.** `press` is now `Option<(Point, Option<Unit>)>`: the press cell, plus the unit for a double- or
  triple-click.
  - When `drag_move` finds no selection, it rebuilds a word or line press with `Anchored::by_unit(&screen, press,
    unit)`. A plain press keeps the old restart from the press cell, once the pointer has left that cell.
  - Either way, `drag_to` then runs on the rebuilt selection.

Tests:
- **Core** (it ran here). `drag_on_a_newer_screen_after_follow_reads_the_new_lines` covers a plain and a word
  selection.
  - The screen scrolls 2 lines without a frame in between. `follow` then `drag_to` reads the pointer's row against
    the new lines, and the text is `a2\na3\na4`. A second `follow` on the same screen changes nothing.
  - It passed on its first run. It pins the core contract the gpui fix relies on, because the bug was in gpui's
    calling order, not in core. Showing the old wrong behaviour in gpui would take a test that changes the screen
    between frames on the Mac.
  - Selection tests: 28 passed.
- **gpui** (written and cross-clippy'd, run on the Mac):
  - `terminal_input.rs` `a_word_drag_whose_selection_was_dropped_rebuilds_it_by_words` (M2, and M1's drop path):
    - a double-click press on "beta";
    - the screen switches to the alternate screen, which drops the selection;
    - the drag goes on to "epsilon";
    - on release, copy on select copies `beta gamma\ndelta epsilon`. A character fallback would give a partial word.
  - `copy_mode.rs` `a_double_click_in_copy_mode_leaves_it_and_selects_the_word` (M3): afterwards the view is not in copy
    mode, and `selection.text()` is `world`.
  - `terminal_input.rs` `triple_click_selects_the_line` now also checks 4 clicks (M4): the same line is copied, and the
    selection is kept.
  - The harness gains `press`, `move_pressed` and `release` (`tests/support/mod.rs`).

Gate (Windows, `CARGO_BUILD_JOBS=4`):
- fmt passes at the root and in app-gpui.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings.
- `cargo test -p twenty2nd-core --no-fail-fast`: 958 passed, 8 failed. The 8 are exactly the known G30 failures.
- `cargo test -p twenty2nd-term --no-fail-fast`: all pass (210 + 1 + 6).
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): Finished, no warnings.

Run on the Mac, in addition to the commands above:

```
cargo test --test terminal_input a_word_drag_whose_selection_was_dropped_rebuilds_it_by_words
cargo test --test terminal_input triple_click_selects_the_line
cargo test --test copy_mode a_double_click_in_copy_mode_leaves_it_and_selects_the_word
cargo test --test copy_mode
```

Hand check, in addition to the list above:
1. In a pane where an agent is streaming output, double-click a word and drag up over several lines.
2. Release with copy on select on.
3. The pasted text matches the highlight, with no line repeated or shifted.
