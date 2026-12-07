# Task R6 report: rebuild the layout after a daemon restart or reboot

Branch rx-r6 (base b2ea31e, then `git merge gpui-port` at 7e97cef per the coordinator; fast-forward). One commit on top: "core: rebuild layout on a new daemon epoch".

## What
- `crates/core/src/workspace/rebuild.rs` (`impl WorkspaceCore`):
  - `rebuild_on_new_epoch()`: runs after `on_new_epoch` has cleared the old lineage. It keeps the saved tree, gives each planned leaf a placeholder id plus a shell, closes `dropped` and `skipped` panes the way a pane close does (`Tab::close` in `retain_tabs`, so the sibling takes the space and an emptied tab or group collapses), runs `reconcile_keeping` with the placeholders kept, then sets the epoch and the message.
  - `rebuild_on_bind(e)`: the launch path when the layout was saved under a foreign or unrecorded epoch. It does the same, then adopts the new lineage's live sessions as orphan tabs (`reconcile_keeping` with the placeholders kept). It also clears `epoch_pending`, because the epoch is known at this point; otherwise `check_epoch`'s `!bound` branch could leave it set and `poll_spawns` would drop the rebuilt shells as stale.
  - Order passed to `rebuild_plan`: `layout.selected` first, then `worktree_order()`, then the remaining keys (R2 appends those). Cap is `REBUILD_CAP` (32). `is_dir` is `Path::is_dir`.
  - Spawn: `spawn_session` (the provisional-id path) with `accounts.source().spec(cwd)`, `feature_env()` and `codex_hook_env()` (the same env `new_tab` gets), tagged by worktree. `spawn_with_fallback` retries once in the worktree root when the saved-cwd spawn fails. Shells only, no agent resume.
  - Message: "The daemon restarted: rebuilt N terminal(s)[, closed D over the limit of 32][, closed K whose worktree is gone] (agents need restarting)".
  - If nothing can be rebuilt (empty plan), it returns false and today's path runs.
  - `pane_cwd` entries of closed panes are removed.
- `core.rs` changes are limited to two gated call lines: `if self.features.rebuild_layout && self.rebuild_on_bind(e) { return; }` at the top of `bind_layout`, and `if self.features.rebuild_layout && self.rebuild_on_new_epoch() { return; }` in `on_new_epoch`. With `Features::NONE` (egui) both lines are skipped and the code is byte-for-byte today's path.
- `panes.rs`: `Tab::set_session(pane, id)` sets a leaf's session by pane id rather than by session id. Replacing by session id could collide if a saved layout held a provisional id.
- `tests/rig.rs`: `rig_featured(ws, accounts, features, seed)` sets the features before the first bind, as the gpui shell does. `rig_seeded` delegates to it with `NONE`.

## Merge with A0b (coordinator instruction)
Both call lines are kept in `on_new_epoch`. I moved A0b's `if self.features.undo_close { self.undo_on_new_epoch(); }` up so it runs **before** the rebuild line. Without the move, the rebuild's early return would skip the undo-stack clear. R5 fills that body: it must not depend on the layout having been reconciled to empty first (today it is a stub, so nothing changes).

## Tests
- `tests/epoch.rs` (real temp dirs as worktrees, because the plan checks directories):
  - `new_epoch_rebuilds_groups_tabs_and_splits`: whole `WorktreeTabs` equal apart from sessions; one spawn per leaf, each in its own worktree; no kill or write; message.
  - `rebuild_uses_saved_cwd_or_worktree`
  - `rebuild_caps_and_reports`: 33 tabs plus a gone worktree. Result is 32 rebuilt, 1 dropped, 1 skipped; `pane_cwd` pruned; exact message.
  - `launch_with_foreign_epoch_rebuilds`: saved epoch 7 or None rebuilds; same epoch binds as today.
  - `rebuild_off_keeps_todays_behaviour`
  - `old_epoch_ids_never_bound`
