# Task S8 report: core program status (reports → pane status, attention, cwd)

Worktree `/Users/admin/WebstormProjects/22nd-rx-s8`, branch `rx-s8`, base 7e97cef. Commit: `fe6fca4` (`core: pane status from program reports`).

## What was done

- **`workspace/program.rs`** (S8's file):
  - `ProgramTrack` (private fields): the latest `ProgramView` per live session, the set of sessions whose reported Done was seen, and each session's `(status, since)` on the run clock.
  - `poll_program(now)`: returns at once unless `features.program_status` (the tick call site also admits `osc_notices`, which is N3's). Reads `scoped.report(id)` for every session in `infos` (see deviation 1). Keeps each `ProgramView`; stores the OSC 7 cwd in `layout.pane_cwd[pane]` for the pane showing that session (empty cwd ignored); prunes `pane_cwd` to the live leaf ids of every worktree's tabs. `mark_changed` only when an entry was added, changed or removed.
  - `apply_program_statuses(&mut next, focused, now)` (new `pub(crate)`): flag-checked first thing. A session with a view takes its status from it: Blocked → `Waiting`, Error → `Error`, Working → `Running`, Done → `Done` latched until the pane is watched (then `Idle` until the program reports another state; Done reported while watched is `Idle` at once, as the detector's "finished while focused"), Idle → `Idle`. Without a view, the detector's status stands. Then stamps `since` whenever a session's status changes.
  - `Attention { status, kind, msg, title, progress, since }` and `WorkspaceCore::attention(id)`: `None` without a status (or `PaneStatus::None`). `kind` only while the view is Blocked; `progress` only for Working / Blocked; view fields only with `program_status`. `since` from the program track when it matches the current status, else `run_since`.
  - `phase_counts()` body: `[Waiting, Error, Done, Running]` counted over `pane_statuses` (Done is the latched, unseen one). `status_counts` / `StatusCounts` untouched.
- **`workspace/core.rs`**: one call in `update_pane_statuses`, after the detector pass and before `run_since`: `if self.features.program_status { self.apply_program_statuses(&mut next, focused, now); }`. With the flag off (egui) the function is byte-for-byte the old behaviour.
- **`workspace/tests/mod.rs`**: `mod program;`.
- **`crates/term/src/program.rs` `Records::view`** (controller design note from the S1 review; see deviation 2): the root record still wins, except that a descendant Blocked or Error that is more urgent than the root's state is shown instead (Blocked over an erroring root; an equally urgent root wins). Without a root: unchanged (most urgent, newest on a tie).
- `pane_status.rs` needed no change.

## Tests

- `crates/core/src/workspace/tests/program.rs` (rig + FakeBackend `set_report`): `report_overrides_detector_when_on`, `detector_used_when_off_or_no_report` (also: flag off → no cwd saved, no attention fields, phase counts from the detector), `blocked_carries_kind_and_msg` (`since` stable while the status holds), `error_status_and_urgency` (worktree mark Error > Running, Waiting > Error; `StatusCounts` still leaves Error out), `done_latches_until_focused`, `progress_passed_through`, `cwd_saved_per_pane_only_on_change`, `pane_cwd_pruned_to_live_leaves` (stray id pruned with `mark_changed`, no change when nothing to prune, closed pane's entry goes), `phase_counts_match_panes` (6 panes over two worktrees).
- Red check: with the `apply_program_statuses` call disabled, 6 of 9 fail (the 3 that pass exercise `poll_program`'s cwd path or the flag-off path).
- term: `view_prefers_root_then_urgency` extended (root idle under blocked / error descendants, error root vs error descendant, blocked descendant over error root, root wins otherwise). `cargo test -p twenty2nd-term --lib program`: 22 passed.
- Main Gate: fmt ok; clippy `--workspace --all-targets`, `--workspace`, `--workspace --target x86_64-pc-windows-msvc --all-targets` clean (`-D warnings`); `cargo test --workspace --no-fail-fast`: 85 targets, 2014 passed, 0 failed (after the documented touch-and-rerun for `twenty2nd-term --test handoff` path artefacts, and one SIGKILL of the core lib test binary at launch, a shared-target relink by a parallel worktree; `-p twenty2nd-core --lib` rerun alone: 688 passed); `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed; `check-standalone`: ok. `git diff 7e97cef -- crates/app crates/ui crates/app-gpui`: empty.
- GPUI Gate (core API grew additively): fmt ok, clippy `--all-targets -D warnings` clean, tests 365 passed / 0 failed over 23 targets (run one target at a time for disk; accounts_screen and band rerun alone because the loop printed no result line for them, then 17 and 14 passed). `crates/app-gpui/Cargo.lock` was rewritten by the build (path artefact) and restored, not committed.

## Deviations

1. **Reports are read for every session in `infos`, not only `attached`.** Only the selected worktree's sessions are attached, so reading only those would drop a blocked agent in another worktree from the Dock badge and Activity the moment you switch away. The client caches the latest report for every session it knows (it forgets on Killed / Parked / Removed and on epoch change), and `report()` returns `None` for sessions without one, so this is cheap and correct as long as the daemon sends `Report` to every client like `Info` (see concern 1).
2. **Edited `crates/term/src/program.rs` (`Records::view`), outside the brief's file list**, to apply the S1-review design note: core only receives the folded `ProgramView`, so the descendant Blocked / Error can only be surfaced in the fold itself. No other task in this batch lists that file. The S1 test asserting "root wins whenever present, even when idle" was changed accordingly.
3. TDD order: implementation and tests went in together; a red check was run afterwards by disabling the call line (above).

## Concerns

1. **S7 / daemon:** if `DaemonMsg::Report` goes only to connections attached to the session, reports of detached (other-worktree) sessions go stale in the client cache (e.g. stay Working). Then either S7 should send reports to every client (as `Info`), or core must stop trusting views of detached sessions. Please confirm with S7.
2. A report's Done shown at reattach / restart (cached Done) latches as Done until focused, even if the user saw it before the restart. Matches "latched until focused"; mention if unwanted.
3. `pane_cwd` stores whatever OSC 7 path the daemon reports (non-empty); R6 already ignores relative and missing dirs at rebuild.
4. `attention()` works with the flag off too (detector status, no report fields); egui never calls it.

## Owner hand checks

None in this task (no UI). Once G1 / G7 / N2 land: a Claude permission prompt in an unselected worktree shows Waiting there and counts in the badge; closing a pane drops its `pane_cwd` entry from `layout.json` after the save debounce.

## Fix round 1

Step 0: merged `gpui-port` (P2, S6, R-tasks) into rx-s8 (`85109bc`, no conflicts). Commit: `f841de3`.

1. **Old child Error no longer sticks** (`term/src/program.rs` `Records::view`). With a root present, a descendant Blocked still always shows over a calmer root. A descendant Error shows only when it reported after the root, compared by `(seq, touched)` because the caller's `seq` can tie. Test `old_child_error_does_not_outrank_a_newer_root`: the child's Error shows, the root's later Working wins, and the root still wins after `on_prompt` (which keeps the child's Error record); a Blocked child shows however old it is. The `view_prefers_root_then_urgency` segment was updated (an older "e" error loses to the root, a newer one shows).
2. **Title fallback:** a shown record without a title takes the root's (`r.title.or(root.title)`), covered in the same test.
4. **Done first seen counts as seen** (controller ruling). In `poll_program`, a view whose state is Done for a session that had no view on the previous poll goes straight into `done_seen`, so it shows `Idle`. That covers attach, app start and reconnect. `ProgramTrack` also remembers the daemon epoch and starts over when it changes. The trade-off is in the module doc: a Done that finished while the app was closed is not announced. Test `done_first_seen_at_attach_or_new_epoch_counts_as_seen` covers a first Done (`Idle`, not counted), a later Working→Done (`Done`, counted), and a daemon restart into epoch 2 whose sessions reuse old ids and first report Done (all `Idle`). Honest note: in the rig, the epoch gap has ticks with no views, which already makes the new Done "first seen", so this test passes with the epoch reset disabled. The reset is defensive, for ids that reappear with no gap tick. `done_latches_until_focused` and `phase_counts_match_panes` now report Working before Done.
5. **Doc note** in `program.rs`: reports are sampled once per tick, so a Done→Working→Done cycle between two ticks reads as a single Done and that run is missed.
6. **P2 `blocked_msg`** (`workspace/models.rs`) is now `attention(session).filter(Waiting).and_then(msg).filter(non-empty)` behind the `full_palette` gate, so P2's direct `backend.report()` read is gone. The `state` parameter was dropped (the Waiting check replaces it). `blocked_tab_row_shows_msg` passes unchanged: its `Features::GPUI` includes `program_status`.
3. No action (settled: N2 iterates `infos`; S7 broadcasts Report).

Gate (on f841de3):
- fmt: ok.
- clippy `--workspace` and the Windows `--all-targets` run: clean.
- **clippy `--workspace --all-targets` fails** on `crates/term/src/session/mod.rs:732` (`extend_with_drain`: `self.1.extend(self.0.seen.drain(..))`). That is S6's test code, merged in from gpui-port, so it is red on gpui-port itself. I left S6's file alone; the fix is one line (`self.1.append(&mut self.0.seen)`).
- Workspace tests: 85 targets, 2035 passed. The first run was void because another worktree wiped the shared target mid-build. On the second run, two egui timing tests failed under load (`slow_daemon_never_blocks_a_frame_on_delete`, `slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed`). They pass alone, and the full egui bin passes 423/423. egui runs with `Features::NONE`, so this round's code is not reachable there.
- Light scheme: 423 passed. check-standalone: ok.
- `crates/app`, `crates/ui` and `crates/app-gpui` are unchanged since the merge.
- GPUI Gate not rerun: no public core API changed this round (`blocked_msg` is private; `attention` is unchanged).
