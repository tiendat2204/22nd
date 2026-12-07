### Task R5: core Undo Close flow (M)

**Files:** Modify `crates/core/src/workspace/undo_close.rs` (`impl WorkspaceCore`), `crates/core/src/workspace/closing.rs` (`kill`, line 40, parks when allowed).

**Interfaces:**
- Consumes: R1, A1 `Backend::park` / `unpark` (FakeBackend), `Settings::undo_close_secs`.
- Produces: with `undo_close` on and `undo_close_secs > 0`, closing a live pane or tab (after any confirm band) runs `park(id, ttl)` on `kill_jobs` instead of `kill`; the pane leaves the layout once parked (a park failure falls back to today's kill); `message` = "Closed <label> — ⇧⌘T to undo"; `undo_close()` pops the newest live item, runs `unpark` off the UI thread, then `restore`s and focuses it; "Nothing to undo" / "<label> is gone" messages otherwise; `expire_undo` forgets expired items; a new epoch clears the stack (`on_new_epoch`); worktree delete and `kill` of an exited session never park.
- [ ] **Step 1: Tests** (`tests/undo_close.rs`): `close_parks_instead_of_kill_when_on`, `close_kills_when_off_or_zero_secs`, `undo_restores_pane_beside_neighbour`, `undo_restores_whole_tab`, `undo_twice_walks_back`, `undo_after_ttl_reports_gone`, `worktree_delete_never_parks`, `park_failure_falls_back_to_kill`, `new_epoch_clears_undo`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-core undo`, Main Gate, commit `core: undo close`.

