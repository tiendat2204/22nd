# Task F7 review: full macOS menu bar (rx-f7, 17084bd)

Reviewed: `git diff 48cf4d2...rx-f7` (6 files, +637/-13). I checked it against the F7 section of `f-batch.md`,
`common.md`, `task-F7-report.md` and `task-F4-report.md`. I read the pinned gpui (zed ce8287d, `gpui_macos/src/platform.rs`
`create_menu_item` / `handle_menu_item` / `validate_menu_item`, `gpui_macos/src/window.rs` `handle_key_equivalent` /
`handle_key_event`, `gpui/src/platform/app_menu.rs`, `gpui/src/app.rs` `dispatch_action` / `is_action_available`). I read
app-gpui but did not run it. I did not run cargo: no question needed it, so the author's gate lines are taken as
reported.

## Critical

None.

## Important

None.

## Minor

1. **The NSMenu-first premise is backwards, so Close Pane, Close Tab and Activity lose their chords for no reason.**
   Files: `crates/app-gpui/src/menu.rs:8-16` and `menu.rs:84` (`command_item`), report "The NSMenu-before-gpui risk".
   - **What gpui does.** In the pinned gpui, the key window's `GPUIView` answers `performKeyEquivalent:`
     (`window.rs:115`, `handle_key_equivalent`). It runs the whole gpui dispatch (interceptors, bindings, key listeners)
     and returns YES when gpui handled the key. AppKit offers a key equivalent to the main menu only after the key
     window returns NO. gpui's own comments say the same thing: "macOS will first dispatch a key equivalent event. If
     that event isn't handled, it will then dispatch a key down event" (`window.rs:3008`), and native_views'
     "Lets the native view … perform a key equivalent before GPUI".
   - **Why a chord on these items would be safe.** A menu item is enabled only when its action is available on the
     main window's focus path (`validate_menu_item` → `is_action_available`). On that path the `Workspace` binding
     (Root, `stage.rs:265`) always matches. A held ⌘W therefore always reaches the interceptor first:
     `held_chord` calls `stop_propagation` on the fresh press and on every repeat (`shell/mod.rs:904-915`). gpui returns
     YES, and the menu never sees the key.
   - **Scenario.** A Rex user opens File and sees Close Pane and Close Tab with no ⌘W / ⇧⌘W, and View → Activity with
     no ⌘. . The spec says "key equivalents shown come from the same keymap", and Rex shows these chords.
   - **Not a bug today.** The chordless design is safe under either key order.
   - **Fix:** on the Mac, put Close Pane back on `action_for(ClosePane)` in a scratch build and hold ⌘W in 3 panes.
     If exactly one closes, drop `chordless_actions` and use the command actions. Either way, correct the module
     doc's premise.
2. **`a_rebind_moves_the_menu_chord` does not pin that the menu is set again.** File: `tests/menu.rs:269-285`.
   - `shown_chord` reads `cx.key_bindings()`, not the menu. The test platform's `set_menus` ignores the keymap. The
     final assertion, `get_menus().len() == 6`, also holds if nothing re-sets the menu.
   - **Scenario.** A refactor drops `crate::menu::install(cx)` from `keymap::apply` (`keymap.rs:298`). The test stays
     green, but on the Mac the menu keeps showing ⌘B after a rebind to ⌥⌘B. Its NSMenu key equivalent then still
     answers ⌘B wherever gpui does not handle it.
   - **Fix:** call `h.app(|cx| cx.set_menus(Vec::new()))` before the reload, then assert that `get_menus()` again
     equals `menus()`.
