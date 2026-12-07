# Task R3 report: focus history ring
- Done: `crates/core/src/workspace/focus_history.rs` (pure part only): `FocusSpot`, `FocusHistory`, `HISTORY_CAP=50`, `visit/back/forward/prune`, plus `len/is_empty/current/new`. Scaffold `FocusTrack`, `track_focus`, `navigate`, `prompt_jump` left untouched for R7/wiring.
- Semantics: visit collapses consecutive repeats; visit after back truncates forward; back/forward skip dead spots without moving if none alive (cursor unchanged, None); `navigating` latch set by back/forward, visit of the landed spot is ignored, cleared by visit of a different spot. prune keeps the current spot even if dead, drops other dead ones, re-collapses newly adjacent equals.
- Tests (6, all pass): back_and_forward_walk, visit_after_back_truncates_forward, repeats_collapse, dead_spots_skipped_and_pruned, cap_drops_oldest, navigation_does_not_record.
- Gate: fmt, 3 clippy runs, light-scheme test, check-standalone ok. Workspace tests: first run had one `test result: FAILED (7 passed, 1 failed)` in an unidentified binary; rerun after the path-artefact touch showed no FAILED results (treated as flake).
- Deviations: none. Concern: `navigate` wiring must call `back/forward` then focus the spot and feed `visit` from `track_focus` (the latch relies on that order). Owner hand checks: none (pure logic).

## Fix round 1
- Deleted the `navigating` latch (visit of the current spot is already a no-op; the cursor is the guard). `navigation_does_not_record` now asserts that after `back()`, `visit(landed)` is a no-op and forward history survives.
- Module doc now carries the R7 call-order contract (track_focus, navigate steps 1-4, prune, Features::focus_history gating, accepted hazard).
- New tests: prune_with_cursor_in_the_middle, visit_after_prune, back_when_current_is_dead, cap_with_truncation (10 focus_history tests total, all pass).
- Gate: fmt, 3 clippy, workspace tests, check-standalone ok. Light-scheme run had one flake (`exited_zoomed_session_clears_zoom`, unrelated); rerun 423 passed.
