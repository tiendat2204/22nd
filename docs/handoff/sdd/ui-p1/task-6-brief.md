### Task 6: Pane status with Done

**Files:**
- Create: `crates/app/src/pane_status.rs`
- Modify: `crates/ui/src/paint.rs` (status mark painter), `crates/app/src/main.rs` (module)
- Test: `crates/app/src/pane_status.rs`

**Interfaces:**
- Consumes: `twenty2nd_proto::{AgentStatus, AgentState, SessionId}`.
- Produces:
  - `pub enum PaneStatus { None, Running, Waiting, Done, Idle }` (`None` = no agent).
  - `pub struct StatusTracker` with `pub fn update(&mut self, id: SessionId, status: &AgentStatus, focused: bool) -> PaneStatus` and `pub fn forget(&mut self, id: SessionId)`. Rules: Waiting if `state == Waiting || attention`; Running if `Running`; when a session goes from Running to not Running while not focused → Done, kept until the pane is focused → Idle; agent present and not running → Idle; no agent → None.
  - `twenty2nd_ui::paint::status_mark(painter: &egui::Painter, center: Pos2, status: MarkKind, time: f64)` with `pub enum MarkKind { Running, Waiting, Done, Idle }`: Running = 11 px arc spinner (stroke 2, `running`, one turn per 0.9 s, requests a repaint only while visible); Waiting = 8 px `waiting` dot with a 3 px 25 % halo; Done = 8 px `running` dot; Idle = 8 px `faint` dot at 55 % alpha.

- [ ] **Step 1: Write the failing tests**
  - `running_then_stopped_unfocused_is_done`
  - `done_clears_to_idle_on_focus`
  - `finishing_while_focused_is_idle` (Review Focus 4)
  - `attention_is_waiting_even_when_running`
  - `no_agent_is_none`
- [ ] **Step 2: Run** `cargo test -p twenty2nd pane_status` — FAIL.
- [ ] **Step 3: Implement** `pane_status.rs` and `paint::status_mark`.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `app: pane status with Done, and the status mark painter`.

