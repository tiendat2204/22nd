### Task R1: undo-close stack and placement (S)

**Files:** Modify `crates/core/src/workspace/undo_close.rs` (pure part; the `impl WorkspaceCore` stubs stay).

**Interfaces:**
- Consumes: `panes::{Tab, Node, PaneId, Dir}`, `groups::{GroupId, WorktreeTabs}`.
- Produces: `pub enum Closed { Pane { session, worktree: PathBuf, group: GroupId, tab_index: usize, place: Place, label: String }, Tab { worktree, group, tab_index, tab: Tab, label } }`; `pub enum Place { OwnTab, Beside { neighbour: PaneId, dir: Dir, after: bool } }`; `pub struct UndoStack` with `UNDO_CAP = 10`, `push(&mut self, c: Closed, epoch: u64, deadline: Instant) -> Vec<SessionId>` (returns sessions pushed out by the cap), `pop(&mut self, now: Instant, epoch: u64) -> Option<Closed>` (skips expired or other-epoch items), `expire(&mut self, now) -> (Vec<SessionId>, Option<Instant>)`, `forget_epoch(&mut self)`; `place_of(tab: &Tab, pane: PaneId) -> Place`; `restore(wt: &mut WorktreeTabs, c: &Closed, alloc: &mut dyn FnMut() -> PaneId) -> Option<PaneId>` (neighbour gone → own tab in the old group, group gone → focused group, index clamped).

- [ ] **Step 1: Write the failing tests:** `place_of_left_and_right_children`, `restore_beside_neighbour_same_dir_and_side`, `restore_falls_back_to_own_tab_then_focused_group`, `tab_restores_whole_tree_at_index`, `cap_pushes_out_oldest`, `pop_skips_expired_and_other_epoch`, `expire_reports_next_deadline`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core undo_close`. Expected: FAIL.
- [ ] **Step 3: Implement.** **Step 4: Run** (PASS) + Main Gate. **Step 5: Commit** `core: undo-close stack and placement`.

