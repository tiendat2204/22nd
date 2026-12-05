### Task 7: Phase-2 check

- [ ] **Step 1:** all Global-Constraints commands clean.
- [ ] **Step 2:** `scripts/measure-rss.sh --idle 10` — ≤ 150 MB, idle CPU within 0.5 pp of phase 1 (0.30 %); busy-terminal CPU (a loop printing every 50 ms) in Dark and Light, focused/unfocused, compared with phase 1's 8.1/8.3/8.0/8.4 %.
- [ ] **Step 3:** screenshots on the 22nd repo, Dark and Light (`TWENTY2ND_SCHEME`), with two panes split and two tabs (one agent-like long title), compared with mockup v5; list differences for the owner.
- [ ] **Step 4:** commit fixes only; push only on the owner's go-ahead.

## Parallel batches (for the controller)

- Batch A (independent): Tasks 1, 2, 4 — separate worktrees; Tasks 2 and 4 both touch `workspace_view.rs` in different regions (commands/zoom vs pane drawing); merge 1 → 2 → 4.
- Batch B: Tasks 3 and 6 in parallel after Batch A (3: `tabs.rs`; 6: `chrome.rs` + Windows bar slot — coordinate the first-bar left slot: Task 6 owns it, Task 3 leaves a `leading: f32` reserved width parameter in `show`).
- Then Task 5 (needs 1, 2, 3, 4), then Task 7.
