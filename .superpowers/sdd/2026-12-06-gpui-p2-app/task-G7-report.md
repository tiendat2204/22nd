# Task G7 report: find bar and launcher

**Status:** DONE_WITH_CONCERNS (see Concerns). Branch `gp-g7`, worktree `/Users/admin/WebstormProjects/22nd-gp-g7`.

- `gpui-port` (9475523: the G5a fix round and FW2) was merged in mid-task, as a fast-forward from ce4958f. The work was stashed, merged and reapplied, then adapted to `SharedCore::with` / `with_mut`.
- Commit: `63ca770 app-gpui: find bar and launcher`, with the Co-Authored-By trailer.
- Nothing was pushed or merged.
- Only app-gpui files changed: `git diff --stat HEAD~1 -- . ':!crates/app-gpui'` is empty.

## Find bar

**`src/find_bar.rs` (new)**
- The bar is docked at the pane's top-right: `BAR_W` 400 (narrower panes get a narrower bar), `BAR_H` 42, margin 8.
- Its key context is `Find`. It is drawn on `card` with `rule` hairlines on the top, bottom and left.
- Contents, left to right:
  - the `TextField` (placeholder `find`);
  - the `Aa` toggle: `bg` on `fg` when on, `dim` otherwise;
  - the counter: `dim`, or `faint` when nothing was found. It shows `…` while the answer is awaited and a trailing `*` for a visible-screen-only search;
  - ↑, ↓ and ×, built with `kit::icon_button`.
