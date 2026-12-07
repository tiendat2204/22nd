# Task FU1 report: G3 / N3 follow-ups

Status: DONE. Branch `rx-fu1` (worktree `/Users/admin/WebstormProjects/22nd-rx-fu1`, base gpui-port 18858f6). One commit: `70adbe0` "notify: FU1 follow-ups from G3 and N3". Not pushed.
Files: `crates/app-gpui/src/{sound.rs, notify_mac.rs}`, `crates/app-gpui/tests/notify.rs`, `crates/core/src/notify.rs`, `crates/core/src/workspace/{core.rs, program.rs}`, `crates/core/src/workspace/tests/program.rs`. Nothing in `crates/app`, `crates/ui`, `crates/notify`, `crates/proto`.

## What

**From G3 (app-gpui)**
1. **Silent speaker in tests.** New `sound::SilentSounds`. `Player::default()` picks it under `cfg!(any(test, feature = "test-support"))`, else `SystemSounds`, in the same way as G2's `Badge`/`NoBadge`. `for_app` without a `Sounds` global goes through `default()`, so no Harness test can play a real sound. `SoundOut` gained `fn name()`, with a default of "custom", "system" for the real speaker and "silent" for the new one. `Player::speaker()` exposes the name so tests can check which speaker is in use.
2. **Epoch race.** I chose to drop queued posts when the epoch changes. Stamping the epoch at queue time would need an epoch field on `Notification` (notify crate), which is a shared append point.
   - `Bridge::set_epoch` now returns whether the epoch changed. On a change it clears the bridge's queued posts.
   - On a change, `deliver_clicks` also calls the new `NotifyGlue::drop_queued()`, which clears `Delivery`'s waiting items. That call goes through `core.with`.
   - Every change counts: E1→0 (pending), 0→E2, and the first 0→E1.
3. **CHANGES on the worktree fallback.** In `route`, the worktree fallback now runs `close_changes()` when CHANGES is open, before `select`. This matches `focus_session`.

**From N3 (core)**

4. **Duplicate announcements.**
   - New `pub const SAME_EVENT = 5 s`. `NotifyGlue::deliver` calls `same_event` first:
     - A Notice is dropped if the same session had a phase or state notification (any reason except Notice and Working) within the last 5 s.
     - A phase or state notification is dropped if the same session had a Notice within the last 5 s. This covers both orders. Codex's OSC 9 usually arrives before the detector's held WAIT.
   - A dropped duplicate queues no sound either.
   - This only applies while `osc` is on. Without it nothing is recorded or dropped, so egui is unchanged. The maps are pruned to the 5 s window on every call and cleared when `osc` goes off.
5. **Blank notices.** `poll_notices` drops a notice whose text is blank after `trim()`. `notice_text` also treats a blank OSC 777 title as no title, so `"  "` with body `done` gives `done`.
6. **No replay of old notices.** When `WorkspaceCore::set_features` turns `osc_notices` from off to on, it first drains the backend's notices (`scoped.take_notices()`).
7. **Test only:** see `notice_of_a_session_not_in_infos_is_dropped` below.

`osc_notify` still defaults to Agents.

## Tests (TDD: written first, red run recorded)
- **core `notify::tests::drop_queued_forgets_what_waits`:** with the worker held by a gate, two items are queued and dropped. After release, only the blocker is delivered, and a new push still goes through. Red: compile error, then with a stub it delivered 3.
- **core `tests/program.rs` `mod notices`:**
  - `blank_notice_is_dropped`: red, 1 sent.
  - `turning_osc_on_never_replays_old_notices`: red, 1 sent.
  - `reported_block_and_its_notice_are_one_banner`: covers both orders, and a notice 20 s later still arrives. Red: 3 sent instead of 2.
  - `detector_wait_and_its_notice_are_one_banner`: red, `[Waiting, Notice]`.
  - `notice_of_a_session_not_in_infos_is_dropped` (item 7): covers a closed pane and an id that was never known. It passed without any change, because the `infos` filter already existed; it is a coverage test.
- **gpui unit tests:**
  - `sound::default_player_is_silent_under_tests`: red, "system".
  - `notify_mac::epoch_change_drops_queued_posts`: red.
- **gpui `tests/notify.rs` (Harness):**
  - `shell_player_is_silent_without_a_test_speaker`: red, "system".
  - `worktree_fallback_closes_changes`: red.
  - `epoch_change_drops_what_waits_for_delivery`: end to end, using a gated notifier in front of `UnNotifier` and the fake daemon's `restart_daemon` + `set_epoch(2)`. Red: posted `22nd:1:2:/r/app`. Mutation check: with only the `drop_queued` call removed, it posts `22nd:2:2:/r/app`, which is exactly the G3 bug (new epoch, old session id).

## Gates
- **Main:**
  - fmt ok.
  - clippy `--workspace --all-targets`, `--workspace` and Windows `--all-targets`: clean with `-D warnings`; the output shows "Checking twenty2nd-core".
  - `cargo test --workspace --no-fail-fast`: 81 result lines, 2166 passed, 0 failed. 5 targets did not run ("No such file", the shared-target pruner): daemon handoff/panic/search and ui themes_color32/widgets. Rerun alone after the touch rule, all are green (24 + 1 + 5 + 1 + 15).
  - light `-p twenty2nd`: 423 passed.
  - check-standalone ok.
