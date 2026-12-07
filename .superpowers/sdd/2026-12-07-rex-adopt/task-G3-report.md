# Task G3 report: UNUserNotificationCenter notifier, click routing, system sounds

Status: DONE. Branch `rx-g3` (worktree `/Users/admin/WebstormProjects/22nd-rx-g3`, base 7213972). One commit: `b62f8ce` app-gpui: native notifications that open their pane, sounds. Only `crates/app-gpui` changed: `src/notify_mac.rs`, `src/sound.rs`, `src/shell/mod.rs` (+6/−2), `tests/notify.rs` (new) and `tests/support/mod.rs` (+`test_cx()`). `shell/pump.rs` needed no change because A2's mount points already call `deliver_clicks` and `play_pending`. egui, core, notify and proto were not touched.

## What was done

- **The UN calls are gpui's own API.** gpui at this pin already wraps UserNotifications: `App::show_system_notification`, `App::on_system_notification_response` and gpui_macos `system_notifications.rs`, all Apache-2.0. That wrapper:
  - checks the bundle identifier, so an unbundled process never touches the center;
  - asks for authorization (Alert | Sound) once, on the first post;
  - keeps the delegate and hands clicks to the main thread;
  - presents banners while the app is frontmost, as Banner | List.
  
  That platform API is the trait seam, and gpui's test platform is the fake (`delivered_system_notifications`, `simulate_system_notification_response`). G3 adds no Objective-C delegate class and no new crate.
- **`notify_mac::UnNotifier`** implements `Notifier` (name `user-notifications`).
  - It runs on the glue's delivery worker, so it only queues a sanitized `Post` on the `Bridge` and wakes the pump. The pump posts it on the main thread in `deliver_clicks`.
  - The tag `22nd:<epoch>:<session>:<worktree>` carries the session, the epoch and the worktree. The epoch is read from the bridge's `AtomicU64`, which the pump sets on every turn (0 means unknown or pending).
  - `available()` is true only when `NSBundle mainBundle.bundleIdentifier` is non-nil; the answer is cached.
  - `notifier_for(bundled)` and `start_glue(root)` are the new production `ShellServices::notify`. An unbundled build keeps `osascript` through `default_notifier()`.
- **Click routing:**
  - `listen()` registers the platform response callback, which pushes the parsed click onto the bridge and wakes the pump through A2's `Clicks` waker.
  - On the next turn, `deliver_clicks` handles it in one `with_mut` step through `route()`:
    - same non-zero epoch and `focus_session(id)` succeeds → the pane is focused;
    - otherwise (another epoch, or the pane was closed or parked) → `select(worktree)`, but only if the layout or snapshot knows that worktree;
    - otherwise nothing changes.
  - After the core step: `cx.activate(true)` and `window.activate_window()`. A click never writes to a PTY.
- **`sound::Player`** has one coalescing slot.
  - `play_pending` takes `notify.take_sounds()` in one step and keeps the most urgent sound (Error > Blocked > Done; Working has no sound). It then plays it on the main thread via `NSSound soundNamed:`: "Basso" for Error, "Ping" for Blocked, "Glass" for Done.
  - The speaker is a `SoundOut` trait. Tests set a `sound::Sounds` gpui global; otherwise `SystemSounds` is used.
- **Bounds:** the bridge holds at most 16 posts (a post with the same tag replaces the queued one) and at most 16 clicks. Both queues are cleared when a new shell attaches.
- **notify_tick:** `WorkspaceCore::tick` already calls `notify_tick` at this base (core.rs:808), so gpui runs it through the pump. Nothing was left to wire.

