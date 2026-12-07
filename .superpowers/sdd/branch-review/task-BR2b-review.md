# Review: task BR2b (G35, G36, G37), commit c3e945c on `rx-br2b`

Reviewer: read-only, Windows. Scope: `git diff rx-br1...rx-br2b` (6 files, +217 / -23): `crates/app-gpui/src/{activity_view.rs, shell/mod.rs}`,
`crates/app-gpui/tests/{activity.rs, flows.rs}`, `crates/core/src/models/activity.rs`, `crates/core/src/workspace/tests/activity.rs`.

What I ran here:
- `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`: Finished, exit 0.
- `cargo fmt --all -- --check` in the root and in `crates/app-gpui`: both clean.
- `cargo test -p twenty2nd-core activity` (target `22nd-targets/br2b`): 17 passed, 0 failed. This includes the new `running_items_carry_their_progress`.
- The gpui tests cannot run here. They are still owed on the Mac, as listed in the report.

## Checks with no finding

### G35: the SharedCore rule
`install_hooks` (`shell/mod.rs:1206-1211`) now calls `c.waker.wake()` inside the `notify` hook's `with_mut`. That is safe.
- The core's waker is the one `Shell::new` builds with `waker_in(window, cx, pump::on_wake)` (`shell/mod.rs:388`).
- `wake()` (`app-gpui/src/waker.rs:17-24`) only swaps an `AtomicBool` and calls `unbounded_send(())`. The send wakes the receiver task, which `cx.spawn_in` runs later through gpui's dispatcher (the main queue on macOS, the queue in `TestDispatcher`). It never runs the task synchronously, so no pump turn runs inside the borrow, and nothing in the closure touches an entity, the window or `cx`.
- The same pattern is already used in `shell/dnd.rs:237-241` (`with_mut` then `waker.wake()`) and in `sync_changes` (`with(|c| c.waker.wake())`).
- The turn it schedules is the normal one, `turn` then `app_icon::sync_badge`, which reads `badge_count` in its own `with`. `NotifyGlue::badge` reads `policy.badge_counts` from the live config, so a matrix change shows on the next turn.

### G36: `keys_unclaimed` is the same check as before
The old `sync_focus` computed `free = dialog.is_none() && !accounts_band_here() && launcher.is_none()` together with `activity` in one `with`, and then `unclaimed = free && !popover.is_open() && !sidebar.menu_open() && ui.menu.is_none() && changes.is_none()`.

`keys_unclaimed` (`shell/mod.rs:1041-1051`) has the same seven terms. It is still evaluated after the stale-menu closes at the top of `sync_focus`, and the code between the two old evaluation points only touches `list_wants_keys`, `activity_scrolled`, `keyboard` and `window.blur`, none of which feeds these terms. So focus behaviour in `sync_focus` does not change. The core part is read in one `with`, and `popover.read(cx)` happens outside it, so the SharedCore rule holds.

### G36: ⌘. for each holder of the keys
This applies when Activity mode is on, the sidebar is shown and the list does not have the keys. `shortcut` is at `shell/mod.rs:852-870`.

| Holder | Before | After |
|---|---|---|
| CHANGES (`sync_band` gives it the focus whenever it is free) | sets `list_wants_keys` and returns; the mode stays, so ⌘. was dead | falls through to `run_shortcut`. `ToggleActivity` is on the list of commands that leave CHANGES open (`core/workspace/commands.rs:125-137`). The mode is left and CHANGES stays. `sync_focus` then clears `list_wants_keys`. |
| ⚙ popover, sidebar menu, `…` menu | dead | the mode is left. The popover or menu stays open, and the keys go to the pane when it closes. |
| Dialog / accounts band | sets `list_wants_keys` | `fx` is `None` because the dialog or band holds it. The mode stays on, so line 865 sets `list_wants_keys`. Same as before. |
| Launcher | sets `list_wants_keys` | `run_shortcut` returns early while the launcher is open (`commands.rs:245-250`). The mode stays on, so `list_wants_keys` is set. Same as before. |

The reverse case also works now. If the mode is off and CHANGES is open, ⌘. turns it on and the list waits for the keys. A second ⌘. now leaves the mode, where before it did nothing.

