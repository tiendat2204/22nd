# Task 6 report: update card, channel and auto-check rows, gear badge

Status: DONE (worktree 22nd-p4-t6, branch ui-p4-t6). Commit message per brief.

## What changed
- settings.rs: `update_channel`, `auto_update_check`, `last_update_check` in their own block (before `extra`), tolerant load per key; not in `Prefs`.
- update_check.rs: removed module `#![allow(dead_code)]`; added `now_unix`, `NoSource` (view default, never networks), `restore_for(last, channel)` (ignores a stored result of another channel, so it reads "Not checked yet"; `restore` is private now), spawn failure now calls `wake` (wake held in `Arc<Mutex<_>>`), `fake::FakeSource`/`settle` (cfg(test)).
- settings_window: `PageCx.updates`; rows.rs `titled_button_row` (dynamic title, fixed search label "Updates") and `ButtonKind::Disabled`; general.rs update card at the top (no section title), LABELS gained the three labels in drawing order; `Fx` has a fake source; `click_at` returns the release pass output.
- workspace_view.rs: `updates` field, `set_updates`, `start_update_check(now)` (launch_action Check/Restore), per-frame `save_finished_update_check` (take_finished -> settings + settings_changed), gear_badge `|| updates.update_available()`, popover gets the tag and maps Details to `open(Some(Page::General))`. has_dialog checks untouched.
- quota_popover.rs: "Update available: <tag>" row with "Details"; `PopoverOut.update_details`.
- main.rs: `set_updates(CurlSource)` + `start_update_check(now_unix())` after `set_settings`.

## Tests
general.rs: general_card_states, download_opens_the_download_page, check_now_runs_one_check, channel_change_checks_preview_url, auto_check_row_writes_settings, label test. group_tests.rs `update_view`: auto_off_skips_launch_check, due_launch_checks_once, fresh_last_check_restores_without_a_request, stored_result_of_another_channel_is_not_shown, finished_check_is_saved_to_settings_json, failed_check_is_not_saved, gear_badge_lights_for_update, popover_update_row_opens_general. settings.rs: unknown_channel_value_defaults_to_stable.

TDD evidence: RED was the compile failure of the first test run (tests written against the missing `PageCx.updates`, `set_updates`, `start_update_check`, `PopoverOut.update_details`); the implementation was then written and the same run went GREEN. I did not capture a behavioural (non-compile) RED per test.
GREEN: `cargo test -p twenty2nd` 701 passed, 0 failed, 16 ignored; `cargo test --workspace` all suites ok (75 result lines, 0 failed); `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` 701 passed. No flaky reruns needed, no NotFound quirks.
Clippy: workspace --all-targets, workspace (no tests), windows-msvc --all-targets all clean; fmt clean.

## Concerns
- `quota::needs_attention` in this base takes one argument (no warn_pct); I only OR-ed the update flag in.
- Changing the channel while a check is running does nothing new (`check` ignores a call while Checking), so the old channel's result lands (saved with its own channel, `restore_for` filters it next launch).
- Spawn-failure wake has no direct test (cannot force a thread-spawn failure).
- Segmented sub line shows the selected channel's sentence only.
- View-level tests that need text lookup define a local `rect_of` in group_tests.rs.
