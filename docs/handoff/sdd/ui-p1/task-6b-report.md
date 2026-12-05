# Task 6b report

Changed: crates/app/src/pane_status.rs (R7 mapping, module doc, detector-real tests), crates/ui/src/status_mark.rs (repaint only if painter visible and spinner bounds intersect clip), crates/ui/tests/status_mark.rs (2 repaint tests).

RED: old tracker: 7 of 9 pane_status tests failed (new tests). Old status_mark: running_outside_clip_schedules_no_repaint FAILED.
GREEN: pane_status 9/9; status_mark 6/6; cargo test --workspace all ok (469 app tests); clippy (all-targets and windows-msvc) clean; fmt clean; no daemons left.

Repaint test observes viewport_output repaint_delay after 4 frames with advancing time (egui's first 2 frames always report 0ns); inside clip = 50ms, outside = Duration::MAX.

Concerns: I briefly used a git stash (shared stack) to check RED, applied and dropped my own entry; stash list is empty now. Done state while attention is set keeps its latch (returns Waiting).

## Fix round: focus acknowledges Done under attention
Every focused update now clears the Done latch and the unseen-run flag before attention returns Waiting; Running while focused no longer marks the run as unseen. Added tests done_then_focused_attention_then_cleared_unfocused_is_idle and running_attention_focused_then_quiet_unfocused_is_idle (RED: both failed; GREEN: pane_status 11/11). Workspace run: only quota::unknown_after_success_is_dash and status_line::usage_percent_text_has_the_bar_level_colour failed, in other agents' in-progress files (not touched here). Clippy x2 and fmt clean.

## Fix round 2: run seen while focused still ends as Done if unwatched
Run memory is kept regardless of focus; a focused update clears the latch and run memory only when the agent is not Running. Added running_focused_then_switch_away_then_quiet_is_done (RED: failed under the round-1 `!focused` rule). Per R7, running_attention_focused_then_quiet_unfocused is now Done (went quiet unfocused after running), so that round-1 test was renamed ..._is_done with the expectation changed. pane_status 12/12; workspace all ok; clippy x2 and fmt clean.
