# Task F4: rebindable shortcuts (branch `rx-f4`, worktree `D:/bai tap/22nd-rx-f4`)

## Design

**What I built.** The gpui app reads `keybindings.json` from the 22nd home (next to
`settings.json`). Each entry overrides or unbinds the default macOS chord of one command. Core
merges the file over the default table. The gpui app binds the merged table, and the palette
shows the effective chords. egui never reads the file.

**How it loads: at startup and through a "Reload keybindings" palette command.** This was the
simpler of the two options. Watching the file would need a watcher or an mtime poll, and the
rebind has to run on the gpui side anyway. The command is `Command::ReloadKeybindings`. It is
`GPUI_ONLY`, palette-only and has no default chord. It sits behind the new switch
`Features::keybindings`. A user can still bind it from the file.

**File format.** A JSON array in `<22nd home>/keybindings.json`:

```json
[
  { "command": "undo_close",     "keys": "cmd-alt-z" },
  { "command": "close_pane",     "keys": "cmd-shift-x" },
  { "command": "toggle_sidebar", "keys": null }
]
```

- `command`: a stable id from `core::keybindings::IDS` (see below).
- `keys`: a chord in gpui keystroke syntax, or `null` to unbind the command.
  - Modifiers are `cmd`, `ctrl`, `alt` and `shift`, in any order and case-insensitive, followed
    by one key. Examples: `cmd-shift-[`, `cmd--`, `ctrl-alt-right`, `cmd-f5`.
  - Allowed keys: letters, digits, F1–F20, arrows, `escape tab backspace enter space insert
    delete home end pageup pagedown`, and the punctuation `: , \ / | ? ! [ ] { } ` - . + = ; '`.
  - A chord must include `cmd`, `ctrl` or `alt`.
  - Reserved chords are refused: ⌘F, ⌘G, ⇧⌘G, ⌘C, ⌘V and ⌘Q.
- If an entry repeats the command's default chord, it is the same as leaving the entry out, so
  the default's layout twins (⌘K, ⌘⇧}, …) stay bound.
- If a command is rebound to a different chord, its twins are dropped.
- JSON comments are not accepted (serde_json is strict).

**Validation.** Each bad entry is skipped with a warning and the rest of the file still applies.
A bad entry is an unknown command, bad keys, a reserved chord, an entry that is not an object, or
a missing or wrong-typed `keys`. If the whole file is not a JSON array, or cannot be read, the
defaults apply with one warning. The warnings appear in the status line as a single
`Notice::Warning`, for example `keybindings.json: entry 1: unknown command "nope"; …`. They are
also printed to stderr. A fixed file followed by Reload clears the warning.

**Conflicts.** A later claim on a chord wins. File entries count as later than the defaults, and
a later file entry as later than an earlier one. The command that loses the chord also loses its
binding, with the warning `cmd-shift-w moved from close_tab to close_pane`. A swap that rebinds
both commands produces no warning. A command listed twice gets the warning `X is listed twice:
the later entry applies`. After a merge, no chord runs two commands (there is a test for this).

**Command ids.** They are snake case of the variant name, derived once and written out
literally. They are pinned by the golden test `keybindings::tests::ids_are_pinned` (the list may
only grow at the end), and `ids_are_snake_case_of_the_variant` checks the derivation. The tab
digits count from 1. In order:

`new_tab close_tab close_pane split_right split_down focus_next_pane focus_prev_pane next_tab
prev_tab select_tab_1 … select_tab_9 next_worktree prev_worktree add_repo new_worktree
split_group_right split_group_down focus_next_group focus_prev_group toggle_changes
open_settings open_launcher new_claude_tab new_codex_tab zoom_pane toggle_sidebar
term_font_bigger term_font_smaller undo_close toggle_activity prev_prompt next_prompt
navigate_back navigate_forward reload_keybindings`

**API for F7, F3 and F5.** One function returns the effective chord of a command:

- **gpui:** `twenty2nd_gpui::keymap::effective_chord(cx: &App, c: Command) -> Option<Chord>`. It
  reads the `ActiveKeymap` global and returns `None` when the command is unbound or has no
  chord. Use `keymap::keystroke(chord)` for the gpui keystroke text and
  `core::keybindings::mac_hint(chord)` for the `⇧⌘T` form.
- **Core:** `WorkspaceCore::keymap` (an `Arc<Keymap>`) and `Keymap::chord(c)`, which
  `effective_chord` uses underneath. Also available: `Keymap::chords(c)` (the chord plus its
  twins) and `Keymap::hint(platform, c)`.
- **New command chords** (F3's ⇧⌘C, F5's hotkey): add the command to `IDS` at the end, then
  the default chord is rebindable automatically.
- **Menu bar:** `keymap::apply` calls `menu::install(cx)` again after a rebind, because gpui reads
  menu key equivalents when the menu is set. F7 should keep a call like that in its own menu
  install.

