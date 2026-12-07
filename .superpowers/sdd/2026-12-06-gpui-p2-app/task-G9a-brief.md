### Task G9a: Settings window, nav and search, row kit, Interface / Terminal / Shortcuts / Notifications / General pages (L)

**Files:**
- Create: `crates/app-gpui/src/settings_window/{mod.rs, nav.rs, rows.rs, pages/{mod.rs, interface.rs, terminal.rs, shortcuts.rs, notifications.rs, general.rs}}`
- Modify:
  - `crates/core/src/settings_nav.rs` (`pub const WINDOW_SIZE: (f32, f32) = (860.0, 620.0)`, `pub const MIN_SIZE: (f32, f32) = (640.0, 420.0)`, moved from `settings_window/host.rs`)
  - `crates/app/src/settings_window/host.rs` (uses them)
- Test: `crates/app-gpui/tests/settings_window.rs`

**Interfaces:**
- Consumes:
  - C11: `settings_nav::{Page, Nav, DaemonRow, DaemonState}`.
  - C3: `prefs::settings::*`, `prefs::update_check::{UpdateChannel, …}`, `prefs::app_icon::{AppIcon, Variant}`.
  - C10: `notify::NotifyGlue` (the keep-awake config).
  - C5: `commands::{LISTED, hint}` (the Shortcuts page).
  - G1: `SettingsStore`, `keymap`.
  - G1b: `TextField`, `Dropdown`, `segmented`, `toggle`.
- Produces:
  - `settings_window::open(cx: &mut App, page: Option<Page>)`:
    - single instance (a `Global` handle, plus an `opening` guard while `open_window` runs); focus on reopen;
    - window `WINDOW_SIZE`, min `MIN_SIZE`, traffic lights (14, 14), minimise disabled;
    - closes when the main window closes.
  - The `OpenSettings` action is registered globally here (`cx.on_action`).
  - `rows::{card, row, toggle_row, segmented_row, dropdown_row, button_row, info_row}`. Rows are 42 high with rules between them, and hide when search does not match; a card hides when it has no rows.
  - The pages write through `SettingsStore::update`, and core's debounce saves them.
  - `settings_window::SettingsHooks`, a `Global` the shell fills in G5a. It has `daemon_row: Box<dyn Fn(&App) -> DaemonRow>`, `check_updates_now`, and `notify` (keep-awake config writer). Its defaults are inert.

- [ ] **Step 1: Write the failing tests.** These are twins of `settings_window/tests.rs`, `host.rs`, `rows.rs`, `interface.rs` and `general.rs`:
  - `open_twice_keeps_one_window_and_focuses_it`, `cmd_w_in_settings_closes_settings_only`, `cmd_q_in_settings_asks_the_main_window_to_close`, `closing_main_closes_settings`, `typing_in_settings_never_reaches_main`;
  - `back_and_forward_follow_history`, `search_filters_rows_and_jumps_to_first_hit`, `search_outline_opens_interface`, `search_without_hits_keeps_page`, `search_with_no_drawn_hit_says_no_results_in_the_page`, `every_drawn_label_is_searchable`, `esc_closes_search_then_window`, `esc_on_an_open_dropdown_keeps_settings_open`;
  - `interface_changes_apply_live_and_persist` (scheme → Light changes the main window's theme; `settings.json` holds it after the debounce), `toggle_and_segmented_change_their_value`, `dropdown_picks_from_its_list`;
  - `general_auto_check_and_reopen_rows_write_settings`, `keep_awake_row_writes_notify_json`, `general_icon_tile_selects_variant`, `daemon_row_text`.
  - Add the pairs to `contrast_pairs`.
- [ ] **Step 2: Run** `scripts/cargo.sh test settings_window`. Expected: FAIL.
- [ ] **Step 3: Implement** from `spikes/gpui-settings/src/settings_view.rs`. The Accounts and Themes pages are placeholders that G9b fills.
- [ ] **Step 4: Run** the tests (PASS), the GPUI Gate and the Main Gate.
- [ ] **Step 5: Commit** `app-gpui: Settings window with nav, search and five pages`.

