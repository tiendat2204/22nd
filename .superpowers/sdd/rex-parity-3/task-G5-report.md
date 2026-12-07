# Task G5: keyboard scrollback and standard chords (branch `rx-g5`, worktree `D:/bai tap/22nd-rx-g5`)

## Design

**What I built.** Seven `GPUI_ONLY` commands, appended after `CopyMode` in this order:
`ScrollPageUp`, `ScrollPageDown`, `ScrollToTop`, `ScrollToBottom`, `ResetFontSize`, `ToggleFullScreen`,
`SelectAllInPane`. They are on through one new flag, `Features::standard_chords` (NONE false, GPUI true).
The flag test now counts 17. ⌃Tab and ⌃⇧Tab are keymap twins of NextTab and PrevTab. The View menu gains
Reset Font Size and Enter Full Screen.

**Chords (Mac; all were free, see Clashes).**

| Command | Chord | Hint | Palette label | id |
|---|---|---|---|---|
| ScrollPageUp | ⌘PgUp (`cmd-pageup`) | ⌘⇞ | Scroll page up | `scroll_page_up` |
| ScrollPageDown | ⌘PgDn (`cmd-pagedown`) | ⌘⇟ | Scroll page down | `scroll_page_down` |
| ScrollToTop | ⌘Home (`cmd-home`) | ⌘↖ | Scroll to top | `scroll_to_top` |
| ScrollToBottom | ⌘End (`cmd-end`) | ⌘↘ | Scroll to bottom | `scroll_to_bottom` |
| ResetFontSize | ⌘0 (`cmd-0`) | ⌘0 | Reset font size | `reset_font_size` |
| ToggleFullScreen | ⌃⌘F (`cmd-ctrl-f`) | ⌃⌘F | Toggle full screen | `toggle_full_screen` |
| SelectAllInPane | none (palette only, as in Rex) | — | Select all in pane | `select_all_in_pane` |

Windows has no chord or hint for any of them. They are all rebindable through `keybindings.json` (F4),
because they are in `IDS` and its golden list.

