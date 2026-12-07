# Task F5 review: Quick Terminal (rx-f5, 5ea1c55 / e132103 / 305932f)

Reviewed: `git diff 50d0883...rx-f5` (31 files, +2040/-12), against `common.md`, the F5 section of `f-batch.md`
and `task-F5-report.md`. I read app-gpui without running it, and read the pinned gpui (rev ce8287d,
`gpui_macos/src/window.rs`, `gpui/src/window.rs`) for its re-entrancy rules. I did not run cargo; the gate lines are
the author's. Fetching Apple's headers failed (no network), so the Carbon checks below are from the header as I know it.

## Important

1. **A quick shell from the earlier run is killed if the Quick Terminal is toggled before the first settled
   sessions list lands.** See `crates/core/src/workspace/quick.rs:99` (`start_quick` gates only on `epoch_pending`)
   and `:152-161` (`take_quick`).
   - Scenario (daemon mode):
     1. The user quits 22nd with work in the quick shell X (a `vim` buffer, a running job). The report's hand
        check 9 promises X is taken back on the next launch.
     2. The user relaunches and presses ⌃` (or uses the palette) before the first list after the epoch settles
        has been applied. The window is wider for this when the daemon link is slow, because the press is kept
        (`shown = true`) and `tick_quick` spawns in the same tick that the epoch settles, before the list job
        returns.
     3. `start_quick` spawns Y. While Y's placeholder is pending, `take_quick` skips X (`placeholder.is_some()`).
        Once Y is ours, the next list has X live and not ours, so `stop_session(X)` runs. The user's shell is
        killed silently.
   - Normal sessions are safe: `take_quick` matches only the exact tag `"22nd:quick"`, worktree tags are
     absolute paths, and the daemon is per data root.
   - No test covers a toggle before the take-back.
   - Fix: add a `QuickState::listed` flag. Set it in `take_quick` once a settled list has been seen, clear it
     in `forget_quick`, and make `start_quick` return until it is set. Add a core test: the earlier run's quick
     session is listed, toggle before the first poll, assert it is adopted and not killed.

2. **`present` resizes the panel inside a gpui window update, so gpui never learns the new size.**
   `crates/app-gpui/src/quick_mac.rs:247` calls `setFrame:display:` synchronously. It is reached from
   `crates/app-gpui/src/shell/quick.rs:82-86` (`cx.defer` → `handle.update` → `present`).
   - How it fails: AppKit resizes the content view in the same call. gpui's `set_frame_size` then runs
     `resize_callback`, and `window_did_move` runs `moved_callback`, both synchronously. Those callbacks call
     `handle.update(&mut AsyncApp, … bounds_changed)` (`gpui/src/window.rs:2394-2410`). That fails
     `try_borrow_mut`, because the App is already borrowed by our update, and the error is only logged. So
     `viewport_size` stays at the creation size (`gpui/src/window.rs:3395` is its only update).
   - gpui itself defers the same native calls for exactly this reason: `resize` and `activate` spawn on the
     foreground executor (`gpui_macos/src/window.rs:1557-1571`, `:1885-1902`).
   - Scenario: the window is created at the primary display's full width × 40 % of its full height
     (`window_options`). The first `present` sets 40 % of the *visible* height, which is shorter by 0.4 × (menu
     bar + Dock). gpui lays out the old, taller size, so the bottom row or two (the prompt line) is cut off.
     On a second display of another width, the columns are wrong and the PTY gets the wrong size.
     `makeKeyAndOrderFront:` in the same block also makes re-entrant frame requests, which fail and are logged.
   - The test platform never reaches this (`present` returns false there), so the gpui tests cannot catch it.
   - Fix: take the `NSWindow` pointer inside the update. Run `setFrame` and `makeKeyAndOrderFront` (and
     `orderOut`) from `cx.foreground_executor().spawn(async move { … }).detach()`, which does not touch the App,
     as gpui's own `activate` does. Then focus the terminal.

3. **Merge seam with F1: the merged tree does not compile.** F1 (now on gpui-port) added
   `Spawned::resume_cwd`. F5's `start_quick` builds `Spawned { id, type_when_ready: None, launch: None }` at
   `crates/core/src/workspace/quick.rs:115`. quick.rs is a new file, so `git merge-tree` reports no conflict
   there, but the merged tree fails with E0063 (missing field). Fix: add `resume_cwd: None` when merging.

## Minor

1. **Window → Bring All to Front shows the hidden panel, and it stays up.** `crates/app-gpui/src/menu.rs:190-197`
   calls `activate_window()` on every window in `cx.windows()`, and that includes the quick panel once it has
   been opened. The panel comes up while `QuickView::visible` and `core.quick.shown` are both false.
   - Result: it sits at pop-up level on every Space. The focus-loss hide ignores it (`v.visible` is false), so it
     stays until the user toggles twice.
   - Fix: leave the quick window out there, for example by storing its id in a global and filtering on it.
2. **Carbon `options = 0`, so "another app already uses this hotkey" probably never shows.** See
   `quick_mac.rs:171` and `:177`.
   - As I read `CarbonEvents.h`, another process holding the chord makes registration fail
     (`eventHotKeyExistsErr`) only with `kEventHotKeyExclusive` (1 << 0). Without it, registration succeeds and
     the two apps share the key. This is from memory: the header fetch failed, so confirm on the Mac.
   - Scenario: hand check 7 (the same chord in another app first) gets no message, and the press goes to one app
     or both.
   - Fix: pass `kEventHotKeyExclusive` (1).
3. **The panel can open on the wrong screen when the mouse is at the top edge.** `quick_mac.rs:194-199`
   (`contains`) uses `y < maxY`. A Cocoa `mouseLocation` on a screen's top row reports `y == maxY` (this is why
   `NSMouseInRect` uses `y > minY && y <= maxY` for unflipped rects).
   - Scenario: the mouse rests on the second display's menu bar, the press matches no screen, and the panel opens
     on `mainScreen`.
   - Fix: use `NSMouseInRect` semantics.
4. **A quick spawn that fails is retried every tick while the window shows.** `quick.rs:189` only sets the
   message, and leaves `placeholder` and `session` at `None` with `shown` still true. `tick_quick` (`:126`) then
   spawns again on every tick, and each failure wakes the next.
   - Scenario: the shell cannot start (for example a bad `$SHELL`, or a daemon refusal). Spawn calls hammer the
     backend, and "could not start a shell" flickers under a "starting…" window.
   - Fix: on `Err`, clear `shown` (and hide the window), or back off.
5. **Hand check 8 in the report contradicts the code.** The report says "Type `exit` … ⌃` hides it, and the
   next ⌃` shows a fresh shell". `toggle_quick` (`quick.rs` `if self.quick.shown && !exited`) and the test
   `an_exited_shell_is_replaced_on_the_next_toggle_and_never_parked` both replace the exited shell in place on
   the first press. Fix: correct the hand check, so the Mac run does not log a false failure.

## Checked and holds

- **egui unchanged.**
  - `take_quick`, `toggle_quick` and `tick_quick` return early without `Features::quick_terminal`.
  - `quick_live` is 0, and the spawn, retain and closing hooks are no-ops while `quick` is `Default`.
  - `ToggleQuickTerminal` is `GPUI_ONLY`, and `enables` gates it.
  - `egui_is_unchanged` pins that a quick-tagged session is still a tab under `Features::NONE`.
- **SharedCore.**
  - The Carbon callback (`quick_mac.rs:94-104`) only does `try_borrow` and `unbounded_send` on a thread-local,
    with no core, entity or window access.
  - `toggle_quick`, `sync_quick_hotkey`, `quick_opened` and `after_turn` take their value from
    `with`/`with_mut` and call `update` afterwards.
  - `QuickView::sync`'s `with_mut` only touches core state.
  - The activation observer calls `dismiss` and then `with_mut`, not nested.
  - gpui's activation callback is spawned (`gpui_macos/src/window.rs:3593-3605`), so it is not re-entrant.
- **FFI.**
  - `InstallEventHandler`, `RegisterEventHotKey` and `UnregisterEventHotKey` match the LP64 header:
    `ItemCount` = usize, `EventHotKeyID` is passed by value as `{OSType, UInt32}` with `repr(C)`, and
    `OptionBits` = u32.
  - `'keyb'`/5 is right, `eventHotKeyExistsErr` is -9878, and the modifiers are cmd 1<<8, shift 1<<9,
    option 1<<11, control 1<<12.
  - The handler is a `'static` `extern "C"` fn with null userData, installed once; its `EventHandlerRef` is
    leaked on purpose, for the program's lifetime.
  - `HotKey` is `!Send` and unregisters on drop, and `set` drops the old key before registering.
  - A panic in an `extern "C"` fn aborts (Rust ≥ 1.81), so it cannot unwind into Carbon.
  - The objc selectors and argument types are right (`setFrame:display:` NSRect+BOOL,
    `standardWindowButton:` NSUInteger, `objectAtIndex:`, `mouseLocation`, `visibleFrame`, `orderOut:`).
    The `NSWindow` from `[view window]` is used unretained, and only within the call.
  - All 82 `kVK_*` codes match `Events.h` (ANSI positions). Shifted symbols are refused.