### G37: the progress field
- **The rule.** `progress: att.progress.filter(|_| att.status == PaneStatus::Running)` (`core/models/activity.rs:167`) is the same rule as `pane_extras` (`tab_status.rs:85-89`). It is also the same as `tab_status` for a single pane, which uses the first Running attention's progress. `Attention.progress` already depends on `features.program_status` and keeps Working or Blocked views (`program.rs:249-253`), so the status filter is what drops a Blocked program's percentage. The core test checks exactly that: Blocked with 30 gives `None`.
- **egui.** `ActivityItem` and `ActivityRow` are used only in `crates/core` and `crates/app-gpui` (I grepped the whole `crates/` tree). They derive only `Debug, Clone, PartialEq`, with no serde, so they are never serialized. egui (`Features::NONE`) never reads them, and with `program_status` off, `Attention.progress` is `None` anyway.
- **Struct literals.** The only ones are the core unit-test helper `item()`, which was updated, the `mk` closure, which uses `..item(..)`, and the new gpui test. Root clippy (per the report) and the gpui cross-clippy both compile.
- **Redraw.** `pump::Seen.program` already holds every session's progress (`pump.rs:73-76`), so a progress change redraws the Activity list too.
- **The watched row.** `still_mark(k, theme, pct)` matches the header's and the tab's still-mark-with-pie behaviour.

### Tests
- **`dock_badge_follows_a_matrix_change_at_once`.** `Harness::app` is `cx.update` plus `run_until_parked`, which never advances the fake clock. Without the wake, no pump turn runs (the setup loop drained the timers and nothing else is pending), so `badges` would stay `[1]`, and the test is red before the fix. With the wake, the spawned task runs a turn, so the badge goes `[1, 0]` and then `[1, 0, 1]`.
- **`blocked_away` refactor.** I diffed it against `rx-br1`. The setup is byte-for-byte the same, except that `msg` is now a parameter (the same `"Allow Bash?"` value). Every assertion of `blocked_report_reaches_tab_badge_and_notification` is kept, in the same order.
- **`cmd_period_leaves_the_mode_while_changes_holds_the_keys`.** This test is red before the fix only if opening CHANGES takes the focus off the list. It does: `sync_band` (`shell/mod.rs:1586-1595`) focuses the CHANGES view whenever no dialog, band, launcher, popover or menu is open. So the old ⌘. took the `list_wants_keys` path, and `!mode` fails. The ending (Esc, then `type_into(b)`) checks that the keys went to the pane and not to the list.
- **`running_row_with_progress_draws_the_pie`.** It uses the same mount-then-`activate_window` pattern as `kit.rs::spinner_wants_frames_only_while_active_and_visible`, which asserts `Some(FRAME)` right after that. So without the fix, the first assertion (arc painted in an active window, giving `Some`) fails. The second half is the positive control.
- **`running_items_carry_their_progress` (core).** It ran green here. It is red without the field. It is also red if the Running filter is dropped, because Blocked keeps its progress in `Attention`.

## Findings

No Critical or Important findings.

### Minor 1: G36 is tested only with CHANGES as the holder
`crates/app-gpui/tests/activity.rs:431-450`.
Scenario: a later change to `keys_unclaimed`, or to the popover's focus handling, makes ⌘. dead again under the ⚙ popover or the `…` menu, and no test catches it.
Fix (optional): add a sibling case that opens the ⚙ popover in the mode (as the existing popover tests do), presses ⌘., and asserts that the mode is off and the popover is still open.

### Minor 2: the G37 view test does not cover the watched (still) row
`crates/app-gpui/tests/activity.rs:494-537` mounts `ListHost` with `watched: None`, so only the `status_mark` arm is tested. The `still_mark(k, theme, pct)` arm (`activity_view.rs:313`) is not.
Scenario: someone reverts that arm to `None`. The watched Running row would then show a still arc instead of the pie, and no test would catch it.
Fix (optional): in the same test, set `watched: Some(7)` with `row(Some(40))`, and assert through a debug selector or a shapes probe that the pie is drawn. A frame count cannot tell the two arms apart, because neither asks for frames.

### Minor 3: the `sync_focus` doc comment leaves out CHANGES
`crates/app-gpui/src/shell/mod.rs:960-962` says "no dialog, band, launcher, popover or menu has it", but the check it now calls (`keys_unclaimed`) also counts CHANGES. This was already the case before the change.
Fix: add "or CHANGES", or point to `keys_unclaimed`.

## Verdict

**Ready.** Nothing blocks. G35, G36 and G37 are fixed as the branch review asked. The SharedCore rule holds, and egui is unaffected. The four new or changed gpui tests and the GPUI gate are still owed on the Mac, as listed in task-BR2b-report.md.
