# Task F3: copy mode (branch `rx-f3`, worktree `D:/bai tap/22nd-rx-f3`, base gpui-port 0576e5f)

## Design

**Owner call needed: the chord is ⇧⌘X, not ⇧⌘C.** ⇧⌘C is taken. It is `ToggleChanges` (Show
Changes) in core's macOS table, which egui shares, and `gpui_only_commands_have_mac_chords`
asserts that no egui command has a gpui-only command's chord. Moving Show Changes would change
egui, so I did not. ⇧⌘X is free in the gpui keymap, in egui, among the view keys and in F7's menu
(F7 writes no chords of its own). It also matches WezTerm's copy-mode key, Ctrl+Shift+X. F4 makes
the chord rebindable: `{"command":"copy_mode","keys":"cmd-shift-c"}` in `keybindings.json` gives
Rex's chord. Show Changes then loses ⇧⌘C, with F4's "moved from toggle_changes" warning.

**Core, `crates/core/src/terminal/copy_mode.rs` (engine-neutral).** `CopyMode` sees a session
only through what both engines already give a frontend:

- the viewport `Screen`;
- `Backend::scrolled_rows`, the BR1 count;
- `Backend::scroll` / `scroll_to`, as `ViewScroll::{By, To}`.

It has no new engine, backend or protocol API, so it uses no alacritty `vi_mode` and works the
same on Ghostty.

- **Coordinates.** The cursor and the selection sit on absolute lines. With the count at `c`
  (unwrapped from `u32` by the wrapping delta) and the screen scrolled back `d`, viewport row `r`
  is line `c + r - d`. A line keeps its number while output pushes rows into history (BR1:
  `L - (c' - c)`), so the cursor and the selection stay on their text. Without a count (a
  backend that has none), `c` stays 0 and the cursor moves with the screen.
- **API.**
  - `observe(CopyFrame { screen, scrolled, ended, now }) -> CopyOut` once per drawn frame, and
    `key(CopyKey) -> CopyOut` for each key.
  - `CopyOut` carries `exit`, `yank`, `find`, `scroll` and `repaint_after`.
  - Read-only: `cursor`, `cursor_point`, `selection_points`, `selecting`.
  - `user_scrolled()` is called when the wheel moves the viewport.
- **Entering.** The first frame puts a block cursor at the terminal cursor. If the screen is
  scrolled back and the cursor is below the view, the cursor starts on the bottom row of the
  view.
- **Motions.**
  - `h l` move within the row. They skip a wide character's second cell and may enter the
    trailing blanks, as on a grid.
  - `j k` keep the wanted column; after `$` they go to each line's end.
  - `w b e` follow vim small words (letters/digits/_, punctuation, blanks). An empty line stops
    `w` and `b`; `e` skips it. A soft wrap does not split a word; a hard line end does.
  - `0`, and `$` to the last character (on a soft-wrapped row, its last column).
  - `g` goes to the top of the scrollback, `G` to the last row of the live screen.
  - `H M L` go to the top, middle and bottom rows of the view.
  - `Ctrl-u` / `Ctrl-d` move the cursor half a screen and scroll the view by as much.
  - The arrow keys work like `h j k l`.
- **Selection.** `v` / `V` start a character / line selection. Pressing the same key again
  ends it; pressing the other key switches mode and keeps the anchor.
- **Yank.** `y` or Enter yanks and leaves. With no selection, nothing is copied. The text comes
  from core's `lines_text`: soft-wrapped rows join, concealed cells are dropped, wide characters
  appear once, trailing blanks are trimmed. There is no trailing newline after a line yank, so a
  paste does not run a command.
- **Leaving and find.** `Esc`, `q` and `Ctrl-c` leave. `/` and `?` leave and open the find bar
  with its field focused. Every other key is swallowed.
- **Leaving on its own.** A resize, a switch between the primary and alternate screens, or the
  session's end leaves copy mode.
- **The top of the scrollback is unknown to the app.** No backend call returns the history size
  without a protocol change. So any move above the topmost row seen so far (`k` at the top, `g`,
  `Ctrl-u`) is provisional:
  - It asks the view to scroll there. Both engines' `scroll_to` clamps to the history.
  - The cursor is drawn on, and the next key starts from, the topmost row actually seen. The
    cursor never rests on a line that does not exist.
  - If keys arrive faster than the daemon's frames, the cursor moves a little less. It never
    moves wrong.
- **Keeping the cursor in view.** When the cursor leaves the view, through a key or through
  output pushing it off the top, the mode asks for `scroll_to` once per target. That centres
  the line, as find does. After the wheel, the view is not pulled back: the next key brings the
  cursor to the nearest row in view.
