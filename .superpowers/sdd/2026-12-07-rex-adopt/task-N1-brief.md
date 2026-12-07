### Task N1: notify policy: per-state matrix, Error, OSC notice rules (S)

**Files:** Modify `crates/notify/src/policy.rs`, `crates/notify/src/config.rs` (helpers only).

**Interfaces:**
- Consumes: A0 matrix fields.
- Produces: `Policy::set_matrix(&mut self, on: bool)` (off: today's rules byte for byte); `pub enum Phase { Working, Blocked, Error, Done }`; `Event::Phase { session, worktree, label, kind: Option<AgentKind>, phase: Phase, msg: Option<String> }` (appended); `Reason::{Blocked, Error, Notice}` (appended); `Policy::wants_sound(&self, phase: Phase) -> bool`, `Policy::badge_counts(&self, phase: Phase) -> bool`; `Event::Notice { session, worktree, label, kind, text }` obeying `OscNotify` and rate limits `NOTICE_PER_SESSION = 1 / 10 s`, `NOTICE_GLOBAL = 6 / 60 s`.

- [ ] **Step 1: Write the failing tests:** `matrix_off_keeps_todays_policy` (every existing `policy.rs` test re-run with `set_matrix(false)` after `Phase` events are ignored), `blocked_notifies_with_msg_body`, `working_never_notifies_by_default`, `error_notifies_once_then_debounced`, `done_respects_matrix_switch`, `focused_pane_never_notified` (as `Context::suppresses`), `notice_agents_only_drops_shell_sessions`, `notice_flood_is_rate_limited` (100 notices in 1 s from 3 sessions → 3 delivered; 60 s later 6 more at most).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-notify`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate.
- [ ] **Step 5: Commit** `notify: per-state matrix, error and notice policy`.

