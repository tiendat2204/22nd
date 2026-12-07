# Task R5 report: core Undo Close flow

Branch `rx-r5` (worktree `/Users/admin/WebstormProjects/22nd-rx-r5`, base 7e97cef). Commit `f222130` core: undo close.

## What
- `closing.rs`:
  - `kill` checks `self.features.undo_close` inline. With the flag on it calls `try_park(id)` and falls back to `stop_session` when `try_park` returns false.
  - `poll_closing` calls `poll_undo()` first, only when the flag is on.
  - egui sees no change (`Features::NONE`).
- `undo_close.rs`, in `impl WorkspaceCore`:
  - **`try_park`**
    - Kills instead of parking when any of these holds: `undo_close_secs == 0`, the epoch is unknown, a kill of the session is already on its way, the session's info shows `exit`, or the session is not in the layout.
    - Otherwise it runs `scoped.park(id, ttl)` on `kill_jobs`.
    - Parks for panes of one tab group into one batch, keeping a snapshot of the tab taken when the first park was asked. A tab close therefore becomes one item.
  - **`poll_undo` / `finish_park`**
    - Waits until every park in a batch has answered.
    - A refused park falls back to `stop_session`, which is today's kill.
    - Parked panes leave the layout, with the same cleanup as a confirmed kill.
    - If every leaf of the snapshot parked, the batch becomes one `Closed::Tab`. Otherwise each parked pane becomes a `Closed::Pane` whose position comes from `place_of(snapshot)`.
    - `push`: sessions it evicts are killed (`stop_session`).
    - `message` = "Closed <label> — ⇧⌘T to undo". The label comes from `session_name`, using the tab's focused session for a whole tab.
  - **`undo_close`**
    - Runs only with the flag on, and not while the epoch is pending.
    - Calls `expire_undo(now)`, then `pop_entry`.
    - Empty stack: says "<label> is gone" if the newest item expired unopened, otherwise "Nothing to undo".
    - Otherwise it runs `unpark` for each of the item's sessions on `kill_jobs`.
  - **`finish_unpark`**
    - Some sessions came back: `restore` into the worktree (a default `WorktreeTabs` if the worktree entry went with its last tab). Sessions that did not come back are pruned with `forget_pane`. Then `focus_tab`, then a fresh `attach` for each session that came back. A leftover "Closed …" message is cleared.
    - Nothing came back and every failure says "no such session": "<label> is gone".
    - Nothing came back and an error was anything else: the item goes back on the stack with its original deadline, and the message reads "could not reopen …".
    - The worktree was deleted meanwhile: the sessions are killed and the message says the item is gone.
  - **Race guard:** while an unpark is in flight, `poll_undo` bumps `sessions_gen` on every poll. That drops any sessions poll that might list a returning session before `restore` puts it back, so it is never adopted as an orphan tab.
  - **`undo_on_new_epoch`** resets `UndoState`, clearing the stack and all pending jobs.
  - **`expire_undo`** checks the flag inline and forgets expired items. The daemon reaps their sessions on the same deadline. It records the newest expired label and returns the wait until the next deadline.
- R1 additions in the same file:
  - `UndoStack::pop_entry`, which also returns the deadline; `pop` now delegates to it.
  - Private `newest_expired`.
  - `UndoState` gained private fields plus `len`, `is_empty` and `busy`. It no longer derives `Debug`, because its job handles have no `Debug`.
- Worktree delete is unchanged: `dialogs::stop_worktree_sessions` calls `backend.kill` directly, so it never parks.

## Tests
- `crates/core/src/workspace/tests/undo_close.rs`:
  - The 9 tests from the brief: `close_parks_instead_of_kill_when_on`, `close_kills_when_off_or_zero_secs`, `undo_restores_pane_beside_neighbour`, `undo_restores_whole_tab`, `undo_twice_walks_back`, `undo_after_ttl_reports_gone`, `worktree_delete_never_parks`, `park_failure_falls_back_to_kill`, `new_epoch_clears_undo`.
  - One extra test, `exited_session_is_killed_not_parked`.
  - `undo_after_ttl_reports_gone` covers two cases: expiry in core, and the daemon having reaped the session first (the unpark answers "no such session").
- `cargo test -p twenty2nd-core undo`: 25 passed.
- Main gate:
  - fmt ok; all 3 clippy runs clean.
  - `cargo test --workspace --no-fail-fast`: 85 ok result lines, 2019 passed, 0 failed.
  - Light scheme: 423 passed. One egui flake, `popover_keeps_keys_from_the_terminal_and_idles`, failed once and then passed on the rerun and in the full rerun. It runs with features off, so it does not touch this code.
  - `check-standalone` ok.
