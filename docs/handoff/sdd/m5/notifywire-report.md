# m5-notifywire report

Branch m5-notifywire (worktree 22nd-m5-notifywire), one commit.

## Design
- New `crates/app/src/notify_glue.rs`, declared inside workspace_view.rs as `#[path] pub mod notify_glue` (child module, so it reads the view's private fields; only hook lines in workspace_view.rs).
- `NotifyGlue::tick(egui_ctx, now, sessions, focused_session, selected, window_focused)` is called once per frame from `ui()` (`notify_tick`). It diffs session status: `Event::State` for every session (repeats are harmless), `Event::Bell` on a rising edge of `attention` (not on first sight), `keep.set_running` on RUN changes, `forget` + `set_running(false)` when a session disappears from `infos`. Window focus = `ctx.input(|i| i.viewport().focused)` (unknown counts as focused). `focus_worktree(selected)` runs while the window is focused. `poll` runs on a context change or when the deadline is due; then `request_repaint_after(next_deadline - now)`, no continuous repaint.
- Delivery: one long-lived "22nd-notify" thread fed by an mpsc channel runs the `Notifier` (OsascriptNotifier in `main`); errors go to eprintln.
- Default `WorkspaceView::new` uses `NotifyGlue::inert()` (null notifier, null power, no config file), so no test can post or hold anything. `main.rs::start_view` installs `NotifyGlue::start(&paths.root)` (real osascript, IoKit, `<root>/notify.json`).
- Sidebar: `WorktreeRow.unread` -> small YELLOW square left of the label (sidebar.rs, +6 lines). Cleared by focus_worktree on selection while the window is focused.
- Status line: `StatusModel.notify` chip, `NOTIFY` (dim) or `AWAKE` (green, while the assertion is held); the text label was used because the Icon enum has no coffee/zap. Click opens a popup menu with checkboxes: Keep awake, Notifications, Claude, Codex. `status_line()` now returns `Vec<StatusAction>`; changes apply at once (policy.config, keep.set_enabled) and save to notify.json. Accounts screen was not touched (no general-settings area).
- Chip is always shown (not only when holding) so the menu stays reachable; priority is low (46) so it drops first on narrow windows.

## Tests (all pass; clippy -D warnings and fmt clean; 254 app + 34 notify, 1 ignored IoKit)
- notify_glue.rs unit tests with FakeNotifier + FakePower: unfocused RUN->WAIT delivers exactly one after the hold; focused session none; focus loss releases a held WAIT; bell rising edge once; keep-awake follows RUN/close; toggle releases.
- notify_glue_tests.rs (included into workspace_view::tests, uses Harness): RUN->WAIT with unfocused window, one notification after the deadline, power follows RUN, unread dot on the other worktree row appears, clears on select + focus.
- status_line test for the chip segment.

## Caveats
- Test ticks use synthetic Instants (frames in between use real now), no sleeping for the 1.5 s hold.
- A notification for a non-focused session in the selected worktree of a focused window shows its dot for one frame (cleared immediately).
- Real osascript/IoKit not exercised in tests; the chip popup click path is not covered by a UI test.
- Focus session is read via `layout.worktrees[sel].tabs[active].focused_session()`; the tab-group track may need to adjust that one expression in `notify_tick`.

## Fix round 1
- Merged m4 (accounts, diffview); conflicts in status_line.rs / workspace_view.rs resolved: `status_line()` now returns `(diff_clicked, Vec<StatusAction>)`.
- Delivery is a bounded queue (`Delivery`: Mutex+Condvar, cap 8, producer never blocks): same-session entries are replaced, a full queue drops the new one, entries older than 30 s at dequeue are dropped. (A plain `sync_channel` cannot coalesce, so a custom queue was used.) Tests use a blocking fake notifier.
- `NotifyConfig::save` now runs on the same worker; only the latest pending config is written, and a pending save is flushed when the glue drops.
- Unknown window focus counts as focused: commented (macOS reports focus; prefer silence); behaviour unchanged.
- Per-frame `SessionFacts` rebuild skipped when (id, tag, status) of every session and a snapshot fingerprint (loaded, repo and worktree counts) are unchanged; compared without allocating. Labels refresh when the snapshot shape changes.
- Focused-session lookup isolated in `WorkspaceView::focused_session_now()` for the tab-groups merge.
- fmt, workspace clippy -D warnings clean; 277 app + 35 notify tests pass.

## Fix round 2
Branch m5-notifywire-fix2 (from m4).
- Queued items carry the agent kind (last kind seen per session, so a Done after the agent exits still has one). `Delivery::set_config` purges queued items the new master/per-tool switches forbid; `push` refuses forbidden items; the worker rechecks the current config right before each `notify`. Tests: Claude item queued behind a blocked delivery, Claude turned off, release -> not delivered; master switch purge; worker recheck.
- Settings writes moved to a separate `Writer` thread (latest value wins). Dropping the glue flushes the pending write and waits up to 500 ms, independent of a blocked osascript. Test: blocked fake notifier, change a setting, drop, file has the new value.
- `focused_session_now` (m4's CHANGES/Accounts-aware version) untouched.
- fmt, workspace clippy -D warnings clean; 283 app + 34 notify tests pass.
