# Flake report: launcher_tests under load

## Repro
14 busy-loop CPU burners plus `cargo test -p twenty2nd launcher_tests` in a loop: 5 failures in 40 runs, all
`typing_filters_tabs_worktrees_and_commands_across_worktrees`. Logs in flake/loaded-*.txt.

## Captured panic
launcher_tests.rs:227 `assertion left == right failed  left: 0 right: 1` (tabs.len(): the claude tab row missing).
(Not an index-out-of-bounds, as the reviewer guessed, but the same mechanism.)

## Root cause
Test helpers set_title/set_agent edit `h.view.infos` and the fake backend directly. `poll_sessions` may have a
job in flight that read the backend BEFORE the edit; its tag (epoch, sessions_gen) still matches, so
`apply_sessions` replaces `view.infos` with the stale answer on a later frame. `settle()` only waits for
pending_spawns, not for that poll. Under load the job completes late, so the edit is lost.
The reviewer's hypothesis is confirmed.

## Fix
`Harness::no_refresh_in_flight()` (until `sessions_poll.is_none()`), called before the edit in launcher_tests
set_agent/set_title, group_tests set_agent, and tab_info_carries_title_program_and_status (same pattern; it
flaked under load too: "zsh" != "Theme colours"). Any poll started afterwards reads the edited backend. Chosen
over the suggested "backend only + wait for view" because it keeps the direct write and avoids a ~500 ms poll wait.
No app-code race: the poll/tag logic is correct for real use.

## Verification
- Loaded loop after fix: 0 failures in 60 runs of launcher_tests (vs 5/40 before).
- clippy (host and x86_64-pc-windows-msvc, -D warnings) and fmt --check clean.
- `cargo test --workspace` x8, final code: 7/8 pass. The one failure was NOT these tests:
  crates/term/tests/session.rs:49 `dim_flag`/`combining_marks_kept` ("timed out; screen was:" empty; spawned sh
  produced no output within TIMEOUT under load). An earlier 8-run batch (before the extra fixes) failed once on
  `delete_band_focuses_cancel` (workspace_view.rs:4556 "nothing focused"; not reproduced in 60 loaded isolated runs).
- Loaded full app-crate loop also saw `accounts_screen_tests::outside_click_closes_popover` once (474).
The 8-consecutive bar is therefore NOT met; remaining flakes are separate, pre-existing, and unfixed.
