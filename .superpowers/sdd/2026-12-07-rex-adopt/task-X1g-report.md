# Task X1g report: app-gpui flow tests and G15 (written on Windows, NOT verified)

Branch `rx-x1g` (worktree `D:/bai tap/22nd-rx-x1g`), base 39d9200. One commit: `c6fdfa2`
"app-gpui: Rex-adopt flow tests; Dock badge waits for its sink (X1g)". Status: **written and
cross-checked, NOT verified** until the Mac run below passes.

## What

### G15: the Dock badge waits for its sink (`src/app_icon.rs`, `src/glass.rs`, `src/shell/mod.rs`)
- `Badge` is now `{ want: u32, sink: Option<(Box<dyn BadgeSink>, u32 /* last told */)> }`,
  `#[derive(Default)]` (no sink yet). `show(n)` always records `want`. It tells the sink only
  when one is attached and `n` differs from what it was last told. `shown()` is what the sink
  was told (0 with no sink), so nothing counts as shown before the sink is attached.
- `Badge::attach(sink)` replays a non-zero `want` once. A new sink starts with no badge (0),
  as the Dock does, so attaching with nothing wanted makes no AppKit call. That keeps G2's
  "no call at launch". `with_sink` = default + attach (the unit tests' API is unchanged).
- The sink lives in the `Desktop` global next to the icon. This is the follow-up the G2 report
  offered: `pub badge: Rc<RefCell<dyn BadgeSink>>`. `production()` uses `DockBadge`, `inert()`
  uses `NoBadge`. `Desktop::current` already picks inert under `test-support`, which replaces
  the old `cfg!(any(test, feature = "test-support"))` in `Badge::default`.
- `Shell::new` calls `pump.badge.attach(Box::new(Rc::clone(&desktop.badge)))` before the
  first pump turn runs. That turn is spawned and only runs after `new` returns, and the replay
  covers the opposite order anyway.
- There is a blanket `impl<S: BadgeSink + ?Sized> BadgeSink for Rc<RefCell<S>>`, so the
  shared `Desktop` sink fits the `Box<dyn BadgeSink>` slot.
- `tests/glass.rs`: its `Desktop` literal gains `..Desktop::inert()` (a field was added).
- SharedCore rule: unchanged. `sync_badge` still reads the count in one `with` and then calls
  `show`. Nothing inside a `with` touches a view or the sink.

### New unit tests (`app_icon::tests`)
- `badge_waits_for_its_sink`: show 2, 3 with no sink gives `shown() == 0`. Attach gives the
  sink [3]. Then 3, 0 gives [3, 0]. Attaching with nothing wanted tells nothing; then 1 gives [1].
- `badge_reaches_a_shared_sink`: the `Rc<RefCell<dyn BadgeSink>>` adapter; 5 replayed, then 6.
- `badge_follows_error_and_done_rows` (the missing Error/Done row test). A real `WorkspaceCore`
  with `Features::GPUI` and panes 1 Waiting, 1 Error, 2 Done, 1 Running. The default count is 4.
  `error.badge = false` gives 3, `done.badge = false` gives 1, error back on gives 2. The sink
  sees [4, 3, 1, 2].

### Flow tests (`tests/flows.rs`)
- `blocked_report_reaches_tab_badge_and_notification`: setup copied from `notify.rs`
  `blocked_in_background` (FakeNotifier glue through `ShellServices`), plus a recording badge
  sink through `Desktop { badge, ..Desktop::inert() }`. Flow: `/r/app` with 2 tabs; the
  background tab reports Working (app "claude"); the user goes to `/r/app-x` and the window
  goes inactive; the tab reports Blocked "Allow Bash?". Checks:
  - exactly one notification, for that session, reason `Blocked`, body = message (from N2's
    `blocked_phase_notifies_with_msg` and `phase_facts`);
  - `badge_count == 1`, and the sink got [1];
  - back in `/r/app`, tab 0 is `Waiting`, `blocked`, `full == msg`;
  - still one notification and badge [1].
- `undo_close_round_trip_keeps_session`: three shells; ⌘W (keys) parks the focused pane; ⇧⌘T
  restores it. Checks:
  - the active tab's `(PaneId, SessionId)` leaves equal the ones before;
  - the restored pane is focused;
  - since the mark: one `Park`, one `Unpark`, no `Kill`, `Spawn` or `Write`;
  - "x" typed reaches that session only.
- `rebuild_after_epoch_change_keeps_splits`: the rig's two worktrees as **real temp dirs**,
  because `rebuild_plan` skips worktrees that fail `is_dir` and the `/r/app` rig would take the
  fallback path. Layout: one tab split right then down, plus a second tab; tab 0 in front.
  Then `restart_daemon`, `next = 100`, epoch 2. Checks (mirroring core's
  `new_epoch_rebuilds_groups_tabs_and_splits`):
  - the same pane ids;
  - `layout.worktrees` equals the old tree with only the sessions swapped;
  - 3 panes drawn;
  - 4 `Spawn`s, no `Kill` or `Write`;
  - status message "The daemon restarted: rebuilt 4 terminals (agents need restarting)".
- `palette_toggle_setting_then_activity_then_back`: `a` in `/r/app` is Blocked; `b` in
  `/r/app-x` is focused. Steps:
  - ⌘T, type "toggle status on tabs" (see deviations), check the selected target is
    `Toggle(StatusOnTabs)`, Enter: the setting flips and the launcher closes;
  - ⌘. turns the mode on with `a` as the top row; Enter selects `/r/app` and focuses `a`;
  - a waker nudge plus settle runs a pump turn, so `track_focus` records `a`;
  - ⌥⌘[ (`cmd-alt-[`) goes back to `/r/app-x` and `b`;
  - no PTY bytes along the way.
- `no_keys_reach_ptys_from_new_chords`: three shells. Each `GPUI_ONLY` command's Mac chord
  comes from `keymap::keystroke(chord_for(Platform::Mac, c))` and is pressed from the terminal:
  - ⇧⌘T says "Nothing to undo";
  - ⌘. turns the mode on, then Esc leaves it;
  - after each chord, no `Write`;
  - in total, the `JumpPrompt` calls are exactly `[(pane, -1), (pane, 1)]`, there are still 3
    panes, and "x" typed reaches the focused session only (back / forward may move the focus).
- `idle_renders_stay_flat` (**changed, not added**: the name already existed). It keeps all the
  old steps. Before them it adds a second tab in front whose shell reports Working (the watched
  pane, still mark) and a first-tab pane at 40 %. It checks tab 0 is Running with
  `progress == Some(40)` and tab 1 is Running, no progress, `still`. Then, as before, it closes
  the overlays, deactivates the window and expects zero renders over 10 s.

No new Harness helpers. Only test-local helpers in `flows.rs` (`report`, `cells`, `selected`,
`wait_selected`, `Badges`, `tab_leaves`, `written_to` / `wait_written`, `real_ws`,
`sessions_by_pane`, `selected_target`, `settings`), each copied from patterns in `tab_status.rs`,
`notify.rs`, `activity.rs`, `launcher.rs` and core's `tests/epoch.rs`.

## Commands run here (Windows) and results
- `cd crates/app-gpui && cargo fmt -- --check`: initially flagged 4 wraps; ran `cargo fmt`,
  then the check passed.
- `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  clean (Finished, no warnings).
- Repo root `cargo fmt --all -- --check`: clean.
- No shared crate was touched (only `crates/app-gpui`), so the Windows host clippy and tests
  for shared crates were not rerun. Cargo.lock is unchanged.
- Nothing was run as a test: gpui tests cannot link here.

## Run on the Mac (owed)
GPUI gate, in `crates/app-gpui` (shared target rule, `scripts/cargo.sh`):
1. `cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test` (all targets; expect previous count + 9 new / changed)

Each new or changed test by name:
- `app_icon::tests::badge_waits_for_its_sink`
- `app_icon::tests::badge_reaches_a_shared_sink`
- `app_icon::tests::badge_follows_error_and_done_rows`
- `flows::blocked_report_reaches_tab_badge_and_notification`
- `flows::undo_close_round_trip_keeps_session`
- `flows::rebuild_after_epoch_change_keeps_splits`
- `flows::palette_toggle_setting_then_activity_then_back`
- `flows::no_keys_reach_ptys_from_new_chords`
- `flows::idle_renders_stay_flat` (changed)
- `glass` test binary (its `Desktop` literal changed; it should be unaffected)
- the existing `app_icon` badge tests (`badge_set_only_on_change`, `badge_zero_clears`,
  `badge_follows_matrix`), which still use `with_sink`

Quick run: `scripts/cargo.sh test --test flows` and `scripts/cargo.sh test --lib app_icon`.

## Deviations
- `idle_renders_stay_flat` existed, so it was extended rather than duplicated.
- The palette query is "toggle status on tabs", not the brief's "status on tabs". It is the
  query `launcher.rs` `enter_on_setting_applies_it` proves selects the toggle with Enter. The
  test also asserts the selected target, so the Mac run shows any ranking change.
- `undo_close_round_trip_keeps_session` overlaps the existing
  `close_pane_then_cmd_shift_t_brings_it_back`. The new one uses real keys (⌘W), compares pane
  ids and sessions, checks focus, no spawn and typing. Both are kept.

## Risks I could not verify (reasoned by reading only)
- **Rebuild test**:
  - relies on `accounts.settled()` becoming true in the Harness (`accounts: false`) so the
    rebuild gate opens;
  - the exact `layout.worktrees` equality assumes the gpui frame step does not change saved
    tab fields between the two snapshots;
  - the exact status message could be replaced by another message in the gpui run.
- **Palette test**: assumes the pump turn after the waker nudge visits `a` in the focus
  history. If it does not, ⌥⌘[ would land on `a`'s predecessor (`a` itself) and the last two
  asserts fail.
- **No-keys test**: if a terminal key handler took ⌘↑ / ⌘↓ before the `Workspace` binding,
  `JumpPrompt` would be missing. That would be a real bug, not a test fault.
- **Blocked test**: the notification's `body == msg` and `reason == Blocked` come from N2's
  core tests and `phase_facts`, and were not seen end to end.
- **Idle test**: assumes nothing time-based in the sidebar or status models changes while the
  window is inactive (the status line's `now_unix` is 0 then). A Working record's `since` is
  not in the pump's `Seen`.
- Line endings: rustfmt rewrote `tests/flows.rs` with LF in this CRLF checkout. Git normalizes
  it on commit (autocrlf), and the committed content is LF like the rest.

## Owner hand checks (gpui, macOS)
1. Bundled app: an agent pane goes Blocked in a background worktree. The Dock shows "1" and
   one notification is posted; going back shows the message as the tab title.
2. Relaunch with a blocked pane already present (restored layout plus a report): the Dock
   badge appears once the shell starts. This exercises the attach-then-replay path.
