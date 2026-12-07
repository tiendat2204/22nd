# Task G1: macOS text-editing keys in the terminal (branch `rx-g1`, worktree `D:/bai tap/22nd-rx-g1`)

## Design

**What it does.** In a gpui terminal pane on the Mac, five chords now type bytes instead of
being dropped (⌘) or losing their Alt (⌥):

| Chord | Bytes | Meaning (readline / zle / fish) |
|-------|-------|---------------------------------|
| ⌘← | `\x01` (^A) | line start |
| ⌘→ | `\x05` (^E) | line end |
| ⌘⌫ | `\x15` (^U) | kill to line start (zsh default: kill whole line) |
| ⌥← | `\x1bb` (ESC b) | word back |
| ⌥→ | `\x1bf` (ESC f) | word forward |

The chords are Rex's Send Key defaults (`reference/mac-actions` § Pane). The bytes are an
**inference**: Rex lists only the chords, so I used the common macOS convention (iTerm2, Ghostty).

**Things that do not change:**
- ⌥⌫ still types ESC DEL.
- App-cursor mode (DECCKM) makes no difference to these five.
- The chords match only with exactly those modifiers. ⇧⌘← and ⌥⌘← are not text-editing keys.
- ⌥↑ and plain arrows keep today's encoding.
- Windows never uses this table.

**Core (`crates/core/src/terminal/input.rs`):**
- `mac_text_edit(key, mods) -> Option<&'static [u8]>` is the pure chord-to-bytes table.
- `EditKeys` is the set of chords a terminal types. `EditKeys::effective(features, keymap)`:
  - returns `EditKeys::NONE` unless `Features::text_edit_keys` is on;
  - otherwise returns the five chords minus any chord that `Keymap::command_on` says a command
    holds. A held chord can be a default chord, a layout twin, or a chord bound in
    `keybindings.json`.
- `translate_with(p, &EditKeys, …)`:
  - On the Mac it checks the edit keys before the `is_app_chord` drop and the general Alt
    encoding.
  - `translate(…)` is now a wrapper that passes `EditKeys::NONE`. The egui app and every
    existing caller therefore behave exactly as before.
  - ⌥← is fixed only through this mapping. `twenty2nd_term::encode_key`'s Alt rule
    (`crates/term/src/input.rs:62-64`) is untouched. I confirmed that it drops the Alt, so ⌥←
    still gives `ESC[D` when the flag is off.
- `Keymap::command_on(chord)` is new in `keybindings.rs`.
- `Features::text_edit_keys` is new: NONE false, GPUI true. It enables no command. I updated the
  flag-count test `gpui_only_commands_each_have_a_flag` from 13 to 14 flags.
- `TerminalState::edit_keys` is new and defaults to `NONE`. `WorkspaceCore` keeps it in step in
  three places:
  - `terminal_or_insert` (new states);
  - `set_features`;
  - `load_keymap`, which also covers Reload Keybindings.

  These all go through the private `refresh_edit_keys`.

**gpui (`crates/app-gpui/src/terminal/view.rs`):**
- `send_with` and the key-down probe call `translate_with(…, &st.edit_keys, …)`.
- The probe now returns bytes for these chords, so the view consumes them (`stop_propagation`).
- No new binding, command, setting or protocol change. Protocol stays 7.

**Precedence:**
1. **Copy mode (F3).** It owns the keys while active. It intercepts in `on_key_down` before any
   `translate_with`. I left a comment at the probe saying that a key-owning mode must take keys
   above that point. G1 does not depend on any F3 code.
2. **A chord held by a command.** In gpui the command's action runs before the view's key
   listener and stops the key. `EditKeys` also leaves such chords out, so even a propagated key
   does not type them.
3. **Otherwise the terminal types the bytes.**

**Rules followed:** egui is unchanged. SharedCore is only reached through `with`/`with_mut`; the
view reads `st.edit_keys` inside its existing `with_state`. The standalone `TerminalView::new`,
used only by tests, keeps `NONE`.

## Commits

- `831bc12` terminal: macOS text-editing keys (G1)

## Tests (red → green)

All of these failed first: they would not compile, because `mac_text_edit`, `EditKeys`,
`translate_with`, `command_on`, `edit_keys` and `text_edit_keys` did not exist (26 errors). All
pass now.

Core, `terminal::input::tests::text_edit`:
- `the_chords_map_to_their_bytes`: the five chords map to their bytes; ⇧⌘←, ⌥⌘←, ⌃←, ⌘↑ and ⌥⌫
  map to nothing.
- `each_chord_types_its_bytes_in_either_cursor_mode`: each chord, with app-cursor off and on.
- `option_backspace_and_other_keys_are_unchanged`:
  - ⌥⌫ types ESC DEL in both cursor modes;
  - ← types `ESC[D` / `ESC OD`;
  - ⌥↑ types `ESC[A`;
  - ⇧⌘← and ⌘K type nothing;
  - ⌘Q still quits.
- `with_the_flag_off_nothing_changes`: `Features::NONE` and `translate` drop ⌘←, ⌘→ and ⌘⌫, and
  ⌥← / ⌥→ give `ESC[D` / `ESC[C`.
