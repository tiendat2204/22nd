### Task 9: ⚙ popover (Accounts & quota)

**Files:**
- Modify: `crates/app/src/accounts_panel.rs` (draw into a given rect, unchanged flows), `crates/app/src/workspace_view.rs`
- Create: `crates/app/src/quota_popover.rs`
- Test: `crates/app/src/workspace_view.rs` tests, `crates/app/src/accounts_screen_tests.rs`, `crates/app/src/fix_tests.rs`

**Interfaces:**
- Consumes: Task 7 `SidebarAction::OpenSettingsPopover`; Task 8 `AccountsPanel::active_usage`, `ProviderUsage`, `quota::draw_bar`, `quota::reset_text`.
- Produces: `pub struct QuotaPopover { open: bool }` with `pub fn ui(&mut self, ctx: &egui::Context, anchor: Rect, accounts: &mut AccountsPanel) -> PopoverOut` where `PopoverOut { manage: bool, open_settings: bool }`. Look (mockup v2 popover): 330 px wide, `card` fill, rounded 10 px, shadow, anchored above the ⚙ button, header "Accounts & quota" + last refresh + refresh button, one section per installed provider with logo, name, account picker (the existing picker), every window of the active account as a full-width bar with "resets in …" (Task 8), then "Manage accounts" and "Open Settings" buttons ("Open Settings" is hidden until phase 3). Closes on Esc (only when no accounts dialog is open), outside click, or ⚙ again. `gear_badge` = any active account's window ≥ `quota::BADGE_PCT` (80, the spec's warning level; phase 3 makes it a setting) or the panel reports attention.

- [ ] **Step 1: Write the failing tests**
  - `gear_opens_and_esc_closes_popover`
  - `esc_with_account_dialog_closes_dialog_first` (Review Focus 5)
  - `outside_click_closes_popover`
  - Un-ignore the accounts tests from Task 7 and make them open the popover first (a helper `open_accounts(&mut Harness)`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `app: accounts and quota move into the ⚙ popover`.

