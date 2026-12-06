### Task 7: Accounts page

**Files:**
- Modify: `crates/app/src/settings_window/accounts.rs`, `crates/app/src/accounts_screen.rs` (drawing moves onto `rows`), `crates/app/src/accounts_screen_tests.rs`, `crates/app/src/accounts_panel.rs` (`screen_ui` → `page_ui`, screen open/close state removed), `crates/app/src/quota.rs` (`needs_attention` threshold), `crates/app/src/status_line.rs` (quota groups optional), `crates/app/src/workspace_view.rs` (gear badge, status model, login tab focus)
- Test: `accounts_screen_tests.rs`, `accounts_panel.rs`, `quota.rs`, `status_line.rs` tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`, `SettingsWindow::open(Some(Page::Accounts))`; Task 2 `Prefs { show_quota_in_status_bar, quota_warning_level }`.
- Produces:
  - `AccountsPanel::page_ui(&mut self, ui: &mut egui::Ui, rows: &mut Rows)` — builds today's `ScreenModel`, calls `accounts_screen::page(ui, rows, &model) -> Vec<ScreenEvent>`, runs the events as `screen_event` does today, then `self.dialog_ui(ui.ctx(), ui.max_rect())` with the page's content rect (bands docked at the bottom of the Settings content). `ScreenEvent::Back` and `screen_open`/`open_screen`/`close_screen` are removed; `login_started` makes `WorkspaceView` send `ViewportCommand::Focus` to `ViewportId::ROOT` (Settings stays open).
  - Page (mockup `#p-accounts`): per installed tool a section ("Claude", "Codex"; Claude's sub "quota refreshes every 5 minutes" only if that is today's interval, else the real one), one card, one block per account: logo 16 px, name SemiBold, detail line (`status_text`, diverged note), right: "In use" (dim) or a "Use" button, then bars for 5 h, week and each per-model week (Claude) with percent coloured by level and time to reset (spec call 6: Unknown → grey empty bar and "—", no `resets_at` → no reset text); row actions kept from today (Log in, Log out, Re-share, Remove…) as plain buttons; "Add account" `button_row` per section → `ScreenEvent::Add(tool)`. Notices (`banner`, `problem`, `MCP_NOTE`) as `info_row`s.
  - Options card: `toggle_row("Show quota in status bar")` → `settings.show_quota_in_status_bar`; `dropdown_row("Quota warning level", sub "Yellow dot on ⚙")` options 60 / 70 / 80 / 90 % → `settings.quota_warning_level`; today's "Usage quota" and (macOS) Claude Keychain switches with `KEYCHAIN_NOTE` as sub; `button_row("Quota", ["Refresh"])` → `RefreshQuota`.
  - `quota::needs_attention(usage: &[ProviderUsage], warn_pct: u8) -> bool` (`BADGE_PCT` removed; callers pass `prefs.quota_warning_level`); `StatusModel` gains `show_quota: bool`, false → no provider groups.
  - `LABELS` = every row label above.

- [ ] **Step 1: Write the failing tests** — port every `accounts_screen_tests.rs` test to drive `page_ui` (same names, same asserted events and actions; `Back` tests deleted), plus `bands_dock_inside_settings_content`, `use_button_selects_account`, `unknown_report_shows_dash_bar`, `warning_level_moves_the_gear_badge` (79 % at 80 → no dot; 70 % at 70 → dot), `quota_hidden_from_status_bar_when_off`, `login_tab_focuses_main_window`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd accounts quota status_line` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `settings: Accounts page from the accounts screen, quota options`.

