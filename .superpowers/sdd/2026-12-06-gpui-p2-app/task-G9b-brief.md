### Task G9b: Settings Accounts screen and Themes page (L)

**Files:**
- Create: `crates/app-gpui/src/settings_window/pages/{accounts.rs, themes.rs}`
- Modify: `crates/app-gpui/src/settings_window/{mod.rs, pages/mod.rs}`; `crates/app-gpui/src/shell/mod.rs` (`SettingsHooks.accounts`, `login_tab`)
- Test: `crates/app-gpui/tests/{accounts_screen.rs, themes_page.rs}`

**Interfaces:**
- Consumes:
  - C10: `accounts::{panel::AccountsPanel, view::*, screen::{ScreenModel, ScreenEvent, UsageModel, QuotaOptions, WARNING_LEVELS, warning_options, KEYCHAIN_NOTE, MCP_NOTE, LABELS}}`.
  - C2: `themes::builtins`, `theme_import`. C3: `prefs::theme_store::ThemeStore`.
  - C12b: `WorkspaceCore::{login_tab, set_accounts, accounts_band_here}`.
  - G9a: `rows`, `SettingsHooks`. G5a: `Shell`.
- Produces:
  - The Accounts page: tools and accounts, quota bars, log in (opens a login tab in main and focuses the main window), use, remove (confirm band inside the Settings content), switches, quota options, notes, footer.
  - The Themes page: built-in cards, a selection per scheme, the in-use marker, imported themes after the built-ins, and import through `cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false })` or a file drop on the window. Errors are shown in `error`.

- [ ] **Step 1: Write the failing tests.** Twins of `accounts_screen_tests.rs` and `settings_window/themes.rs`:
  - Accounts: `cmd_comma_opens_the_screen_and_esc_returns`, `manage_in_the_popover_opens_the_screen`, `the_screen_lists_installed_tools_and_their_accounts`, `quota_shows_bars_where_known_and_a_dash_where_not`, `remove_needs_the_confirm_band`, `esc_closes_the_band_before_the_screen`, `log_in_on_the_screen_opens_a_login_tab`, `login_tab_focuses_main_window`, `a_login_that_cannot_start_leaves_the_screen_up_with_the_reason`, `use_button_selects_account`, `quota_options_write_the_settings`, `a_band_in_the_settings_window_leaves_the_main_keyboard_alone`, `the_claude_section_carries_the_mcp_note`.
  - Themes: `themes_page_lists_all_builtins`, `clicking_a_card_selects_it_in_its_list`, `in_use_marker_follows_the_resolved_scheme`, `imported_themes_appear_after_builtins`, `import_error_is_shown_in_error_colour`, `dropped_file_is_imported`, `unsaved_import_is_flagged`.
- [ ] **Step 2: Run** `scripts/cargo.sh test --test accounts_screen --test themes_page`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: Settings accounts screen and themes page`.

