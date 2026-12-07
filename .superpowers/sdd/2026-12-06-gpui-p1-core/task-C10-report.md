# Task C10 report: accounts, quota, session accounts, notify glue

**Status:** DONE (with the deviations listed below)
**Worktree / branch:** `/Users/admin/WebstormProjects/22nd-gp-c10`, `gp-c10` (base `f342a4a`)
**Commit:** `0dc23ef core: accounts panel and view state, quota, notify glue` (not pushed, not merged)

## What moved

| Core module | From | What stays in app |
|---|---|---|
| `core::accounts::panel` | `app/accounts_panel.rs` | free fns `page_ui(panel, ui, rows, options)`, `dialog_ui(panel, ctx, area)`, `picker_ui(panel, ui, state)`, plus `pub use twenty2nd_core::accounts::panel::*` |
| `core::accounts::view` | `app/accounts_view.rs` | free fns `picker_ui`, `dialog_ui`, `row_ui`, `add_ui`, `logout_ui`, `remove_ui` over `&mut AccountsView`, `rule`, `PAD`/`ROW_H`, plus the 4 egui tests |
| `core::accounts::screen` | `app/accounts_screen.rs` | all drawing (`page`, rows, bars, buttons) |
| `core::accounts::quota` | `app/quota.rs` | `draw_bar`, `BAR_MAX_H`, `clock_of`, `cell`, a `level_color -> Color32` wrapper, 4 tests |
| `core::accounts::session_accounts` | `app/session_accounts.rs` (whole file, `git mv`) | re-export only |
| `core::notify` | `app/notify_glue.rs` | the `impl WorkspaceView` block (`set_notify`, `notify_tick`, `focused_session_now`, `focused_pane_session`, `worktree_label`, `notify_status_actions`); `notify_glue_tests.rs` unchanged |

- `NotifyChip`/`StatusAction` now live in `core::notify`; `status_line.rs` re-exports them.
- `AccountsPanel::start(waker: Waker, home, probe)` and `start_with(waker, …)` replace the `egui::Context` versions. `quota::start_service(waker, …)` does the same: `set_on_update` calls `waker.wake()`. The call sites (`main.rs`, the workspace_view test harness) pass `egui_adapt::waker(ctx)`.
- `NotifyGlue::tick(now, sessions, focused, selected, window_focused) -> Option<Instant>` and `tick_cached(…) -> Option<Instant>` return `policy.next_deadline(ctx)`. `WorkspaceView::notify_tick` turns that into `ctx.request_repaint_after(d.saturating_duration_since(now))`, which is exactly what it did before.
- `facts_current`, `set_facts` and `tick_cached` are now `pub` (app's `notify_tick` uses them). `notify::fakes` is behind `cfg(any(test, feature = "test-util"))`, so app's `notify_glue_tests` still gets `rig`/`wait_sent`.
- New public panel accessors for the app drawing: `view_mut()` (no longer test-only), `usage_model() -> Option<UsageModel>`, `problem()`. `screen_event` is `pub`. `idle`, `toggle` and `usage_for_test` are behind `cfg(any(test, feature = "test-util"))` because app tests use them.
- New view accessors: `add_dialog()`, `remove_dialog()`, `logout_dialog()`, `open_tool()`. `row_name` is now `pub`.
- `PickerRow::detail_color` and `status_text` use `Rgba`, and so does core `level_color`. The one app use of `detail_color` (`launcher.rs`) converts it with `twenty2nd_ui::color::c32`. App `quota::level_color` is a `Color32` wrapper that shadows the glob re-export, so `status_line`, `quota_popover` and `accounts_screen` are unchanged.
- `crates/core/Cargo.toml` gains `twenty2nd-design`, `twenty2nd-usage` and `twenty2nd-notify` (all path deps, no pins). Design was needed for `Rgba` and `theme::t`; the brief listed only usage and notify.

## Tests

- **Moved into core: 60 tests, plus 1 new (core `accounts::` 45, `notify::` 16).**
  - panel: 16 (all of them). Their `&egui::Context::default()` became `Waker::noop()`.
  - view: 8 state tests.
  - quota: 9.
  - session_accounts: 12.
  - notify: 15 (all of them).
- **The notify tests had one edit beyond the type swaps:** the `egui` argument was removed from `tick` calls, and the unused `let egui = …` lines were deleted. Assertions are unchanged.
- **New test:** `notify::tests::notify_tick_reports_hold_deadline`. A RUN returns `None`. A WAIT in an unfocused window returns `Some(t1 + MIN_HOLD)`, and `tick_cached` returns the same.
  - TDD note: the test was written after the move, so it never ran red. It passes against the new interface.
- **Edits to tests that stay in app:**
  - The accounts_view egui tests call the free functions: `v.picker_ui(ui, s)` became `picker_ui(&mut v, ui, s)`, and the same for `dialog_ui`.
  - `v.open.is_none()` became `v.open_tool().is_none()`, because the field is private now.
- **Workspace test count:** 1627 before, 1628 after.
- **Gate, all clean:**
  - clippy `--workspace --all-targets`, `--workspace`, and Windows msvc `--all-targets`, each with `-D warnings`
  - `cargo fmt --check`
  - `cargo test --workspace --no-fail-fast`: 1620 passed, 0 failed
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 668 passed
  - `check-standalone.sh`: ok
  - the `cargo tree` UI-crate grep on core: prints nothing
- **Flakes:** the first full run had the known daemon "No such file" (spawn NotFound) failures and the term `Cargo.lock: NotFound` failure. After `touch` (tests/*.rs, and `term/src/{lib,state}.rs`) and a rerun, everything passed. A second full run was clean.

## Deviations / concerns

1. **Quota: 4 of the 13 tests stay in app.**
   - `unknown_after_success_is_dash` uses `status_line::usage_items`.
   - `cells_for_every_state`, `quota_cell_shows_dash_for_unavailable` and `unknown_keeps_the_last_good_value_in_the_reason` test `cell()`. `cell()` stays in app because it needs `clock_of` → `status_line::clock_of` (the local-time FFI, which C9a moves to `core::models::clock`).
   - `QuotaCell` itself moved. `reason_text`, `reset_text`, `reset_compact`, `refreshed_text`, `last_success` and `last_updated` also moved (pure, and their tests went with them).
   - Suggestion: once C9a lands, move `cell`/`clock_of` and those 3 tests to core.
2. **Dialog structs are `pub`, not `pub(crate)`.** `AddDialog` and `RemoveDialog` have pub fields. The brief's `pub(crate)` cannot work with public accessors used from the app crate (`private_interfaces`).
3. **Free functions sit at the top of `accounts_panel.rs`,** not in a nested `accounts_ui` module. Call sites are `crate::accounts_panel::page_ui(…)` (in `settings_window/accounts.rs`) and `crate::accounts_panel::picker_ui(…)` (in `quota_popover.rs`).
4. **Files shared with other tasks:**
   - I edited `status_line.rs` (C9a's file): the definitions became a re-export.
   - I made a one-line edit in `launcher.rs` (C8's file).
   - No C3 files were touched, but `crates/core/Cargo.toml` and `crates/core/src/lib.rs` will need a trivial merge with C3.
5. **Security rules unchanged:**
   - Account operations still run on the panel's job threads.
   - Nothing new is logged.
   - Tests use `core::test_env::tempdir` and fake homes, and never touch `~/.claude`, `~/.codex` or `~/.claude.json`.
   - `notify.json` is still read and written only through `NotifyConfig` (the same `Writer`).
