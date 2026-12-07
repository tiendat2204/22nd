### Task R2: layout rebuild plan (S)

**Files:** Modify `crates/core/src/workspace/rebuild.rs`.

**Interfaces:**
- Produces: `pub struct Respawn { pub worktree: PathBuf, pub pane: PaneId, pub old: SessionId, pub cwd: PathBuf }`; `pub const REBUILD_CAP: usize = 32`; `pub fn rebuild_plan(layout: &LayoutFile, is_dir: &dyn Fn(&Path) -> bool, cap: usize) -> (Vec<Respawn>, usize /*dropped*/)`: every leaf of every saved worktree whose worktree dir exists, cwd = `pane_cwd[pane]` when absolute and a dir, else the worktree path; worktrees in sidebar order, then tab order; leaves past `cap` dropped and counted.
- [ ] **Step 1: Tests:** `plan_covers_every_leaf_in_order`, `missing_cwd_falls_back_to_worktree`, `relative_or_missing_cwd_rejected`, `missing_worktree_skipped`, `cap_drops_rest_and_counts`.
- [ ] **Step 2–5:** run `cargo test -p twenty2nd-core rebuild` (FAIL → PASS), Main Gate, commit `core: layout rebuild plan`.

