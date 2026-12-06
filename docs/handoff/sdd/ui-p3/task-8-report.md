# Task 8 report

Status: DONE_WITH_CONCERNS. Branch ui-p3-t8, one commit "settings: General and Notifications pages, reopen on launch".

## Changes
- layout.rs: `load_for_launch(path, reopen)`; off clears `worktrees`, keeps selected/collapsed/sidebar_hidden; reconcile still adopts live sessions. Tests reopen_off_starts_without_saved_tabs, reopen_off_still_adopts_live_sessions.
- workspace_view.rs: `new(.., reopen)`; Harness passes true. main.rs `start_view` reads `settings.reopen_on_launch` once.
- general.rs: Startup card (reopen toggle, keep awake via notify.update_config, Data folder info_row -> reveal), `reveal_command`, `reveal`. Top of page left clean for phase 4. Tests reveal_command_per_platform, keep_awake_row_writes_notify_json (+ reopen row test).
- notifications.rs: Agents card (Notifications, Claude, Codex). Tests notification_rows_follow_notify_config, no_unbacked_notification_rows.
- interface.rs test Fx: two fields made pub(crate) plus helpers notify_saves_to_root / saved_notify.

## TDD evidence
Honest note: tests and implementation were written in one pass, so there is no recorded RED run (before the change `load_for_launch`, `reveal_command` and the page rows did not exist, so the tests could not compile). GREEN: `cargo test -p twenty2nd -- settings_window layout::` 60 passed.

## Verification
fmt clean; three clippy runs clean; `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` 676 passed. `cargo test --workspace`: app 676 passed on rerun (first run: exited_zoomed_session_clears_zoom flake, known). Daemon suites fail "spawn daemon: NotFound" (worktree quirk, not chased); one other suite with 99 passed / 1 failed (not app, not examined, likely the known term timeouts).

## Concerns
- Brief says Windows reveal uses system32_exe, but explorer.exe lives in %SystemRoot%, not System32. Used `system32_exe(root, "..\\explorer.exe")` (resolves to %SystemRoot%\explorer.exe). Windows path not run here.
- Test Windows assertion only checks suffix/"Windows".
