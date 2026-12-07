# Task E2 review: Mute Tab / Mark as Unread (rx-e2: e3a829c, a52bdab, dde8791)

Reviewed: `git diff 7946017...rx-e2` (17 files, +747/-29). The merge base is 7946017 itself, so this diff is the
whole delta gpui-port would take. I checked it against `common.md`, survey item 28 and `task-E2-report.md`. app-gpui
was read, not run. I did not run cargo; the author's gate lines are taken as reported.

## Critical

None.

## Important

None.

## Minor

1. **A mute set on a tab whose panes are still placeholders is lost when the shell lands**
   (`crates/core/src/workspace/program.rs:325`, `:342`; `crates/core/src/workspace/spawn.rs:230`).
   - How it happens: `toggle_mute_tab` stores the leaf ids, which can be provisional (`>= PROVISIONAL_BASE`) while the
     spawn is queued or running. `replace_session(placeholder, id)` swaps the leaf to the real id. On the next tick,
     `sync_muted` finds no muted id in the tab and drops it.
   - Scenario: at launch, with restored tabs still spawning on a cold daemon, the user runs "Mute tab" on a one-pane tab.
     When its shell comes up, the struck bell disappears and its agent's Blocked banners come back.
   - Fix: where `replace_session` returns true in `spawn.rs`, run `if self.program.muted.remove(&placeholder) { self.program.muted.insert(id); }`.

2. **A pane moved into another tab carries its mute and silences that whole tab** (`program.rs:342-350`).
   - How it happens: `sync_muted` treats a tab as muted while any leaf is muted, then widens the set to every leaf.
   - Scenario: the user drags a pane out of muted tab A and drops it on an edge of unmuted tab B (tab DnD edge split).
     Tab B's other agents, which the user never muted, stop giving banners, sounds and badge counts. The only sign is
     the small struck bell on B's capsule.
   - Fix: decide the rule and pin it with a test. Either keep it and say so in the report and gpui-parity, or have the
     DnD move drop the moved session from `program.muted` when the destination tab is not muted.

3. **A Blocked seen while muted can still be announced after unmuting** (`crates/core/src/notify.rs:676`, `:659`, `:791`).
   - How it happens: in `tick_phases`, a silenced phase comes back empty from `observe`. If the pane is watched, it
     still enters `owed`. `set_silenced` clears the policy's held WAIT and held phase, but not the glue's `owed`.
   - Scenario: the user is watching pane P in a muted tab, and P reports Blocked. The user runs "Unmute tab" while still
     on P, then switches tab. The retry fires a "needs input" banner and sound for the Blocked they just saw. This
     contradicts the report's "unmuting never releases a late one". If P was not watched, the same Blocked is never
     announced, so behaviour depends on where the user was looking.
   - Fix: in `NotifyGlue::set_silenced`, also run `self.owed.retain(|id| !sessions.contains(id));`.

