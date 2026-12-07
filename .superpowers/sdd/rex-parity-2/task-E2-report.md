# Task E2 report: Mute Tab / Mark as Unread (survey item 28)

Branch `rx-e2` (worktree `D:/bai tap/22nd-rx-e2`). gpui-port was merged in mid-task as the controller asked (no rebase).

## Commits
- `e3a829c` wip: E2 mute tab / mark as unread (core, notify). Core, notify and tests, committed before the merge.
- `a52bdab` Merge gpui-port into rx-e2 (E3, E4, E5, E7, F4). Conflicts resolved as instructed. Also in this commit: the E2 ids in `keybindings::IDS` and its golden list, `PALETTE_ONLY` (commands.rs tests), the `flows.rs` `matches!` guard, the gpui `actions!`/`command_table!` rows, a muted session's held phase (E7/G10) dropped, and the ProgramTrack epoch-reset fix (below).
- `dde8791` gpui: a muted tab's capsule shows a small struck bell before its title.

## What and why
- **Commands.** `Command::MuteTab` and `Command::MarkTabUnread` are appended after `ReloadKeybindings` in the enum, `GPUI_ONLY` and `PALETTE` ("Mute tab", "Mark tab as unread"). Both are palette-only, with no chord and no hint on either platform. They are gated by `Features::program_status`, so egui never runs them (test `egui_never_mutes_or_marks`). Keybinding ids are `mute_tab` and `mark_tab_unread`. Neither command closes CHANGES.
- **Palette label shows the state.** The palette had no dynamic labels, so I added `RowsOptions::relabel`. While the focused tab is muted, `rows_options` relabels MuteTab as "Unmute tab" (`commands::UNMUTE_TAB`).
- **How mute works.**
  - The muted set is `ProgramTrack::muted: HashSet<SessionId>`.
  - A tab counts as muted while any of its panes is muted. `sync_muted` runs every `notify_tick`. It widens the set to every session of such a tab, so a pane split into a muted tab is muted too, and it drops sessions that are in no tab. It then hands the set to the glue (`NotifyGlue::set_silenced`, which copies only on change) and on to `Policy::set_silenced`.
  - In the policy, `verdict` returns Drop for a silenced session. That covers detector Waiting and Done, the bell, phases and the E7 held-phase release in `poll`. `notice()` returns nothing for one.
  - The result: no banner, no sound, no unread dot, and no debounce spent, so the first change after unmute is announced. `set_silenced` also drops a held WAIT or held phase at once, so unmuting never releases a late one.
  - `phase_counts` leaves muted sessions out, so they leave the Dock badge. Pane status, `attention`, the tab mark and Activity are unchanged.
  - Keep-awake is not affected.
- **Epoch: I chose clearing, not remapping.** Mute is in memory only and cleared in `on_new_epoch`, so a rebuilt layout comes back unmuted. Two related fixes:
  - `poll_program`'s lazy ProgramTrack epoch reset now carries `muted` over. Otherwise a tab muted before the first program poll was silently unmuted; a test caught this.
  - An undo-closed tab also comes back unmuted, because it has new sessions.
- **Mark as Unread.**
  - **Which pane:** among the focused tab's panes with a *seen* Done, the one that went Idle last (by `ProgramTrack::since`). On a tie, the focused pane wins.
  - **With a program report:** the pane leaves `done_seen` and enters `unread_hold`.
  - **Detector only:** `StatusTracker::mark_unread` handles it. The tracker gained `seen` and `hold` flags; egui never sets `hold`, so its path is unchanged.
  - **Rule:** the Done stays Done while the pane is watched. The first update where it is not watched ends the hold. That can be another pane, tab or worktree, or the window losing focus. The next watch then sees it as usual.
  - **Error:** an Error is never latched as seen in this app, so there is nothing to mark.
- **Mute mark.** The Lucide subset has no bell-off icon, so the mark is `Icon::BellDot` at 9 pt in `faint`, struck through with `line_through`, placed before the title. The title is fitted to the room left after the mark (`MUTE_W`). Its look needs a Mac hand check.

## Tests (red → green)
- notify `policy.rs`: `silenced_session_announces_nothing_and_keeps_its_track` (was red: no `set_silenced`) and `muting_drops_a_held_phase`.
- core glue `notify.rs`: `silenced_sessions_get_no_banner_sound_or_unread`, covering phase, notice, detector, bell, sound and unread, with the other session still told.
- core `workspace/tests/program.rs`, `mod mute_unread`, 7 tests:
  - `muted_tab_is_not_told_and_not_in_the_badge_but_keeps_its_status` covers the badge count through `phase_counts`.
  - `mute_follows_the_tab_and_is_forgotten_on_a_new_epoch`
  - `palette_label_shows_the_mute_state`
  - `egui_never_mutes_or_marks`
  - `mark_unread_relatches_the_done_until_focus_leaves_and_returns`
  - `mark_unread_takes_the_latest_seen_done_only`
  - `mark_unread_relatches_a_detector_done`
