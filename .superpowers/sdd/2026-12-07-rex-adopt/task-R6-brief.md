### Task R6: rebuild the layout after a daemon restart or reboot (M)

**Files:** Modify `crates/core/src/workspace/core.rs` (`on_new_epoch`, line 436; `bind_layout`, line 372), `crates/core/src/workspace/rebuild.rs` (`impl WorkspaceCore`), `crates/core/src/workspace/spawn.rs` (a spawn into an existing pane slot through the provisional-id path).

**Interfaces:**
- Consumes: R2, A0 `pane_cwd`, `Features::rebuild_layout`.
- Produces: with `rebuild_layout` on, `on_new_epoch` and a launch-time `bind_layout` with a foreign epoch keep the saved tree, replace each leaf's session by a provisional id and spawn a shell (shim env as `new_tab`) in the plan's cwd, at most `REBUILD_CAP`; the message reads "The daemon restarted: rebuilt N terminals (agents need restarting)" or names the dropped count; live sessions of the new lineage are still adopted as orphan tabs by `reconcile`. Off: today's code path unchanged.
- [ ] **Step 1: Tests** (`tests/epoch.rs`, next to `crates/core/src/workspace/tests/epoch.rs` cases): `new_epoch_rebuilds_groups_tabs_and_splits`, `rebuild_uses_saved_cwd_or_worktree`, `rebuild_caps_and_reports`, `launch_with_foreign_epoch_rebuilds`, `rebuild_off_keeps_todays_behaviour` (existing `epoch.rs` tests pass with `Features::NONE`), `old_epoch_ids_never_bound`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-core epoch rebuild`, Main Gate, commit `core: rebuild layout on a new daemon epoch`.

