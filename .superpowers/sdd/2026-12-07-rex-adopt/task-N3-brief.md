### Task N3: OSC notices into notifications (S)

**Files:** Modify `crates/core/src/notify.rs`, `crates/core/src/workspace/program.rs` (drain `take_notices` in `poll_program`).
- Consumes: N1 `Event::Notice`, A1 `take_notices`, `NotifyConfig::osc_notify`.
- Produces: notices become notifications titled with the pane's label and worktree, through N1's limits; dropped when `osc_notices` is off.
- [ ] **Step 1: Tests:** `notice_from_agent_session_notifies`, `notice_from_shell_dropped_under_agents_only`, `notice_flood_is_rate_limited` (end to end through the glue), `notice_off_without_feature`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: terminal notifications from OSC 9 and 777`.

