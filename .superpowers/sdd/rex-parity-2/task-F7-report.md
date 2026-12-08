# Task F7: full macOS menu bar (branch `rx-f7`, worktree `D:/bai tap/22nd-rx-f7`)

## Design

**What I built.** `crates/app-gpui/src/menu.rs` now builds the whole menu bar in a pure function,
`menu::menus() -> Vec<Menu>`. `menu::install` sets it with `cx.set_menus`. The menus are 22nd, File,
Edit, View, Window and Help. Every item dispatches an action the app already handles. Nothing new
was added to core: no new `Command`, no `IDS` change, no protocol change, no settings key.
egui is untouched.

**Where the chords come from.** The pinned gpui (rev ce8287d, `gpui_macos::platform::create_menu_item`)
sets each item's key equivalent itself, when the menu is set, from the live key bindings for the
item's action. It takes the first binding whose context matches a `Workspace > Pane > Editor` stack,
else the first binding, and only single keystrokes. Because of this:

- `menu.rs` writes no chords.
- The chords follow `keybindings.json` automatically. F4's `keymap::apply` already re-runs
  `menu::install` after a rebind.
- `menu::shown_keystroke(&Keymap, &dyn Action)` copies that selection rule so tests can see the
  chord the Mac menu would show. (The test platform's `set_menus` ignores the keymap.)

**The NSMenu-before-gpui risk.**

- **Items with a chord dispatch the exact action the keymap binds that chord to.** Copy, Paste and
  Find are the terminal's own `keymap::Copy`, `keymap::Paste` and `keymap::Find`. Settings, the
  sidebar and the text size use the command actions. So the result is the same whether NSMenu or
  gpui catches the chord.
- **Every chord the menu shows has ⌘.** On macOS a ⌘ chord is never typed into a PTY
  (`core::terminal::input::is_app_chord(Mac) == mac_cmd`). So no chord the terminal needs is
  taken.
- **Fire-once items show no chord.** These are Close Pane ⌘W, Close Tab ⇧⌘W and Activity ⌘.
  (`shell::fires_once`). The held-key interceptor only works on keys that reach gpui, so if NSMenu
  caught a held ⌘W it would close pane after pane. These items dispatch their own unbound actions
  instead: `MenuClosePane`, `MenuCloseTab` and `MenuToggleActivity` (`menu::chordless_actions`).
  The shell routes them to `Shell::shortcut(command)` exactly as it routes the command's own
  action. They run the same command, but they show no chord, so they can never repeat.
- **Copy, Paste and Select All use `MenuItem::os_action`** (the `copy:`, `paste:` and
  `selectAll:` selectors). gpui's app delegate answers these with the same tagged action, so a
  system panel (the Add Repo folder picker) also gets ⌘C and ⌘V.
- **Text fields now also take `keymap::Copy` and `keymap::Paste`** (two `on_action` lines in
  `kit/text_field.rs`). Edit → Copy and Edit → Paste therefore work in the launcher, find and
  Settings fields too. No key binding changes: in a field, ⌘C still resolves to the field's own
  `text_field::Copy`, because the deeper context wins.
- **New bindings for Hide ⌘H, Hide Others ⌥⌘H and Minimize ⌘M.** gpui only shows a chord that has
  a binding, so `menu::bind_keys` adds these in any context. It is called from `keymap::install`,
  and F4's `apply` keeps it as one of the non-command bindings. No command uses these chords.
  Today they do nothing in a terminal, since ⌘ chords are dropped.

**Platform calls used (pinned gpui):**

| Item | Call |
|---|---|
| Hide | `cx.hide()` |
| Hide Others | `cx.hide_other_apps()` |
| Show All | `cx.unhide_other_apps()` |
| Minimize | `window.minimize_window()` |
| Zoom | `window.zoom_window()` |
| Bring All to Front | `cx.activate(true)`, then `activate_window()` on every window, the active one last |
| Help | `cx.open_url(README_URL)` |

- gpui has no `arrangeInFront:` call, so Bring All to Front is approximated as above.
- gpui makes the menu named "Window" `NSApp.windowsMenu`, so AppKit lists the open windows in it.
- The window actions are deferred, because a menu action is dispatched while its window is being
  updated, the same way `About` already works.
- The handlers are registered once, in `menu::register` (called from `app::install`). `install`
  only sets the menus, so re-running it on a rebind adds no duplicate handlers.

**README URL.** `https://github.com/tiendat2204/22nd#readme`, the repo of the README's Releases
link and of `update_check`. Cargo.toml has no `repository` field.

**Not built:**
- **New Window.** The app has a single main window.
- **Zoom reset.** No such command exists. Only bigger and smaller text exist.

## Items and routes

| Menu | Item | Action dispatched | Route | Chord shown (default) |
|---|---|---|---|---|
| 22nd | About 22nd | `twentytwo::About` | global handler (`app::about`, the existing prompt) | — |
| 22nd | Settings… | `twentytwo::OpenSettings` | command (`Command::OpenSettings`, the same as ⌘,) | ⌘, |
| 22nd | Hide 22nd | `twentytwo::Hide` (new) | global → `cx.hide()` | ⌘H |
| 22nd | Hide Others | `twentytwo::HideOthers` (new) | global → `cx.hide_other_apps()` | ⌥⌘H |
| 22nd | Show All | `twentytwo::ShowAll` (new) | global → `cx.unhide_other_apps()` | — |
| 22nd | Quit 22nd | `twentytwo::Quit` | Root's QuitGuard, else global `request_quit` (unchanged) | ⌘Q |
| File | New Terminal Tab | `twentytwo::NewTab` | Shell → `run_shortcut(NewTab)` | — (shows the chord if `new_tab` is bound) |
| File | Close Pane | `twentytwo::MenuClosePane` (new, unbound) | Shell → `shortcut(ClosePane)` | — (fire-once) |
| File | Close Tab | `twentytwo::MenuCloseTab` (new, unbound) | Shell → `shortcut(CloseTab)` | — (fire-once) |
| Edit | Copy | `twentytwo::Copy`, os `copy:` | terminal `on_copy` (the same as its ⌘C); text field `copy` | ⌘C |
| Edit | Paste | `twentytwo::Paste`, os `paste:` | terminal `on_paste` → PTY (the same as its ⌘V); text field `paste` | ⌘V |
| Edit | Select All | `text_field::SelectAll`, os `selectAll:` | text field (the same as its ⌘A); off in a terminal, as today | ⌘A |
| Edit | Find… | `twentytwo::Find` | terminal `on_find` (the same as ⌘F) | ⌘F |
| View | Show or Hide Sidebar | `twentytwo::ToggleSidebar` | command | ⌘B |
| View | Show or Hide Activity | `twentytwo::MenuToggleActivity` (new, unbound) | Shell → `shortcut(ToggleActivity)` | — (fire-once) |
| View | Bigger Terminal Text | `twentytwo::TermFontBigger` | command | ⌘= |
| View | Smaller Terminal Text | `twentytwo::TermFontSmaller` | command | ⌘- |
| Window | Minimize | `twentytwo::MinimizeWindow` (new) | global → active window `minimize_window()` | ⌘M |
| Window | Zoom | `twentytwo::ZoomWindow` (new) | global → active window `zoom_window()` | — |
| Window | Bring All to Front | `twentytwo::BringAllToFront` (new) | global → activate and raise every window | — |
| Help | 22nd README | `twentytwo::OpenReadme` (new) | global → `cx.open_url(README_URL)` | — |

**When items are enabled.** gpui enables an item when `cx.is_action_available(action)` is true for
the focused path:
- Copy, Paste and Find are enabled in a terminal.
- Select All, Copy and Paste are enabled in a text field.
- The command items are enabled in the main window.

A disabled item does nothing, and its chord does what it does today.

## Commits

- `17084bd` gpui: full macOS menu bar (F7)

Files changed:
- `src/menu.rs`: the menus, actions, `bind_keys`, `register`, `shown_keystroke` and 2 unit tests.
- `src/app.rs`: calls `menu::register`.
- `src/keymap.rs`: calls `menu::bind_keys` from `install`.
- `src/shell/mod.rs`: handles the chordless menu actions.
- `src/kit/text_field.rs`: takes `keymap::Copy` and `keymap::Paste`.
- `tests/menu.rs`: new, 7 tests.

## Tests: red → green

All the new tests are gpui tests. They were written together with the code, and each fails
without it because the actions, functions and menus are new. They were type-checked here with
the cross-clippy and **not run**: they run on the Mac.

- **`menu::tests::menu_tree_is_pinned`** (lib): pins every menu title, item title and action name
  as data, from the pure `menus()`.
- **`menu::tests::fire_once_commands_go_through_menu_only_actions`** (lib):
  - no item's action is a fire-once command's own action;
  - each chordless action maps back to its command and is not a command action.
- **`tests/menu.rs`:**
  - `startup_sets_the_menu_bar`: `cx.get_menus()` after `app::start` equals `menus()`.
  - `no_menu_chord_reaches_a_pty`: every chord the menu shows has ⌘. None of them is a live
    fire-once chord. In the `Workspace > Terminal` stack and in the bare `Workspace` stack, each
    chord resolves to the item's own action or to nothing. 12 items have a chord, and the
    chordless actions show none.
  - `menu_chords_come_from_the_keymap`: pins each item's shown chord (the Chord column above).
  - `edit_items_do_what_their_keys_do`: Edit → Paste types the same bytes as ⌘V. In a terminal,
    Copy, Paste and Find are available and Select All is not. In the launcher field, Select All,
    Copy and Paste are available.
  - `chordless_items_run_their_commands`: Close Pane closes one of three panes, Activity turns the
    mode on, and no PTY gets a byte.
  - `a_rebind_moves_the_menu_chord`: `toggle_sidebar` → ⌥⌘B and `new_tab` → ⌥⌘N in
    `keybindings.json`, then Reload. The shown chords follow, and the menu is still set.
  - `help_opens_the_readme`: `opened_url() == README_URL`.

## Gate (Windows, worktree `D:/bai tap/22nd-rx-f7`)

- `cargo fmt --all -- --check`, root: clean. In `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (target `22nd-targets/f7`): clean
  (`Finished`).
- `cargo test -p twenty2nd-core`: 833 passed, 8 failed. The 8 are the known G30 Windows failures:
  `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`,
  `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `settings_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`,
  `layout_fixture_round_trips_bytes`, `plan_covers_every_leaf_in_order`. Core is unchanged by this
  task.
- gpui cross-clippy (`crates/app-gpui`, shared `gpui-mac-check`,
  `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`): clean.

## Run on the Mac

In `crates/app-gpui`:
- `cargo test --lib menu`
- `cargo test --test menu`
- `cargo test --lib keymap` and `cargo test --test launcher rebound_close_pane_fires_once_held`
  (the keymap now also binds ⌘H, ⌥⌘H and ⌘M)
- `cargo test --test flows no_keys_reach_ptys_from_new_chords`
- the full `cargo test`

## Mac hand check

1. **Every item works:**
   - About shows the prompt; Settings… opens Settings.
   - Hide, Hide Others and Show All work, from the menu and from ⌘H and ⌥⌘H.
   - Quit asks first while agents run.
   - New Terminal Tab opens a shell tab.
   - Close Pane and Close Tab close one each.
   - Find… opens the find bar.
   - The sidebar and Activity toggle; the text gets bigger and smaller.
   - Minimize works from the menu and ⌘M; Zoom works; Bring All to Front raises the main and
     Settings windows.
   - Help opens the README in the browser.
   - The Window menu lists the windows.
2. **The menu shows the chords** from the Chord column. Close Pane, Close Tab and Activity show
   none.
3. **Copy and paste in a terminal:**
   - Select text and press ⌘C, then paste elsewhere: copied.
   - ⌘V pastes into the PTY once, not twice.
   - Edit → Copy and Edit → Paste with the mouse do the same.
   - In the ⌘K field, ⌘A, ⌘C and ⌘V still work, and so does Edit → Select All.
   - In the Add Repo folder picker, ⌘V pastes a path.
4. **Held keys:** hold ⌘W in a 3-pane tab. Exactly one pane closes, so the menu does not repeat it.
5. **Rebind:** put `[{"command":"toggle_sidebar","keys":"cmd-alt-b"}]` in `keybindings.json`,
   then run "Reload keybindings" from ⌘K. View → Show or Hide Sidebar now shows ⌥⌘B, and ⌥⌘B
   toggles the sidebar.
6. **AppKit's own items:** AppKit adds its own items to Edit (Dictation, Emoji & Symbols) and to
   View or Window (Enter Full Screen). Check that they do not get in the way. All of them are ⌘
   chords or fn chords, so none reaches a PTY.

## Left for later

- **Fire-once items show no chord.** Close Pane, Close Tab and Activity show none (see Design).
  Showing one would need either a gpui way to show a chord without it being a key equivalent, or a
  Mac check that the key window always sees the chord before NSMenu does, so that the
  interceptor's swallowing of held repeats stops the menu.
- **Bring All to Front is approximated:** gpui has no `arrangeInFront:`.
- **Missing commands and items:** zoom reset (no command), New Window (single-window app), the
  Services submenu (`MenuItem::os_submenu`, easy to add), and Cut / Undo / Redo (a terminal has
  none).
- **⌘H, ⌥⌘H and ⌘M are not reserved in `keybindings.json`.** If a user binds a command to one of
  them, the command wins in the main window, which is the deeper context, and the menu shows the
  chord on both items. Adding them to F4's reserved list is a core change for later.
- **More items could go in the menus:** Undo Close, Add Repo, New Worktree, splits, CHANGES,
  Zoom Pane and the palette. They would only need `command_item(...)` lines.

## Fix round 1 (review `task-F7-review.md`)

**Commits:**
- `26b60db` gpui menu: F7 fix round 1 (M1–M4)
- `7801660` merges gpui-port (498dbde) into rx-f7. It was a merge, not a rebase, and it had no
  conflicts.

**M4: ⌘H, ⌥⌘H and ⌘M are now reserved in core** (`crates/core/src/keybindings.rs` `reserved()`).
- A `keybindings.json` entry on one of these chords takes the same Warning path as any other bad
  entry. The entry is skipped and the command keeps its chord.
- The error text is now "is reserved (find, copy, paste, quit, hide or minimize)".
- New test `keybindings::tests::menu_chords_are_reserved`:
  - `cmd-h`, `cmd-alt-h`, `alt-cmd-h` and `cmd-m` are refused;
  - `cmd-shift-h` and `cmd-alt-m` stay free;
  - binding `toggle_sidebar` → `cmd-h` and `zoom_pane` → `cmd-m` gives 2 warnings, and both
    commands keep their defaults.
- Red → green: before the change it failed at `parse_chord("cmd-h").unwrap_err()`; it passes now.
- Protocol, settings and egui are unchanged: the egui app never reads the file.

**M2: `a_rebind_moves_the_menu_chord` now proves the menu is set again.**
- It clears the menu bar with `cx.set_menus(Vec::new())` and asserts it is empty.
- It then reloads the rebinding, and asserts the installed tree equals `menus()` again and that
  the shown chords are ⌥⌘B and ⌥⌘N.
- If `menu::install` is dropped from `keymap::apply`, the test goes red.
- To support this, `tests/menu.rs` gained the `installed()` and `want_tree()` helpers.

**M3: `edit_items_do_what_their_keys_do` now runs Edit → Copy and Edit → Paste in the ⌘T
launcher field.**
- It types "abc", runs Edit → Select All, then Edit → Copy. The clipboard is "abc" and the query
  is unchanged.
- It then sets the clipboard to "xyz", runs Edit → Select All, then Edit → Paste. The query is
  "xyz".
- If the two closures in `text_field.rs` were swapped, the test would go red.
- Edit → Copy in a terminal with a drag selection is still not exercised (see the hand check).

**M1: no code change.** The top comment in `menu.rs` now gives the real order: the key window's
`performKeyEquivalent:` runs the whole gpui dispatch first, and the menu sees a chord only when
gpui returned NO. The comment calls the chordless fire-once items caution, not need.

**Gate after the merge:**
- `cargo fmt --all -- --check`, at the root and in `crates/app-gpui`: clean.
- Workspace clippy with `-D warnings`: clean.
- `cargo test -p twenty2nd-core`: 837 passed, 8 failed. The 8 are the same known G30 Windows
  failures.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): clean.

**Run on the Mac (in addition to the list above):**
- `cargo test --test menu`
- `cargo test --lib menu`
- `cargo test --test launcher rebound_close_pane_fires_once_held`

**Mac hand check (in addition to the list above):**
- **Hold ⌘W in a 3-pane tab, with the menu bar present.** If exactly one pane closes, the window
  handled the chord before the menu. In that case:
  1. Switch Close Pane, Close Tab and Activity back to their command actions. In `menu.rs`,
     `command_item` should use `action_for(c)`. Remove `chordless_actions` and the shell loop that
     handles them.
  2. Update `menu_tree_is_pinned`, `fire_once_commands_go_through_menu_only_actions` and
     `no_menu_chord_reaches_a_pty` (its fire-once assertion, and the count, which becomes 15).
  3. The menu then shows ⌘W, ⇧⌘W and ⌘. as Rex does.

  If more than one pane closes, keep the code as it is.
- **Edit → Copy in a terminal:** with a drag selection, Edit → Copy puts the same text on the
  clipboard as ⌘C does.