- **Non-activating panel.** `WindowKind::PopUp` is a `GPUIPanel` with `NonactivatingPanel`, `NSPopUpWindowLevel`
  and `CanJoinAllSpaces|FullScreenAuxiliary`. Within the app:
  - Keys reach the panel: its `GPUIView` is first responder and `canBecomeKeyWindow` returns YES.
  - Paste and Copy are the `TerminalView`'s own actions (`terminal/view.rs:1333-1335`). The key window's
    `performKeyEquivalent:` runs first, so ⌘V works without activating the app.
  - IME uses the same `GPUIView` input client.
  - Focus loss hides it on `windowDidResignKey`.
- **Core exclusion.** `take_quick` runs first in `apply_sessions`, which is the only consumer of the poll, and in
  `set_features`, for the unscoped list `new()` loads. The quick session is not in any of these:
  - `infos`, so not in reconcile, the layout, `layout.json`, the sidebar or rebuild;
  - F1 resume, whose records are keyed by pane;
  - pane statuses, Activity, the badge, notifications or unread (covered by `an_agent_in_it_counts_nowhere`);
  - undo-close (an exited shell goes through `stop_session`, never `kill`);
  - the F6 ports chip, which is asked per pane header;
  - E2 mute, which is per tab;
  - E6 `ptys` (`infos.len()`, so it is not counted).

  `terminal_count` counts it on purpose, for the quit prompt.
