# Task G3 report: terminal input (keys through `core::input`, IME, clipboard, mouse selection, focus)

Worktree `/Users/admin/WebstormProjects/22nd-gp-g3`, branch `gp-g3`, base `d5603d8` (G2 fix round). Not pushed or merged.

- `a552c5c app-gpui: terminal keys, IME and clipboard through core input`

## Status

DONE. Only app-gpui files changed; `git diff --stat HEAD~1 -- . ':!crates/app-gpui'` is empty.

## What was built

### `src/terminal/input.rs`
- `modifiers(&gpui::Modifiers) -> core::input::Modifiers`. On the Mac, Cmd sets both `mac_cmd` and `command`, as egui does.
- `key(name) -> Option<Key>` maps gpui key names to core keys: named keys, punctuation (shifted symbols too), letters, digits and F-keys. Letters, digits and F-keys are matched through `Key::name`.
- `key_events(&KeyDownEvent) -> Vec<InputEvent>` gives the `Key` press only. Text comes from the input handler.
- `bind_keys(cx)` binds `cmd-c` → `Copy` and `cmd-v` → `Paste` in `Terminal`. `keymap::install` calls it, which is one added line in `keymap.rs`. It is bound after `bindings()`, so `Copy` takes precedence over `CopySelection` on ⌘C, and the view handles both the same way. `bindings()` is unchanged, so `every_binding_parses_back_to_core` is unaffected.

### `src/terminal/ime.rs`
- `ImeModel` and `ImeEffect` are spike 1's, verbatim, with their 13 tests.
- `commit_bytes` is kept as it was in the spike, but nothing uses it. Its doc says so: commits go through core's `translate`, so the bytes stay egui's.
- `strip_c0(&str) -> Cow<str>` drops C0 controls except `\r`, `\n` and `\t`. It is applied to IME commits only. It has one unit test.
- `TermInputHandler { view }` implements `InputHandler` directly, with `apple_press_and_hold_enabled() = false`. Every call is forwarded to `TerminalView`'s `EntityInputHandler` impl, which `ime_probe` (the Harness) drives as well.

### `src/terminal/view.rs`
- **`feed(events)`.** Every batch goes through `translate(state.platform, …, held, &screen, has_selection, …, cell.h)`. This mirrors egui's `handle_input`:
  - Only the caller's focused pane types.
  - It handles quit (deferred `dispatch_action(Quit)`), the preedit, copy (non-empty selection text goes to the clipboard; the Mac keeps the selection), and bytes.
  - Bytes clear the selection, restart the blink, jump back to the live output when scrolled back, and go to `backend.write`.