**Not rebindable, and why.**
- The view keys (⌘F, ⌘G, ⇧⌘G, ⌘C copy, ⌘Q) and the terminal's ⌘C / ⌘V are bound outside the
  command table, in the `Terminal`/`Find` contexts. Their chords are reserved.
- The launcher's ⌃J/⌃N/⌃K/⌃P, the text field, dropdown, popover, band, CHANGES, Activity and
  Settings window keys, and Esc are view-local bindings, not commands.
- Everything that does not route through `command_table!`.

**Held-key interceptor.** It still works for rebound chords. `once_chords` used to be computed
once from the default `bindings()`. It is now read from the live gpui keymap
(`cx.key_bindings()`) at each key, in both the interceptor and `held_chord`. A fire-once command
on a new chord therefore fires once while held, and its old chord is gone. The gpui invariants
in KNOWN-GAPS are unchanged. I added one sentence about this to `crates/app-gpui/KNOWN-GAPS.md`.

**Rebind mechanics.** `keymap::apply(keymap, cx)` does nothing when the keymap equals the active
one. Otherwise it copies every non-command binding, calls `clear_key_bindings`, binds the
keymap's command bindings, then binds the copied rest. That keeps the original order (commands
first, then Quit, the view keys, terminal, kit, band, diff, Activity and Settings), so
precedence is the same as `install`.

**Left for later.**
- Watching the file for changes.
- Key sequences and key modes (tmux style).
- Rebinding the view keys.
- A Settings UI ("Change Shortcut…").
- These places still show the fixed hints: pane header tooltips, sidebar / title tooltips, the
  Settings → Shortcuts page (`settings_nav`), the quick-open Claude/Codex rows ("⌘⌥T"/"⌘⌥C"),
  and the Undo Close notice. Only the palette's COMMANDS hints and the menu follow the keymap.
- Layout twins for user chords: a user chord binds exactly as written, with no shifted-symbol
  alternative such as ⌘⇧} for ⌘⇧].
- Hints for custom chords are always macOS style. The gpui app is macOS-only.

## Commits

- `6069de8` shortcuts: keybindings.json rebinds the gpui shortcuts (F4)

## What changed

