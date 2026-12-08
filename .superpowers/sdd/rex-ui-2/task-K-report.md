# Task K report: Rex keys (batch 2 item 1) and the Activity focus fix

Branch `rx2-keys`, base `c71a504`.

## Spec rows covered

- **G15:** ⌘T is New Tab. It opens at the end of the selected worktree, in the focused pane's cwd. This is core's `new_tab`, the same path as the title `+`.
- **G15:** ⌘K is Change Worktree… (`Command::ChangeWorktree`). It opens the launcher in picker mode:
  - the worktrees in sidebar order, each followed by its tabs (indented);
  - the current worktree marked ✓ and highlighted;
  - "New worktree ⌘N" as the last row;
  - the field reads "Filter or create…", with no section captions;
  - a query that matches nothing leaves only New worktree, so Enter creates one.
- **G15:** ⇧⌘P opens the full palette (`OpenLauncher`).
- **G16:** ⌘/ toggles the sidebar and is now its primary chord. Batch 1 already had ⌘/, but only as an alias. ⌘B stays as a twin.
- **G17:** ⇧⌘S is `Command::ToggleToolbarLayout`. It swaps Left or Right with Above, and Above or Below with Left. It goes through `apply_setting`, so the change is saved to `settings.json`.
- **§5, other chords that differed:**
  - ⌥⌘W is Close Tab, with ⇧⌘W kept as a twin;
  - ⌥⌘U is Mark as Unread, so `PALETTE_ONLY` shrinks from 12 to 11.
- **§5, not done:**
  - ⌘P Go to Anything and ⇧⌘G Go to Directory: there is no command for either, and ⇧⌘G is Find Previous.
  - ⌥⌘ arrows: 22nd uses them for worktree and group focus.
  - ⌥⌘↩ Float: no floats yet.
  - ⌥⌘F filter: the filter is in `sidebar.rs`, which tasks M and D own.
- **Codex #5:** `activity_dot` counts a status as seen only when the window had focus at the last `tick`. This applies both to the focused pane and to the visible Activity list. I wrote the test first and saw it fail before the fix.

## Design

- **egui is unchanged.** `chord_for`, `hint`, `command_for_on` and `LISTED` keep their Mac table, and `egui_chords_unchanged` passes. The gpui table is `keybindings::default_chord`, which lays Rex's keys over `chord_for`. `Keymap::default` and `merge` use it, so precedence over `keybindings.json` (F4) and the G1 text-edit keys works exactly as before.
- **New commands:** both new commands are gpui-only.
  - ChangeWorktree is gated by `full_palette`. Its ⌘K exists only in the gpui table, because egui's ⌘K is the launcher.
  - ToggleToolbarLayout is gated by a new `Features::toolbar_layout` flag. Its ⇧⌘S is in `chord_for`.
- **Hints:** `keybindings::default_hint` gives the gpui hint text, so the title tools show "Command Palette ⇧⌘P" and "New Tab ⌘T". The gpui bars' `+` and ⌘ tooltips go through `palette_*` aliases in `tab_bar.rs`; that change is confined to the import line. The sidebar toggle tooltip uses the effective keymap.
- **Menu (F7):**
  - File: New Tab ⌘T, New Worktree ⌘N, Change Worktree…, Command Palette…
  - View: Toggle Toolbar Layout.
  - Change Worktree…, Command Palette… and Toggle Toolbar Layout are fire-once commands, so their menu items use menu-only actions and show no chord, following the existing rule for fire-once commands.

## Files changed

- **core:**
  - `commands.rs`, `keybindings.rs`, `features.rs`, `launcher.rs`
  - `models/controls.rs`, `models/frame.rs`
  - `workspace/commands.rs`, `workspace/models.rs` (`launcher_input` keeps sidebar order for the picker)
  - `workspace/core.rs` (`window_focused`), `workspace/program.rs`
  - `workspace/tests/{activity,commands}.rs`
- **gpui:**
  - `keymap.rs`, `launcher.rs`, `menu.rs`
  - `shell/mod.rs`: `fires_once` and the toggle tooltip (a small edit)
  - `shell/tab_bar.rs`: import aliases only
- **Docs:** `docs/handoff/gpui-parity.md`: P19, P30 and P55 updated; P73 and P74 added.

## Tests

- **New in core:**
  - `default_keymap_has_rex_keys`
  - `rex_chords_rebind_and_unbind` (every new chord can be rebound and unbound)
  - `change_worktree_picks_a_worktree_and_a_tab`
  - `change_worktree_filters_and_offers_new_worktree`
  - `toggle_toolbar_layout_swaps_and_persists`
  - `activity_dot_needs_the_window_focused`
- **New in gpui:**
  - `rex_chords_run_their_commands_and_type_nothing` (flows)
  - `cmd_k_picker_selects_a_worktree_and_a_tab` (launcher)
  - picker and layout clicks added to `chordless_items_run_their_commands` (menu)
- **Ported (old assumptions, none deleted):**
  - The ⌘T / ⌘K launcher openers in `tests/launcher.rs`, `flows.rs`, `add_repo.rs`, `activity.rs`, `dnd.rs`, `band.rs`, `accounts_screen.rs`, `settings_window.rs` and `menu.rs` now press ⇧⌘P.
  - `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it` now checks ⇧⌘P for the palette and ⌘K for the picker.
  - `no_keys_reach_ptys_from_new_chords` now reads the gpui keymap's chords.
  - The core keybindings conflict tests now use ⌘/ and ⌘B, and ⌥⌘W and ⇧⌘W, where they used ⌘T and ⌘K.
  - Two existing `activity_dot` tests now tick with the window focused before they expect "seen". They depended on the bug.