- **Rows never shown.** A yank whose selection covers rows that were never on screen (`g V G y`)
  scrolls through them, about a screen per frame, then yanks. If no new row arrives within
  `COLLECT_TIMEOUT` (1 s), it gives up and the missing rows read as empty lines. While it waits,
  keys do nothing except the ones that leave.
- **Memory.** The only rows kept are those in view, under the selection, and around the cursor.
  Trailing blanks are dropped from rows that do not soft-wrap.

**Command.** `Command::CopyMode` is appended last (after `ToggleSidebarTabs`) to:

- the enum, `GPUI_ONLY`, `PALETTE` ("Copy mode") and `IDS` (`copy_mode`) with its golden list;
- `hint` (Mac `⇧⌘X`, Windows ""), and `chord_for` (Mac `(X, ⌘⇧)`, Windows `None`);
- the new flag `Features::copy_mode` (NONE false, GPUI true). The flag-count test is now 14.

In core, `run(CopyMode)` toggles `TerminalState::copy` (a new field, `None` by default) on the
focused, drawn terminal. Entering closes the find bar and drops the mouse selection. It sets
`fx.repaint`. Like any pane command, it reveals the panes behind CHANGES. It waits for the
epoch. egui never sets the flag, so `Features::NONE` does nothing
(`gpui_commands_do_nothing_without_features` covers this).

**gpui.**

- **Commands and keymap.** The `CopyMode` action and its `command_table!` row are in
  `keymap.rs`. `shell::fires_once` includes CopyMode, so a held ⇧⌘X toggles once.
- **Key routing (`terminal/view.rs`).**
  - While copy mode is on, `on_key_down` maps each press with `input::copy_key`: the typed
    character with Shift applied, `ctrl-<letter>`, Esc, Enter and the arrows. It feeds the result
    to core and stops propagation, except for ⌘ chords, which stay the app's.
  - ⌘C yanks, like `y`. ⌘V pastes nothing.
  - The element registers no input handler in copy mode, so no text or composition arrives.
  - `replace_text_in_range` and `replace_and_mark_text_in_range` also refuse while in copy mode.
  - An open composition is dropped, not typed.
  - Result: no key ever reaches the PTY.
- **Frames.** `prepare` reads `scrolled_rows` before and after `screen()`. If the count moved
  meanwhile, that frame is skipped and another is asked for (`window.on_next_frame`), so a screen
  is never paired with the wrong count. The scroll requests go to `backend.scroll` /
  `scroll_to`. A yank goes through `cx.write_to_clipboard`; that is the same call
  `copy_selection` makes. Core builds the text itself, from its own rows instead of `Anchored`.
- **Drawing.**
  - `paint::plan_rows` now takes the selection's visible points `Option<(Point, Point)>`: the
    mouse selection's `Anchored::visible`, or copy mode's. The selection overlay is unchanged.
  - The new `paint::plan_copy_cursor` draws a solid block at copy mode's cell. The program's own
    cursor is not drawn meanwhile.
  - `FrameInfo::copy_cursor` reports the cell to tests.
- **Leaving.** These leave copy mode:
  - a mouse press in the pane (`take_keys`, which also covers dropped files);
  - the pane losing the focus (`set_focused(false)`);
  - ⌘F;
  - the pane leaving the screen (`sync_views`);
  - a resize or the session ending (core).

  The view emits `TerminalEvent::CopyMode`, and the shell redraws.
- **Header (`shell/header.rs`).** A `COPY` mark (`HeaderPlan::copy`, selector `hdr-<pane>-copy`)
  sits left of the status text and the ports chip. It is shown only while the title keeps its
  minimum width (`ports_chip_fits`).

Protocol: still 7. Settings: no new key. egui: no code path changed.

## Commits

- `6f39585` copy mode: ⇧⌘X vim-style cursor, select and yank over screen and scrollback in the
  gpui pane (F3)

## Tests (red → green)

- **Red.** I wrote the 45 core tests first, over a stub API whose methods return defaults:
  `cargo test -p twenty2nd-core --lib copy_mode` gave 0 passed, 45 failed. After the
  implementation, all 45 passed on the first run.