- GPUI gate: fmt ok, clippy clean, `cargo test --no-fail-fast` 24 result lines, 365 passed, 0 failed. The touched `Cargo.lock` was restored.

## Deviations
- **gpui test files (outside the brief's file list).** gpui turns on `Features::GPUI`, so a confirmed close now parks. Three close-band tests asserted `Call::Kill`:
  - `band.rs` `close_band_keeps_its_target_when_tabs_shift` and `close_band_asks_again_when_more_agents_appeared`.
  - `flows.rs` `drag_tab_then_close_confirm_targets_the_moved_tab`.
  - They now count kills and parks together through a `stopped` helper and also wait for `!undo.busy()`. What they check is unchanged: which tab gets stopped.
- `tests/mod.rs`: added the line `mod undo_close;`.
- `core.rs` is not touched: A0b's call sites were enough.
- TDD: tests and code went in together. There was no red run.

## Concerns
- **R4 must match these assumptions:**
  - The daemon refuses to park an exited session, and core then kills it.
  - `kill` of a parked id works: core uses it for sessions the stack evicts and for parked sessions of a deleted worktree.
  - `unpark` of an expired or unknown id answers with the typed `NoSuchSession`.
- **Undo after a worktree delete:** items already on the stack from that worktree stay parked until their TTL, because the delete lists sessions and `list` hides parked ones. ⇧⌘T on such an item kills it and says it is gone. Killing them during the delete itself would be a `dialogs.rs` change and was left out.
- **"Other" worktrees** (layout-only, not in the snapshot) whose last tab was closed count as deleted on undo, so the item reports "is gone".
- **Partial tab closes:** when some but not all panes of a tab are closed while their parks are still in flight, they join one batch and become per-pane items. When they cover the whole tab, they become one tab item.
- **Toggling the flag:** if `undo_close` is switched off at runtime while parks are in flight, those parks are no longer polled. Today gpui never switches it off.
- **Cost:** while an unpark is in flight, `sessions_gen` is bumped every tick. That window is short, normally one job round trip.

## Owner hand checks (with G5)
- In gpui, close a split pane and press ⇧⌘T: the pane returns next to its neighbour with its screen intact, and the status line shows "Closed zsh — ⇧⌘T to undo" in between.
- Close a tab and press ⇧⌘T: the tab returns at the same index.
- Wait past `undo_close_secs` and press ⇧⌘T: the status line says "zsh is gone".
- Restart the daemon (`pkill 22nd-daemon`) and press ⇧⌘T: "Nothing to undo".
- In egui, closing still kills.

## Fix round 1

`git merge gpui-port` was a fast-forward: R5 was already in it, so there were no conflicts.

### Must-fix items
- **M1 (a layout-only worktree reported "is gone"):** `finish_unpark` now treats the worktree as deleted only when the snapshot does not know it now and `!path.is_dir()`. A layout-only worktree whose layout entry went with its last tab now comes back.
  - **Deviation:** there is no `known` flag. A delete in 22nd now drops its items itself (M2), so a flag recorded at park time adds nothing. An outside delete is caught by the snapshot together with `is_dir`.
  - Test: `layout_only_worktree_comes_back` (real temp dir).
- **M2 (a delete left closed panes parked):**
  - New `UndoState::forget_worktree(wt) -> Vec<SessionId>` drops that worktree's stack items, parks in flight and unparks in flight.
  - The delete flow (`dialogs_flow.rs`, where it starts stopping the worktree's sessions) adds those ids, deduplicated, to the ids `stop_worktree_sessions` kills. The flag is checked inline. The parked sessions are therefore stopped before git deletes, and a refused kill blocks the delete.
  - `WorkspaceCore::undo_forget_worktree(path)` (flag-checked, kills through `stop_session`) is there for other callers.
  - Test: `worktree_delete_never_parks` now closes a pane first, then deletes. It asserts that pane is killed, that nothing else was parked, and that the stack is empty.
- **M3 (two undos restored panes in the wrong order):**
  - `Closed::Pane` gained `pane: PaneId`, its old id.
  - `finish_unpark` passes an `alloc` that hands back the old ids in leaf order for both pane and tab items, wherever they are free. `alloc_pane` never reuses ids. Otherwise it allocates fresh ones.
  - Tests: `undo_twice_restores_split_order` (a|b|c: close c, close b, undo twice; the tree is equal, ids and ratios included) and `undo_restores_tab_closed_down_to_last_pane`.

### Lower-priority items
- **L1:** ⇧⌘T while a park is still on its way sets `want_undo`, and the undo runs once the parks answer. Test: `undo_while_parking_waits_for_the_park`.
- **L2:** labels are captured per session in `try_park` and kept on `Parking`.
- **L3:** when `restore` returns `None`, each session that came back gets a fresh tab. A comment says this is unreachable, since a `WorktreeTabs` always has a group.
- **L4 (gpui):**
  - `band.rs` `close_band_keeps_its_target_when_tabs_shift` asserts `parks == [id]` and no kills.
  - New `flows.rs` `close_pane_then_cmd_shift_t_brings_it_back`: close, then real ⇧⌘T keys; the pane is back with the same session, parked once and never killed.
- **L5 (missing coverage):**
  - `eviction_past_the_session_cap_kills`: 9 two-pane tabs; the oldest tab's 2 sessions are killed and 8 items remain.
  - `unpark_error_keeps_the_item`: a wrapper backend makes unpark time out; the message reads "could not reopen …", the item stays, and a later ⇧⌘T reopens it.
  - `partial_tab_unpark_restores_what_came_back`.

### Info item: close-band copy
- `Dialog::Close` gained `undo_secs: u32`, set from the new `WorkspaceCore::undo_window_secs()`, which returns 0 when the flag is off. egui only matches with `..`, so it needs no edit.
- New `dialogs::close_copy(tab, agents, undo_secs) -> CloseCopy { message, hint, label }`.
  - Undo off: today's copy ("… will be stopped." / "enter stops and closes" / "stop & close tab").
  - Undo on: "N agent(s) running here. Closes it. ⇧⌘T within 30s to reopen." / "esc cancels · enter closes" / "close tab".
- gpui `band/close.rs` uses `close_copy`. Tests: `close_band_says_closes_with_undo_on` and extra asserts in `dialogs.rs`.
- **Deviation:** the new `Dialog::Close` field is outside the listed scaffold append points. I added it because the band only receives the `Dialog`. Its constructors are in `tabs_ops.rs` (3) and the gpui `band/mod.rs` test.

### Gate
- `cargo test -p twenty2nd-core undo`: 33 passed.
- Main gate:
  - fmt ok; all 3 clippy runs clean. The first clippy run failed on `notify.rs` with an unknown `banner` field, which was stale shared-target state; touching notify fixed it.
  - `cargo test --workspace --no-fail-fast`: 85 results, 2085 passed, 1 failed. The failure was the agent `live` flake `fake_claude_running_then_waiting`, which passed on the rerun.
  - Light scheme: 423 passed. `check-standalone` ok.
- GPUI gate: fmt and clippy clean; the tests result is listed below.
- GPUI gate (before the second merge): 24 results, 366 passed, 0 failed.
- Commit `6a2e5d4` core: undo close fix round 1.
- **Second merge of gpui-port (head f3e2a61, which brings in R6 and S8):** no conflicts, since R5 never edited `core.rs`. `on_new_epoch` keeps R6's order: `undo_on_new_epoch()` runs before the rebuild and the reconcile.
- Gate after the second merge:
  - fmt ok; all 3 clippy runs clean.
  - Workspace tests: 86 results, 2105 passed, 0 failed.
  - Light scheme: 423 passed. `check-standalone` ok.
  - GPUI gate: fmt and clippy clean; 24 results, 366 passed, 0 failed.

## Fix round 2

Before this round I merged gpui-port, which now includes S7 and the R6 follow-up. There were no conflicts.

1. **⇧⌘T while a close is still parking (L1, now complete).**
   - What changed: `undo_close` now checks whether a park is still on its way before it pops anything from the stack. If one is, it sets `want_undo` and returns. The undo then runs from `poll_undo` once the park answers, so the newest close is reopened rather than an older item already on the stack. The comment is updated to match.
   - New test `undo_prefers_the_close_still_parking`: split into a | b | c and close c, which parks and goes on the stack. Close b and press ⇧⌘T at once. b comes back, and c stays on the stack.
2. **Close band copy.** With Undo Close on, the band now says "Closes the tab." or "Closes the pane." instead of "Closes it.", depending on what is being closed. The asserts in `dialogs.rs` cover both wordings.

### Gate
- fmt ok; all 3 clippy runs clean.
- `cargo test --workspace --no-fail-fast`: 77 test-binary result lines, 2126 passed, 0 failed.
- The 9 doctest targets failed the first time with "can't find crate". That was the shared target directory changing underneath the build, not this code. `cargo test --workspace --doc` then passed on its own: 13 result lines, all ok.
- An earlier run of the gate failed in every target with missing rlibs, also from that shared directory churn. It was rerun.
- Light scheme: 423 passed. `check-standalone`: ok.
- GPUI gate: fmt ok, clippy clean, 24 result lines, 366 passed, 0 failed.