- `windows_never_uses_them`.
- `no_default_command_takes_a_text_edit_chord`: this is the clash check.
- `a_user_bound_chord_wins`: with cmd-left, alt-right and cmd-backspace bound in JSON, those three
  are left to their commands, and ⌘→ and ⌥← still type.

Core, `workspace::tests::commands::keybindings::terminals_follow_the_text_edit_keys`: egui states
get `NONE`; `set_features(GPUI)` updates states that already exist; new states get the keys; a
reload with cmd-left bound leaves 4 keys on every state; turning the features off clears them.

Core, `features::tests::gpui_only_commands_each_have_a_flag`: now 14 flags.

gpui, `tests/flows.rs::text_edit_keys_reach_the_focused_pty`. Written and cross-clippy'd only;
it runs on the Mac.
- With three shells, ⌘← ⌘→ ⌘⌫ ⌥← ⌥→ ⌥⌫ write `\x01\x05\x15\x1bb\x1bf\x1b\x7f` to the focused
  pane only, and no command runs.
- After binding cmd-left to split_right and reloading, ⌘← splits and writes nothing, while ⌘→
  still types `\x05` in the newly focused pane.

**`no_keys_reach_ptys_from_new_chords` is unchanged.** It only presses the chords of
`GPUI_ONLY` commands. None of the five text-editing chords is a command chord, so it does not
cover them and still holds. The new flows test covers the case where they do reach the PTY.

## Gate (run here, Windows)

- `cargo fmt --all -- --check`, root and `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (target `22nd-targets/g1`): clean.
- `cargo test -p twenty2nd-core --lib`: 859 passed, 8 failed. The 8 are the known G30 Windows
  failures:
  - `shell_spec_adds_shim_env`
  - `daemon_exe_is_sibling`
  - `lock_refuses_second_holder`
  - `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`
  - `settings_fixture_round_trips_bytes`
  - `layout_pane_cwd_is_optional`
  - `layout_fixture_round_trips_bytes`
  - `plan_covers_every_leaf_in_order`
- `cargo test -p twenty2nd-term`: all passed (210 + 1 + 6).
- gpui cross-clippy (`crates/app-gpui`, `--target aarch64-apple-darwin -- -D warnings`, shared
  `gpui-mac-check`): clean.

## Run on the Mac

In `crates/app-gpui`:
- `cargo test --test flows text_edit_keys_reach_the_focused_pty no_keys_reach_ptys_from_new_chords`
- the full `cargo test`. The view's key path changed, so run the existing input/IME/find tests
  too.

Status: written and cross-checked; NOT verified until this Mac run.

## Mac hand check

In each case, type a long line, then press ⌘←, ⌘→, ⌥←, ⌥→ and ⌘⌫.

- **zsh:** ⌘← / ⌘→ go to the line start / end, and ⌥← / ⌥→ move by word. ⌘⌫ (^U) kills the
  **whole line** in zsh's default emacs keymap (`kill-whole-line`), not just the part left of
  the cursor. iTerm behaves the same way. Report it if the owner wants backward-kill-line.
- **fish:** the same moves; ⌘⌫ deletes to the line start.
- **Claude Code prompt** (and Codex): moves and kills work on the current line of a multi-line
  prompt. ⌥⌫ still deletes a word.
- **Checks in any pane:**
  - ⌥⌘← / ⌥⌘→ still switch the group.
  - ⇧⌘← does nothing.
  - With `[{"command":"split_right","keys":"cmd-left"}]` in `keybindings.json` and Reload
    keybindings, ⌘← splits.
  - In copy mode (once F3 lands), the arrows move the copy cursor and nothing reaches the shell.
- **Research question:** check whether ESC b/f or CSI 1;3D/1;3C works better for ⌥←/→ in vim and
  other full-screen programs.

## Clashes found

**None.** No default command holds ⌘←, ⌘→, ⌘⌫, ⌥← or ⌥→. The test
`no_default_command_takes_a_text_edit_chord` pins this, and plain ⌘←/⌘→ were already noted as
free in `commands::tests::group_shortcuts_do_not_clash`.
- **Nearby chords:** ⌥⌘←/→ are FocusPrev/NextGroup. They are a different chord and are
  untouched (§3 of research notes the Rex habit clash).
- **Not chords of the terminal:** the kit text field binds these same chords in its own context
  (`kit/text_field.rs:69-82`), and the gpui menu and view keys use none of them.
- **Reserved chords:** none of the five is an F4 reserved chord (⌘F/G/⇧G/C/V/Q) or one of the
  batch's reserved chords (⌘H, ⌥⌘H, ⌘M).

## Later

- ⌘⌫ sends ^U, which in zsh's default keymap kills the whole line. A zsh-specific binding, or a
  Settings choice, would be an owner call.
- ⌥←/→ as CSI 1;3D/1;3C, or a setting for full-screen apps. This is the iTerm trade-off noted in
  research row 1.
- ⇧⌘←/→ and ⌥⇧ arrows (select), and ⌘⌦ / ⌥⌦ (forward kills). Rex does not list them.
- An "Option sends Alt" setting (research row 17) would make ⌥ letters into ESC letters. G1 only
  covers the arrows.
- `docs/handoff/gpui-parity.md` row not updated (optional; left for the controller).