- The first run was red: 3 mute tests failed on the epoch-reset bug, then went green after the fix.
- core `pane_status.rs`: `mark_unread_relatches_a_seen_done_until_focus_leaves_and_returns`.
- core `launcher.rs`: `relabel_replaces_a_commands_label`.
- Updated for the new commands: the commands.rs `PALETTE_ONLY` list, `keybindings` `IDS` and its golden list.

## Gate
- `cargo fmt --all -- --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings.
- `cargo test -p twenty2nd-core --no-fail-fast`: 807 passed, 8 failed. The 8 failures are the known G30 Windows set (wiring shim env, bundle paths, instance lock, login-path tool, settings and layout fixtures, pane_cwd, rebuild plan). Doc-tests ok.
- `cargo test -p twenty2nd-notify`: 66 passed.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): Finished, clean.

## Run on the Mac
- Tests:
  - `cargo test -p twenty2nd-gpui --test tab_status muted_tab_capsule_is_marked_and_keeps_its_status`
  - `--test flows no_keys_reach_ptys_from_new_chords`
  - the `keymap` unit tests
- Hand check: run "Mute tab" from the palette. The capsule shows a small struck bell before its title that reads as "muted"; the status mark stays; the palette then says "Unmute tab"; a Blocked agent in that tab gives no banner and no Dock badge.
- Hand check: run "Mark tab as unread" on a tab whose Done you've seen. The Done mark returns and stays until you leave the tab and come back.

## Fix round 1

### Commits
- `48de5d5`: merge of gpui-port 978b175 (E6 CopyDebugInfo, E1), no rebase. The order is now `…, ReloadKeybindings, CopyDebugInfo, MuteTab, MarkTabUnread`. It applies in these places:
  - the enum, `GPUI_ONLY`, `PALETTE` and the gpui `actions!`/`command_table!`;
  - `IDS` and its golden list;
  - `PALETTE_ONLY` (now 6) and the flows `matches!`.
  Every arm from both sides was kept. E2 adds no setting, so `diagnostics.rs` is unchanged.
- `e7ffbeb`: fixes M1, M2, M3 and M5.

### What changed
- **M1:** `poll_spawns` (`spawn.rs`) moves a muted placeholder id to the real session id. Test `mute_moves_from_the_placeholder_to_the_real_session` was red before the change and is green now.
- **M2:** mute belongs to the tab. `WorkspaceCore::mute_takes_tab(ids)` sets each moved session to its destination tab's state, judged from the tab's other panes, and the session carries none of its own. A tab made only of those sessions (a tab reopened whole) comes back unmuted.
  - The one pane move the app has today is Undo Close reopening a pane. It calls this hook after attaching. Any future pane move must call it too, as the program.rs module doc says.
  - Tests:
    - `a_moved_pane_takes_the_destination_tabs_mute` moves a pane in the layout tree directly. Out of the muted tab into the unmuted one, the pane is unmuted, the destination stays unmuted and the source stays muted. Moved back, it is muted again.
    - `a_reopened_pane_takes_its_tabs_mute_now` runs through Undo Close in both directions.
  - Both tests were green before the hook. The ticks between close and undo already drop the parked id. The hook covers a restore that happens with no tick in between.
- **M3:** `NotifyGlue::set_silenced` now removes every session it mutes or unmutes from `owed`. `tick_phases` no longer marks a silenced session as owed. Test `unmute_owes_nothing_seen_while_muted` was red (a late Blocked banner after unmute and a focus move) and is green now.
- **M5:**
  - `mark_unread_takes_the_latest_seen_done_only` now uses three panes. The two Dones are in unfocused panes, so the focused-pane tie-break cannot decide. They are seen in the order `b`, then `a`, which is against leaf order, so only the time ordering picks `a`.
  - New test `closing_a_muted_tab_forgets_its_mute`.

### Gate
- fmt is clean at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished.
- core: 824 passed, 8 failed. These are the same 8 known G30 Windows failures as before.
- notify: 66 passed.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`): Finished, clean.

### Run on the Mac (addition)
- **M4, the mute glyph:** check the struck-through `BellDot` at 9 pt in `faint` before the title. If it does not read as "muted", use the fallback.
- **Fallback:** add Lucide `bell-off` to the icon subset, in four steps:
  1. Add a row such as `BellOff = '<code point from lucide-static 1.73.0 font/codepoints.json>', "bell-off", "muted tab";` to `crates/design/src/icons.rs`.
  2. Rerun the documented `pyftsubset` with that extra code point, then `scripts/patch-lucide-m.py`, and replace `lucide-22nd.ttf`. `tests/icons.rs` checks that the font matches the table.
  3. In `tab_bar.rs` `mute_mark`, draw `Icon::BellOff` without `line_through`.
  4. Run the tab_status test again and look at the capsule.
