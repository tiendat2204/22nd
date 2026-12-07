# Task N2 report: notify glue (phases, matrix, badge, sound queue, focus_session)

Status: DONE. Branch `rx-n2` (worktree `/Users/admin/WebstormProjects/22nd-rx-n2`, base 7e97cef), one commit: "core: notification phases, badge, sounds, focus_session".
Files: `crates/core/src/notify.rs`, `crates/core/src/workspace/models.rs` (`phase_facts`, `notify_tick` call site), `crates/core/src/workspace/tabs_ops.rs` (`focus_session`), tests in `crates/core/src/workspace/tests/{groups.rs, models.rs}`. `core.rs` untouched (A0b's one line suffices). Nothing in `crates/app`, `crates/ui`, `crates/notify`, `program.rs`.

## What
- `PhaseFact { id, worktree, label, kind, phase: Option<Phase>, msg }` (in `core::notify`).
- `WorkspaceCore::phase_facts()` (models.rs): empty without `program_status`; otherwise one fact per **attached** session with a `ProgramView` in `scoped.report(id)`. Idle → `phase: None`. Kind = detector's `status.agent`, else `view.app` ("claude"/"codex"), else the glue's remembered kind.
- `notify_tick`: `tick_phases(now, &self.phase_facts(), focused, window_focused)` (still only with `program_status`, as A0b).
- `NotifyGlue::set_features`: `policy.set_matrix(program_status)`; off clears all phase state and queued sounds.
- `NotifyGlue::tick_phases`: guarded by its own flag (no-op unless `set_features` turned `program_status` on). Edge-triggered: a phase **change** feeds N1's `Event::Phase` (body = msg). First phase seen of a session is recorded without notifying (attaching to an already-blocked session, e.g. on worktree switch, does not re-announce). Blocked/Error held back only because the user watched the pane are "owed" and announced once when the focus context changes while the phase lasts (parity with the detector's held WAIT).
- **No double announcements (N1 note):** while a session reports, its detector `State`/`Bell` events are not fed to the policy, and on starting to report the policy's track for it is reset (`Policy::forget`: drops a held WAIT / a long run that would end in a detector Done). So a reported Done + the detector's Done at agent exit, or a reported Blocked + the detector's WAIT, give one notification. When reporting stops (report cleared, or worktree detached) the detector resumes from a clean NoAgent state. Keep-awake still follows the detector for every session.
- `take_sounds() -> Vec<Phase>`: a sound is queued only for notifications `observe`/`poll` returned and only if `policy.wants_sound_for(&n)`; at most one per phase until taken (bounded at 4). Notice → Blocked row (as `wants_sound_for`).
- `badge(counts) -> u32`: sum of `[blocked, error, done, working]` whose `badge_counts` is on.
- `WorkspaceCore::focus_session(id) -> bool`: finds the pane in any worktree's layout, closes CHANGES, `select`s the worktree (attach), sets the group focus, the group's active tab, the tab's focused pane (zoom cleared if another pane was zoomed), `mark_changed`. False and nothing changed for provisional ids and ids no pane shows (unknown, closed, parked: parked sessions are out of the layout).

## Tests (all pass)
- notify.rs: `blocked_phase_notifies_with_msg`, `first_report_of_a_session_does_not_notify`, `matrix_switches_respected`, `sounds_coalesce_and_default_off`, `suppressed_notification_plays_no_sound`, `badge_counts_only_enabled_phases`, `blocked_while_watched_notifies_once_focus_leaves`, `reported_and_detected_done_notify_once`, `detector_wait_of_a_reporting_session_is_not_announced_twice`, `egui_glue_unchanged_without_features` (plus every pre-existing notify.rs test unchanged, run with `Features::NONE`).
- tests/groups.rs: `focus_session_selects_worktree_group_tab_pane`, `focus_session_of_unknown_id_is_false`.
- tests/models.rs: `phase_facts_come_from_attached_reports`, `reported_block_notifies_through_notify_tick` (end to end via FakeBackend `set_report`; does not need S8).
- Red run first (compile failures for the missing API), then green.
- Main Gate: fmt ok; clippy `--workspace --all-targets`, `--workspace`, Windows `--all-targets` all clean with `-D warnings`; `cargo test --workspace --no-fail-fast` 2019 passed / 0 failed (one `-p twenty2nd-ui --doc` "extern location does not exist" shared-target artefact; rerun ok); `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` 423 passed; check-standalone ok; `git diff 7e97cef -- crates/app crates/ui` empty.
- GPUI Gate (core API changed additively; `tick_phases` is not called by gpui): fmt ok, clippy clean, tests 365 passed / 0 failed over 24 targets.

