# Task G2 report: Dock badge

Branch `rx-g2` (worktree `/Users/admin/WebstormProjects/22nd-rx-g2`), base 7213972. One commit: `8cb7864` "app-gpui: Dock badge". Only `crates/app-gpui/src/app_icon.rs` changed.

## What
- `app_icon::set_badge(count: u32)`: `NSApplication.sharedApplication.dockTile setBadgeLabel:` with an `NSString` through raw `msg_send!`. It is the same pattern as `set_dock_icon`, and it is guarded to the main thread (FW3 guard: `MainThreadMarker` plus `debug_assert`; off the main thread it returns). On non-macOS it is a no-op.
- `badge_label(count)`: `""` for 0 (this clears the badge), otherwise the number.
- `BadgeSink` trait. `DockBadge` calls `set_badge`. `NoBadge` sets nothing.
- `Badge { shown, sink }` keeps the pump's state between turns. `show(count)` tells the sink only when the count changes. The Dock starts with no badge, so `shown` starts at 0 and launch makes no AppKit call.
  - `Default` uses the Dock in the app and `NoBadge` under `cfg(test)` or `test-support`, so no test reaches AppKit.
  - `with_sink(..)` is for fakes.
- `badge_count(core) = core.notify.badge(core.phase_counts())`.
- `sync_badge(&mut Badge, &SharedCore)` reads the count in one `with` (SharedCore rule), then calls `show`.
- The pump call already existed from A2 (`shell/pump.rs`, after `sync_icon`), so `pump.rs` and `shell/mod.rs` are untouched.

## Tests (in `app_icon::tests`)
- `badge_set_only_on_change`: feeding 0,2,2,2,3,3,1 sets the sink to [2,3,1].
- `badge_zero_clears`: 4 then 0,0 gives [4,0]; label(0) is `""`.
- `badge_follows_matrix`: builds a real `WorkspaceCore` (FakeBackend, `Features::GPUI`) with pane statuses 2 Waiting, 1 Done, 1 Running and 1 Idle, then runs `sync_badge` through `SharedCore`:
  - 3 at first (Working is off by default).
  - 1 with `matrix.blocked.badge = false`.
  - 2 with `working.badge = true`.
  - The sink got [3,1,2]; a repeated sync adds nothing.
- Red first: compile failure (`BadgeSink` and `badge_label` missing). Then green: 5/5 in `app_icon`.
- GPUI Gate: fmt ok, clippy `--all-targets -D warnings` clean, `cargo test --no-fail-fast` 369 passed / 0 failed over 24 targets (rerun after the owner pause and target prune).

## Deviations
- The sink is held in `Badge` and chosen by cfg. It is not a new `Desktop` field (glass.rs), because the brief names only `app_icon.rs` and this avoids touching shared files (`glass.rs`, `tests/glass.rs`'s `Desktop` literal) while other tasks run in parallel. If reviewers want the Dock badge injectable through `Desktop`, like the icon, that is a small follow-up.
- `badge_follows_matrix` sets `pane_statuses` directly instead of going through reports. S8's report → status mapping is covered by core's `phase_counts_match_panes`.

## Concerns
- `notify_tick`: gpui already reaches it through `WorkspaceCore::tick` (core.rs: `tick` → `notify_tick`), and G2 does not need any other call. Calling `tick_phases` from gpui is not in G2's brief and was not added here; G3 or the coordinator should confirm who owns it.
- The badge counts panes (`phase_counts`, where Done is "done-unseen" and latches until focused), not notifications. This is by design per N2, but it means the badge and the sidebar's unread dot can disagree.
- The label has no cap (for example, it does not show "99+").
- The app has one main window, so it has one Shell and one `Badge`. A second main window would need the badge owned app-wide.

## Owner hand checks (gpui, macOS)
1. Make an agent pane go Blocked (or Done in an unfocused pane): the Dock icon shows "1".
2. A second blocked pane shows "2". Focusing the Done pane (so it is seen) lowers the count.
3. When all are idle or seen, the badge disappears (no "0").
4. Turning the Blocked row's badge switch off (G4, when it lands) removes blocked panes from the count.
5. egui: no change.