**⌃Tab / ⌃⇧Tab.** These go in `keybindings::default_alternatives`, the gpui keymap's twin list (the same
place as ⌘K for the launcher and ⌘⇧} for Next Tab).
- NextTab gains `(Tab, ⌃)` and PrevTab gains `(Tab, ⌃⇧)`. Their primary chords and hints stay ⌘⇧] / ⌘⇧[.
- If `keybindings.json` rebinds a command, it drops that command's twins (F4's rule).
- The egui table (`command_for_on`) is unchanged, and egui never builds a `Keymap`.
- **The PTY loses nothing.** In legacy encoding a terminal cannot tell ⌃Tab from Tab: both are `\t`.
  Only the kitty/CSI-u keyboard protocols encode ⌃Tab separately, and 22nd does not speak them.
  So before this change ⌃Tab simply typed a Tab. Now the `Workspace` binding catches it first
  (gpui runs bindings before the view's key listener), and nothing reaches the PTY.
  `ctrl_tab_steps_tabs_and_types_nothing` checks this.

**Behaviour (core, `workspace/commands.rs`).**
- **Scroll.** `scroll_focused` calls `scoped.scroll(id, lines)` on the focused session. Up is positive.
  - **Page.** The page is the drawn grid's rows (`TerminalState::last_size`). An undrawn pane falls back to
    the backend screen's rows. That is a full screen, as alacritty's own `Scroll::PageUp` does.
  - **Top / Bottom.** These send `±SCROLL_ALL` (`1 << 30`). Both engines clamp the delta to the history.
    alacritty computes `display_offset as i32 + delta`. A `const` assert checks that this sum cannot
    overflow for any offset below 2^30. I used `scroll` and not `scroll_to`, because the app does not know
    the history size (F3's note), and `scroll` needs no count.
- **Copy mode: these chords exit it first.** The four scroll commands and Select All set `st.copy = None`,
  then act, with `fx.repaint`. This is the same core path as the ⇧⌘X toggle, so the header's COPY mark goes
  the same way.
  - Why exit rather than letting copy mode own them: copy mode keeps its own cursor in view and has its own
    paging (⌃u/⌃d, g/G).
  - F3 already lets ⌘ chords pass to the app while copy mode is on, so these reach the command table.
- **Reset Font Size.** It calls the new `Settings::reset_font_size()`, which sets the size back to
  `Settings::default().font_size` (14).
  - When the size changes, it calls `settings_changed()` (debounced save) and sets
    `fx.font_step = Some(new - old)`. gpui's existing `font_step` path resizes every view and tells the
    Settings window.
  - At the default it does nothing.
  - It is sessionless (works while reconnecting), and CHANGES stays open, as for ⌘= / ⌘-.
- **Full Screen.** It sets a new `Effects::toggle_fullscreen` (appended, merged with `|=`).
  `shell/effects.rs` then calls `window.toggle_fullscreen()` on the main window.
  - It is sessionless, and CHANGES stays open.
  - It is in `shell::fires_once`: a held ⌃⌘F flips once, not in and out.
- **Select All in Pane: the visible screen only** (the simpler option). The new `Anchored::all(screen)`
  selects from (0,0) to the last column of the last row that has text or the cursor, using the existing
  selection model.
  - The blank rows under a prompt would otherwise copy as a run of empty lines.
  - From then on the selection is followed and copied exactly like a drag selection: ⌘C or Edit → Copy.
  - Scrollback is left out: the model caches only rows it has seen.
  - It needs a drawn terminal and a screen; otherwise it does nothing.
  - It drops copy mode, since copy mode and the mouse selection exclude each other.
  - Scroll and Select All are pane commands, so they close CHANGES to show the pane (the default arm).
- **Epoch.** The scroll commands and Select All wait for the epoch, like other pane commands. Reset and
  Full Screen do not.

**gpui.**
- `keymap.rs`: 7 actions and their `command_table!` rows.
- `shell/mod.rs`: `fires_once` includes ToggleFullScreen.
- `shell/effects.rs`: applies `toggle_fullscreen`.
- `menu.rs` View menu, in order: Show or Hide Sidebar, Show or Hide Activity, —, Bigger Terminal Text,
  Smaller Terminal Text, **Reset Font Size** (shows ⌘0), —, **Enter Full Screen**.
  - Enter Full Screen fires once, so under F7's rule it dispatches the new chordless `MenuToggleFullScreen`
    and shows no chord.
  - Its title is static: gpui menus are not rebuilt on state, so it does not change to "Exit Full Screen".

**Unchanged.** egui (`Features::NONE`: `gpui_commands_do_nothing_without_features` covers the 7, and
`egui_chords_unchanged` and `mac_hints_unchanged` pass), protocol 7, settings (no new key), SharedCore
use.

## Commits

- `da1e7f2` keys: scrollback and standard chords (G5): ⌘PgUp/⌘PgDn/⌘Home/⌘End scroll, ⌘0 resets the
  text size, ⌃⌘F full screen, ⌃Tab/⌃⇧Tab step tabs, Select All in Pane

This sits on a merge of gpui-port (G4, c16c138) into rx-g5 (fast-forward, no rebase).

## Tests red → green

**Red.** I wrote the core tests first. `cargo test -p twenty2nd-core --lib --no-run` failed with 33
errors: the missing variants, `SCROLL_ALL`, `Effects::toggle_fullscreen`, `Features::standard_chords`,
`Settings::reset_font_size` and `Anchored::all`.

**Green.** After the implementation, one more red: my own test bound `SCROLL_ALL < i32::MAX / 2` was off
by one. I moved it to a `const` assert in the source, because clippy refuses constant assertions. The
lib then gave 979 passed and only the 8 known failures.

**Core tests added or changed:**
- `commands::tests::gpui_only_commands_have_mac_chords`:
  - the 6 new chords;
  - hints ⌘0 and ⌃⌘F;
  - ⌘0 is free in the egui table;
  - `PALETTE_ONLY` gains SelectAllInPane (now 9).
- `keybindings::tests::ids_are_pinned`: 7 new ids.
- `keybindings::tests::ctrl_tab_twins_next_and_prev_tab` (new):
  - the twins, `command_on`, and keystrokes `ctrl-tab` / `ctrl-shift-tab`;
  - the primary chord and hint are unchanged;
  - a rebind drops only that command's twin.
- `features::tests::gpui_only_commands_each_have_a_flag`: 17 flags.
- `prefs::settings::tests::reset_font_size_goes_back_to_the_default` (new).
- `terminal::selection::tests::all_selects_the_visible_screen` (new): the full screen; blank rows below
  are left out, but a gap row and the cursor's row are kept; a blank screen.
- `workspace::tests::commands::standard_chords` (new, 9 tests):
  - `page_keys_scroll_the_focused_pane_by_a_screen`
  - `top_and_bottom_scroll_all_the_way`
  - `a_page_without_a_drawn_grid_uses_the_session_screen`
  - `scrolling_leaves_copy_mode` (all four)
  - `scrolling_waits_for_the_epoch`
  - `reset_font_size_goes_back_to_the_default` (step −2, saved, no-op at the default, sessionless)
  - `toggle_full_screen_asks_the_frontend` (no backend call, sessionless, CHANGES stays)
  - `select_all_in_pane_selects_the_visible_screen` (copy mode leaves, text "hello", no backend call)
  - `select_all_needs_a_drawn_terminal`

## Gate (Windows, worktree `D:/bai tap/22nd-rx-g5`)

- `cargo fmt --all -- --check`: clean, at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings` (target `22nd-targets/g5`): clean.
- `cargo test -p twenty2nd-core --no-fail-fast`: 979 passed, 8 failed. The 8 are the known G30 Windows
  failures: `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`,
  `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `settings_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`,
  `layout_fixture_round_trips_bytes`, `plan_covers_every_leaf_in_order`.
- gpui cross-clippy (`crates/app-gpui`, shared `gpui-mac-check`,
  `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`): clean, on the commit.

## Mac tests (written and cross-clippy'd, NOT run)

In `crates/app-gpui`:
- `cargo test --test flows no_keys_reach_ptys_from_new_chords`. This now presses ⌘PgUp, ⌘PgDn, ⌘Home and
  ⌘End, and checks one `Scroll` each on the focused pane (±rows, ±SCROLL_ALL). It checks that ⌘0 brings a
  15 pt font back to 14, and that ⌃⌘F enters full screen and a second press leaves it. No PTY bytes.
  SelectAllInPane is admitted as chordless.
- `cargo test --test flows ctrl_tab_steps_tabs_and_types_nothing` (new): three tabs; ⌃Tab wraps to the
  first, ⌃⇧Tab steps back twice; no write.
- `cargo test --test copy_mode select_all_in_pane_leaves_copy_mode_and_cmd_c_copies_the_screen` (new):
  copy mode on → palette Select All → copy mode off; the selection survives the frames; ⌘C gives
  `first line\nsecond line`.
- `cargo test --test menu`:
  - `chordless_items_run_their_commands` now enters and leaves full screen through View.
  - `no_menu_chord_reaches_a_pty` counts 13 items with a chord.
  - `menu_chords_come_from_the_keymap` checks Reset Font Size = `cmd-0`.
- `cargo test --lib menu` (`menu_tree_is_pinned` with the two new View rows;
  `fire_once_commands_go_through_menu_only_actions` covers `MenuToggleFullScreen`).
- `cargo test --test launcher held_launcher_and_agent_keys_fire_once` (ToggleFullScreen fires once).
- The full `cargo test`.

## Mac hand check

1. **Scroll chords.** Run `seq 1 3000` in a pane.
   - ⌘PgUp moves up one screen and ⌘PgDn moves back down.
   - ⌘Home goes to the oldest line kept and ⌘End to the live prompt.
   - On a laptop keyboard these are ⌘fn↑, ⌘fn↓, ⌘fn← and ⌘fn→.
   - Do the same on the Ghostty engine build, if available.
   - Typing after scrolling jumps back to live, as before.
2. **⌘0.** Press ⌘= three times, then ⌘0: the text is back to 14 pt. Settings → Terminal shows 14, and it
   stays 14 after a restart.
3. **⌃Tab / ⌃⇧Tab** step through tabs and wrap. In `cat -v`, ⌃Tab types nothing.
4. **Full screen.**
   - ⌃⌘F and View → Enter Full Screen each enter and leave full screen.
   - Check the traffic lights, the title-row drag region and the Glass sidebar in full screen (research §4).
   - **Look at the View menu.** AppKit may add its own "Enter Full Screen" item (⌃⌘F / fn F) to a menu named
     View, so check for two such items. If there are two, drop ours (see Later). Holding ⌃⌘F must flip once.
5. **Menu.** View shows Reset Font Size with ⌘0, and Enter Full Screen with no chord. Both work.
6. **Copy mode.**
   - Press ⇧⌘X, move with `k`, then press ⌘PgUp: copy mode leaves (the COPY mark goes) and the view
     scrolls a page.
   - Do the same with ⌘Home, ⌘End and ⌘PgDn.
   - ⇧⌘X, then ⌘K "select all in pane": copy mode leaves, the screen's text rows are highlighted, and ⌘C
     copies them.
   - ⌘0 and ⌃⌘F still work in copy mode. Both resize the grid (when the size or window changes), and
     F3 ends copy mode on a resize, so expect copy mode to leave then.

## Clashes

None. I checked each chord before binding it:
- **⌘0.** The egui/core table's `digit()` starts at Num1, so ⌘0 returned no command. No `SelectTab`
  variant uses 0.
- **⌘PgUp, ⌘PgDn, ⌘Home, ⌘End, ⌃⌘F.**
  - `mac_command` returns nothing for them (⌃ chords are refused outright).
  - `view_key_on` is None for all of them.
  - They are not in F4's `reserved()` (⌘F/G/⇧G/C/V/Q, ⌘H, ⌥⌘H, ⌘M).
  - F7's menu writes no chords of its own.
  - No gpui binding uses them: the text field binds plain `home`/`end` and `cmd-a`, and no `ctrl-tab`
    exists.
- **⌃Tab / ⌃⇧Tab** were unbound in gpui. The band and text field bind only plain `tab` / `shift-tab`.

## Later

- **AppKit's automatic "Enter Full Screen" in View** may duplicate ours (Mac check 4). If it does, either
  remove our item, or set `NSFullScreenMenuItemEverywhere = NO` at launch (an objc call gpui does not
  wrap).
- **The full-screen item title is static** ("Enter Full Screen", even while in full screen). A dynamic
  title would need the menu rebuilt on the window's full-screen change.
- **Fire-once menu items show no chord.** That now includes Enter Full Screen (F7's rule). It goes away with
  F7's pending Mac check.
- **Select All in Pane covers the visible screen only.** Including scrollback would need a history read the
  backend does not offer without a protocol change.
- **Scroll by lines** (Rex's Scroll Line Up/Down) is not added. Rex lists it without a default chord.
- **⌃Tab under the kitty keyboard protocol.** If 22nd ever speaks it, an app could want a distinct ⌃Tab.
  The twin can then be unbound in `keybindings.json`.

## Fix round 1 (review `task-G5-review.md`)

Commits: `43f37a6` (fixes), then a merge of gpui-port (G2 paste and the batch G ledger) into rx-g5. The merge was
clean: G2 adds no Command and no flag, so the Features count stays 17 and G5's commands still follow `CopyMode`.

- **Important 1, fixed.** The View menu no longer has our Enter Full Screen item. macOS adds its own
  Enter/Exit Full Screen (⌃⌘F) to the menu titled "View", and a comment there says so.
  - `MenuToggleFullScreen` is gone from `actions!`, `chordless_actions`, the `menu_tree_is_pinned` rows and
    `tests/menu.rs` `chordless_items_run_their_commands`. The module docs list the fire-once commands that are in
    the menu (Close Pane, Close Tab, Activity).
  - Kept: the ⌃⌘F chord, the palette row ("Toggle full screen"), `fires_once(ToggleFullScreen)`, the flows test
    (⌃⌘F in and out) and the launcher held-key test.
  - Mac hand check 4 and 5 now read: View shows exactly one Enter/Exit Full Screen, from macOS, and its title
    follows the state. ⌃⌘F enters and leaves full screen. The "static title" and "AppKit duplicate" items under
    Later are settled by this.
- **Minor 2, fixed.** `standard_chords::reset_font_size_goes_back_to_the_default` clears `settings_changed_at`
  before the second ⌘0 at 14 pt and asserts it stays `None`.
- **Minor 3, fixed.** `scroll_focused` calls the new `FindBar::note_user_input()` (sets `recent_input = 3`, as the
  wheel's `FindFrame::user_input` does) when the find bar is open. So the four scroll chords no longer look like
  output, and no search starts again. New test: `standard_chords::scrolling_is_user_input_for_the_find_bar`.
- **Minor 4, fixed.** `Anchored::all` uses `live_cursor(screen).unwrap_or(0)`. Scrolled back, the cursor's row no
  longer extends the selection. `all_selects_the_visible_screen` gains that case (cursor on row 5, offset 2: the
  selection ends on row 2).
- **Minor 5, later.** Not done in this round: an engine conformance test that sends ±2^30 to `scroll_display`.
- **Minor 6, owner question.** Select All does not copy, even with `copy_on_select` on. Left as is for the owner.

Run on the Mac, in addition: with the find bar open, press ⌘PgUp several times. The counter must not flicker to
pending.

### Gate (Windows, worktree after the merge, 972c779)

- `cargo fmt --all --check`: clean, at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core --no-fail-fast`: 1010 passed, 8 failed. These are the 8 known G30 Windows
  failures.
- gpui cross-clippy (`crates/app-gpui`, `--target aarch64-apple-darwin`, `gpui-mac-check`): clean.
