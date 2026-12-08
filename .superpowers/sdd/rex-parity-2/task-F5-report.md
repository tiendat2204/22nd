# Task F5: Quick Terminal (branch `rx-f5`, worktree `D:/bai tap/22nd-rx-f5`, off gpui-port 50d0883)

## Design

**What gpui allowed (pinned rev ce8287d).**

- **No global-hotkey API.** The hotkey is Carbon `RegisterEventHotKey`, in
  `crates/app-gpui/src/quick_mac.rs` (`#[cfg(target_os = "macos")]`). I wrote the FFI declarations
  myself from `HIToolbox/CarbonEvents.h`: `GetApplicationEventTarget`, `InstallEventHandler`,
  `RegisterEventHotKey` and `UnregisterEventHotKey`. They link the Carbon framework.
  - One handler is installed once on the application target for `kEventClassKeyboard` /
    `kEventHotKeyPressed`. Its signature is '22qt'.
  - A press only sends `()` on a `futures` unbounded channel. The shell's task then runs
    `toggle_quick`. Nothing runs inside Carbon's dispatch, and nothing unwinds into it.
  - Registration needs no Accessibility permission. A registered hotkey takes the key system-wide,
    so it never reaches a PTY.
  - `eventHotKeyExistsErr` (-9878) gives "another app already uses this hotkey".
  - No crates were added (objc2, objc2-foundation and raw-window-handle were already there).
- **The panel is a real non-activating panel.** `WindowKind::PopUp` in this gpui is a `GPUIPanel`
  (an NSPanel) with the `NonactivatingPanel` style, `NSPopUpWindowLevel` and
  `CanJoinAllSpaces | FullScreenAuxiliary`. `canBecomeKeyWindow` returns YES, so it takes the keys
  without activating 22nd and shows over full-screen apps on every Space. I did not need a normal
  window.
  - `titlebar: None` still gives a Titled + FullSizeContentView window with a hidden, transparent
    title. `present` hides the three standard buttons, which a titled window would otherwise show
    greyed.
- **No hide, move or placement per window in gpui.** These are done in `quick_mac.rs` with objc2
  through the window's raw handle (the `glass_mac` pattern):
  - `present`: `NSEvent mouseLocation` picks the screen whose `frame` contains the mouse, falling
    back to `mainScreen`. That screen's `visibleFrame` (below the menu bar, beside the Dock) goes
    through `core::quick_terminal::frame_on` for the full width and the top 40 %. Then it calls
    `setFrame:display:` and `makeKeyAndOrderFront:`.
  - `hide`: `orderOut:`.
  - On the test platform both return false. `present` then falls back to `window.activate_window()`.
- **The window is opened once**, hidden, on the first show (`open_window` is a Task). After that it
  is only hidden and shown, so the terminal keeps its scroll and selection.
- **Focus loss hides it.** `observe_window_activation` on the quick window: when it is no longer
  active while visible, it dismisses itself and calls `core.quick_hidden()`.

**Core (`crates/core/src/workspace/quick.rs`, `crates/core/src/quick_terminal.rs`).**

- The quick session is an ordinary daemon session, spawned with the opaque tag `QUICK_TAG =
  "22nd:quick"` in `$HOME`, or `/` when there is none.