- **Key down.**
  - A key whose `translate` gives bytes first ends any open composition. The commit is prepended to the same batch, so the word goes out before the key. Then the key stops propagation.
  - Plain text keys and ⌘ chords propagate. The text arrives through the input handler, and macOS menus (⌘H, ⌘\`) keep working.
  - `held` follows key-down and `ModifiersChanged`.
- **IME calls.**
  - `replace_text_in_range` gives `Ime(Commit(strip_c0))` when marked text existed, else `Text`.
  - `replace_and_mark_text_in_range` gives `Ime(Preedit)`.
  - `unmark_text` commits.
  - `bounds_for_range` is the cursor cell, shifted right by one cell per grapheme of the preedit before `range`.
  - All of these are ignored while the pane is not the caller's focused one.
- **The composition ends (committed in place)** on:
  - gpui blur (`cx.on_blur`);
  - window deactivation (the existing activation observer);
  - `set_focused(false)`;
  - a mouse press;
  - a paste;
  - a key that types.

  Ending it twice is harmless: the second time is a no-op.
- **Clipboard.** The `Copy` / `CopySelection` actions give `InputEvent::Copy`. `Paste` gives `InputEvent::Paste(clipboard text)`, through `clipboard_action` inside `translate`.
- **Mouse selection.** A left press focuses the view's handle, emits `TerminalEvent::Pressed` (new `EventEmitter`, for G5a to focus the pane), and clears the selection. A drag to another cell starts `Anchored::start(press)` and then follows with `drag_to`. A click without a drag clears the selection. Release also clears the press when it happens outside the pane (`on_mouse_up_out`).
- **The wheel.** `hovered` is now real: the scroll position is inside the pane's bounds from the last frame. It was hard-coded to `true` in G2. Any hovered pane scrolls, focused or not, as in egui.
- **Carry: preedit plate.** `SceneColors::preedit_bg` is the pane surface when one is set, else `term_bg`. The element paints it. A contrast pair `terminal preedit on pane` (`term_fg` on `pane`) was appended; it passes in Dark and Light.
- `TerminalView::new` still does not call `set_wakeup`. The new `ime()` accessor exists for tests.

### `src/terminal/element.rs`
- paint registers `window.handle_input(&focus, TermInputHandler { view })`. While the view is focused, it also registers `ime_probe::register(&view)`.

### `src/running.rs` (demo hook)
- The demo terminal takes the keyboard on its first frame, so the hand checks can type. It is still in-process only and still removed by G5a.

### `KNOWN-GAPS.md` (new)
- The Option-as-Meta-while-composing patch recipe (vendored `gpui_macos/src/window.rs`, an opt-in to skip the IME-first path when Alt is held). **Not applied.**
- The platform-side composition-across-focus gap (no `discardMarkedText`).
- VoiceOver and Windows.

## Tests

`tests/terminal_input.rs` has 22 tests, all passing. The brief's 19, with egui's names where they exist:
- Keys and text:
  - `plain_letter_is_sent_once_via_text`
  - `ctrl_letter_is_control_byte`
  - `shift_enter_is_esc_cr` (also checks that Enter gives CR only, not CR plus the LF text)
  - `arrow_up_is_ss3`
  - `mac_option_text_is_plain` (a real keystroke `alt-b` with `key_char` `∫`, through `dispatch_keystroke`)
  - `cmd_keys_are_not_typed_and_cmd_q_quits`
- Clipboard:
  - `mac_copy_keeps_the_selection`
  - `mac_copy_without_selection_sends_nothing`
  - `paste_uses_bracketed_mode`
  - `mac_bracketed_paste_keeps_crlf_as_m4`
- IME:
  - `ime_commit_is_sent_once_even_with_matching_text`
  - `preedit_is_not_sent`
  - `telex_tieengs_vieetj_sends_exact_bytes` (exact bytes `74 69 e1babf 6e 67 20 76 69 e1bb87 74`)
  - `ime_commit_with_c0_is_filtered`
  - `blur_ends_composition_in_terminal`: two panes; `việ` is composed in A, then B is clicked. A gets `việ` exactly once and B nothing. Redraws write nothing more. Typing then goes to B only. A composition in B followed by window deactivation is committed in B.
- Mouse and focus:
  - `wheel_points_become_lines_only_when_hovered` (inside, outside and fractions, on an unfocused pane)
  - `drag_selects_and_copy_takes_text`
  - `copy_after_scrolling_takes_the_selected_text`
  - `unfocused_view_sends_nothing`

Three extra tests:
- `typing_while_scrolled_back_jumps_to_the_live_output`
- `ime_candidate_window_sits_at_the_cursor`
- `a_key_that_types_ends_the_composition_first` (`viê` then ⌃C gives `viê\x03`)

New unit tests:
- input: `gpui_names_map_to_core_keys`, `modifiers_map_like_egui_on_mac`, `key_events_give_the_press_only`;
- ime: `strip_c0_keeps_line_breaks_and_tabs`, plus the 13 spike tests.

Red checks:
- Step 2 failed to compile, as expected: the view had no input handler.
- After the tests passed, I made `end_composition` a no-op, and `blur_ends_composition_in_terminal` failed. The code was then restored.

## Gates

**GPUI Gate** (`scripts/cargo.sh`, target `22nd-gpui-target`):
- fmt: ok.
- clippy `--all-targets -D warnings`: ok, re-run after a touch to force the check.
- test: lib 65, harness 1, kit 12, smoke 10, terminal 8, terminal_input 22. All pass.
- Both `tree` greps print nothing.
- `build --release` was **not run**: the controller's rule is no release builds unless one is needed.

**Main Gate** (target `22nd/target`):
- fmt: ok.
- clippy ×3 (all-targets, workspace, Windows all-targets): ok.
- `check-standalone`: ok.
- `cargo test --workspace --no-fail-fast`: 1669 passed, 1 failed. The failure was `twenty2nd` `workspace_view::tests::notify_view_tests::run_to_wait_notifies_once_unread_dot_clears_on_select`, in egui code this task does not touch. It is a timing flake: it passed twice on rerun, and in the light run. That makes 1670, the same count as G2.
- Light scheme: 436 passed, 0 failed.

## Owner hand checks (for G12)

Run `TWENTY2ND_GPUI_DEMO='' scripts/run.sh -- --in-process` from `crates/app-gpui`. This needs a release build. The demo terminal has the keyboard.

1. **Live Simple Telex:** `echo tieengs vieetj` then Return should print `tiếng việt`. An underlined inline preedit should show while composing, and the candidate window should open at the cursor.
2. **Telex mid-word, then a focus change.** Type `vie` (composing).
   - Then ⌘-Tab away and back, and type `e`. Expected: `vie` was committed once, with no `viêe` and nothing doubled.
   - Once G5a has more panes: compose, click another pane, then type. Expected: the first pane keeps `vie` and the second starts a fresh word.

   If AppKit carries the marked text over, that is the `discardMarkedText` gap in KNOWN-GAPS.md.
3. **Keys:**
   - ⌃C interrupts `cat`;
   - ↑ recalls history;
   - Option+b types `∫`;
   - ⌘K types nothing;
   - holding `a` repeats it (no accent picker).
4. **Clipboard:** drag-select some text, then ⌘C; it pastes elsewhere correctly. ⌘V of a two-line text in zsh is a bracketed paste.
5. **Wheel:** the wheel scrolls back. Typing then jumps back to the live output.

## Concerns

- **Commit, not drop, on focus change.** I followed the carry and the G1b pattern. The platform-side leak remains an owner check; see Hand check 2.
- **One-line edits outside the brief's file list:**
  - `keymap.rs`: `install` calls `terminal::input::bind_keys`.
  - `running.rs`: the demo focus.
  - `palette.rs`: one appended pair.
- **`TerminalEvent::Pressed` is new.** G5a should subscribe to it to set the pane focus (`set_focused`). The view only takes the gpui keyboard focus itself.
- **Candidate-window offset is approximate for CJK.** It counts one cell per grapheme of the preedit; app-gpui has no unicode-width dependency. For Vietnamese it is exact.
- **The release build was not run here.**

## Fix round 1

Commit: `app-gpui: terminal fix round 1 (drag-select follows the pointer outside the pane)`, on `gp-g3`. Only app-gpui files changed.

1. **(Important) A drag-select now follows the pointer outside the pane.**
   - The div's `on_mouse_move` listener only fires while its hitbox is hovered, so it was removed.
   - While `TerminalView::dragging()` is true (a left press is held), the element's paint registers a window-wide `window.on_mouse_event::<MouseMoveEvent>` in the bubble phase. It calls `drag_move`, which keeps `cell_at`'s clamping to the grid.
   - The release (`on_mouse_up` / `on_mouse_up_out`) ends the drag.
   - New test: `drag_outside_the_pane_selects_to_the_clamped_edge`. The terminal sits in a 640×400 box; a drag from (6, 0) to (1100, 760) selects (6, 0)–(79, 23), and the release ends the drag.
   - Red check: with the window-wide listener disabled, this test and the 3 other drag tests fail.
2. **(Minor) A one-cell drag selects nothing.** This is egui's click rule and is kept. It is now documented in `drag_move`'s doc and in KNOWN-GAPS.md.
6. **(Minor) `commit_bytes`** is kept and documented as unused (spike 1's file "as is" with its 13 tests).

Carried, no change:
- **#4: composing, then ⌃C, commits first** (`viê\x03`). This is deliberate: it matches G1b's "end the composition before a key action", and Apple Telex does the same itself (spike 1, caveat 3).
- **#5:** the CJK candidate-window offset (one cell per grapheme).
- **#3:** see the added hand check below.

**Added owner hand check (2b).** With Simple Telex, compose `vie` and then:
- press ⌃C;
- separately, click inside the same pane.

Then type `e`. Expected: the shell got `vie` once (then ^C), and the new `e` starts a fresh word, with no `viêe` or doubled characters. AppKit may still hold the marked text after our local commit; that is the `discardMarkedText` gap.

Gates:
- **GPUI Gate:** fmt; clippy `--all-targets -D warnings` (after a touch); tests lib 65, harness 1, kit 12, smoke 10, terminal 8, terminal_input 23, all passing; both tree greps empty.
- **Main workspace:** untouched (the diff outside app-gpui is empty). fmt, `clippy --workspace --all-targets -D warnings` and `check-standalone` all OK.