- **Core `terminal::copy_mode::tests` (45).** They run over a fake terminal (`Term`: every line
  ever shown, a viewport offset, the rows-scrolled count from a settable base, engine-like
  `scroll_to` clamping) and a `Rig` that draws as an in-process backend does, or holds scrolls
  back like a daemon.
  - Entering: `enters_at_the_terminal_cursor`, `entering_scrolled_back_starts_on_the_viewport`,
    `entering_on_a_wide_character_takes_its_first_cell`.
  - `h j k l`: `h_and_l_move_one_character_within_the_row`, `j_and_k_keep_the_column`,
    `j_onto_a_wide_character_takes_its_first_cell`, `j_stops_at_the_bottom_of_the_screen`,
    `k_scrolls_into_the_history`, `k_stops_at_the_top_of_the_history`,
    `j_below_the_viewport_scrolls_down`.
  - Words:
    `w_moves_to_the_next_word_and_stops_on_empty_lines`,
    `e_moves_to_the_end_of_a_word_and_skips_empty_lines`,
    `b_moves_to_the_start_of_a_word_and_stops_on_empty_lines`,
    `a_soft_wrap_does_not_split_a_word`, `words_treat_a_wide_character_as_one_cell`.
  - `0 $ g G H M L Ctrl-u Ctrl-d`: `zero_and_dollar`,
    `g_and_shift_g_go_to_the_top_and_the_bottom`, `h_m_l_go_to_the_viewport_rows`,
    `ctrl_u_and_ctrl_d_move_and_scroll_half_a_screen`.
  - Selection and yank: `v_selects_characters_and_y_yanks_them`,
    `a_selection_made_backwards_reads_in_order`, `a_selection_across_lines`,
    `shift_v_selects_whole_lines`, `v_and_shift_v_toggle_and_switch`,
    `the_yank_keeps_wide_characters_and_drops_concealed_ones`,
    `a_selection_ending_on_a_wide_character_covers_both_cells`,
    `the_yank_joins_soft_wrapped_rows`,
    `the_yank_reads_rows_never_shown_by_scrolling_to_them`,
    `the_yank_gives_up_on_rows_it_cannot_reach`,
    `escape_while_waiting_for_rows_copies_nothing`.
  - Leaving: `escape_q_and_ctrl_c_leave`, `slash_and_question_mark_hand_over_to_find`,
    `other_keys_do_nothing`, `a_resize_leaves`, `switching_screens_leaves`,
    `the_session_ending_leaves`, `keys_before_the_first_frame_only_leave`.
  - Output and scrolling, for the BR1 contract: `output_keeps_the_cursor_on_its_line` (live, then
    pushed off the top and scrolled back to, then scrolled back and stable),
    `output_keeps_the_selection_on_its_text`,
    `output_between_a_key_and_its_frame_moves_nothing` (the daemon case),
    `keys_faster_than_frames_never_lose_the_cursor`, `the_rows_scrolled_count_may_wrap` (base
    `u32::MAX - 1`), `without_a_count_the_viewport_still_follows`,
    `the_wheel_leaves_the_cursor_until_a_key`, `a_selection_partly_out_of_view_is_clipped`.
- **Core `workspace::tests::commands::copy_mode` (4).** `copy_mode_toggles_on_the_focused_terminal`,
  `copy_mode_needs_a_drawn_terminal`, `copy_mode_reveals_the_panes_behind_changes`,
  `copy_mode_waits_for_the_epoch`.
- **Core tests updated.**
  - `commands::tests::gpui_only_commands_have_mac_chords`: CopyMode has `(X, ⌘⇧)`, hint `⇧⌘X`,
    and no egui command or view key shares it.
  - `features::tests::gpui_only_commands_each_have_a_flag` (14 flags).
  - `keybindings::tests::ids_are_pinned` (+`copy_mode`).
  - `state::tests::terminal_state_defaults_match_view`.
- **gpui, written and cross-clippy'd, run on the Mac.**
  - New `tests/copy_mode.rs` (12 tests):
    - `copy_mode_starts_at_the_terminal_cursor_and_moves`
    - `copy_mode_keys_never_reach_the_session` (every motion, unknown keys, text, IME, ⌘V)
    - `y_yanks_the_selection_to_the_clipboard_and_leaves` (also V/Enter and ⌘C)
    - `y_without_a_selection_copies_nothing`
    - `the_selection_is_drawn_with_the_selection_overlay`
    - `escape_and_q_leave`
    - `a_click_in_the_pane_leaves`
    - `losing_the_focus_leaves`
    - `the_session_ending_leaves`
    - `slash_and_question_mark_open_the_find_bar`
    - `moving_above_the_screen_scrolls_the_viewport`
    - `shift_cmd_x_enters_copy_mode_and_marks_the_header` (the workspace: header mark, held ⇧⌘X
      toggles once, palette, no PTY write)
  - Lib tests: `terminal::input::tests::copy_keys_from_key_presses` and
    `terminal::paint::tests::plan_copy_cursor_is_a_block_at_its_cell`.
  - `tests/flows.rs::no_keys_reach_ptys_from_new_chords`: CopyMode has a chord, so the test
    presses ⇧⌘X. It asserts copy mode is on, types `j k v y`, presses ⇧⌘X again and Esc, and
    asserts no bytes reached any PTY. The test's final typing check still applies.
  - `tests/launcher.rs` fire-once list (+CopyMode).

