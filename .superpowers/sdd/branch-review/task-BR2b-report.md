# Task BR2b report: G35, G36, G37 (gpui minors)

- Branch `rx-br2b`, worktree `D:/bai tap/22nd-rx-br2b`, base a1aa5c6 (rx-br1 tip).
- Commit: `c3e945c` gpui: notify hook wakes the pump; ⌘. leaves Activity under CHANGES; Activity rows draw the pie (BR2b: G35-G37).
- Fixed: **G35, G36, G37**. KNOWN-GAPS.md not edited.
- Status: written and cross-checked. The gpui tests have NOT run, because they need macOS (see "Run on the Mac").

## Fixes

- **G35** (`crates/app-gpui/src/shell/mod.rs`, `install_hooks`): the `notify` hook now calls `c.waker.wake()`
  after `c.notify.update_config(edit)`, inside the same `with_mut`. The waker only sends on a channel and runs no
  gpui code, so the SharedCore rule holds. The next pump turn runs `sync_badge` straight away, so the badge no
  longer waits up to 10 s.
- **G36** (`shell/mod.rs`): new `Shell::keys_unclaimed(&self, cx)` checks that there is no dialog, accounts band,
  launcher, ⚙ popover, sidebar menu, `…` menu or CHANGES. The core part is read inside one `with`, and the
  popover is read outside it. `sync_focus` now uses this helper instead of its own copy of the check. In
  `shortcut`, ⌘. in Activity mode with the list unfocused takes the "give the list the keys" path only when
  `keys_unclaimed`. Otherwise it falls through to `run_shortcut`, which leaves the mode, and `sync_focus` then
  clears `list_wants_keys`. A dialog or the launcher still holds the shortcut, as before.
- **G37**: `ActivityRow` is a **core** type (`crates/core/src/models/activity.rs`), so this one item needed a small
  core change. The progress is carried on the row's item:
  `ActivityItem.progress: Option<u8>`, filled in `activity_items` from `att.progress`, and only while the status is
  Running (the same filter as `tab_status` / `pane_extras`). In `activity_view::row`, `item.progress` is passed to
  `status_mark` / `still_mark`. This adds a plain field to a model struct, with no serde and no
  Command/setting/protocol change. egui does not use `ActivityItem`/`ActivityRow` (grep), so `Features::NONE` behaves
  as before.

## Tests

| Test | Where | Red → green |
|---|---|---|
| `workspace::tests::activity::running_items_carry_their_progress` | core (ran here) | red: did not compile (no field) → green |
| `dock_badge_follows_a_matrix_change_at_once` | `app-gpui/tests/flows.rs` | written, Mac. Red before the fix: with no time passing, nothing runs a pump turn, so the badges stay `[1]` |
| `cmd_period_leaves_the_mode_while_changes_holds_the_keys` | `app-gpui/tests/activity.rs` | written, Mac. Red before the fix: ⌘. only set `list_wants_keys`, so the mode stayed on |
| `running_row_with_progress_draws_the_pie` | `app-gpui/tests/activity.rs` (view test: `activity_view::render` mounted alone, spinner driven) | written, Mac. Red before the fix: the row spins, so `wants_frame` is `Some` |

`flows.rs`: the setup of `blocked_report_reaches_tab_badge_and_notification` moved into a helper
`blocked_away(msg)` and is reused by the G35 test. The old test's assertions did not change.

## Gate (run here)

- `crates/app-gpui`: `cargo fmt --all -- --check` passes.
- Root: `cargo fmt --all -- --check` passes. `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings.
- `cargo test -p twenty2nd-core`: `test result: FAILED. 745 passed; 8 failed`. All 8 failures are the known G30
  Windows tests (settings/layout fixtures ×3, `daemon_exe_is_sibling`, `shell_spec_adds_shim_env`,
  `a_tool_on_the_login_path…`, `plan_covers_every_leaf_in_order`, `lock_refuses_second_holder`). Activity tests: 17 passed.
- gpui cross-clippy: `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`
  Finished, no warnings.

## Run on the Mac

In `crates/app-gpui`: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and in particular:
- `cargo test --test flows dock_badge_follows_a_matrix_change_at_once`
- `cargo test --test flows blocked_report_reaches_tab_badge_and_notification` (its setup was refactored)
- `cargo test --test activity cmd_period_leaves_the_mode_while_changes_holds_the_keys`
- `cargo test --test activity running_row_with_progress_draws_the_pie`
