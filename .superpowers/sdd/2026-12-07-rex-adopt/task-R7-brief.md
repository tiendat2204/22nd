### Task R7: navigate back / forward and prompt-jump dispatch (S)

**Files:** Modify `crates/core/src/workspace/focus_history.rs` (`impl WorkspaceCore`).

**Interfaces:**
- Consumes: R3, A1 `Backend::jump_prompt`, `focus_session` (N2; until it merges use `tabs_ops::focus_pane`).
- Produces: `track_focus()` visits the focused spot each tick when `focus_history` is on; `navigate(-1 | 1)` walks and focuses (skipping closed panes); `prompt_jump(dir)` calls `scoped.jump_prompt(focused, dir)` on the UI thread (it never blocks: fire-and-forget) when `prompt_jumps` is on.
- [ ] **Step 1: Tests:** `navigate_back_returns_to_previous_pane_across_worktrees`, `navigate_skips_closed_panes`, `prompt_jump_sends_to_focused_session`, `nothing_without_features`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: back / forward and prompt-jump commands`.

