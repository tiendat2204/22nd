# Task G5 review: keyboard scrollback and standard chords (rx-g5, da1e7f2)

Reviewed: `git diff c16c138...rx-g5` (15 files, +630/-22). I checked it against `g-batch.md`, research §5 G5 and
row 6/7, `task-G5-report.md`, the F7 review (the window handles ⌘ chords first, then the menu), F4's keymap rules and
`../rex-parity-2/common.md`. I read app-gpui but did not run it. I read the pinned gpui (zed ce8287d:
`gpui_macos/src/window.rs` `toggle_fullscreen`, `gpui/src/platform/test/window.rs`, and Zed's own `app_menus.rs`).
Cargo: one run, `cargo test -p twenty2nd-core --lib` filtered to the G5 tests. 18 passed (standard_chords ×9,
`all_selects_the_visible_screen`, `ctrl_tab_twins_next_and_prev_tab`, `reset_font_size_…`, the flag count and the
gpui-only chord tests).

## Critical

None.

## Important

1. **View → Enter Full Screen will very likely appear twice on the Mac, and our copy keeps the wrong title.**
   File: `crates/app-gpui/src/menu.rs:142-144` (plus the pinned row at `:315-316`).
   - **Why I think AppKit adds its own item.** AppKit inserts its own `toggleFullScreen:` item ("Enter Full Screen",
     ⌃⌘F / fn F) into the menu titled "View" of any app whose windows can go full screen. Titled, resizable windows
     can by default since 10.11, and the 22nd main window is one. Our gpui item uses gpui's own selector, so AppKit
     does not recognise it as that item and adds its own anyway. This is an inference I cannot run on Windows.
     Zed is evidence for it: Zed's `app_menus.rs` View menu has no full-screen item, yet Zed's View menu on macOS ends
     with "Enter Full Screen". The well-known way to remove that item is the `NSFullScreenMenuItemEverywhere` default.
   - **Scenario.** On every Mac launch, View lists "Enter Full Screen" twice:
     - AppKit's item, whose title changes to "Exit Full Screen";
     - ours, which keeps saying "Enter Full Screen" while the window is full screen (report "Later").
   - Function is not at risk. gpui answers ⌃⌘F first, so neither item toggles twice. The report already flags the
     duplicate as Mac check 4. But both outcomes of that check favour dropping our item. If AppKit adds its item,
     ours is the duplicate. If it does not, View only loses a row: ⌃⌘F and the palette row still work.
   - **Fix:** remove our View → Enter Full Screen item, and with it `MenuToggleFullScreen` from `chordless_actions`,
     the pinned row and `chordless_items_run_their_commands`. Keep the ⌃⌘F chord, the palette row and `fires_once`.
     Add to the Mac check: "View shows exactly one Enter/Exit Full Screen".

## Minor

2. **The core test does not pin "Reset at the default does not save".**
   File: `crates/core/src/workspace/tests/commands.rs:1278-1294`.
   - `settings_changed_at` is already `Some` from the first reset when the second reset runs, and only `font_step ==
     None` is asserted.
   - **Scenario.** A refactor calls `settings_changed()` before the `if reset_font_size()` check, so ⌘0 at 14 pt
     rewrites `settings.json`. The test stays green.
   - The code is right today (`workspace/commands.rs` ResetFontSize arm).
   - **Fix:** set `r.core.settings_changed_at = None` before the second `ResetFontSize`, and assert it is still `None`.
3. **A keyboard scroll while the find bar is open looks like output, so the find bar searches again.**
   Files: `crates/core/src/workspace/commands.rs:333` (`scroll_focused`), `crates/core/src/terminal/find.rs:496-499`.
   - The wheel sets the find bar's `user_input` flag (`view.rs:689`). The ⌘PgUp action never reaches the view's key
     listener, so the flag stays unset.
   - **Scenario.** With the find bar open, ⌘PgUp twice: the second frame sees `quiet`, an offset above 0, the count
     unmoved and the view hash changed. It sets `output_rev += 1`, which starts a debounced daemon search on each
     page.
   - Not harmful: the search is not fresh, so it does not snap the view back to the match. It is wasted work, and the
     counter flickers to pending.
   - **Fix:** in `scroll_focused`, mark user input on `st.find`. That needs a small `FindBar::note_user_input()` that
     sets `recent_input = 3`.
4. **Select All counts the cursor row even while the view is scrolled back.** File:
   `crates/core/src/terminal/selection.rs:339`.
   - The selection model itself trusts the cursor only on the live screen: `live_cursor` (`:305`) is
     `display_offset == 0`.
   - **Scenario.** Press ⌘PgUp, then palette → Select All in Pane on a short history whose shown rows end blank. The
     out-of-view cursor row is clamped to the last row, so the copy ends in a run of blank lines.
   - **Fix:** `.max(live_cursor(screen).unwrap_or(0))` in place of `.max(screen.cursor.1)`.
5. **No engine test sends the huge delta itself.** The ±`SCROLL_ALL` (2^30) behaviour rests on alacritty's
   `display_offset as i32 + delta`, which the `const` assert covers, and on libghostty's `isize` delta walk.
   - The conformance tests use ±1000 only (`term/src/engine/conformance.rs:582-584`).
   - **Fix:** add `e.scroll_display(1 << 30)` (offset == history) and `e.scroll_display(-(1 << 30))` (offset 0) to
     `scroll_display_and_scroll_to_move_the_offset`, so both engines run it (Ghostty on the Mac).
6. **Owner question, not a bug: Select All does not copy, even with `copy_on_select` on.** Copy on select only copies
   on a drag's mouse-up (`view.rs:1039-1046`). Rex documents neither behaviour, so the user must press ⌘C. Note it
   for the owner, or copy in the gpui shell when `copy_on_select` is on and the command set a selection.

## What was checked and holds

- **Chords: no clashes.**
  - ⌘PgUp, ⌘PgDn, ⌘Home, ⌘End, ⌘0 and ⌃⌘F are absent from:
    - `mac_command` and the egui/core table (`command_for_on(M, Num0, cmd) == None` is pinned);
    - `view_key_on`;
    - F4's `reserved()` (⌘V/H/⌥⌘H/M plus the view keys);
    - F7's menu, which writes no chords of its own;
    - G1's `TEXT_EDIT` (⌘← ⌘→ ⌘⌫ ⌥← ⌥→);
    - F3's ⇧⌘X.
  - No `bind_keys` in app-gpui binds any of them, or `ctrl-tab` (grep: only `tests/flows.rs`). The text field binds
    plain `home`/`end`.
  - `default_keymap_is_the_table` checks that the keymap hint equals `hint()` for every id, and `mac_hint`'s ⌃⌥⇧⌘
    order gives "⌃⌘F", which matches.
- **Nothing that reaches a PTY today is taken.**
  - On macOS every ⌘ chord is an app chord and is never typed (`core/src/terminal/input.rs:67-70`). G1's five
    chords are the only exception, and they do not include Home, End, PgUp or PgDn.
  - So ⌘PgUp, ⌘Home and ⌘End never reached less, vim or the shell. Plain PgUp, Home and End still do
    (`term/src/input.rs:56-59`).
  - ⌃Tab typed `\t` and ⌃⇧Tab typed `ESC [ Z` (`term/src/input.rs:49-50`: ctrl is ignored), the same bytes as Tab
    and ⇧Tab. So nothing distinct is lost. (The report says "both are `\t`"; for ⌃⇧Tab it is back-tab, with the same
    conclusion.)
  - The kitty keyboard protocol stays unannounced on both engines (`term/src/engine/kitty_reply.rs`).
- **⌃Tab twins.**
  - Directions: NextTab ⌃Tab and PrevTab ⌃⇧Tab. The flows test checks the wrap.
  - They are bound under `Workspace` (`keymap.rs:241-253`). The Quick Terminal's window has only the `Terminal`
    context, so there ⌃Tab still types a Tab, which is fine.
  - With the launcher open, `run_shortcut` keeps the keys. The field binds only plain `tab`, so nothing changes there.
  - In copy mode the binding runs before the view's key listener, and the pane then loses focus, which ends copy
    mode.
  - A rebind drops only that command's twin (F4 rule, pinned). The keymap is macOS-only, and egui never builds one.
- **Page size and overflow.**
  - The page is `TerminalState::last_size.rows`: the size the view last sent with `resize` (`view.rs:654-660`), so
    the drawn grid. It falls back to the backend screen's rows.
  - The product is at most `u16::MAX`, so no overflow.
  - `±(1 << 30)` goes unchanged through `ClientMsg::Scroll { lines: i32 }` and `registry.scroll`, to
    `scroll_display`:
    - alacritty clamps `display_offset + delta` to 0..history; the const assert covers the i32 sum.
    - Ghostty negates the delta into an `isize` (`engine/ghostty/history.rs:355-362`), with no narrowing.
    - The daemon broadcasts Dirty, as for the wheel.
- **Alternate screen (vim).** Both engines have no history there (conformance `:595-599`), so the four chords are
  no-ops. They send no keys, unlike the wheel's alternate-scroll path through `translate`. Nothing odd happens.
- **Copy mode leaves first.**
  - `st.copy = None` is the same core path as the ⇧⌘X toggle, and the header follows from the repaint.
  - The view's yank `copy_timer` can survive one tick, and only repaints. ⇧⌘X behaves the same way.
- **Reset Font Size.**
  - No save at the default: `reset_font_size()` returns false and nothing is called.
  - When the size changed, it saves through the debounce. `font_size` is an existing field that is always
    serialized, so this is no new "written at default" key.
  - `font_step`'s sign is unused by gpui, which re-reads `prefs`.
  - It is sessionless, and CHANGES stays open.
- **Full screen.**
  - `fires_once` makes a held ⌃⌘F flip once: the interceptor reads the live bindings.
  - `Effects::toggle_fullscreen` is merged with `|=`.
  - `effects::apply` uses the shell's own window. The palette, the menu and the chord all reach that window, and
    gpui defers `toggleFullScreen:`.
  - The test window flips `is_fullscreen`, so the flows and menu tests are meaningful.
- **Select All text.**
  - It selects rows 0 through the last row with text or the cursor, to the last column. Each row loses its trailing
    spaces, and soft-wrapped rows join.
  - Wide spacers and concealed cells are skipped, the same as a drag (`lines_text`). Empty cells are `' '` on both
    engines.
  - Tests: core gives "one\n\ntwo" with a gap row kept. gpui gives "first line\nsecond line" through ⌘C after copy
    mode.
- **Menu.**
  - Reset Font Size shows ⌘0 from the keymap. It is not fire-once, so it is right to show the chord.
  - Enter Full Screen is fire-once, so it is chordless (F7's rule). See Important 1.
  - With a chord: 13.
- **Rules.**
  - egui: `Features::NONE.standard_chords = false`. `egui_chords_unchanged` and `listed_is_unchanged` pass. No file
    in `crates/app` changed.
  - SharedCore: the core changes run inside `run_shortcut`, under `with_mut`.
  - Protocol stays 7, and there is no new setting.
  - Append-only everywhere: the enum, `GPUI_ONLY`, `PALETTE`, `actions!` and `command_table!`, `IDS` and its golden
    list, `PALETTE_ONLY` (9), the flows `matches!` guard, and `Effects`.
  - The flag count is 17. It includes G1's `text_edit_keys` and the new `standard_chords`.
  - No GPL.

## Merge seams

- `git merge-tree --write-tree gpui-port rx-g5` (gpui-port 3fe4dc4, with G7 merged) is clean: tree a3868b2.
- G7 adds no Command or flag. Its tests module (`palette`) and G5's (`standard_chords`) both sit in
  `workspace/tests/commands.rs` without overlap. The merged `features.rs` counts 17.
- G6's appends to the same lists are not reported, as asked.

## Run on the Mac (in addition to the report's list)

- View menu: exactly one Enter/Exit Full Screen (Important 1).
- With the find bar open, ⌘PgUp several times: the counter should not flicker to pending (Minor 3).

## Verdict

**Needs fixes.** Important 1 is a one-item removal, plus its test rows. The Minor items are cheap, and none of them
blocks the merge.
