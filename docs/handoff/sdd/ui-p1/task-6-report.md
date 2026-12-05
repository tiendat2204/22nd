# Task 6 report
Status: DONE. Commit fe63f3a "app: pane status with Done, and the status mark painter" (branch ui-p1-t6).

Implemented
- crates/app/src/pane_status.rs: PaneStatus, StatusTracker (update/forget), From<PaneStatus> for Option<MarkKind>. 6 tests (5 from brief + mapping).
- crates/ui/src/status_mark.rs: MarkKind, status_mark(painter, center, kind, time, &Theme). Running = 11px arc (stroke 2, 0.9 s/turn), request_repaint only when drawn; Waiting 8px dot + 3px 25% halo; Done 8px running dot; Idle 8px faint at 55% alpha.
- crates/ui/tests/status_mark.rs: all kinds paint shapes; Idle fill == faint*0.55.
- main.rs: `mod pane_status` with #[allow(dead_code)] "Used from Task 7"; ui lib.rs: pub mod status_mark.

TDD: RED = pane_status tests ran 0 tests before the module was wired (module absent from build); ui test initially failed to compile (API), then panicked on undropped textures_delta (fixed with clear()). GREEN afterwards.
Results: cargo test --workspace all pass (app 463 passed); clippy all-targets and windows-msvc clean; fmt clean.
Semantics: Done set when was_running && !running && !focused; cleared on focus or when running again; attention/Waiting wins over Running.
Self-review / concerns: none notable. Running arc is 270deg sweep (brief did not specify); radius 4.5 so outer extent is 11px with stroke.

## Fix round (commit 6181a98)

Files: crates/app/src/pane_status.rs, crates/ui/src/status_mark.rs, crates/ui/tests/status_mark.rs

Changes:
- status_mark.rs: Running repaints every 50 ms instead of every frame; magic numbers replaced by named constants with one-line docs.
- pane_status.rs tests: added done_then_running_again_clears_done and agent_removed_while_done_is_none; no_agent_is_none now checks a fresh update after forget starts clean.
- status_mark tests: Waiting paints exactly two circles; Running paints a path or line shape.

Verification:
- Focused tests: 8 pane_status, 4 status_mark pass.
- cargo test --workspace: pass.
- cargo clippy --all-targets: clean (host).
- cargo clippy --target x86_64-pc-windows-msvc --all-targets: "No issues found" (first attempt hit ENOSPC, rerun after disk freed).
- cargo fmt --check: clean.