- `rebuild.rs` unit tests: `a_failed_spawn_retries_once_in_the_worktree`, `message_names_rebuilt_dropped_and_skipped`.
- `cargo test -p twenty2nd-core --lib -- epoch rebuild`: 44 passed.
- Main Gate:
  - fmt, the 3 clippy runs, light-scheme egui (423 passed), check-standalone: all green.
  - `cargo test --workspace`: 2014 passed, 1 failed (`twenty2nd-term --test handoff adopt_restores_title`, which passed 18/18 when rerun alone: flake).
  - An earlier concurrent run also showed doctest "can't find crate" artefacts and `park_and_jump_answer_unsupported_until_implemented` failing; that test passed when rerun alone.
  - `git diff gpui-port -- crates/app crates/ui` is empty.
- app-gpui gate: fmt and clippy are green. `cargo test`: 240 passed, 0 failed. The `--test radii` target errored in the concurrent run (another build held the lock) and passed 2/2 when rerun.

## Deviations
- The spawn helper is in `rebuild.rs` (`spawn_rebuilt`), not `spawn.rs`, to keep shared files untouched. It goes through `spawn_session`, the provisional-id path.
- Added `Tab::set_session` (panes.rs) and `rig_featured` (test rig). Both are additive helpers, not scaffold append points.
- Skipped panes (worktree dir gone) are removed, not kept as exited.

## Concerns
- If the plan is empty (no leaves, or every worktree gone), today's on-new-epoch path runs: message "the daemon restarted: earlier terminals are gone", plus a fresh tab in the selected worktree if the snapshot knows it.
- Rebuilt shells start when accounts install settles (queued like every spawn). Until then the panes show placeholders.
- `zoomed_alive`, `pane_statuses` and `run_since`, which are keyed by old session ids, are not cleared. Today's path does not clear them either.
- With the in-process backend the epoch source is constant, so a relaunch never sees a foreign epoch and no rebuild happens. That is unchanged behaviour.

## Owner hand checks
1. In gpui, open two worktrees with splits and groups and `cd` into subdirectories (shell marks on). Kill the daemon (`pkill 22nd-daemon`) while the app runs. The same layout should come back with shells in the same directories, and the status line should read "The daemon restarted: rebuilt N terminals (agents need restarting)".
2. Quit the app, kill the daemon, relaunch. The layout should be rebuilt the same way.
3. In the egui app, do the same restart. It should behave exactly as before: the old panes go and one fresh shell appears.
4. Delete a worktree directory outside 22nd, then restart the daemon. Its panes should be gone and the message should name them.

## Fix round 1 (commit f3e2a61)
- **Major: launch rebuild before the account shims.** Under the flag, `bind_layout` now only saves the layout aside (`RebuildState::due`), and today's bind runs as normal: old ids are dropped and live sessions are adopted. `maybe_start` calls `run_due_rebuild()` (one gated line) at its top every tick. Once its gate is open (snapshot loaded, epoch known, `accounts.settled()`), the saved tree replaces the interim one, the plan is made with the real sidebar order, the shells spawn with the then-current shim source, and live sessions are re-adopted through `reconcile_keeping`. This runs before `initial_selection`, so the plain start opens no shell of its own. `on_new_epoch` rebuilds at once if the gate is open; otherwise it defers the same way and shows "The daemon restarted: rebuilding terminals". This also fixes #2 (order now known).
  - New field `WorkspaceCore::rebuild: RebuildState`, defined in rebuild.rs. It is a struct field that no scaffold task owns, and it is needed for the "record that a rebuild is due" the review asked for.
  - core.rs changes: the field and its init, the `maybe_start` line, and a `save_now` guard.