- **Stray-stop safety.** Other sessions are matched on the exact tag. A stale list from before the quick spawn is
  dropped by the `sessions_gen` bump in `poll_spawns`. A list from an unsettled epoch touches nothing.
- **Lifecycle.**
  - Hide keeps the shell alive.
  - A new epoch forgets the session (never kills it), and starts a fresh one at once if the window shows.
  - An exited shell is stopped (never parked) and replaced.
  - A confirmed kill forgets it.
  - Daemon mode leaves it running across quit.
- **Rules.**
  - Protocol stays 7, and `proto` and the daemon are untouched.
  - The command is appended at the end. `IDS` and the golden list are updated, as are `PALETTE`,
    `PALETTE_ONLY` [8], the flows `matches!` and the CHANGES no-close list. The count test has 14 flags.
  - The setting has `skip_serializing_if = "String::is_empty"`, and `diagnostics.rs` prints only the parsed
    chord.
  - Tests use temp dirs and fakes, with no network. No GPL code.

## Merge seams

- `git merge-tree gpui-port rx-f5`: append conflicts only (`resume_agents` vs `quick_terminal_hotkey`), in:
  - `diagnostics.rs` (field list, line, test);
  - `prefs/actions.rs` (coverage literal);
  - `prefs/settings.rs` (field, default, load).

  Keep both sides. There is also the semantic break in Important 3.
- `git merge-tree rx-f3 rx-f5`: append conflicts in `keymap.rs`, `commands.rs`, `features.rs`,
  `keybindings.rs` and `workspace/commands.rs`. Keep both sides, and then:
  - the flag count test becomes 15;
  - recount `PALETTE_ONLY` if F3's command is palette-only;
  - merge F5's `IDS` and golden entries after F3's in merge order.

## Mac checks to add (could not be settled from the code)

- **With 22nd hidden (⌘H), press ⌃`.** `makeKeyAndOrderFront:` on a hidden app's panel may stay invisible
  unless the app is unhidden (`[NSApp unhideWithoutActivation]`). If so, the core thinks the window shows, and
  the next press hides it.
- **NSPanel `hidesOnDeactivate` defaults to YES.** Show the panel from an active 22nd, ⌘Tab away, then
  reactivate 22nd. Check that AppKit does not re-show the panel after our `orderOut:`. If it does, set
  `hidesOnDeactivate:NO` in `present`.

## Tests

The core tests are good. They are behavioural, include a positive control for notifications, and cover every
lifecycle edge except the launch race (Important 1) and a failed spawn (Minor 4). The gpui tests run through
`FakeHotkeys` and the test platform, so they cannot exercise `quick_mac` (Important 2, Minor 2 and Minor 3).
Those need the hand checks.

## Verdict

**Needs fixes.** Fix Important 1 (a data-loss race) and Important 2 (a wrong viewport on the Mac) on the branch.
Important 3 is a one-line fix at merge time.