- **GPUI:**
  - fmt ok.
  - clippy `--all-targets -D warnings`: clean.
  - `cargo test --no-fail-fast`: 27 targets, 414 passed, 1 failed. The failure was `glass_fills_only_sidebar_and_title` ("see-through once the effect is up"), a timing test in code I did not touch. Rerun alone: 8/8 green. I treat it as a flake.

## Deviations
- Item 2 drops queued posts instead of stamping the epoch at queue time, to avoid a new field on `Notification`. It needed one new public core method, `NotifyGlue::drop_queued()`, which is additive and called only by gpui.
- Item 4 counts every phase or state reason except Working (Waiting, Bell, Blocked, Error, Done) as "the same event". This is broader than the brief's list, which was detector WAIT, reported Blocked and Done.

## Concerns
- **Residual epoch race.** A notification the worker has already popped, and is between the pop and `notify()` at the moment the pump sees the new epoch, can still get the new epoch's tag. The window is microseconds. Closing it fully needs the epoch on `Notification` (notify crate) or a change to the `Notifier` trait.
- **Duplicate window.** Inside the 5 s window the first announcement wins, even when the later one has the better text. For example, Codex's OSC 9 "Approval requested" can suppress the report's Blocked message that follows. The suppressed one still gets its unread mark from the policy.
- **Shared bridge.** `Bridge::global` is per process. Harness tests that post through the global bridge (`bundled_notifier_posts_through_the_pump` and the new epoch test) rely on attach/clear ordering if they run in parallel. They passed in the full run.

## Owner hand checks (bundled gpui build)
- Codex with `tui.notifications` asking for approval in a background worktree gives exactly one banner. The same holds for Claude's WAIT when an agent also emits OSC 9.
- `printf '\e]9;   \a'` posts nothing.
- With CHANGES open, after `pkill 22nd-daemon`, clicking an old banner selects its worktree and closes CHANGES.

## Fix round 1
Merged `gpui-port` first (merge commit `75d7bea`, no conflicts). The fixes are in one commit on top of it.

1. **Narrow "same event".** `same_event` now matches only Waiting, Blocked and Bell against a Notice. Done, Error and Working neither record nor drop, in either direction. `SAME_EVENT`'s doc says so.
   - Test `notice_and_error_are_both_told` covers Notice then Error, and Error then Notice: both are delivered each time.
   - Test `notice_then_blocked_then_error_is_notice_and_error`: the Blocked is dropped and the Error is delivered.
   - Red run: delivered 1 instead of 2.
2. **Banners only.** `same_event` returns false for `!n.banner`, before it records anything or drops anything. A sound-only row neither swallows a notice banner nor is swallowed by one, and its sound still plays.
   - Test `sound_only_row_and_a_notice_do_not_swallow_each_other` covers both orders. Red run: the notice banner was dropped (0 delivered).
3. **No shared epoch or queue across shells.**
   - The epoch is now tracked per pump: `Clicks.seen` and `Clicks::epoch_changed`. Another shell on the same bridge no longer counts as a change.
   - `Bridge::set_epoch` is a plain store again. Posts already tagged on the bridge are kept; only the glue's `Delivery` queue is dropped.
   - New gpui global `notify_mac::AppBridge`. The shell uses `Clicks::for_app(waker, cx)`, which takes `AppBridge` when it is set and the process bridge otherwise.
   - The two Harness tests that post through a bridge, `bundled_notifier_posts_through_the_pump` and `epoch_change_drops_what_waits_for_delivery`, now each set their own bridge and use `UnNotifier::on`.
   - Unit test `epoch_changes_are_per_pump_and_keep_tagged_posts`: a second pump on the same bridge does not register as a change, and tagged posts survive a change. Red run: compile failure (no `epoch_changed`).
4. **Doc.** A line in the module doc and at the call in `deliver_clicks` notes the rare case: a notification raised in the same tick for a new-epoch session is dropped too.
5. **Tests.**
   - `osc_off_forgets_the_recent_announcements`: Notice, then `osc_notices` off and on, then Blocked. Both are delivered.
   - `handed_back_wait_after_a_notice_is_one_banner`: the detector's WAIT is held while the session is muted by its reports, a notice arrives, then the hand-back releases the WAIT within 5 s. Only the Notice is delivered.
   - Both tests are coverage for existing behaviour, so they passed without changes.
   - Each new glue test waits for one delivery before the next notification. The delivery queue keeps one item per session (N2/N3's documented behaviour), so without the wait two quick notifications would collapse into one.

Gates:
- **Main:**
  - fmt ok.
  - clippy ×3 clean; the output shows "Checking twenty2nd-core".
  - `cargo test --workspace --no-fail-fast`: 84 result lines, 2199 passed, 0 failed. 4 targets did not run ("never executed", shared-target pruner): design lib, design fonts, ui themes_color32 and ui widgets. Rerun alone, all are green (22 + 2 + 1 + 15).
  - light: 423 passed.
  - check-standalone ok.
- **GPUI:** see the line below.
- **GPUI:** fmt ok; clippy `--all-targets -D warnings` clean. The first test run failed to compile the lib-test ("couldn't create a temp dir", shared-target pruner). Rerun: 28 targets, 438 passed, 0 failed.