- `take_quick` runs at the top of `apply_sessions` and takes quick-tagged sessions out of the list
  before `infos` sees them. This is the single point of exclusion. Everything that walks `infos` or
  the layout never sees the session:
  - reconcile and adoption as a tab;
  - the sidebar, `layout.json` and rebuild;
  - resume (F1's records come from layout panes);
  - pane statuses, Activity, the badge and phase counts, notification facts and unread;
  - undo-close (the session is never closed through `kill`).
- Its `SessionInfo` is kept in `QuickState::info`. The terminal state and the attachment are kept
  while it lives.
- With `Features::quick_terminal` off (egui, `Features::NONE`), none of this runs. A quick-tagged
  session would just be a tab, as before.
- **Lifecycle:**
  - Hide only clears `shown`; the session stays alive.
  - A new epoch calls `forget_quick`. If the window is shown, `tick_quick` starts a fresh one at
    once; otherwise the next toggle does.
  - An exited shell stays on screen with its exit line. The next toggle stops it (never parked) and
    starts a new one.
  - A confirmed kill forgets it.
  - A live quick session left from an earlier app run is taken back. An exited one is stopped.
    Fix round 1 changed this: other live ones are kept, never stopped.
  - Quitting counts it in `terminal_count`, so the in-process backend kills it with the rest. In
    daemon mode it survives an app quit like every session and is taken back on the next launch.
- **Races.**
  - While a quick spawn placeholder is pending, or before the epoch has settled, unknown
    quick-tagged sessions are neither adopted nor stopped.
  - A spawn that finishes in another epoch is not kept.
- **Ports chip:** none. The window has no header (my call, as allowed).

**Setting.**

- `quick_terminal_hotkey: String`, empty by default, meaning off. It is not written at its default
  (`skip_serializing_if = "String::is_empty"`).
- It is parsed with F4's `parse_chord`, then `carbon_hotkey` maps it to kVK codes plus Carbon
  modifiers. Shifted symbols (`|`, `:`, `?`, …) have no key code and are refused with "use the
  unshifted key with shift".
- `diagnostics.rs` prints it (off, the keystroke, or invalid).
- **It is settings.json-only.** The Settings window has no text or chord field, so there is no
  row; it is on the `LEFT_OUT` list in `prefs/actions.rs`.
- The shell re-registers from the settings store observer whenever the value changes:
  - The old registration is dropped first.
  - An empty value unregisters.
  - A bad or refused chord leaves none registered and puts the reason on the status line (and
    stderr).
- An external edit of `settings.json` while 22nd runs is only picked up at launch, as for every
  setting.

**Command.**

- `Command::ToggleQuickTerminal` is appended at the end of the enum.
- It is GPUI_ONLY, in PALETTE ("Show or hide Quick Terminal") and PALETTE_ONLY. It has no default
  chord on either platform.
- It is in IDS and the golden list as `toggle_quick_terminal`.
- It is in the gpui `actions!` / `command_table!`, the flows.rs `matches!` guard, and the CHANGES
  no-close list.
- `Features::quick_terminal` is on for GPUI and off for NONE; the count test now has 14 flags.
- No protocol change: protocol 7, and no `ClientMsg` / `DaemonMsg` was added. The daemon is not
  touched.

## Commits (rx-f5)

- `5ea1c55` core: Quick Terminal session, setting, command (F5)
- `e132103` gpui: Quick Terminal window and Carbon global hotkey (F5)
- `305932f` docs: README Quick Terminal (F5)

## Tests (red → green)

Every core test was written first and failed. The failures were compile errors (missing field,
module or methods), then assertion failures, until the code went in.

- **`prefs::settings`:** `quick_terminal_hotkey_defaults_off_and_is_not_written_off`. It first
  failed with "no field `quick_terminal_hotkey`".
- **`prefs::actions`:** the coverage test now carries the field (it is on `LEFT_OUT`).
- **`diagnostics`:** off, invalid (`"Ctrl-\`\nos: fake"`) and `ctrl-\``.
- **`features`:** the count test with 14 flags, and `ToggleQuickTerminal` enabled only by the
  flag.
- **`commands` / `keybindings`:** PALETTE_ONLY [8], IDS, the golden list.
- **`quick_terminal` (7 tests):**
  - the hotkey parse (off, valid, invalid, shifted symbol refused);
  - the Carbon modifiers;
  - 82 bindable keys with unique codes (a first draft asserted `> 90`, which was wrong; it is
    exact now);
  - `frame_on` top 40 %.
- **`workspace::tests::quick` (13 tests):**
  - `the_toggle_shows_a_shell_in_home_and_hides_it_alive`
  - `focus_loss_hides_and_the_next_toggle_shows`
  - `it_is_in_no_layout_sidebar_or_layout_file`
  - `an_agent_in_it_counts_nowhere`. A notifying control pane shows the rig works. The quick
    session has no pane status or status count, phase counts stay `[0,0,0,1]`, and it has no
    Activity item, no phase facts and no unread.
  - `a_new_daemon_lineage_drops_it_and_the_next_toggle_starts_another`
  - `a_lineage_change_while_shown_starts_a_fresh_one`
  - `an_exited_shell_is_replaced_on_the_next_toggle_and_never_parked` (also covers undo-close)
  - `a_killed_session_is_forgotten_and_restarted_while_shown`
  - `a_live_one_from_an_earlier_run_is_taken_back_not_shown_as_a_tab`
  - `a_stray_or_exited_one_is_stopped`
  - `egui_is_unchanged`
  - `the_palette_command_toggles_it`
  - `quitting_counts_it`
- **gpui `tests/quick.rs` (5 tests, Mac-run).** They type-check through the cross-clippy but are
  not run here.
  - `the_palette_toggles_a_window_with_the_quick_shell`
  - `keys_typed_there_reach_the_quick_shell_only`
  - `focus_loss_hides_it_and_the_next_toggle_shows_it`
  - `the_hotkey_follows_the_setting`. Off at start, so a press does nothing. `ctrl-\`` registers
    (0x32, control). A press shows it and the next hides it. An unrelated setting change does not
    re-register. Clearing the setting unregisters. `ctrl-|` gives a message. A refused chord gives
    "another app". `ctrl-alt-\`` then registers.
  - `the_main_window_never_shows_it`

## Gate (Windows host)

- `cargo fmt --all -- --check` at the root: clean. `cargo fmt -- --check` in `crates/app-gpui`:
  clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core`: **857 passed, 8 failed**. The 8 are exactly the known G30 set:
  `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`,
  `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
  `settings_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`,
  `layout_fixture_round_trips_bytes` and `plan_covers_every_leaf_in_order`.
- gpui cross-clippy, from `crates/app-gpui`:
  `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  clean. This covers `quick_mac.rs` and the Mac-only tests.
- The daemon was not touched, so there is no daemon cross-clippy.

## Mac: tests to run

From `crates/app-gpui`:

- `cargo test --test quick`
- `cargo test --test flows no_keys_reach_ptys_from_new_chords` (the guard now includes
  `ToggleQuickTerminal`)
- `cargo test --lib keymap`
- the full `cargo test` (every `ShellServices { .. }` literal in the tests now uses
  `..ShellServices::offline()`)

## Mac: hand check

Set `"quick_terminal_hotkey": "ctrl-\`"` in `~/Library/Application Support/…/settings.json` (or the
`TWENTY2ND_HOME` one) with 22nd closed, then launch the bundle.

1. **Show and hide.** With another app in front, press ⌃`. A borderless window drops in at the top
   of the screen under the mouse: full width, about 40 % of the usable height, under the menu bar,
   with no traffic lights. The other app stays active (its menu bar stays), and typing goes to the
   quick shell (`pwd` shows `$HOME`). Press ⌃` again and it hides.
2. **Focus loss.** Show it, then click another app or the 22nd main window. It hides. The next ⌃`
   shows it (it does not hide it).
3. **The session survives a hide.** Run `sleep 1000` or type some text, hide it, then show it. The
   same shell is there with the same scrollback. The main window has no new tab, and the sidebar,
   Activity and the Dock badge show nothing for it. Running `claude` there must not notify or
   badge.
4. **Multi-screen.** Move the mouse to the second display and press ⌃`. It opens at the top of that
   display, full width. Move back and press it twice: it is on the first again. Check a display
   arranged above or left of the main one too (negative coordinates).
5. **Full-screen and Spaces.** It shows over a full-screen app and on another Space.
6. **Turning the setting off unregisters.** Quit, clear the value (or set it to `""`), and
   relaunch. ⌃` now reaches the frontmost app (for example, it types into a terminal). The palette
   item "Show or hide Quick Terminal" still works.
7. **A conflicting hotkey.**
   - Register the same chord in another app first (for example a second 22nd profile, or any app
     with a global hotkey). The status line says "Quick Terminal hotkey "…": another app already
     uses this hotkey", and 22nd works on.
   - With a chord macOS keeps for itself (for example ⌘Space for Spotlight, or ⌃↑ for Mission
     Control), registration may succeed while the system still wins. Note which one gets it.
8. **Exit and restart.** Type `exit` in the quick shell: the exit line shows and the window stays.
   The next ⌃` replaces it in place with a fresh shell (it does not hide first). If you hide it
   while exited, the next ⌃` also shows a fresh shell. Kill the daemon (or `22nd-daemon` restart): the next ⌃` shows a
   fresh shell and no stray `22nd:quick` tab appears.
9. **Quit.** Quit 22nd with the quick shell running. The quit prompt counts it, and the next launch
   takes the same shell back (daemon mode) without showing it.

## Left for later

- **A Settings row.** A toggle, or a chord recorder field once one exists. For now the setting is
  settings.json-only.
- **Hiding during screen share** (`NSWindowSharingNone`).
- **Picking up external `settings.json` edits while running.** This applies to all settings, not
  only this one.
- A slide animation, and settings for height, screen and position.
- **Layout-independent keys.** The kVK codes are ANSI key positions, so on a non-US layout ⌃`
  means the key in the ` position.
- **The in-process backend on Windows (egui) has no Quick Terminal**, as specified.
- A ports chip for the quick shell (no header to put it in).

## Fix round 1

The review (`task-F5-review.md`) said "Needs fixes". Commits on rx-f5:

- `42aa8ac` Merge branch 'gpui-port' into rx-f5. This brings in F1 resume and F7 menu.
  - The append conflicts in `prefs/settings.rs` (field, default, load), `prefs/actions.rs` (coverage
    literal) and `diagnostics.rs` (destructure, line, test) kept both sides: `resume_agents` first,
    then `quick_terminal_hotkey`.
  - **I3:** the quick spawn's `Spawned { … }` gets `resume_cwd: None`.
- `7c118eb` F5 fix round 1. This covers I1, I2 and the minors.

**I1 (data loss).** In `crates/core/src/workspace/quick.rs`:

- **`QuickState::listed`.** `take_quick` sets it once a list from a settled epoch has been seen;
  `forget_quick` (a new lineage) clears it.
  - `start_quick` does nothing until it is set. A toggle before that returns `Show`, and the window
    draws "starting…".
  - The same `take_quick` call that sets `listed` takes the earlier run's shell back. The next
    `tick_quick` then finds it there and starts nothing.
  - This closes the reviewer's scenario: Y is never spawned, so X is never "other".
- **Live quick sessions are never stopped.**
  - With no session of ours, the oldest live one (lowest id) is taken back. Any other live ones go
    into `QuickState::kept` and stay alive in the daemon. They get no tab, sidebar row or count;
    the in-process quit prompt does count them (`quick_live`).
  - When the shown one has exited, the next toggle takes back the oldest kept one instead of
    spawning. So each stray comes back in turn and is reached and closed like the quick shell
    itself, by typing `exit`.
  - A daemon restart or new lineage also drops them, like every session.
  - Exited quick sessions are still stopped (they hold nothing).
  - Only exact `"22nd:quick"` tags are affected, as before.
- **How strays can still arise.** Two live quick sessions now only come from:
  - an earlier build of rx-f5 (before this fix);
  - a quick spawn that completes into a lineage change (its `Spawned` is not kept, and the id is
    kept as a stray if it shows up in the new list);
  - a hand-made session with the tag.

  None is killed silently.
- **New core tests (red first, now green):**
  - `a_toggle_before_the_first_list_takes_back_the_earlier_one_and_starts_none`. It was red: a
    fresh shell had been spawned and taken, not 5.
  - `an_exited_one_is_stopped_and_a_second_live_one_is_kept_for_later`. This replaces
    `a_stray_or_exited_one_is_stopped`. Only the exited 5 is killed; live 6 is kept, is no tab, and
    is shown by the toggle after 4 exits, with no spawn.

**Minor 4 (failed spawn).**

- `QuickState::failed` is set when the spawn fails. While it is set, neither `tick_quick` nor
  `start_quick` tries again.
- The next toggle clears it and retries. A shown window whose start failed is not hidden by that
  toggle: it is retried.
- Test `a_failed_start_waits_for_the_next_toggle` was red: the placeholder was always pending and
  the start was retried every tick.

**I2 (AppKit inside the update).**

- `quick_mac::native(window)` takes the `NSWindow` inside the gpui update and retains it (objc2
  `Retained`).
- `NativeWindow::present` runs from `cx.spawn` and `NativeWindow::hide` from
  `cx.foreground_executor().spawn`. Both run after the update, on the main thread, the way gpui's
  own `resize`/`activate` work:
  - `present` does `setFrame:display:`, `makeKeyAndOrderFront:` and the button hiding;
  - `hide` does `orderOut:`.
- AppKit's resize, move and activation callbacks into gpui now find the App free, so gpui gets
  `bounds_changed` and the viewport follows the real frame. Keyboard focus is still set inside the
  update; it does not depend on the frame.
- Both tasks run in FIFO order on the main queue, so a hide that follows a show stays ordered.
- If the panel is not on screen after `makeKeyAndOrderFront:`, the task tells the view and the core
  it is hidden, so the next press shows it rather than "hiding" an invisible window.

**Minors 1 to 3** (in `crates/app-gpui/src/menu.rs` and `quick_mac.rs`):

- Window → Bring All to Front skips windows whose root is `QuickView`
  (`AnyWindowHandle::downcast`). Only the toggle shows it.
- `RegisterEventHotKey` gets `kEventHotKeyExclusive` (1 << 0). A chord another process holds is
  then refused with `eventHotKeyExistsErr` and shows "another app already uses this hotkey".
- The screen match now uses `NSMouseInRect` rules: `y > minY && y <= maxY`, so the top row
  (menu bar) counts. If no screen contains the mouse, the nearest screen frame wins, then
  `mainScreen`.
- I also added two things the reviewer listed only as checks:
  - `present` unhides a ⌘H-hidden 22nd with `unhideWithoutActivation` before ordering the panel
    front;
  - it sets `hidesOnDeactivate:NO`, so AppKit cannot re-show the panel after our `orderOut:`.

  Both need the Mac checks below.

**Report:** hand check 8 is corrected above (an exited shell is replaced in place on the first
press).

**Gate (Windows host):**

- fmt at the root and in `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core`: **873 passed, 8 failed**. The 8 are the same known G30 set.
  The 15 F5 quick tests are green.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): clean.
- The daemon is still not touched.

**Mac checks added (run after the list above):**

10. **⌘H, then the hotkey.** Hide 22nd with ⌘H, then press ⌃`.
    - Expected: the panel shows over the frontmost app and takes keys, and that app stays active.
    - Note whether the 22nd main window also reappears. `unhideWithoutActivation` unhides the whole
      app, so the user's ⌘H is undone, and hiding the panel later leaves the main window up.
    - If that is unwanted, try the alternative from the re-review (M2): send the panel
      `setCanHide:NO` (a window that cannot hide is not hidden with its app, so it can be ordered
      front while 22nd stays hidden). Drop the unhide, or keep it only as a fallback when the
      panel is still not visible.
    - Press ⌃` again: it hides. The next press shows it, never a dead press.
11. **Reactivation.** With 22nd active, show the panel, ⌘Tab to another app (the panel hides on
    focus loss), then ⌘Tab back to 22nd. The panel must stay hidden (`hidesOnDeactivate:NO`). The
    next ⌃` shows it.
12. **Exclusive hotkey.** Run a second app that registers ⌃` first, then launch 22nd with ⌃`
    set. The status line shows "Quick Terminal hotkey "ctrl-`": another app already uses this
    hotkey", and the press goes to the other app only. Also try it the other way round (22nd
    first).
13. **Real size.**
    - Show the panel on a display whose visible height differs from the primary display's full
      height. The bottom prompt line must be fully visible, and `stty size` rows × cols must match
      the panel.
    - Move the mouse to a second display of another width and toggle twice. `stty size` follows
      the new width.
    - With the mouse resting on the second display's menu bar, the panel opens on that display.
14. **Window items.**
    - Show the panel, hide it, then choose Window → Bring All to Front. The panel stays hidden.
    - With the panel shown and key, press ⌘M, then choose Window → Zoom. Neither touches the panel.
15. **Launch race.** Leave work running in the quick shell (`top`), quit 22nd (daemon mode),
    relaunch, and press ⌃` at once.
    - Expected: "starting…" briefly, then the same `top`.
    - No second shell: `ps -o pid,tty,command -t <the panel's tty>` from another terminal shows
      only the old shell and `top`.
    - The earlier shell is never killed.

## Fix round 2

The re-review in `task-F5-review.md` says "Ready to merge". I folded in its minors on rx-f5, in
commit `6fd8ae3` ("F5 fix round 2: re-review minors"). gpui-port is not merged again.

- **M1.** When `NativeWindow::present` reports the panel not on screen, the task now also calls
  `native.hide()` (`orderOut:`) before it tells the view and the core the panel is hidden. The panel
  can no longer reappear later (for example when 22nd unhides) while the core says it is hidden.
- **M3.** Window → Minimize (⌘M) and Zoom now act on `framed_active_window`, which is the active
  window unless it is the Quick Terminal (`is_quick`, the same `downcast::<QuickView>` test that
  Bring All to Front uses). The panel is never miniaturized or zoomed. See Mac check 14.
- **M4.**
  - `QuickState::failed` is now `Option<String>`, the start error, and `quick_error()` returns it.
  - The panel draws that error in place of "starting…". The shell's `after_turn` redraws the panel
    when the error appears or clears.
  - A press while it is shown with the error hides the panel, as for any shown state.
  - The next show clears the error and tries again. Ticks still never retry.
  - Test: `a_failed_start_waits_for_the_next_toggle` is renamed
    `a_failed_start_waits_for_the_next_show`. It now asserts that the error is in `quick_error`,
    that ticks make no retry, that a press returns `Hide` with no retry, and that the next show
    clears the error and spawns.
- **M6.** New core test `a_lineage_change_starts_nothing_before_its_first_list`.
  - Setup: the panel is shown, the daemon restarts, and the epoch is pending and then settles to 2.
  - On the tick that settles the epoch, `listed` is false, there is no placeholder, and there is
    still only 1 quick spawn.
  - Once the new lineage's list has been applied, a fresh shell starts (2 spawns).
  - Mutation check: with `forget_quick` changed to carry `listed` over, this test fails and the
    existing `a_lineage_change…` tests still pass. I then restored the code.
- **M2.** No code change. Mac check 10 now names the `setCanHide:NO` alternative.
- **M5.** No change (optional per the review). Kept strays are rare and reached by exiting the shown
  shell.

**Gate (Windows host):**

- fmt at the root and in `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core`: **874 passed, 8 failed**. The 8 are the known G30 set, and the 16
  quick tests pass.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): clean.
