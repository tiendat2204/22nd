# Task G1 review: macOS text-editing keys (rx-g1, 831bc12)

Reviewed: `git diff 6a22cdf...rx-g1` (8 files, +412/-8), against `g-batch.md`, research row 1 and §5 G1,
`task-G1-report.md` and `../rex-parity-2/common.md`. app-gpui was read, not run. I ran one cargo command,
`cargo test -p twenty2nd-core --lib text_edit` (target `22nd-targets/g1`): all 8 G1 tests pass (7 in
`terminal::input::tests::text_edit`, plus `terminals_follow_the_text_edit_keys`). gpui-port moved during the
review (F3 merged at 4d05990, F5b at 76aaa22). The merge checks below use its tip, 0dbfa26.

## Critical

None.

## Important

None.

## Minor

1. **There is no way to turn the bytes off, and ⌘← sends ^A to full-screen programs.**
   `crates/core/src/terminal/input.rs:84` (`TEXT_EDIT`), `:113` (`EditKeys::effective`).
   - Scenario: a vim user in normal mode presses ⌘← out of habit on `port = 8080`. vim reads ^A as
     "increment", so the line silently becomes `port = 8081`. Before G1, ⌘← did nothing.
   - Same with a `C-a` tmux prefix, or GNU screen's default prefix: ⌘← now starts a prefix sequence, and
     the next key runs a tmux or screen command.
   - ⌥→ in vim insert mode sends ESC f. That leaves insert mode, and `f` then swallows the next key.
   - This is the same convention as iTerm2's "Natural Text Editing" preset and Ghostty's macOS default
     keybinds. Both send these bytes unconditionally, alternate screen or not. So gating on the alternate
     screen would be a departure from both, and I do not ask for it.
   - The gap is the opt-out. In 22nd the only way to stop a chord typing is to bind it to some command in
     `keybindings.json`. iTerm and Ghostty both let the user unbind it.
   - Fix (later, owner call): let `keybindings.json` free a text-edit chord, or add a Settings toggle that
     clears `Features::text_edit_keys`' effect. Add it to the report's "Later" list next to the zsh ^U item.

2. **Nothing pins copy mode's precedence over the five chords.**
   - The order holds today. On merged gpui-port, `on_key_down` (`crates/app-gpui/src/terminal/view.rs:802-816`
     in the merge tree) takes every key in copy mode before `key_down_with`. ⌥←/⌥→ become `CopyKey::Left`/`Right`
     and stop there. ⌘←, ⌘→ and ⌘⌫ get `None` from `copy_key` (it refuses `platform`) and propagate, so
     nothing types them.
   - But F3's guard test `copy_mode_keys_never_reach_the_session` (`crates/app-gpui/tests/copy_mode.rs:88`)
     cannot cover G1. It presses only unmodified and ⌃ keys. It also mounts a standalone
     `TerminalView::new` (`copy_mode.rs:38`), whose `edit_keys` stay `NONE`, so adding the chords there
     would prove nothing.
   - Scenario: a later refactor hoists `key_down_with` (or the probe) above the copy-mode branch. In copy
     mode ⌥← then types ESC b and ⌘⌫ types ^U into the shell, killing the user's typed line. Every test
     stays green.
   - Fix: in `flows.rs`, enter copy mode with ⇧⌘X on a shell pane, press
     `cmd-left cmd-right cmd-backspace alt-left alt-right`, and assert `writes_since(&h, mark)` is empty.
     Doing this in the merge commit is fine.

3. **The flows test has raw control bytes in its source.** `crates/app-gpui/tests/flows.rs:976` and `:998`.
   - The byte strings hold literal 0x01, 0x05, 0x15, 0x1B and 0x7F characters, not escapes.
   - Scenario: `git diff` and most terminals render line 976 as `b"bf"`. A reviewer reads it as "expects
     `bf`". Also, an editor or formatter that strips control characters silently changes the expectation.
   - Fix: write `b"\x01\x05\x15\x1bb\x1bf\x1b\x7f"` and `b"\x05"`.

4. **Two docs still say a ⌘ chord is never typed.**
   - `crates/app-gpui/src/menu.rs:15-16` says every menu chord has ⌘, "on macOS a ⌘ chord is never typed into
     a PTY (`is_app_chord`), so no chord the terminal needs is taken".
   - `crates/core/src/terminal/input.rs:63` says "Mac: anything with Cmd".
   - Both are now false for ⌘←, ⌘→ and ⌘⌫.
   - Scenario: an author adding a menu item, or a G5 or row-13 chord, relies on the menu.rs argument and
     never checks the G1 table.
   - Behaviour is still right: a bound chord wins, both through gpui dispatch order and through
     `EditKeys`. Only the reasoning in the docs is stale.
   - Fix: add "except the free G1 text-editing chords (`EditKeys`); a chord bound to a command still wins" to
     both docs.

## What was checked and holds