## Gate (Windows; `CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0`)

The host target dir is `22nd-targets/f6`, reused because the disk has 3 GB free.

- `cargo fmt --all -- --check`: root clean; `crates/app-gpui` clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no warnings.
- `cargo test -p twenty2nd-core --no-fail-fast`: 885 passed, 8 failed. The 8 are the known G30
  Windows failures: `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `daemon_exe_is_sibling`, `shell_spec_adds_shim_env`, `lock_refuses_second_holder`,
  `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`,
  `layout_pane_cwd_is_optional`, `plan_covers_every_leaf_in_order`.
- `cargo test -p twenty2nd-term`: 210 passed, 1 ignored (+1 and +6 in the other test binaries),
  0 failed. The term crate is untouched.
- gpui cross-clippy, in `crates/app-gpui`:
  `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`.
  Result: `Finished`, clean.
- The Ghostty cross-clippy was not needed: `crates/term` is untouched.

## Run on the Mac

- In `crates/app-gpui`:
  - `cargo test --test copy_mode`
  - `cargo test --lib copy_keys_from_key_presses plan_copy_cursor_is_a_block_at_its_cell`
  - `cargo test --test flows no_keys_reach_ptys_from_new_chords`
  - `cargo test --test launcher` (fire-once list)
  - the full `cargo test`, and the GPUI gate from the handoff
- Core and term need nothing more on the Mac. Their tests ran here.

## Mac hand check

Do this once on the default engine (alacritty), then again with the Ghostty build (`--features
ghostty` or the Ghostty setting).

1. In a pane, run `seq 1 300`. Then:
   - press ⇧⌘X. The header shows `COPY` and a block sits at the shell's cursor;
   - press `k` a few times, then `Ctrl-u`. The view scrolls back and the block stays in view;
   - press `g`. You are at line 1;
   - press `G`. You are at the prompt.
2. Press `g`, `w`, `v`, then `j` ×3 and `e`, then `y`. Copy mode ends and the mark goes. ⌘V in
   another pane, or in TextEdit, pastes exactly the selected text.
3. Press ⇧⌘X, then `V`, `g`, `G`, `y` (the whole scrollback). After a short scroll through it,
   the paste holds every line from 1 to the prompt.
4. With output arriving: run `while true; do date; sleep 0.3; done` in the pane. Press ⇧⌘X, `k`
   ×5 and `v`, `k` ×2, then wait a few seconds. The block and the selection stay on the same
   timestamps while new lines arrive; the view scrolls back to them once they would leave the
   top. `y`, then paste: the same lines.
5. Leaving:
   - Each of these ends copy mode: Esc, `q`, a click in the pane, ⌘[ to another pane, a window
     resize, `/` (the find bar opens with the cursor in its field).
   - While copy mode is on, typing letters, Enter and ⌘V never reaches the shell.
   - With a Japanese IME active, typing in copy mode shows no composition.
6. Ask the owner: ⇧⌘X as the default chord, or move Show Changes off ⇧⌘C (an egui change) so copy
   mode takes Rex's ⇧⌘C.

## Left for later

- Counts (`5j`), `gg` as two keys (`g` alone goes to the top), `f` / `t` / `%`, `W B E` big
  words, `{ }`, `zz`, block (rectangular) selection, `o` to swap the selection's ends.
- `/` and `?` hand off to the find bar but do not search backward, and `n` / `N` do not move copy
  mode's cursor to the matches.
- Leaving the screen's edge with `j`/`k` centres the cursor's line (core's `scroll_to` rule)
  instead of scrolling one row.
- The yank of a large selection over the daemon takes a frame per screen of rows it never saw.
  (Fix round 1: rows trimmed meanwhile now cancel the yank with a warning instead of reading
  as empty lines.)
- A scrollback clear (`CSI 3J`) during copy mode is caught only by fix round 1's trimmed-top
  rule: the cursor may sit on a cleared line for up to one wait (1 s) before it moves to the
  new top.
- Hints: the menu bar (F7) has no Copy Mode item. The pane header's mark has no tooltip.

## Fix round 1 (review: `task-F3-review.md`, "Needs fixes")

Commit `eda3c02` on `rx-f3`.

### C1: a big yank never puts blank lines on the clipboard

- **The wait starts with the first frame after the yank key.** `key()` has no clock, so
  `yank` leaves the deadline unset (`Collect { first, deadline: None }`) and the next
  `observe` sets it from that frame's `now`. The stale `self.now` field is gone. An idle
  pause before `y` cannot use up the wait.
- **Progress is reading the first unread line**, not "any new row". The wait restarts when
  the first line under the selection that is still unread changes. New rows elsewhere in the
  span (a trimming view moving down under output) do not stretch it.
- **No partial yank.** `CopyOut::missing` counts the lines under the selection still unread.
  When the wait runs out, or the first unread line is above the history's top, copy mode exits
  with `yank: None` and that count. The view emits `TerminalEvent::CopyIncomplete { missing }`;
  the shell shows a Warning, `copy_mode::incomplete_notice`: "Copy cancelled: N lines were not
  available" ("1 line was"). The clipboard is untouched.
- Rows already read stay readable after the history drops them: a selection whose every row
  was read yanks at once, trimmed or not (that is the real text).

### I1: lines trimmed at the history cap

- **Detecting the top.** A line copy mode asked the view to show that stays above the view's
  top, with no frame moving the view up, for one wait (`COLLECT_TIMEOUT`, 1 s) means the view
  is at the history's top. `seen_top` becomes the view's top, and `cap` records the view's
  offset there (the history's size).
- **Following the top.** From then on every frame sets `seen_top = max(seen_top, count - cap)`
  (`cap` grows if the view is ever seen scrolled further back, so a wrong guess corrects
  itself). The cursor (`shown_line`) clamps to it, so it moves with the top as output drops
  lines and stays drawn; motions start from it.
- **The anchor and the yank.** The selection's drawing clips at the view, as before. A yank
  whose first unread line is above `seen_top` cancels at once (C1's path, counted missing);
  lines held from earlier reads still count as read.
- **Waking up.** While an asked line is above the view, `observe` asks for a frame every 0.1 s,
  so the check runs without output. The wheel (`user_scrolled`) clears the ask, so a line left
  above the view on purpose is never taken for the top.
- **Keys are swallowed for at most one wait without progress**, output or not.

### Minors

1. **⇧⌘X from the find field.** `find_frame`'s "closed elsewhere" branch now gives the keyboard
   back to the pane when the field had it (blur if the pane is not the focused one), as the
   bar's own close does.
2. **`w`/`b`/`e` into unseen rows: left for later.** Doing it right means replaying the motion
   after the scroll lands, and handling the history's top on `b`. A half version (press twice)
   is not worth the extra state. `w`/`b`/`e` still stop at the rows copy mode holds (always
   the view, plus the cursor's neighbours).

### Tests (red → green)

Core (`crates/core/src/terminal/copy_mode.rs`, 56 now). The fake `Term` has a history `cap`:
output past it drops the oldest line and `base` counts on. The rig adds `answer()` (the daemon
answers, one frame), `later(dt)` (a frame `dt` on, unanswered) and a sticky `missing`.

- Red before the fix (6):
  - `the_yank_gives_up_on_rows_it_cannot_reach_and_copies_nothing` (was "…reach", which
    asserted blank lines): not done 0.1 s before the wait ends; then `yanked == None`,
    `missing == 8`.
  - `an_idle_pause_before_y_does_not_use_up_the_wait`: 5 s idle, `y` with the scroll held, a
    stale frame. It must not exit; after the answer, the full text.
  - `the_cursor_follows_the_top_of_trimmed_history`: `g`, 3 lines trimmed. A repaint is asked;
    after one wait the cursor is on the top line left and drawn. 2 more trimmed: it follows at
    once. `j`, then `k k` stop at the top.
  - `a_yank_over_lines_trimmed_before_they_were_read_copies_nothing`: `g V`, 6 trimmed, `G y`,
    then output every 0.05 s. It ends within two waits, with no yank and `missing >= 2`.
  - `once_the_top_is_known_trimmed_a_yank_over_it_stops_at_once`: the same with the top already
    found. It cancels on the key.
  - `the_notice_counts_the_lines`.
- Green guards (passed before too):
  - `a_slow_daemon_still_gives_the_whole_text`: each answer takes 0.9 s with a stale frame
    between, about 6 s in all. The full text.
  - `a_selection_from_trimmed_lines_yanks_what_it_still_holds`.

gpui (`crates/app-gpui/tests/copy_mode.rs`, Mac only, 14 now):

- `a_yank_it_cannot_finish_copies_nothing_and_warns`: workspace; the fake never scrolls; after
  1.2 s the clipboard is still "kept", copy mode is off, `core.message` is the notice for 16
  lines, and `info_message` is `None`.
- `shift_cmd_x_from_the_find_field_gives_the_keys_to_copy_mode`: ⌘F, type, ⇧⌘X, `k` moves the
  copy cursor, no PTY write.

### Gate (Windows; `CARGO_BUILD_JOBS=4`, own target dir `22nd-targets/f3`)

- **fmt:** root and `crates/app-gpui` clean.
- **Workspace clippy:** `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no
  warnings.
