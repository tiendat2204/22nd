### Task C10: accounts, quota, session accounts, notify glue (M)

**Files:**
- Create: `crates/core/src/accounts/{mod.rs, panel.rs, view.rs, screen.rs, quota.rs, session_accounts.rs}`, `crates/core/src/notify.rs`
- Modify:
  - `crates/core/Cargo.toml` (`twenty2nd-usage`, `-notify`).
  - `crates/app/src/accounts_panel.rs`: keeps `page_ui`, `dialog_ui` and `picker_ui` as free fns `accounts_ui::{page_ui(panel: &mut AccountsPanel, ui, rows, options), dialog_ui(panel, ctx, area), picker_ui(panel, ui, state)}` in the same file, plus a re-export.
  - `crates/app/src/accounts_view.rs`: keeps `picker_ui`/`dialog_ui`/`row_ui`/`add_ui`/`logout_ui`/`remove_ui`/`rule` as free fns over `&mut AccountsView`.
  - `crates/app/src/quota.rs` (keeps the bar painters).
  - `crates/app/src/accounts_screen.rs`: `UsageModel`, `QuotaOptions`, `ScreenModel`, `ScreenEvent`, `WARNING_LEVELS`, `warning_options`, `KEYCHAIN_NOTE`, `MCP_NOTE`, `LABELS` and `refresh_note` move; drawing stays.
  - `crates/app/src/session_accounts.rs`, `crates/app/src/notify_glue.rs`: the `impl WorkspaceView` block (456-545) and the egui test rig stay in app.
  - Call sites in `workspace_view.rs`: `AccountsPanel::start(waker, …)`, `notify.tick(...)` repaint.
- Test: the moved tests (accounts_panel logic 12–16, accounts_view state 8–12, quota 13, session_accounts 12, notify_glue's non-egui tests); `crates/app/src/notify_glue_tests.rs` stays

**Interfaces:**
- Consumes: C1 `Jobs`/`Waker`; C2 `Rgba`, `design::theme::t`; C4 `daemon::wiring::ShellEnvSource`.
- Produces `twenty2nd_core::accounts::panel`: `AccountsPanel` (every public method listed in `accounts_panel.rs:207-1015` except the three `*_ui`), `PathProbe`, `login_path_probe`, `Startup`, `UNAVAILABLE`, `SIGN_OUT_UNFINISHED`. `AccountsPanel::start(waker: Waker, home, probe)` replaces `start(ctx, …)`. `start_with` takes `Waker` likewise. `screen_event(&mut self, ScreenEvent)` becomes `pub`.
- Produces `twenty2nd_core::accounts::view`: `AccountAction`, `ToolState`, `PickerRow`, `picker_rows`, `status_text(&AccountStatus) -> (String, Rgba)`, `remove_message`, `unknown_agents_note`, `running_agents_note`, `diverged_text`, `selected_label`, and `AccountsView` state methods (`new` … `close_picker`). The dialog structs become `pub(crate)`, with accessors the app drawing needs: `add_dialog(&mut self) -> Option<&mut AddDialog>` and the same for log out and remove.
- Produces `twenty2nd_core::accounts::screen`: the model types listed above.
- Produces `twenty2nd_core::accounts::quota`: `WARN_PCT`, `DANGER_PCT`, `needs_attention`, `start_service`, `tightest`, `level_color(pct) -> Rgba`, `Bar`, `ProviderUsage`, `provider_usage`, `QuotaCell`, `BAR_RADIUS`.
- Produces `twenty2nd_core::accounts::session_accounts`: `Launched`, `AgentAccounts`.
- Produces `twenty2nd_core::notify`:
  - `NotifyGlue`, `Delivery`, `Writer`, `SessionFacts`.
  - `NotifyGlue::tick(&mut self, now: Instant, sessions: &[SessionFacts], focused_session: Option<SessionId>, selected: Option<&str>, window_focused: bool) -> Option<Instant>`, returning the hold deadline the egui caller turns into `request_repaint_after`.
  - `chip(&self) -> NotifyChip`.
  - `NotifyChip`/`StatusAction` move here from `status_line.rs` (`status_line` re-exports them).

- [ ] **Step 1: Write the failing tests:** move the listed tests (any `Jobs::new(ctx)` → `Waker::noop()`). New: `notify_tick_reports_hold_deadline` (unfocused window and a waiting agent → `tick` returns `Some(t)` with `t` = now + the hold; Review Focus 5).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core accounts:: notify::`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS); `cargo test -p twenty2nd accounts_screen notify_glue` (the frame tests are unchanged and pass); then the Gate.
- [ ] **Step 5: Commit** `core: accounts panel and view state, quota, notify glue`.