4. **The mute mark reuses the WAIT/Notifications glyph** (`crates/app-gpui/src/shell/tab_bar.rs:657-662`).
   - What it is: `Icon::BellDot` is the design's "agent WAIT" icon and the Notifications page icon.
   - Scenario: at 9 pt in `faint`, if the 1 px `line_through` does not read clearly over the glyph (it is drawn at the
     icon font's strikeout metric, which may not cross the bell), a muted tab shows a "bell with a dot", the symbol for
     "something wants you". That is the opposite of muted.
   - Fix: if the Mac hand check finds the strike illegible, add Lucide `bell-off` to the bundled subset and use it
     without the strike.

5. **Test gaps** (`crates/core/src/workspace/tests/program.rs:1034-1046`, `mod mute_unread`).
   - `mark_unread_takes_the_latest_seen_done_only`: `b` is both the latest seen and the focused pane when the command
     runs, so the tie-break ("focused wins") alone would pass it. The ordering by `since` is not actually pinned.
     - Fix: `FocusPrevPane` to `a` before `MarkTabUnread`, then expect `b` (latest) marked and `a` still Idle.
   - Untested paths: pruning of `program.muted` when the muted tab closes (memory), and the placeholder case and
     moved-pane case above.
     - Fix: one test closes the muted tab and asserts `program.muted.is_empty()` after a tick.

## Checked and fine

- **Mute completeness.**
  - `verdict` returns `Drop` for a silenced id before the kind, switch and matrix checks. That covers:
    - detector Waiting, on both `observe` and `poll`;
    - Done of a run, Bell, every phase;
    - the E7 held-phase release in `poll`: `verdict` sees the silenced id and the phase is cleared on Drop.
  - `notice()` checks `silenced` before `osc_notify`, so OSC 9/777 with `All` is dropped too.
  - Unread is only inserted in `fire`/`notice`, after those checks, so a muted session gets no sidebar dot.
  - Sounds come only from notifications that were released, so a muted session plays none.
  - The Dock badge (`app_icon.rs:202`, `phase_counts`) skips muted ids.
  - `set_silenced` clears the held WAIT and held phase, and `next_deadline` has nothing left for them.
  - Order in `tick`: `notify_tick` runs `sync_muted` first, then the phases, then `poll_program`'s notices. A mute run
    between ticks therefore covers that tick's notices.
  - Unread from before muting: to mute, the user must select the tab's worktree, and `focus_worktree` already cleared it.
- **egui inert.**
  - `MuteTab`/`MarkTabUnread` are behind `program_status` (`features.rs:78`); `run_inner` returns early when not
    enabled, and `egui_never_mutes_or_marks` checks this.
  - On the shared notify path, `sync_muted` skips the widening when the set is empty, and `set_silenced` compares
    before copying. That is a no-op under `Features::NONE`.
  - `StatusTracker`'s `hold` is never set in egui, so `if !t.hold { t.done = false }` and `focused && !t.hold` reduce to
    the old code. `seen` is write-only for egui.
  - No file under `crates/app` changed.
- **Lifecycle.**
  - `on_new_epoch` clears `program.muted`, and the policy follows on the next `sync_muted`.
  - The lazy ProgramTrack reset in `poll_program` now carries `muted`, which is the fix for a first poll unmuting.
  - Closed tabs' ids drop out in `sync_muted`. `unread_hold` and `done_seen` are pruned on every status update.
- **Mark as Unread.**
  - Program path: `unread_hold` survives only while `focused == id` (window focus included) and the view is still
    Done. Once the pane is unwatched it is not re-added to `done_seen`, so it stays Done until the next watch.
  - Detector path: the hold is cleared by the first unfocused `update`.
  - Neither can stick: a new run clears both the hold and `seen`.
  - CHANGES open makes `focused_session_now` None, so the hold ends and the Done stays unseen, which is correct.
  - Error: never latched seen, so there is nothing to mark (report).
- **`relabel`.** Only `rows_options` sets it, behind `full_palette`; egui gets `RowsOptions::default()`. It only
  rewrites the `Target::Command(MuteTab)` row, and fuzzy matching runs on the new label.
- **Rules.**
  - Commands, `GPUI_ONLY`, `PALETTE`, `IDS` and the IDS golden list are appended at the end.
  - The hints and `chord_for` arms are exhaustive and return none.
  - `PALETTE_ONLY` and the `flows.rs` `matches!` guard both list the two commands.
  - The gpui `actions!` and `command_table!` rows are added.
  - No proto change and no settings key.
  - `tab_status` only reads `core.tab_muted`, so there is no view or entity access inside the core.
- **Capsule layout.** The title box is `flex().items_center()`, so the mark sits inline. The title is fitted to
  `width - MUTE_W`, clamped at 0.
- **Merge `a52bdab`.** The merge base is 7946017. Every removed line in the delta is an intended E2 edit:
  - the hint/chord arms widened;
  - `PALETTE_ONLY` 3 → 5;
  - the Commands section rebuilt with relabel;
  - tracker latch, `done_seen` retain, `phase_counts`.

  None of E3, E4, E5, E7 or F4 is dropped or duplicated.

## Verdict

**Ready to merge.** There are no Critical or Important findings. Minors 1 and 3 are one-line fixes, worth folding in
before the Mac pass.
