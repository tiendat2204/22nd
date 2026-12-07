# Task C12a report: `WorkspaceCore` part 1

**Status:** DONE. Commit `a4e2823` on `gp-c12a` (parent `77ee15f`). Not pushed or merged.
Message: `core: WorkspaceCore owns sessions, epoch, spawns and closing` + Co-Authored-By trailer.

## What was done
A previous agent left uncommitted WIP. I took it over. It already built cleanly, so I reviewed it against base `77ee15f`, ran mutation checks, ran the Gate and committed.

- New in `crates/core/src/workspace/`:
  - `snapshot.rs`: `Snapshot`, `RepoSnap`, `WorktreeSnap`, `load_snapshot`, `tag_of`, `tilde`, `common_parent`. Their 3 tests moved 1:1 (`tilde_shortens_home`, `common_parent_of_repos`, `snapshot_reads_demo_workspace`). Their bodies diff identical to base.
  - `core.rs`: `WorkspaceCore`, the consts (`SESSIONS_POLL`, `AGENT_POLL`, `DETAIL_POLL`, `SAVE_DEBOUNCE`, `SPAWN_SIZE`, `EPOCH_RETRY`, `PROVISIONAL_BASE`, `TYPE_WAIT`, `STARTING_NOTE`), `Tick` and `tick`.
  - `sessions.rs`, `spawn.rs`, `closing.rs`: the moved methods.
  - `tests/sessions.rs`: the 7 new pure tests (`FakeBackend`, `Waker::noop()`, temp dir via `core::test_env`).
- `WorkspaceView` now holds `core: WorkspaceCore`. Its callers delegate through `self.core.x(...)`, and the tests use thin `#[cfg(test)]` forwarders: `select`, `session_detail`, `start_refresh`, `save_now`, `forget_pane`, `run_age`, `poll_typing`, `poll_spawns`, `new_tab`, `kill`, `attach` and `apply_sessions`.
- `TerminalView` is now render-only (it holds only the backend). `TerminalState` lives in `core.terminals`.
  - Views are created lazily with their state when a pane is drawn.
  - `sync_views` drops the views whose state the core dropped.
  - The widget tests use a test-only `OwnedView`, which is the old `TerminalView`-with-state shape renamed. That is a mechanical rename in the `terminal_view` and `find_bar` tests.
- Harness edits in `group_tests`, `fix_tests`, `launcher_tests`, `accounts_screen_tests`, `notify_glue_tests`, `visual_check` and `notify_glue.rs` are path-only (`view.x` → `view.core.x`, `views[&s]` → `core.terminals[&s]`).

## Behaviour-preservation review
- I compared every moved fn body against base with a script.
  - The only differences are visibility, `ctx` dropped, `views` → `terminals`, and `ctx.request_repaint_after(d)` → `return Some(d)`.
  - In egui, the caller requests the repaint for each returned duration. Taking the soonest is equivalent because egui keeps the minimum.
- `maybe_save` and `Drop` keep their order: settings are saved in the view, then the layout in the core. `WorkspaceCore`'s `Drop` also saves a pending layout. The view's `Drop` saves first, so the core then has nothing to save.
- The recent fixes are preserved:
  - `clear_exited_zooms` (an exited zoomed session clears the zoom) and `poll_details` (the detail follows a foreground change) moved verbatim.
  - The SessionScan nohup kill and the rollback copy bound are in the daemon and term crates, which were not touched.

## Deviations / concerns (for review)
1. **`tick` order.** The brief lists `check_epoch, poll_jobs, poll_sessions, poll_details, poll_spawns, poll_typing, poll_closing, update_pane_statuses, maybe_save`, but it also says "in today's order inside `WorkspaceView::ui`". Those two conflict, and I followed today's order to keep behaviour: `check_epoch, poll_spawns, poll_closing, poll_typing, poll_jobs`, then refresh-due, `poll_sessions, clear_exited_zooms, poll_details`, then `update_pane_statuses, maybe_save`.
2. **egui does not call `tick` itself.** In `ui`, the egui frame interleaves `poll_accounts`, focus-gained and `notify_tick` between core steps. So `tick` is split into `tick_jobs()` and `tick_sessions(now, focus_gained)`, which `ui` calls in place. `tick` composes those two plus `update_pane_statuses` and `maybe_save` for the gpui frontend. The egui `ui` still calls `update_pane_statuses` and `maybe_save` at their original points.
3. **Extra items moved early (from the C12b list)** because the moved methods call them:
   - `select`, `initial_selection`, `worktree_order`, `other_keys` (needed by `poll_jobs` and `poll_details`).
   - `new_tab`, `open_shell_tab` (needed by `on_new_epoch` and `select`).
   - The fields `accounts`, `started`, `pending_select`, `removing`.

   C12b should treat these as already in core.