- **#3:** the spawn closure fails when `dir` is not a directory, so the worktree root is tried. Verified in the source: portable-pty 0.9.0 `CommandBuilder::as_command` (cmdbuilder.rs about lines 501–507) filters the cwd with `is_dir()` and falls back to `$HOME`. term passes the cwd straight through (`session/mod.rs:128`).
- **#4:** failures are counted on the job threads. When every rebuilt placeholder has resolved, the message becomes the summary plus "; N failed to start" (`with_failures`).
- **#5:** `save_now` returns early while a rebuild is due or its placeholders are pending (`RebuildState::holds_save`), so the old layout stays on disk. Once they resolve, `mark_changed` triggers the normal debounced save. This holds on quit too: a quit mid-rebuild keeps the previous file, so the next launch rebuilds again.
- **#6:** `rebuild_off_keeps_todays_behaviour` asserts exact values: one plain non-provisional shell in app-x, spawns == [app_x], message None.
- **#7:** `crates/app-gpui/Cargo.lock` restored to its pre-R6 state. The diff was a lock regeneration from twenty2nd-agent's new deps (base64, serde_json), not from R6.
- **New tests:**
  - `launch_waits_for_the_account_shims` (unix): install blocked. With the snapshot and epoch in, there is no spawn, the rebuild is due, and `save_now` leaves the file byte-identical. After install: exactly one spawn and its spec carries `ZDOTDIR` / `TWENTY2ND_SHIM_DIR`. This fails on the old code.
  - `layout_is_not_saved_while_rebuilt_shells_start`
  - `failures_are_appended_to_the_summary`
- **Gate:**
  - epoch and rebuild filter: 47/47.
  - fmt, the 3 clippy runs, light-scheme egui (423), check-standalone: green.
  - workspace: 2034 passed, 2 egui bin failures (`outside_click_closes_popover`, `run_to_wait_notifies_once…`). The egui bin rerun alone passed 423/0 (flake under load; egui never sets the flag).
  - app-gpui: fmt and clippy green. `cargo test` passed 365/0 on rerun; the first run aborted at `--test diff` under concurrent load.
  - `git diff gpui-port -- crates/app crates/ui` is empty.
- **R5 note:** in `on_new_epoch`, `undo_on_new_epoch()` runs **before** the layout is reconciled and before the rebuild line (moved there so the rebuild's early return cannot skip it). R5's body must not assume the layout is already empty or reconciled.
- **Residual:** a user change made in the short window while rebuilt shells start is saved only once they resolve. If the app quits in that window, the change is lost.

## Follow-up (after merge 9d0f19e)
`git merge gpui-port` was a fast-forward to 9d0f19e. Commit: "core: rebuild follow-up (due layout on a new epoch, empty fallback)".
1. In `rebuild_on_new_epoch`, when the gate is open and a launch rebuild is still due, `restore_due()` puts the saved tree back before planning, so no interim shell is spawned and then discarded. If that plan comes out empty, the interim worktrees are put back and today's path runs.
   - Test: `new_epoch_while_a_launch_rebuild_is_due_rebuilds_the_saved_tree` (unix). The daemon goes away, the shims settle, then epoch 2 arrives. Expect exactly 2 spawns, no kills, and panes 1 and 2 kept.
   - On the old code: 3 spawns.
2. `RebuildState::due_restart` records whether a restart set the due layout. If nothing is left to plan when the gate opens, a restart gets "the daemon restarted: earlier terminals are gone" plus `new_tab` (same as today's fallback). At launch it restores the interim layout, and today's first selection follows.
   - Test: `deferred_rebuild_with_nothing_left_falls_back_to_a_fresh_tab` (unix). The worktree dir is removed while the rebuild is deferred. Expect that message and exactly one spawn.
   - On the old code: the message stayed at "rebuilding terminals".
3. Added a comment in `run_due_rebuild`: a tab the user opened before the shims settled is replaced, and its shell is stopped when it comes up.
4. A `Release` drop guard opens the install gates (also on panic). Each gated test has its own static gate.
- Gate:
  - epoch and rebuild filter: 51/51.
  - fmt, the 3 clippy runs, light-scheme egui (423), check-standalone: green.
  - `cargo test --workspace`: 2107 passed, 0 failed.
  - app-gpui: fmt and clippy green, `cargo test` 365 passed, 0 failed.
  - egui diff vs gpui-port is empty; app-gpui Cargo.lock unchanged.
