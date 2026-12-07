# Branch review: gpui (`crates/app-gpui/**`, `git diff main...gpui-port`)

Reviewer: read-only, Windows. Scope: 44 files, +6278 / -222 (src 4.8k diff lines, tests 3.2k).

What ran here:
- `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`
  finished clean (exit 0) on the branch head, so core/term changes after X1g did not break the gpui build.
- Nothing can run here. The X1g flow tests and the X1g `app_icon` unit tests are still owed on the Mac (handoff 485bb49).
  That is known and not a finding.

## Checks with no finding

- **SharedCore rule.** A script pulled out all 77 `.with(` / `.with_mut(` call sites (paren-matched closure bodies) and
  I read each new one: `notify_mac::deliver_clicks` (epoch read, `drop_queued` under a shared borrow, `route` in one
  `with_mut`), `sound::play_pending`, `app_icon::sync_badge`, `Shell::activity_act`, `Shell::shortcut` (⌘. path),
  `sync_focus`, the render step (adds `tab_status`, `blocked_messages`, `side_still`, `activity_list`, all plain core
  reads), `launcher` render (`shown`), and the Settings hooks `notify_config` / `notify`. No closure calls
  `view.update`, `entity.read` / `update`, `window.*` or `cx.notify`. Each one takes its data out, then acts.
  `SharedCore::with` uses `try_borrow`, so nested reads are allowed and only `with_mut` overlap panics. No new site
  nests a `with_mut`.
- **Re-entrancy in gpui callbacks.** The Activity intents go through a `WeakEntity::update` from element handlers,
  never from inside a Shell update. The crate has no synchronous `dispatch_action` apart from the existing deferred
  Quit. The hook-install task and the Codex confirm click touch `Rc<RefCell<HookState>>` and `SettingsStore` only
  outside render. `edit_notify` now defers the Settings refresh, which is correct for a dropdown pick that arrives
  while the view is updating.
- **Badge / Desktop attach (X1g).** There is one `Shell` per process (`stage.rs`: Gate → Running once). `Pump::default()`
  has no sink, and `Shell::new` attaches `Desktop::current(cx).badge` before the first pump turn. `Badge::attach`
  replays a non-zero wanted count once, and after that only changes go to the sink. `Desktop::current` falls back to
  inert under `test-support` and to production in the app. Both test sites that build `Desktop` use `..Desktop::inert()`.
- **Notification listener.** gpui's `on_system_notification_response` replaces any earlier handler (gpui `app.rs:2244`),
  so nothing accumulates. The callback captures only `Arc<Bridge>`.
- **Leaks.** No new `Subscription`s. The install task is detached and finite. The spinner timer is unchanged.
  `still_mark` never asks for frames. The pump keeps one timer.
- **GPL.** No Zed copyright, SPDX or GPL header in `src` / `tests` / `scripts`. The new code (pie/ring paths, bridge,
  sound slot, activity view) is original. `notify_mac` calls gpui's Apache-2.0 API and does not copy its code.
- **Flow tests (`tests/flows.rs`).** I traced them against the code: `stopped()` counts `Park` (Undo Close is on in
  gpui), and the badge test installs its sink through `Desktop` before the shell starts. The idle test's pie and still
  mark match `tab_status` (the tab of the focused session is `still`, and the first Running attention's progress is
  shown). The idle measurement runs with the window inactive, so `spinner::painted` asks for no frames.
- **Home rule.** The tests use fake homes (`dir/home/.claude`, `.codex`) and assert that `~/.claude.json` is untouched.
  Hook install writes only under `<accounts root>/agent-hooks`.

## Findings

### Minor 1: the Dock badge lags a change to the notify matrix by up to 10 s
`src/shell/mod.rs:1199` (`notify` hook) together with `src/shell/pump.rs:177` (`sync_badge` runs only in `turn`).
`NotifyGlue::update_config` (`core/src/notify.rs:482`) does not wake the pump, and `edit_notify` refreshes only the
Settings window.
Scenario: one pane is blocked and the app is idle, so the Dock shows 1. In Settings → Notifications the user turns off
Blocked × Dock. The Dock keeps "1" until the next `REFRESH_INTERVAL` tick (10 s) or some other wake. Turning a Dock
switch on lags in the same way.
Fix: wake the core waker in the hook: `c5.with_mut(|c| { c.notify.update_config(edit); c.waker.wake(); })`.

### Minor 2: ⌘. does nothing in Activity mode while CHANGES, the ⚙ popover or a narrow-bar menu holds the keys
`src/shell/mod.rs:850-857`. In the mode, with the list unfocused, ⌘. only sets `list_wants_keys` and returns.
`sync_focus` (`:1000-1004`) moves the focus only when `unclaimed`, and that is false while one of those holds the keys.
Scenario: Activity is on and CHANGES is open. The user presses ⌘. to leave the mode and nothing happens, however many
times they press it. When CHANGES closes later, the list takes the keys instead of the pane.
Fix: take the "give the list the keys" path only when the list could take them now (the same `unclaimed` test).
Otherwise fall through to `run_shortcut`, or clear `list_wants_keys` when something else claims the keys.

### Minor 3: Activity rows never show the progress pie
`src/activity_view.rs:313-316` passes `progress: None` to `status_mark` / `still_mark`.
Scenario: a program reports 40 %. Its tab and its pane header show the static pie, but its Activity row shows the
spinning arc and asks for spinner frames.
Fix: give `ActivityRow` the attention's progress (or look it up in the render step) and pass it on, as `tab_status`
does.

## Verdict

**Ready to merge.** No Critical or Important findings. The three Minors can be done after the merge. The X1g flow tests
and unit tests are still owed on the Mac, as the handoff says.