- **Core, new `crates/core/src/keybindings.rs`:** `IDS`, `id_of`, `command_of_id`, `key_name`
  and `keystroke` (moved from gpui `keymap.rs` without change), `parse_chord`, `mac_hint`,
  `default_alternatives` (moved from gpui's `alternatives()`, as chords), and
  `Keymap { default, load, from_json, merge, chord, chords, hint, warnings, warning }`.
- **`commands.rs`:** `Command::ReloadKeybindings` appended to the enum, `GPUI_ONLY` and
  `PALETTE` ("Reload keybindings"). It has no chord or hint on either platform. In the existing
  test `gpui_only_commands_have_mac_chords`, the count is now `want.len() + 1` and the test
  asserts the new command has no chord.
- **`features.rs`:** `keybindings` appended: NONE false, GPUI true. It enables
  `ReloadKeybindings`, and the flag test now covers 11 flags.
- **`launcher.rs`:** `RowsOptions.keymap: Option<Arc<Keymap>>` (default `None`, which is today's
  behaviour) and `command_entries_with`. `command_entries_of` is unchanged and delegates to it.
- **Workspace:**
  - `WorkspaceCore.keymap` field.
  - `load_keymap()` reads the file only with `Features::keybindings` and a settings root.
  - `run(ReloadKeybindings)` reloads and sets `Effects.keybindings` (appended, merged). It is
    sessionless (works while the epoch is unknown) and leaves CHANGES open.
  - `rows_options` passes the keymap to the full palette.
  - `status_model` pushes the keymap warning.
- **gpui:**
  - `keymap.rs`: `ReloadKeybindings` action and table row; `command_bindings(&Keymap)`;
    `bindings()` now means the default keymap plus the view keys, with the same keystrokes as
    before; `ActiveKeymap` global; `effective_chord`; `apply`. `install` sets the default global.
  - `shell/mod.rs`: `once_chords(cx)` reads the live bindings and the `once_chords` field is
    removed. `Shell::new` calls `core.load_keymap()` and then `keymap::apply`.
  - `shell/effects.rs`: `fx.keybindings` triggers `keymap::apply(core.keymap)`.
- **egui:** no code change. With `Features::NONE` the file is never read, the keymap stays
  default, palette rows use the fixed `hint()`, and there is no warning. The egui chord tests
  (`egui_chords_unchanged`, `mac_hints_unchanged`, `listed_is_unchanged`) still pass.
- **Protocol:** no change.
- **Settings:** no new `settings.json` key. The settings-v1 fixture is untouched.

## Tests

The tests and the code were written in the same pass rather than strictly red first. Every test
below fails without its implementation, since the code paths are new.

- Core `keybindings::tests` (16):
  - `ids_are_pinned` (golden), `ids_are_snake_case_of_the_variant`,
    `every_bound_or_listed_command_has_an_id`
  - `chords_parse_and_print_back`, `bad_chords_are_refused`
  - `default_keymap_is_the_table`, `file_overrides_and_unbinds`,
    `a_rebound_command_drops_its_alternatives`
  - `bad_entries_warn_and_the_rest_applies`, `a_broken_file_keeps_the_defaults_with_a_warning`
  - `the_later_claim_wins_a_chord`, `a_command_listed_twice_takes_the_later_entry`,
    `no_chord_runs_two_commands_after_a_merge`
  - `load_reads_the_home_file`, `mac_hints_of_chords`
- Core `launcher::tests::palette_hints_follow_the_keymap`.
- Core `workspace::tests::commands::keybindings`: `egui_never_reads_the_file`,
  `load_applies_the_file_and_warns_about_the_rest`, `reload_reads_the_file_again`.
- gpui (cross-clippy'd here, run on the Mac):
  - `keymap::tests::every_action_command_has_an_id`
  - `keymap::tests::command_bindings_follow_the_keymap`
  - `tests/launcher.rs::rebound_close_pane_fires_once_held`: rebinds close_pane to ⇧⌘X and
    reloads; ⌘W held closes nothing, ⇧⌘X held closes exactly one pane, and the palette shows
    `⇧⌘X`.
  - The existing tests `every_binding_parses_back_to_core`,
    `every_palette_command_has_an_action` and `held_launcher_and_agent_keys_fire_once` cover the
    default path.

## Gate

- `cargo fmt --all -- --check`, root and `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (target `22nd-targets/f4`): clean.
- `cargo test -p twenty2nd-core`: 771 passed, 8 failed. The 8 are the known G30 Windows failures,
  the same list as E4's: `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `daemon_exe_is_sibling`, `shell_spec_adds_shim_env`, `lock_refuses_second_holder`,
  `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`,
  `layout_pane_cwd_is_optional`, `plan_covers_every_leaf_in_order`.
- gpui cross-clippy (`crates/app-gpui`,
  `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`, shared
  `gpui-mac-check`): clean.

## Run on the Mac

- In `crates/app-gpui`:
  - `cargo test --lib keymap`
  - `cargo test --test launcher rebound_close_pane_fires_once_held held_launcher_and_agent_keys_fire_once`
  - the full `cargo test`
- Hand check:
  1. Put `[{"command":"close_pane","keys":"cmd-shift-x"},{"command":"nope","keys":"cmd-y"}]` in
     `keybindings.json` next to `settings.json` in the 22nd home, then start the app or run "Reload
     keybindings" from ⌘K.
  2. ⇧⌘X closes a pane, ⌘W does nothing, and the palette's "Close pane" row shows ⇧⌘X.
  3. The status line shows the `unknown command "nope"` warning.
  4. Delete the file and reload: ⌘W is back and the warning is gone.

## Fix round 1 (review `task-F4-review.md`)

Commits:

- `cd96e51` merges gpui-port (229f30a, E3) into rx-f4. I merged rather than rebased.
  - The order everywhere is now `…, NavigateForward, BalanceSplits, SplitBestFit,
    ReloadKeybindings`. That covers the enum, `GPUI_ONLY`, `PALETTE`, `IDS` and the golden list
    (now with `balance_splits`, `split_best_fit`), and the gpui `actions!` and `command_table!`.
  - `PALETTE_ONLY` has 3 entries.
  - Both arms are kept in `features.rs` and `workspace/commands.rs`.
  - I1 is in this commit: the `flows::no_keys_reach_ptys_from_new_chords` guard also admits
    `ReloadKeybindings`, and its comment says so.
- `a61ff17` (fix round 1):
  - **M2:** `set_features` has its doc comment back.
  - **M1:** when a command's main chord is taken, its first remaining twin becomes its chord.
    So `new_tab` on ⌘T leaves the launcher on ⌘K, with hint `⌘K`. The new assertions are in
    `the_later_claim_wins_a_chord`.
  - **M3:** new tests `an_unreadable_file_warns_without_its_path` and
    `no_warning_carries_a_path`. Two entries without a string `"command"` were added to
    `bad_entries_warn_and_the_rest_applies`.

Not done: M4–M7 (optional). M6, refusing or warning on ctrl/alt chords that take terminal keys,
is the owner's call.

Gate:

- fmt (root and app-gpui): clean.
- Workspace clippy: clean.
- `cargo test -p twenty2nd-core`: 779 passed, 8 failed (the same 8 G30 failures).
- gpui cross-clippy: clean.

Run on the Mac after the merge:

- `cargo test --lib keymap`
- `cargo test --test flows no_keys_reach_ptys_from_new_chords palette_only_pane_commands_type_nothing`
- `cargo test --test launcher rebound_close_pane_fires_once_held`