- **Byte mapping.**
  - The table is right: ⌘← ^A, ⌘→ ^E, ⌘⌫ ^U, ⌥← ESC b, ⌥→ ESC f. These are iTerm2's natural-editing and
    Ghostty's macOS values.
  - Matches are exact. `pressed` compares ctrl, alt, shift and cmd, so ⇧⌘←, ⌥⌘←, ⌃← and ⌥⌘⌫ do not match.
    `modifiers()` in app-gpui maps no `function` flag, so the arrows' fn bit cannot break the match.
  - The check runs before `map_key`/`encode_key`, so app-cursor (DECCKM) makes no difference, and the tests
    cover both modes. ⌥⌫ is not in the table and still types ESC DEL.
  - Windows is excluded by `.filter(|_| p == Platform::Mac)`.
- **⌘⌫ with a selection.** On Mac, `has_selection` only affects the Copy event. ⌘⌫ sends ^U, and
  `send_with` clears the selection, as every typed key does. The clipboard is not touched and nothing is
  lost. This matches iTerm.
- **IME.**
  - During a composition, a free chord makes the probe non-empty. `key_down_with` then commits the
    composition and types the bytes after it. This is exactly what plain ← and ⌥← (ESC[D) did before G1, so
    it is not a new class of behaviour.
  - ⌘⌫ during a composition commits the word, then kills the line, which is what the chord means.
  - In copy mode, F3 drops the composition and registers no input handler.
- **egui is unchanged.** `translate` passes `&EditKeys::NONE`, and `EditKeys::bytes` returns `None` for an
  empty set. The egui callers are `crates/app/src/egui_adapt.rs:618` (keys) and the gpui wheel path
  (`view.rs:679`), and both still call `translate`.
  - `Features::NONE.text_edit_keys` is false.
  - The other `Features { .. }` literals are test-only and use `..`.
  - Nothing under `crates/app` changed.
- **Shared core.** Edit keys are written by `WorkspaceCore` only (`refresh_edit_keys`, `terminal_or_insert`).
  The view reads `st.edit_keys` inside its existing `with_state`. There is no new `entity.read` or
  `view.update` under the core.
- **Protocol** is untouched (7).
- **Refresh paths.** These are the only writes of `keymap` and `features` on rx-g1, gpui-port, rx-f3,
  rx-g4 and rx-g7:
  - `set_features` (core.rs:419);
  - `load_keymap`, which ReloadKeybindings and startup go through (core.rs:399; shell/mod.rs:403-406 runs
    `set_features(GPUI)`, then `load_keymap`);
  - `terminal_or_insert` (core.rs:778) for new states.
  - The Quick Terminal's state comes from `c.terminal_or_insert(id, platform)` (`quick.rs:268` on
    gpui-port), so it gets the keys too.
  - The standalone `TerminalView::new` and the view's `gone` placeholder keep `NONE`.
- **Effective keymap and user bindings.**
  - `command_on` checks the effective chord and the alternatives with the keymap's own `same`.
  - gpui matches bindings and runs a command's action before key listeners. A fire-once command bound to a
    text-edit chord is also caught: F4's interceptor plus `held_chord` stop the key in the root capture
    phase. So a bound chord never reaches `key_down_with`, and `EditKeys` leaves it out besides.
  - No default command, alternative, view key or menu chord uses the five chords. Copy mode's ⇧⌘X does
    not, and ⌥⌘←/→ (groups) differ by modifier.
- **F7 menu.** The window answers `performKeyEquivalent:` first. A typed chord stops propagation, so gpui
  answers YES and the menu never sees it. No menu item, including the Edit OsActions, has ⌘←, ⌘→ or ⌘⌫.
- **Flag count.** It went from 13 to 14 on the branch; see the merge section for 16.
- **Tests.** The core tests are pure and need no home. The workspace test uses the existing `Rig` temp root.
  None touches the network.
  - The tests cover each chord in both cursor modes, near-miss modifiers, flag off, Windows, the default
    clash check, user bindings (⌘ dropped, ⌥ back to `ESC[C`) and state refresh on reload and feature
    change.
  - `text_edit_keys_reach_the_focused_pty` checks the exact bytes on the focused pane only, that no
    command runs, and a rebind followed by a reload. It has not run yet; it needs the Mac run.
- **GPL.** None.

## Merge seams

`git merge-tree --write-tree gpui-port rx-g1` at 0dbfa26, with F5, F3 and F5b merged, gives three conflicts.
All three are trivial "keep both":
- `crates/core/src/features.rs`, 4 hunks:
  - the struct field, `NONE` and `GPUI`: keep `quick_terminal`, `copy_mode` and `text_edit_keys`;
  - the test's flag array: list all three;
  - the range: `(0..14)` and `(0..15)` become **`(0..16)`**. Note that a range shorter than the array
    still passes and leaves the last flag untested. Check the number by hand.
- `crates/core/src/terminal/state.rs`: the field and its `new` initialiser, `copy: None` and
  `edit_keys: EditKeys::NONE`. Keep both.
- `crates/core/src/workspace/core.rs` `set_features`: keep F5's `if quick_on { … take_quick … }` block and
  `self.refresh_edit_keys();`. Both go after `self.features = f`, and neither depends on the other.

`view.rs` and `flows.rs` merge without conflicts. In the merged `on_key_down` the find-field check comes
first, then the copy-mode intercept, then `key_down_with` with G1's probe. That is the precedence the
controller asked for.

## Verdict

**Ready to merge.** The Minors can go into the merge commit or a follow-up. Pending: the author's Mac run of
`text_edit_keys_reach_the_focused_pty` and of the full app-gpui suite, plus the hand check.