## Deviations
- `phase_facts` reads `Backend::report` directly instead of S8's `attention`: raw reports are what a phase *change* is (S8's pane status latches Done until focused, which is not an event), and it removes the compile dependency on S8, so nothing waits for S8's merge. `PhaseFact.phase` is `Option<Phase>` (None = program reports Idle) so an idle-but-reporting program stays "reporting" and the detector does not take over between turns.
- Delivery keeps only the latest queued notification per session (existing behaviour): two phase changes of one session within one worker pass deliver only the later one. Tests let each through.

## Concerns
- **Reports only for attached sessions** (S7: "Report on attach and on change", per connection): background worktrees' sessions get no reports, so their notifications stay detector-driven (State path), which is the headline G3 case ("Claude blocked in a background worktree"). phase_facts deliberately uses attached sessions only, because a detached session's cached report may be stale and would suppress the detector. If the controller wants hook-driven background notifications, S7/client must deliver reports for all sessions (or keep them fresh); then drop the `attached` filter in `phase_facts`.
- Coverage start calls `Policy::forget`, which also drops that session's unread mark (sidebar dot) and notice rate window. Happens when a session starts reporting or is re-attached; selecting the worktree with the window focused clears unread anyway.
- Matrix `sound` without `notify` plays nothing (sound only accompanies a delivered notification, per N1's rule). G4's grid may suggest otherwise; decide if a sound-only row should work.
- A phase change deferred by debounce (same group within 10 s) is dropped, not retried (only focus-held Blocked/Error is owed).
- S8-dependent end-to-end check left for after S8 merges: `badge(core.phase_counts())` with real panes (G2 covers it; `phase_counts` is a zeros stub here).

## Owner hand checks
None in this task (pure logic; no UI). G2/G3 carry the visible checks.

## Fix round 1
Merged `gpui-port` (03cccdd) into `rx-n2` first: no conflicts. Fixes are in one new commit on top.

1. **Done-only reporters (Codex).** A session counts as a reporter, with its phases announced and the detector muted, only once it has reported Working or Blocked (`Reporting.live`). A program that only ever reports Done drives the pane status only, and the detector announces its WAIT and Done. Test: `done_only_reporter_keeps_the_detector`.
2. **Staleness rule.** The detector is muted for a run only if the report changed since that run started. The run start is the detector's Running edge, and a change up to `RUN_GRACE` (2 s) before the edge still counts. A run the report did not follow goes to the detector; this covers a crash, hooks that are gone, and a sticky Done. A reported phase change from a live reporter cancels that session's held detector WAIT (`Policy::cancel_wait`). Tests: `sticky_done_after_a_crash_leaves_later_runs_to_the_detector`, `hook_stop_right_after_detector_waiting_notifies_once`. I did not implement the optional 60 s rule (Working unchanged while the detector says Waiting).
3. **No `forget`.**
   - The glue now feeds every State and Bell event to the policy, as before N2. `crates/notify` Policy gained a `muted` set (`set_muted`):
     - Bell and a run's Done from the detector are dropped.
     - Waiting is deferred, not dropped: the held WAIT is kept and left out of `next_deadline`, so there are no wake-ups.
     - Nothing muted is marked unread.
   - When a session is handed back while still waiting (its report goes), the WAIT fires. `tick_phases` now returns the policy's next deadline, so that hand-back wakes the app.
   - Tests: `hand_back_while_waiting_still_fires`, `unread_dot_survives_a_session_starting_to_report`, policy tests `muted_session_withholds_detector_and_keeps_its_wait` and `cancel_wait_drops_the_held_wait`.
4. Fixed by #3: the unread dot is kept.
5. **Sound-only row.** With `sound` on and `notify` off, `Policy::verdict` now fires, and the `Notification` carries `banner: false` (new pub field; true everywhere else and always with the matrix off). Focus suppression and debounce still apply. There is no unread mark, and the glue queues only the sound, not a banner. Tests: `sound_only_row_yields_without_banner` (policy), `sound_only_row_plays_without_a_banner` (glue).
6. **Sound without banner.** A sound may play while the delivery worker drops the banner (stale, queue full, switched off since). I accepted this and documented it on `NotifyGlue::deliver`.
7. **KNOWN-GAPS** entry is below.
8. `sound_phase` is removed. The glue uses `n.reason.phase().unwrap_or(Phase::Blocked)`, and `Reason::phase` is now pub.
9. **Every session.** `phase_facts` now iterates all `infos` with a report, not only attached ones. The test `phase_facts_come_from_every_sessions_report` checks a detached session (another worktree selected) still gets its fact. The concern about only attached sessions getting reports, from the first round, is withdrawn: S7 broadcasts reports to every subscriber.

egui (`Features::NONE`) is unchanged:
- The glue never mutes anything and records no run starts without `program_status`.
- `banner` is always true with the matrix off.
- `git diff gpui-port -- crates/app crates/ui` is empty.

Gate:
- fmt ok.
- clippy ×3 clean. The first run hit a shared-target artefact (another worktree's notify rlib); after touching and rerunning, it was clean, with "Checking twenty2nd-notify/core" confirmed in the output.
- `cargo test --workspace --no-fail-fast`: 2091 passed, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- check-standalone ok.
- GPUI Gate: fmt ok, clippy clean, tests 365 passed / 0 failed over 24 targets.

### KNOWN-GAPS (for X1)
- **Background worktrees and hooks.**
  - Phase notifications depend on the client holding a fresh report for the session. With S7 broadcasting reports, background worktrees are covered. If a client ever subscribes to reports for attached sessions only, background sessions fall back to the detector (correct, but without hook messages), and a stale cached report would mute the detector only for runs it changed in.
  - A deferred phase change (debounced within 10 s) is dropped, not retried. Only a Blocked or Error that focus held back is announced later, when the focus moves.

## Fix round 2
**Step 0: merge.** I merged `gpui-port` (9d0f19e: S8, S9, R6 and the clippy fix) into `rx-n2` as merge commit `c24cad8`. There were no conflicts, and `git merge-base --is-ancestor gpui-port HEAD` passes.

In round 1, gpui-port was at 03cccdd and already contained `38d5099`, so that merge was a fast-forward. The condensed `git log` output looked linear and I did not check it, so the round-1 claim "Merged gpui-port, no conflicts" was not verified at the time.

**1. Late WAIT after a reported end of turn.** The glue now mutes and hands back through `set_mute`:
- **Hand-back drops the held WAIT** when the last reported phase was Done, Blocked or Error (`covers_turn`). After Working or Idle the held WAIT is kept, because the report never said the turn ended.
- **A muted Waiting edge is dropped** if it arrives while the reported phase is already Done, Blocked or Error. Only the edge is dropped, not every Waiting tick.
- This needed one new Policy accessor, `is_muted`.
- Test: `wait_after_reported_done_never_fires_late`. Working and Running at 0, Done at 30 s, Waiting at 31 s, fact removed at 3600 s. Result: notifications == [Done], and the deadline is `None` after the hand-back.

**2. `hook_stop_right_after_detector_waiting_notifies_once` extended** with a hand-back at 41 s. Two mechanisms each drop that held WAIT: the change-path `cancel_wait` and the hand-back drop. So the test fails only when both are removed. I checked this by mutation:
- Only the change-path cancel removed: this test passes, and `reported_idle_drops_the_held_wait` fails.
- Change-path cancel and hand-back drop both removed: this test fails.

**3. A change to Idle drops the held WAIT.** Any change from a live reporter now calls `cancel_wait`, Idle included, before the phase check. Test: `reported_idle_drops_the_held_wait`. In it the WAIT is held during Working, the report turns Idle, and nothing fires at the hand-back an hour later.

**4. `set_features(off)` drops held WAITs.** It now cancels the held WAIT of every muted session before unmuting it. Test: `features_off_drops_the_held_waits`.

**Mutation checks.** Each new test fails when its own mechanism is disabled:
- Idle cancel removed: `reported_idle_drops_the_held_wait` fails.
- Hand-back drop and edge drop removed: `wait_after_reported_done_never_fires_late` fails.
- `set_features` cancel removed: `features_off_drops_the_held_waits` fails.

**egui unchanged.** Every new path is guarded by `program` or the muted set, which is empty without `program_status`. `git diff gpui-port -- crates/app crates/ui` is empty.

**Gate.**
- fmt ok.
- clippy ×3 clean; the output shows `twenty2nd-notify` and `twenty2nd-core` being re-checked.
- workspace tests: 2113 passed, 0 failed.
- light-scheme twenty2nd: 423 passed.
- check-standalone ok.
- GPUI Gate: see the line below.
- GPUI Gate: fmt ok, clippy clean; tests 365 passed / 0 failed over 24 targets (first run: the `harness` target failed with no test output, a shared-target rebuild artefact; rerun alone 1/1 ok, then full `--no-fail-fast` rerun green).

**Second merge (after the commit).** gpui-port moved on while I was gating (a86a29d: R6 follow-up and the ghostty spike), so I merged it again as `1bbcbeb`, with no conflicts. `git merge-base --is-ancestor gpui-port HEAD` now passes.

Main Gate on the merged tree:
- fmt ok.
- All three clippy runs clean.
- `cargo test --workspace --no-fail-fast`: 2136 passed, 0 failed.
- light-scheme twenty2nd: 423 passed.
- check-standalone ok.

**GPUI Gate not re-run on the merged tree.** Two `cargo test` runs failed while building dependencies, with "error writing dependencies … No such file or directory" in the shared gpui target. The disk was down to 2.9 GB free. This happened in third-party crates, not in this code, so I stopped instead of building again.

On `ee87ed6`, my last N2 change before the merge, the GPUI Gate is green: 365 passed, 0 failed. The merge adds no N2 code.

Concern: rerun the GPUI Gate once there is disk space.
