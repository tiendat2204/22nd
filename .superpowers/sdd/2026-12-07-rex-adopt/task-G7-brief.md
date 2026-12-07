### Task G7: Activity sidebar mode ⌘. (M)

**Files:** Modify `crates/app-gpui/src/activity_view.rs`, `crates/core/src/models/activity.rs` (`impl WorkspaceCore { toggle_activity, activity_mode, activity_items(&self) -> Vec<ActivityItem> }`).
- Consumes: V1, S8, N2 `focus_session`.
- Produces: ⌘. swaps the sidebar list for ACTIVITY rows (status mark, worktree / tab, `msg`, age); click or Enter focuses the pane and stays in Activity mode; ↑ ↓ move; Esc leaves the mode (`Activity` context); empty state "Nothing needs you"; the sidebar's head and footer unchanged.
- [ ] **Step 1: Tests:** `cmd_period_toggles_activity`, `rows_ordered_by_urgency`, `enter_focuses_pane_across_worktrees`, `esc_leaves_activity_mode`, `empty_state_text`, `activity_idle_renders_flat`, `activity_pairs_meet_4_5`.
- [ ] **Step 2–5:** run, GPUI Gate + Main Gate, commit `app-gpui: Activity sidebar mode`.