3. **The text field's new Copy/Paste handlers are only checked for availability.** Files:
   `crates/app-gpui/src/kit/text_field.rs:813-815`, `tests/menu.rs:220`.
   - `edit_items_do_what_their_keys_do` asserts that `Copy` and `Paste` are *available* in the launcher field. It never
     dispatches them.
   - **Scenario.** The closures get swapped (`keymap::Copy` → `f.paste`), and every test stays green. On the Mac, Edit →
     Copy in the ⌘K field then replaces the query with the clipboard. Copy through the menu in a terminal (with a
     selection) is not exercised either.
   - **Fix:** in the launcher, type "abc", `SelectAll`, then `click(&Copy)` and assert the clipboard is "abc".
     Then `set_clipboard("xyz")`, `click(&Paste)`, and assert the query is "xyz". For a terminal, drag a selection,
     `click(&Copy)`, and compare the clipboard with what ⌘C gives.
4. **⌘H, ⌥⌘H and ⌘M can be claimed by a `keybindings.json` command and still show on Hide or Minimize.** Files:
   `menu.rs:151-157`, `crates/core/src/keybindings.rs:189` (`reserved`).
   - **Scenario.** A user binds `toggle_sidebar` to `cmd-h`. The `Workspace` binding outranks Hide's context-free one
     in the main window, so ⌘H toggles the sidebar. The menu shows ⌘H on both 22nd → Hide 22nd and View → Show or Hide
     Sidebar. In the Settings window, ⌘H hides the app.
   - Nothing reaches a PTY, and the held-key interceptor still sees the chord: `once_chords` reads the live bindings,
     and Hide is not a command. The report lists this under "Left for later".
   - **Fix (core, later):** add cmd-h, cmd-alt-h and cmd-m to `reserved()`, with a test next to `bad_chords_are_refused`.

## What was checked and holds

- **Every chord routes the same way whether the menu or the keymap catches it.** gpui gets every key first (Minor 1).
  The menu acts only on keys gpui left unhandled. It then dispatches the same action to the same focused node
  (`App::dispatch_action` → `Window::dispatch_action`, deferred), and the item is enabled only if that action is
  available there. There is no double run: the handlers that propagate do so without side effects. These are
  `on_copy`/`on_paste`/`on_find` while not focused, and `Shell::shortcut` while `typed_chord` is set.
  - **Terminal focused:**
    - ⌘C runs `keymap::Copy` → `on_copy` → `InputEvent::Copy`, with or without a selection. It does not propagate when
      focused, so the menu never runs it a second time. Edit → Copy dispatches the same `Copy` to the same view.
    - ⌘V runs `on_paste` once, and returns handled even with an empty clipboard.
    - ⌘A has no binding in a terminal. Select All is disabled there (it is `text_field::SelectAll`), so the result
      matches today.
    - ⌘F runs `on_find`.
    - ⌘B, ⌘= and ⌘- go through the `Workspace` bindings to `Shell::shortcut`. Root carries `Workspace`, so every focus
      in the main window matches the keymap first.
  - **Text field focused:**
    - In the launcher, the find bar and Settings, ⌘C/⌘V/⌘A resolve to the field's own `text_field::*` actions. The
      field's context is the deepest, and those actions never propagate.
    - Settings has ⌘F as `FocusSearch`.
    - The command items are disabled in the Settings window. Nothing there handles their actions, which matches the
      keymap, where `Workspace` is absent.
  - **Palette open:** the same as a text field. ⌘B and ⌘= still reach the shell through `Workspace`. Find… is disabled
    because no terminal is on the path.
  - **Copy mode:** not on this branch (F3 adds it later).
- **Chords come from gpui's own `create_menu_item`.**
  - gpui takes `bindings_for_action(...).find_or_first(...)` against `Workspace > Pane > Editor`, and only
    single-keystroke bindings.
  - `shown_keystroke` copies that rule faithfully.
  - The default chords are the 12 the test pins.
  - Under a `ctrl-`/`alt-` rebind (F4), the menu shows the rebound chord. Taking the key from a PTY is F4's doing, not
    the menu's.