## Tests (TDD)
- **Red run:** `tests/notify.rs` was written first. With the stubs in place, 6 of 7 failed: clicks were never routed and no banner or sound happened. After wiring, all 7 pass.
- **`tests/notify.rs` (Harness, gpui test platform):**
  - `click_focuses_pane_and_brings_window_front`: selects the worktree, focuses the pane, makes the main window active, and writes nothing to the PTY.
  - `click_from_other_epoch_only_selects_worktree`
  - `click_for_closed_pane_selects_worktree`
  - `click_with_a_foreign_tag_changes_nothing`
  - `bundled_notifier_posts_through_the_pump`: a post from a worker thread reaches the platform with its tag, the epoch and sanitized text, and a click on it opens the pane.
  - `no_sound_when_matrix_off`: the banner goes out and no sound plays.
  - `blocked_plays_ping_once_when_matrix_on`
- **Unit tests:**
  - `notify_mac`: `unbundled_build_uses_osascript`, `clicks_wake_the_pump` (now on a local bridge), `tag_round_trips_and_rejects_foreign_tags`, `un_notifier_queues_and_wakes`, `queues_are_bounded`.
  - `sound`: `sounds_coalesce_to_one_slot`, `each_phase_has_its_system_sound`.
- No test posts a real notification, plays a real sound or uses the network. The Harness services are inert, and the speaker is either a recorder or never asked.
- **GPUI Gate:** `cargo fmt --check` ok; `cargo clippy --all-targets -D warnings` clean; `cargo test --no-fail-fast` 372 passed, 0 failed, over 24 targets. The shared target was pruned, so this was a full rebuild.
- **Main Gate:** not run. No main-workspace crate changed and no core API changed.

## Deviations
1. **No `userInfo`.** gpui's API has no `userInfo`, so the session, epoch and worktree travel in the request identifier (the tag). This has a side effect: a newer post for the same session in the same epoch replaces its older banner.
2. **The delegate is gpui's.** It is not our own `UNUserNotificationCenterDelegate`. gpui requests authorization with Alert | Sound, and its will-present shows Banner | List. Our sounds come only from `sound::Player`, not from the notification.
3. **The bridge is per process** (`Bridge::global`), like the notification center. The delivery worker reaches it without a handle, and `Clicks::new` attaches the latest shell's waker.
4. **The window comes forward on every click**, including the worktree-only and no-op cases. macOS activates the app on a banner click anyway.
5. **`tests/support/mod.rs` gained `test_cx()`.** This may cause a small merge conflict with G2 or G4 if they add helpers in the same place.

## Concerns
- **Click on a cold app.** A click that launches a quit app arrives before any shell's waker is attached. It is queued on the bridge, and `Clicks::new` then clears it, so the click is dropped and the app just opens. This is acceptable, since the session ids may belong to an old epoch.
- **Epoch race.** The tag's epoch is the one from the pump's last turn. If a daemon restart happens between the core queueing a notification and the worker delivering it, the tag carries the old epoch. In that case a click falls back to selecting the worktree only, which is safe.
- **Authorization denied.** If the owner denies the permission prompt, a bundled build posts nothing; it does not fall back to osascript. This matches Rex and Orca.

## Owner hand checks (bundled build: `scripts/bundle.sh`, gpui)
1. **Permission prompt:** on the first notification after install, macOS asks once to allow 22nd notifications; it does not ask again later. Notifications show as 22nd with its icon, not Script Editor.
2. **Click routing (X1 / parity):**
   - With Claude blocked in a background worktree, a banner appears. Clicking it brings 22nd to the front with that worktree, tab and pane focused, and nothing is typed.
   - Repeat with the window minimised or behind another app.
   - After `pkill 22nd-daemon`, clicking an older banner only selects its worktree.
3. **Sounds:**
   - With the default matrix, a notification plays no sound.
   - Turn on Blocked's sound (G4 grid, or `notify.json` `matrix.blocked.sound`): a block plays "Ping" once.
   - Error plays "Basso" and Done plays "Glass".
   - Several events at once play one sound.
4. **Unbundled:** an unbundled run (`crates/app-gpui/scripts/run.sh`) still notifies through osascript, and a click there opens Script Editor (today's behaviour).