4. `tick`'s run clock is seconds since the core was made. The egui path still passes `ctx.input(|i| i.time)` to `update_pane_statuses`, so egui behaviour is unchanged.
5. **TDD.** The WIP had already written the implementation, so I could not show a red step. I ran mutation checks instead, and all 11 mutants were killed:
   - `TYPE_WAIT` 3→2 s
   - typing ignoring the prompt
   - save debounce shortened
   - detail interval halved
   - `tick.removed` emptied
   - `apply_sessions` not dropping terminals
   - `poll_closing` not dropping the terminal
   - `stop_session` deduplication removed
   - spawn placeholder never replaced
   - `on_new_epoch` without `new_tab`
   - `on_new_epoch` without clearing terminals

## Tests
- `workspace_view.rs` has 56 `#[test]`, plus 3 moved to `snapshot.rs`, which makes 59. All pass, as do `group_tests` and `fix_tests`.
- Test-name comparison against base: none missing, 7 added.
- Test count (`cargo test --workspace -- --list | grep -c ': test$'`):
  - Before: **1678**. This is derived as after minus the 7 added names, with no names removed. I did not run the base checkout, because I could not touch another worktree.
  - After: **1685**.
- `fn ` count in `workspace_view.rs`: 260 → 226.

## Gate (on the committed tree, with the R2 touch, shared target, CARGO_INCREMENTAL=0)
1. clippy `--workspace --all-targets -D warnings`: clean
2. clippy `--workspace -D warnings`: clean
3. clippy `--workspace --target x86_64-pc-windows-msvc --all-targets -D warnings`: clean
4. `cargo fmt --all -- --check`: clean
5. `cargo test --workspace --no-fail-fast`: 1677 passed, 0 failed, 8 ignored (85 suites).
   - The first run hit the known path artefact `header_names_the_alacritty_version_in_cargo_lock`.
   - After touching the daemon/term tests and `state.rs`, the rerun was green.
6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 434 passed, 0 failed, 3 ignored.
7. `cargo tree` egui/eframe/winit/epaint/gpui/unicode-properties check for core and design: empty.
8. `bash scripts/check-standalone.sh`: ok (exit 0).
9. Test count 1685 ≥ 1678.

## Fix round 1 (commit below `a4e2823`, see `git log gp-c12a`)
1. **Important (start gate).**
   - Added `WorkspaceCore::maybe_start()`, which holds the gate body unchanged: `snapshot.loaded && !started && !epoch_pending && accounts.settled()` sets `started` and calls `initial_selection()`.
   - egui calls `core.maybe_start()` at the gate's old spot.
   - `tick` calls it after `tick_sessions`, and calls `accounts.on_focus_gained()` when focus is gained, as egui does.
   - New test `tick_alone_starts_and_selects_the_first_worktree`, driven by `tick` only. Red was confirmed: with `maybe_start` removed from `tick`, it fails after a 15 s timeout.
   - `Rig::started()` now relies on `tick` and no longer sets `started` by hand.
   - `save_debounces_one_second` now starts from `Rig::started()`. The start's own layout change (made at wall-clock time) otherwise moved `changed_at` and broke its 500 ms assertion; one full run caught that. The assertions are unchanged, and the test was stable over 8 reruns.
2. Added `clock(at) -> f64` (seconds since the core was made). `tick` uses it.
3. The `Tick.messages` doc now reads "the latest status-line message, if it changed this tick". The behaviour was already that.
4. Added `terminal_or_insert(id, platform)`. egui's pane code uses it. A fresh `TerminalView` is still inserted exactly when the state is new (`core.terminal(id).is_none()` is checked first), so behaviour is identical.
- **Not done (note for C12b / gpui):** `tick` does not poll the accounts. `AccountsPanel::settled()` flips only after `accounts.poll()`, which today runs in the view's `poll_accounts`. That function also handles login tabs, and it is on C12b's move list. With real accounts, a tick-only frontend must call `core.accounts.poll()` until C12b moves `poll_accounts`. With `AccountsPanel::disabled()`, which the tests use, `settled()` is true at once.
- **Gate (R2 touch, shared target):**
  - clippy ×3 and fmt: clean.
  - Workspace tests: 1679 passed, 0 failed, 8 ignored.
    - The first full run also hit the known flake `detail_follows_foreground_change`; it passed on the rerun.
  - Light scheme: 434 passed.
  - check-standalone: ok. The `cargo tree` check: empty.
- Test count: 1685 → **1687** (2 tests added: `tick_alone_starts_and_selects_the_first_worktree`, `clock_counts_seconds_since_the_core_was_made`).
