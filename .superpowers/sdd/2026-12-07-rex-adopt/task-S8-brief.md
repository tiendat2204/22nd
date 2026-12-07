### Task S8: core program status: reports → pane status, attention, cwd tracking (M)

**Files:** Modify `crates/core/src/workspace/program.rs`, `crates/core/src/workspace/pane_status.rs`.

**Interfaces:**
- Consumes: A1 `Backend::report` / `FakeBackend::set_report`; A0 `Features::program_status`.
- Produces: `poll_program(now)` (called from `tick`): reads `scoped.report(id)` for every attached session; when `program_status` is on and a `ProgramView` exists, the pane status comes from it (Blocked → `Waiting` with `kind` / `msg`, Error → `Error`, Working → `Running` with `progress`, Done → `Done` latched until focused as today, Idle → `Idle`), else from the detector exactly as today; the OSC 7 cwd is stored in `layout.pane_cwd` (`mark_changed` only on change). `attention(id) -> Option<Attention>`; `WorkspaceCore::status_counts(&self) -> [u32; 4]` (blocked, error, done-unseen, working) for the badge.
- [ ] **Step 1: Tests** (`crates/core/src/workspace/tests/program.rs`, FakeBackend): `report_overrides_detector_when_on`, `detector_used_when_off_or_no_report`, `blocked_carries_kind_and_msg`, `error_status_and_urgency`, `done_latches_until_focused`, `progress_passed_through`, `cwd_saved_per_pane_only_on_change`, `status_counts_match_panes`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-core program`, Main Gate, commit `core: pane status from program reports`.