- **The new ⌘H, ⌥⌘H and ⌘M bindings shadow nothing.**
  - No Mac command default uses them (`commands.rs:470-503`).
  - No view key or kit key uses them either (grep). The Settings window binds only ⌘W and ⌘F.
  - They survive `keymap::apply`, because `rest` keeps every non-command binding in install order.
  - The global handlers run as in Zed's own `cx.on_action(|_: &Hide, cx| cx.hide())`. The window calls are deferred,
    which is correct: the dispatching window is leased.
- **Run-once items.**
  - A menu click dispatches `MenuClosePane` once, deferred to the focused node, and `Shell::shortcut(ClosePane)` runs once.
  - `typed_chord` is cleared at the end of the effect cycle of the last keystroke, so a click never meets a stale note.
  - `chordless_items_run_their_commands` pins 3 → 2 panes, and Activity on.
- **Text fields gaining Copy/Paste cause no regression** to their own ⌘C/⌘V. The key bindings are unchanged, and
  `text_field::Copy`/`Paste` still win by depth. Nothing else dispatches `keymap::Copy`/`Paste` programmatically
  (grep), so no existing route changes.
- **ReloadKeybindings** re-runs `menu::install` through F4's `apply`, and only when the keymap changed.
  `app::install` binds the keys before the first `set_menus` (`app.rs:152-153`). A file present at startup goes
  through `Shell::new` → `apply` → `install`.
- **Help URL:** `https://github.com/tiendat2204/22nd#readme`. It matches `origin`, README's Releases link and
  `update_check.rs:50`. Cargo.toml has no `repository` field.
- **Bring All to Front:** `cx.activate(true)`, then each window's `activate_window`, the active one last. This is a
  fair approximation, since gpui has no `arrangeInFront:`. Menu → Window is `NSApp.windowsMenu`.
- **Rules.**
  - egui: no file outside `crates/app-gpui` changed.
  - Protocol and settings: no change.
  - SharedCore: the new shell handler is the existing `shortcut` path, and the global handlers never touch the core.
  - No GPL: `shown_keystroke` mirrors logic from `gpui_macos`, which is Apache-2.0 (`gpui_macos/Cargo.toml`). The
    Hide handlers are trivial one-line calls.
- **Tests.**
  - The 9 tests pin the tree, the startup install, the chord column, ⌘ only / no fire-once chord / the same action in
    `Workspace` and `Workspace > Terminal`, menu Paste typing the same bytes as ⌘V, the chordless items, and the Help URL.
  - Gaps: Minor 2 and 3. Close Tab and the window items have no test, which is acceptable on the test platform.

## Merge with the current gpui-port (498dbde, which contains 0576e5f)

- `git merge-tree --write-tree gpui-port rx-f7` is clean (tree d266579).
- Since the 48cf4d2 base, gpui-port has changed only `shell/header.rs` and `tests/header.rs` in app-gpui (F6), plus
  proto, core and daemon. F7 changes neither file.
- E1, E2, E6 and F2 were already in the base. Their commands (`CopyDebugInfo`, `MuteTab`, `MarkTabUnread`,
  `ToggleSidebarTabs`) are palette-only and chordless, and none is `fires_once`. The menu does not list them. The
  shell's `all_commands()` loop still handles them, so nothing interacts.
- F6's chip uses `cx.open_url` in its own rig, so it does not interfere with `help_opens_the_readme`.
- Protocol stays 7.

## Run on the Mac (in addition to the report's list)

- **Key order (Minor 1):** hold ⌘W in 3 panes and confirm exactly one closes. Press ⌘C in a terminal with no selection,
  and check that nothing beeps and Edit does not flash.
- **The native panel:** ⌘V into the Add Repo panel's ⇧⌘G field now works, through the `paste:` selector.

## Verdict

**Ready to merge.** There are no Critical or Important findings. Minor 2 and 3 are cheap test additions. Minor 1 is a
Rex-parity follow-up that needs a hand check on the Mac.
