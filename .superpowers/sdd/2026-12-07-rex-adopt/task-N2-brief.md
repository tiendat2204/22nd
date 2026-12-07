### Task N2: notify glue: phases, matrix, badge, sound queue, focus_session (M)

**Files:** Modify `crates/core/src/notify.rs`, `crates/core/src/workspace/tabs_ops.rs` (`focus_session`).

**Interfaces:**
- Consumes: N1, S8 `attention`, A0 matrix.
- Produces: `NotifyGlue::set_features(&mut self, f: &Features)` (matrix on with `program_status`); `SessionFacts` gains nothing (facts for phases come from `WorkspaceCore::phase_facts(&self) -> Vec<PhaseFact { id, worktree, label, kind, phase, msg }>`); `NotifyGlue::tick_phases(now, facts, ctx)`; `NotifyGlue::take_sounds(&mut self) -> Vec<Phase>` (coalesced: at most one per phase per tick); `NotifyGlue::badge(&self, counts: [u32; 4]) -> u32` (sum of the phases whose `badge` switch is on); `WorkspaceCore::focus_session(&mut self, id: SessionId) -> bool` (selects worktree, group, tab and pane; false for unknown, provisional or parked ids).
- [ ] **Step 1: Tests:** `blocked_phase_notifies_with_msg`, `matrix_switches_respected`, `sounds_coalesce_and_default_off`, `badge_counts_only_enabled_phases`, `focus_session_selects_worktree_group_tab_pane`, `focus_session_of_unknown_id_is_false`, `egui_glue_unchanged_without_features` (the existing `notify.rs` tests pass with `Features::NONE`).
- [ ] **Step 2–5:** `cargo test -p twenty2nd-core notify`, Main Gate, commit `core: notification phases, badge, sounds, focus_session`.