- **Core tests:** `cargo test -p twenty2nd-core --no-fail-fast`: 892 passed, 8 failed. The 8 are
  the known G30 Windows failures (bundle_paths, wiring, instance, accounts panel login path,
  settings/layout fixtures, layout cwd, rebuild plan).
- **gpui cross-clippy:** `crates/app-gpui`,
  `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`: `Finished`, clean.

### Mac

Run `cargo test --test copy_mode` (14) in `crates/app-gpui` as well as the earlier list. Add to
the hand check:

- Start the app (and its daemon, quit first) with `TWENTY2ND_SCROLLBACK_LINES=200`, then run
  `while true; do date; sleep 0.05; done`. Press ⇧⌘X, `g`. Within about a second the block sits
  on the top line and moves down with it.
- `V`, `G`, `y` while output flows: within about two seconds copy mode ends with the Warning
  "Copy cancelled: N lines were not available", and ⌘V pastes the old clipboard.
- ⌘F, type, ⇧⌘X, `k`: the block moves.

## Fix round 2 (re-review: "Re-review" in `task-F3-review.md`, "Needs fixes")

Commit `4bc389b` on `rx-f3`. This round supersedes round 1's `count - cap` rule and its
`CopyOut::missing` / `incomplete_notice` (now `CopyOut::cancelled` / `cancel_notice`).