- `FindInputs { nav, close, user_input }` gathers what arrived since the last update; `take(now, focused)` turns it into one `FindFrame`.
- `repaint_timer(repaint_after)` notifies the view when the next frame is due (the debounce, or a lost search's retry).

**`src/terminal/view.rs` (G7 block appended, plus small hooks)**
- The model is `state.find` (in the core). The view owns the field (`find_ui`), `find_in` and `find_timer`.
- **Opening and keys**
  - `Find` (⌘F) opens the bar, or calls `focus_field()` when it is already open.
  - `FindNext` / `FindPrev` (⌘G / ⇧⌘G) set `nav`. Both are bound in the `Terminal` and `Find` contexts and handled on the pane div.
  - Field events:
    - `Changed` → `query_mut`, and it counts as user input;
    - `Submitted { shift }` → `nav`;
    - `Escaped` → `close`.
  - The ↑ / ↓ buttons call `navigate` at once, as egui does. × sets `close`.
- **Each render (`find_frame`)**
  1. Build the `FindFrame` and call `FindBar::update`.
  2. On close: drop the bar and the field, and the terminal takes the keyboard.
  3. `want_focus_take()` focuses the field; `field_gained_focus()` runs while the field has focus.
  4. An unfocused pane whose field still holds the keyboard calls `window.blur`.
  5. The timer is set from `repaint_after`.
- **Clock:** `FindFrame.now` is the view's clock. `TerminalView::in_core` now aligns `clock_zero` with `WorkspaceCore::clock`, so the find frames and the blink share the core's clock. Standalone views keep their own monotonic clock.
- **`FindBar::hidden()`** stays the shell's job: G5a's `sync_views` calls it when a pane leaves the drawn set. Nothing calls it merely because a view was not re-rendered.
- **Keys never reach the PTY.** The terminal's `on_key_down` returns early while the bar's field holds the window's focus, so ⌃C, PageUp and other unbound keys are not typed. The field's own bindings (Enter, Esc, ⌘V, arrows) win by depth.
- **User input** is marked for keys and text that reach the terminal, for the wheel over the pane and for a press in the terminal. A press in the terminal also calls `terminal_clicked()`.
- **A press on the bar** stops propagation and occludes. On an unfocused pane it calls `focus_field()` and emits `TerminalEvent::Pressed`, so the shell focuses that pane.

## Launcher

**`src/launcher.rs` (new): `LauncherView` entity over `SharedCore`**
- **Keys.** Every step goes through the core's ranking commands, as the ruling requires:
  - `Changed` → `launcher_set_query`;
  - Enter → `launcher_accept`;
  - Esc → `launcher_key(Escape)`;
  - `Nav` Up / Down / Left / Right / Tab → `launcher_key(.., caret_at_end)`;
  - while the submenu is open, ← and → are captured from the field (`capture_action` on `text_field::Left` / `Right`), wherever the caret is.
- **Mouse.**
  - Hovering a row selects it, and an agent row opens its submenu.
  - A click on a row picks it (`launcher_outcome`); a click on the `›` zone opens the submenu.
  - Hovering or clicking a submenu row selects or picks that account (`pick_sub`).
- **Effects** go to the shell as `LauncherEvent::Applied(Effects)`, which calls `effects::apply`.
- **Closing.**
  - An outside click closes it, except a press on the popup, the submenu or the anchor `+`, which toggles itself.
  - Losing window activation closes it.
  - Every close goes through `launcher_key(Escape)`.
- **Layout follows egui.**
  - Width `WIDTH` (400), clamped to the window with an 8 pt margin; placed 2 pt under the anchor.
  - The list scrolls past 312 (or the window's room), and a selection moved by key is scrolled into view (`reveal_take`).
  - Section captions are tracked `dim` caps. The selected row is `selection` with a 2 pt `fg` edge.
  - Hints, details and the footer are `faint`; agent badges come from `badge`.
  - The account submenu is 248 wide, to the right of the popup, or to its left when it does not fit, at its row's height. Its detail uses `detail_color` (status meaning).

**Shell integration**
- `Shell::launcher` is created in `Shell::new`.
- `effects::apply` takes `pending_launcher`, then calls `LauncherView::open`: the field is emptied and gets the keyboard.
- `render` mounts the launcher only while `core.launcher_live()`, which closes it under a dialog or an accounts band.
- Opening it unfocuses the panes (G5a's `sync_focus`), so an open terminal composition is committed where it was typed.
- **TODO(G7) removed:** `escape_unseen` no longer touches the launcher, which takes its own Esc. Its dialog half is kept and marked TODO(G8).

**Held keys (`held_launcher_and_agent_keys_fire_once`)**
- The problem: gpui runs a key binding's action before any key listener can see `KeyDownEvent::is_held`, and macOS does not deliver keyUp for ⌘ chords, so key-up tracking cannot work.
- The mechanism:
  1. A keystroke interceptor notes when a fire-once chord is typed in the main window. The fire-once commands are `CloseTab`, `ClosePane`, `OpenLauncher`, `NewClaudeTab` and `NewCodexTab` (`shell::fires_once`), with their keystrokes taken from `keymap::bindings()`.
  2. That command's action handler then `propagate()`s instead of running.
  3. The shell root's `capture_key_down` (`held_chord`) runs the command only when `!is_held`.
- Actions dispatched without a keystroke (menus, `Harness::command`) run as before.
- **Note:** a first try stopped propagation in the interceptor. Its key listener was never reached, because gpui then calls only the first listener on the path.

## Tests (TDD note)
The find code was written first and its 12 tests then passed at once. The launcher tests were written before the shell integration and failed until it was in (12 of 13 failed while the interceptor stopped propagation).

Mutation checks, all restored afterwards:
- **Find:**
  - with the field key guard off, `typing_and_keys…` fails;
  - with no `Pressed` from the bar, `clicking_the_find_field…` fails;
  - with a dead debounce timer, the debounce, ellipsis, case, next/prev and visible-only tests fail.
- **Launcher:**
  - ignoring `is_held` makes `held_…` fail;
  - without `launcher_live`, and with no outside-click close, `an_outside_click_and_a_dialog_close_it` fails.

**`tests/find.rs` (12).** It mounts a standalone view over a `Probe` backend (the fake plus counted, holdable searches); the brief's 11 plus one:
- `cmd_f_opens_and_focuses_the_field`
- `typing_and_keys_in_the_bar_never_reach_the_pty`: the query is `fpasted`, because gpui's ↑ is the field's Nav and does not move the caret as egui's did.
- `ime_composition_works_in_the_field`
- `next_and_prev_wrap_around`: also the ↑ / ↓ buttons.
- `matching_case_narrows_the_results`: the `Aa` click.
- `escape_closes_and_the_terminal_types_again`: also ×.
- `search_is_debounced_and_not_repeated_while_idle`: no search at 50 ms, one at 150 ms (fake clock), none while idle, and once more after output.
- `counter_shows_an_ellipsis_until_the_reply_arrives`: the answer lands through the view's waker.
- `a_visible_only_backend_is_marked`
- `a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back` (the extra one)
- `text_committed_as_the_find_bar_closes_stays_out_of_the_shell`: a composition still open, and a commit just before Esc.
- `clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane`: the whole shell.

**`tests/launcher.rs` (13).** Through the whole shell; the brief's 12 plus one:
- `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it`
- `cmd_t_hangs_under_the_focused_groups_plus`
- `an_outside_click_and_a_dialog_close_it`
- `typing_filters_tabs_worktrees_and_commands_across_worktrees`
- `enter_on_terminal_spawns_one_shell_in_the_focused_group`
- `enter_in_the_same_frame_as_typing_acts_on_the_new_rows`
- `only_installed_tools_are_offered`
- `picking_a_tab_or_worktree_focuses_it`: also a row click.
- `typing_never_reaches_the_pty_and_ime_works`
- `a_composition_open_in_a_pane_ends_where_it_was_typed_when_the_launcher_opens` (the extra one; Review Focus 5)
- `held_launcher_and_agent_keys_fire_once`: holding ⌘T, ⌘K and ⌘W fires once; held ⌘] still repeats.
- `no_repaint_loop_while_open`
- `accounts::claude_account_submenu_spawns_with_that_account_and_records_it` (unix): a temp `AccountsHome`, a `.codex` dir, an empty login PATH. It covers ↓ → ↑ ↵ to `work`, attribution to `work` while the picker stays on `side`, ← closing the submenu, and a click on `system`.

**Other test changes**
- Harness (append only): `hold(keystroke, repeats)`, which sends a key-down, `is_held` repeats, then a key-up.
- `palette::contrast_pairs`: 17 G7 pairs appended (find counter, case toggle, launcher rows, details, captions, footer, account error). All are ≥ 4.5:1 in Dark and Light.

## Gates
- **GPUI Gate:**
  - `fmt --check`: clean.
  - `clippy --all-targets -D warnings`: clean.
  - `cargo test`: **248 passed, 0 failed** (lib 76, find 12, groups 18, harness 1, header 5, kit 12, launcher 13, settings_window 22, shell 13, sidebar 18, smoke 10, status_line 17, terminal 8, terminal_input 23).
  - Both `tree` greps print nothing.
  - `build --release`: **not run** (the rule is no release builds unless needed for a hand check).
- **Main workspace** (untouched by this task): `cargo fmt --check` clean, `clippy --workspace --all-targets -D warnings` clean, `check-standalone.sh` ok.
- No flakes seen.

## Owner hand checks
Run `scripts/run.sh` from `crates/app-gpui` (it needs a release build).

1. **Find (⌘F):**
   - The bar sits at the top-right of the pane and the field has the cursor.
   - Typing highlights matches after about 0.15 s. Enter / ⇧Enter and ⌘G / ⇧⌘G move through them, and the counter wraps.
   - `Aa` narrows the results.
   - Esc closes the bar and the terminal types again.
   - With `cat` running in the pane, ⌃C pressed in the field must not interrupt it.
   - Clicking the field of another pane's bar focuses that pane.
2. **Launcher:**
   - ⌘T, ⌘K and `+` open it under the focused group's `+`, and Esc closes it.
   - An outside click or ⌘-Tab away closes it.
   - Hover over an agent row opens its account submenu.
   - Hold ⌘T: it must open once and not flicker. Hold ⌘W over 3 panes: exactly one closes.
   - **Also check:** with ⌘ held, tap T twice. Expected: open, then closed. This checks that a second tap is not taken for a repeat.
3. **Telex (from G1b and G3):**
   - In the find field, compose `vie`, then click another field or another pane, then type `e`. Expected: no `viêe` and nothing doubled.
   - Compose in a pane, then press ⌘T. Expected: the word is committed once in the pane, and the launcher's field starts empty.
   - Compose in the field, then ⌘-Tab away and back, and type.
   - Compose in a pane, then press ⌃C. Expected: `vie` is committed, then `^C`.
   - If AppKit carries the marked text across the focus change, that is the known `discardMarkedText` gap (KNOWN-GAPS.md).
4. **Look against Rex:**
   - square card popups with hairlines;
   - neutral rows, a `selection` row with an `fg` edge;
   - faint hints;
   - colour only in the agent badges and the account status.

## Concerns
1. **Held-key detection depends on gpui internals.** It relies on the interceptor running before the bindings, and on a propagating action reaching the key listeners. Both are confirmed at this gpui rev and covered by the test. A gpui bump could change either.
2. **⌘W / ⌘T while focus is in the Settings window** do not reach this path, because the interceptor only notes chords typed in the main window.
3. **Behaviour that differs from egui:**
   - **↑ in the find field** fires Nav (nothing happens) instead of moving the caret to the start.
   - **Find's `user_input`** also counts typing in the query, as egui did, because egui's text events stay in its input.
4. **The `open(anchor)` signature is not followed.** It is `open(window, cx)`: the anchor is always read live from `core.launcher.anchor()`, so a move to another group's `+` is followed.
5. **The release build was not run here.**

## Fix round 1

Commits on `gp-g7`:
- `51a283a` merges `gpui-port` at a64dd56 (G10 Glass, G5b tab DnD). There were conflicts in `palette.rs` and `shell/mod.rs`; both sides were kept: Shell fields, `Shell::new` and the render slots, with the launcher mounted before G5b's drop overlay.
- `1b986c2` is `app-gpui: G7 fix round 1`.

Since then `gpui-port` has moved on to G9b (f0498fa). That merge is not in this branch. The only diff outside app-gpui against `gpui-port` is G9b's own.

1. **(Important) A whole-shell test for the `FindBar::hidden()` contract.**
   - The new test is `a_bar_on_a_tab_switched_away_and_back_gets_its_field_back`. It presses ⌘F in tab A, opens a new tab (A is no longer drawn), then runs `SelectTab(0)`.
   - It asserts that A's find field has the window's keyboard again, that "zq" lands in A's query, and that no PTY write happened.
   - **Mutation check:** with the `hidden()` loop in `Shell::sync_views` replaced by a no-op, this test fails ("the field has the keys again"). The code was restored afterwards.
2. **`typed_chord` cannot go stale.**
   - The interceptor now also clears the note at the end of the effect cycle: `cx.defer(move |_| typed.set(None))`.
   - The comment at the mechanism names the two gpui invariants it relies on (rev ce8287d, `Window::dispatch_key_event`): interceptors run before binding matching, and a propagating action lets the key event reach the key listeners, with the root's capture listener first.
   - No dedicated test: a stale note cannot be produced through the Harness. `held_launcher_and_agent_keys_fire_once` and the ⌘T / ⌘K toggle tests still pass with the deferred clear.
4. **Buttons on an unfocused pane's bar take the pane.**
   - The bar now has a capture-phase `capture_any_mouse_down` (`find_bar_takes_pane`). On an unfocused pane it calls `focus_field()` and emits `Pressed`, before `Aa` / ↑ / ↓ / × stop propagation.
   - The bubble-phase handler only stops propagation.
   - New test `clicking_a_button_on_an_unfocused_panes_bar_focuses_that_pane` covers `Aa` (the pane takes the focus, its field the keys, and the toggle still flips) and ↓.
   - **Mutation check:** without the capture listener, this test and `clicking_the_find_field…` fail.
5. **↑ / ↓ in the find field go to the start / end** (egui's one-line field).
   - `Nav(Up)` / `Nav(Down)` call the new `TextField::caret_to(end)`, a small addition to the kit that ends any composition first.
   - New test `up_and_down_in_the_field_go_to_its_start_and_end`.
   - **Mutation check:** with `caret_to` a no-op, it fails.
   - The earlier "↑ in the field does not move the caret" concern is resolved.

Carried, no action: #6 (focus while a dialog is up) is a note for G8; #7 (the offset clock) is accepted.

### Gates
- **GPUI:**
  - fmt: clean.
  - clippy `--all-targets -D warnings`: clean.
  - `cargo test`: **278 passed, 0 failed** across 18 binaries (find 15, launcher 13).
  - Both tree greps print nothing.
  - No release build: the coordinator said to skip it.
  - The first test run fell on the disk-full window and showed only 202 tests. The rerun after the cleanup is the one counted.
- **Main workspace** (not touched by this task): fmt, clippy `--all-targets -D warnings` and `check-standalone`: all clean.
