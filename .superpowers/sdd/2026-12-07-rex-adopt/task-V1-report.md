# Task V1 report: Activity list model

Commit: see `git log` on rx-v1 ("core: activity list model"). Only crates/core/src/models/activity.rs touched.

## Done
- ActivityItem, ActivityRow, activity_rows(items, now) added above the A0 scaffold (ActivityState / toggle_activity / activity_mode untouched).
- Order: Waiting, Error, Done, Running; Idle/None dropped; oldest `since` first within a state, unknown `since` last, stable ties.
- Tests: orders_blocked_error_done_working, idle_and_none_excluded, oldest_first_within_state, age_text_short_forms (4 pass; core 614 pass).
- Gate: fmt, 3 clippy runs, workspace tests, light-scheme twenty2nd tests, check-standalone all green. First workspace run had 2 failing suites (path artefacts); after the touch + rerun, none.

## Deviations
- `models::clock` has no age formatter, and `workspace::models::short_age` gives "42s/4m/1h 2m" (not "now"/"2h"). Wrote a private `age_text` in activity.rs: <5s "now", Ns, Nm, Nh, Nd (days added past 24h); empty string when `since` is None.
- Design note (descendant Blocked/Error): not applicable in V1. The model takes one folded PaneStatus per item; surfacing a descendant blocked/error is the fold in S1 (`ProgramView`) / G7's gathering. Concern: S1/G7 must map the folded state into `ActivityItem.status` (and `msg` of the blocked descendant).

## Owner hand checks
None (pure logic).

## Fix round 1
- `age_short(secs)` now lives in `models/clock.rs` (now/Ns/Nm/Nh/Nd); `activity_rows` does the Option and subtraction. `short_age` unchanged apart from a one-line doc on how the two differ (touches `workspace/models.rs` doc comment only).
- Sort tiebreak: since, then worktree path, then `pane.0`. Doc comments: flat list, every Done listed (G7 filters seen ones).
- Tests (7 in activity): age boundaries via rows (59/60, 3599/3600, 86399/86400, 3d), empty/future/NaN since, tie order independent of input, empty input.
- Gate green; one run showed `exited_zoomed_session_clears_zoom` fail (unrelated flake), passed on rerun.
