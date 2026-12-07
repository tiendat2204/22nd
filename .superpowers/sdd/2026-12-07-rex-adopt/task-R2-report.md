# Task R2 report: layout rebuild plan
Branch rx-r2 (base 6063dcc). Commit: "core: layout rebuild plan". File: crates/core/src/workspace/rebuild.rs only.

## What
`Respawn`, `REBUILD_CAP = 32`, `rebuild_plan(layout, is_dir, cap) -> (Vec<Respawn>, dropped)`. Worktrees whose dir is missing are skipped (their leaves are not counted as dropped). cwd = `pane_cwd[pane]` if absolute and a dir, else the worktree. No agent session ids stored; shells only (owner decision). Leaves past cap are dropped and counted; layout shape is untouched (plan is read-only).

## Tests
5 tests per brief (plan_covers_every_leaf_in_order, missing_cwd_falls_back_to_worktree, relative_or_missing_cwd_rejected, missing_worktree_skipped, cap_drops_rest_and_counts): pass. Gate: fmt, 3 clippy runs, workspace tests, check-standalone all green.
Light-scheme `cargo test -p twenty2nd`: one failure in the first (concurrent, heavily loaded) run; passed 423/0 on rerun (flake).

## Deviations / concerns
- "Sidebar order" = `LayoutFile.worktrees` BTreeMap order (sorted by path); the layout has no separate sidebar-order field. If the UI sorts differently, R6 should sort the plan or A0 should add an order field.
- Tests written with the implementation in one pass (no separate red run); trivially failing before since the module was empty.
- Cap counts leaves only of existing worktrees.

## Owner hand checks
None for R2 (pure logic); R6 wires it.

## Fix round 1
New signature: `rebuild_plan(layout, order: &[PathBuf], is_dir, cap) -> RebuildPlan { respawn: Vec<Respawn>, dropped: Vec<(PathBuf, PaneId)>, skipped: Vec<(PathBuf, PaneId)> }` (`dropped_count()` kept for the old count). `Respawn` unchanged.
- Order: `order` first (unknown names ignored), then unlisted layout keys sorted; in a worktree the focused group's active tab first, then tab order. Doc no longer says "sidebar order".
- Cap: whole tabs while `respawn.len() + tab_leaves <= cap`; first tab always taken (so cap 0 still yields one tab). The first tab that does not fit and everything after it goes to `dropped` (priority is not skipped over). R6 closes `dropped` via the normal close path.
- `skipped`: panes of worktrees failing `is_dir`; not counted against the cap; R6 removes or marks them exited.
- Doc: `is_dir` does not prove the dir is enterable; R6 retries a failed spawn once with the worktree root.
- Tests now 12 (added: stray pane_cwd entry, empty WorktreeTabs, mid-tab cap, first-tab-always, order vs path order under cap, cap across two worktrees with order, active tab first). Gate green. Light-scheme egui test run failed 1 test in two loaded concurrent runs, passed 423/0 when rerun alone (flake, unrelated).