### Important 1: a valid yank refused with a wrong "Copy cancelled"

- **No extrapolation.** The top is no longer `count - cap`. That assumed the history's size is
  fixed once full: false on Ghostty, which trims a page at a time and grows between trims,
  and false after a slow answer is taken for the history's end.
- **Where the top is trusted.** `cap` (the history's size found by the 1 s rule) marks a frame
  as showing the history's top only when its offset is exactly `cap` (`top_shown`). Then
  `seen_top` becomes that frame's top, which keeps alacritty's line-by-line trim followed at
  once.
- **Correcting a wrong top.** A frame scrolled back further than `cap` proves it wrong (the
  history grew, or the "end" was a slow answer). `cap` is then forgotten and found again by
  the same rule when needed. `seen_top` comes back up as before (`min` with every view's top).
  "Grow `cap` to the new offset" was rejected: a view parked mid-history after a centred scroll
  would then pass for the top on its next frame (a test pins this).
- **The yank cancels at once only when the frame shows the history's top** with the first
  unread line above it. Otherwise it scrolls there and the 1 s no-progress rule decides.

### Minors

1. **The count.** `Cancelled::Gone(n)` counts only unread lines above a shown history top, the
   ones known to be gone: "Copy cancelled: N lines were not available". A wait that ran out is
   `NotShown`, "Copy cancelled: the selected lines could not be read", with no count.
2. **Interrupted.** A resize, an alt-screen switch or the session ending during a yank sets
   `Cancelled::Interrupted`, which shows the Warning "Copy cancelled". Without a waiting yank,
   these exits stay silent.
3. **Skipped frames.** `CopyMode::tick(now)` runs the yank's wait on the frontend's clock.
   `copy_frame` calls it when it skips a frame (the count moved between its two reads), so the
   wait runs out under any output. The trimmed-top rule still needs observed frames, but a
   yank no longer depends on it to end.
4. **Size.** `MAX_YANK_LINES = 10_000`. A longer selection is refused at `y` (`TooLarge`: "Copy
   cancelled: a copy takes at most 10000 lines"), and while it is that long `remember` keeps
   no rows for it beyond the view and the cursor's neighbours. So the cache is at most 10,000
   rows of cells: about 40 MB at 80 used columns, about 100 MB at 200. That is transient, until
   the yank ends. Storing slim rows instead is left for later.
5. Left as documented (`gVGy` typed before `g`'s scroll lands).

### Tests (core `copy_mode.rs`, 62)

- The fake `Term` has a `page`: past its `cap`, output drops `page` lines at once.
- New:
  - `a_history_trimmed_a_page_at_a_time_still_yanks_in_full`: the review's Mac scenario. Cap
    30, page 8: `g`, a page trim, the top found, `V G`, 6 lines of output (more than the
    4-row screen, less than a page), `y`. It yanks the full h8..o0 with no cancel. Round 1 put
    `seen_top` at `count - cap = 14`, above the first unread line (12), and cancelled.
  - `a_wrongly_found_top_is_forgotten_when_the_view_goes_above_it`: a 1.1 s held answer to `k`
    is taken for the top. The answer lands, the view goes above it, and `gV…y` over unread
    lines above the view yanks h0..h9. It fails under the "grow `cap`" variant (checked by
    mutation).
  - `the_wheel_keeps_an_unanswered_scroll_from_finding_the_top`: it fails without
    `user_scrolled`'s clear (checked by mutation).
  - `a_yank_cut_short_by_a_resize_a_screen_switch_or_the_end_warns`: `Interrupted` for each of
    the three; a plain exit when no yank waits.
  - `the_wait_runs_out_on_ticks_when_frames_are_skipped`.
  - `a_selection_over_the_yank_limit_is_refused_at_once`: exactly 10,000 lines copy; 10,001 are
    refused with at most 60 rows held.
  - `the_notices`.
- Changed:
  - `the_yank_gives_up…` now runs from the top with downward, unanswered scrolls and expects
    `NotShown`. An unanswered upward scroll is indistinguishable from the history's end, so it
    may warn `Gone` (see below).
  - The trimmed-yank tests expect `Gone(4)` (h2..h5; h1 was held beside the cursor).
- gpui `a_yank_it_cannot_finish_copies_nothing_and_warns` expects the `NotShown` notice. Its
  unanswered scroll is downward.

### Gate (Windows; `CARGO_BUILD_JOBS=4`, target dir `22nd-targets/f3`)

- **fmt:** root and `crates/app-gpui` clean.
- **Workspace clippy** `-D warnings`: clean.
- **Core tests** `--no-fail-fast`: 898 passed, 8 failed (the known G30 Windows failures, as
  before).
- **gpui cross-clippy** `aarch64-apple-darwin` `--all-targets -D warnings`: clean.

### Still open

- A daemon that does not answer an upward scroll for 1 s or more still looks like the
  history's end. During a yank this cancels with `Gone(n)` rather than `NotShown`. The
  clipboard is untouched either way, and the next view above the false top clears it.
- After a Ghostty page trim while the view sits at the top, the top is found again by the 1 s
  rule (offset < `cap`). The cursor may sit invisibly above the view for up to 1 s.
- Slim rows for the yank cache; a "Copying…" sign during a long collect; `w`/`b`/`e` into
  unseen rows.

## Fix round 3 (Codex)

Branch `rx-f3b` (worktree `D:/bai tap/22nd-rx-f3b`) off gpui-port `0dbfa26`, which includes
the F3 merge. Commit `0fbe421`.

### The bug

A selection key that arrived while `g` (or `k` or ⌃U above the rows seen) still waited for its
target frame acted on the old view. `key` replaced the provisional line with the topmost row
seen. So `g V G y` typed before `g`'s frame anchored at the old view's top, and the yank
succeeded with a shorter text, silently. The mutation run reproduces it: the yank gave
`s0..s3` instead of `h0..h99, s0..s3`.

### Fix

- **Pending.** A key that leaves the cursor above the rows seen (`cursor < seen_top`) marks the
  move pending. It does so only with a count, and only when the view is not already at the
  history's top.
- **Queue.** Keys after a pending move queue in order: motions, `v`/`V`, `y`/Enter, `/`, `?`.
  The queue holds up to `MAX_QUEUED = 32` keys, and later keys are dropped. Esc, `q` and ⌃C
  still leave at once and drop the queue silently.
- **Settled.** A frame settles the move when the cursor's line has been seen, or when the view
  is at the history's top. That means one of:
  - the alternate screen;
  - `offset >= count` (scrolled back over every row ever counted, so no history was trimmed);
  - a trimmed top found by the 1 s rule after the view answered (moved up since the key).

  A top "found" while the view never moved may be a slow answer, so it does not settle.
- **Replay.** A settled move replays the queue in order through `act`. Replay stops at a key
  that scrolls, which resumes on the next frame; at one that is provisional again, which waits
  again; and at a yank or exit. Keys typed during a replay join the queue's end.
- **Give up.** If the view does not move for `COLLECT_TIMEOUT` after the key, the queue is
  dropped. If it held a yank, copy mode exits with `Cancelled::Interrupted` ("Copy cancelled").
  A `y` or Enter past the bound cancels the same way. Never a shorter text.
- **At the top already.** Nothing waits when the view is already at the top: no history,
  `offset >= count`, or the alternate screen. `g V j y` there yanks on the key.
- **No count.** Without a count (the gpui fake backend), nothing waits: lines move with the
  screen anyway. So the gpui tests are unchanged.

### Tests (core `copy_mode.rs`, 69)

- New:
  - `g_v_shift_g_y_typed_before_gs_frame_yanks_everything`: the Codex scenario, 100 lines.
    After the held answer lands, the yank holds all 104 lines.
  - `typed_ahead_over_a_slow_daemon_still_yanks_everything`: every answer is late. Full text.
  - `typed_ahead_over_a_trimmed_history_waits_for_its_top_then_yanks_everything`: the history
    is capped and trimmed, `g V G y` typed ahead, and full text after the 1 s top.
  - `a_move_whose_frame_never_comes_drops_the_queue_and_a_yank_warns`: the answer is lost.
    After 1 s copy mode exits with `Interrupted` and no yank. Without a yank queued, the keys
    are dropped and copy mode stays.
  - `escape_leaves_at_once_while_keys_wait`.
  - `the_queue_holds_a_bounded_number_of_keys`: `g` plus 40 `j` ends at line 32. A `y` past the
    bound cancels with `Interrupted`.
  - `at_the_history_top_nothing_waits`.
- Changed: `keys_faster_than_frames_never_lose_the_cursor`. The second `k` typed before the
  first's frame now replays (h8, then h7) instead of being lost.
- Mutations:
  - Turning queueing off fails 5 tests, including the Codex one (short text).
  - Trusting a found top without movement fails the cancel test.

### Gate (Windows; `CARGO_BUILD_JOBS=4`)

- **fmt:** root and `crates/app-gpui` clean.
- **Workspace clippy** `-D warnings`: clean.
- **Core tests** `--no-fail-fast`: 944 passed, 8 failed (the known G30 Windows failures).
- **gpui cross-clippy** `aarch64-apple-darwin --all-targets -D warnings`: clean (no gpui
  change).

### Left for later

- `g` (or `k` at the top) on a trimmed history whose view is already at the top, with that top
  not yet found: the view cannot move, so after 1 s the queued keys are dropped (a queued yank
  warns). Retyping works, since the top is found by then.
- Keys past the bound (other than a yank) are dropped silently. This is harmless for held
  motion keys.

## Fix round 4 (Codex)

`rx-f3b`, on top of `0fbe421`. Commit `e170e40`.

### Bug

`CopyMode::observe` returned `interrupted()` on any frame with `ended` set. That included a
session that had already ended before copy mode was entered. So ⇧⌘X on an exited pane, to copy
its final log, closed at once. The test `the_session_ending_leaves` pinned this ("Also when it
had ended before the first frame").

### Fix

- **Ended before entry.** `CopyMode::ended` records the session's state at the first frame. A
  session that had already ended stays copyable: its last screen is readable, and motions,
  selection and yank work.
- **Ended during copy mode.** Only a live→ended change while copy mode is on leaves. When a
  yank was waiting, it leaves with `Cancelled::Interrupted` (the "Copy cancelled" warning).
- **Scrolls on an ended session** may go unanswered. A yank waiting on one is cancelled by the
  usual 1 s wait (`NotShown`) or the round-3 queue rule. It is never partial.
- **Test literals.** Three test literals from earlier rounds (`want.join("…")`) held a raw
  newline inside the quotes instead of `\n`. That is the same value, but now written as `\n`.

### Tests

- Core `copy_mode.rs`, 71 tests:
  - `the_session_ending_leaves` now covers only the live→ended case, with no warning when no
    yank was waiting.
  - New `an_ended_session_can_be_copied`. It enters on an ended pane (`Rig::with_ended`), then
    `k k V j y` yanks "log one\nlog two". A yank over rows above the screen whose scroll goes
    unanswered is cancelled after the wait, with no yank.
  - New `a_session_ending_while_a_yank_waits_warns`: live→ended mid-collect gives
    `Interrupted` and no yank.
- gpui `tests/copy_mode.rs` (Mac only): new `an_ended_pane_can_be_copied`. With the fake
  session's `exit` set before ⇧⌘X, copy mode stays on, and `k shift-v j y` puts both lines on
  the clipboard. `the_session_ending_leaves`, which enters live and then ends, is unchanged.

### Gate (Windows; `CARGO_BUILD_JOBS=4`)

- **fmt:** root and `crates/app-gpui` clean.
- **Workspace clippy** `-D warnings`: clean.
- **Core tests** `--no-fail-fast`: 946 passed, 8 failed (the known G30 Windows failures).
- **gpui cross-clippy** `aarch64-apple-darwin --all-targets -D warnings`: clean.
