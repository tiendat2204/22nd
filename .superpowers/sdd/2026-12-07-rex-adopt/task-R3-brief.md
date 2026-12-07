### Task R3: focus history ring (S)

**Files:** Modify `crates/core/src/workspace/focus_history.rs` (pure part).

**Interfaces:**
- Produces: `pub struct FocusSpot { pub worktree: PathBuf, pub pane: PaneId }`; `pub struct FocusHistory` with `HISTORY_CAP = 50`, `visit(&mut self, s: FocusSpot)` (collapses repeats; truncates the forward part when the cursor is back), `back(&mut self, alive: &dyn Fn(&FocusSpot) -> bool) -> Option<FocusSpot>`, `forward(...)`, `prune(&mut self, alive)`; a spot reached by `back` / `forward` is not re-recorded (`navigating` latch cleared by the next `visit` of a different spot).
- [ ] **Step 1: Tests:** `back_and_forward_walk`, `visit_after_back_truncates_forward`, `repeats_collapse`, `dead_spots_skipped_and_pruned`, `cap_drops_oldest`, `navigation_does_not_record`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: focus history ring`.

