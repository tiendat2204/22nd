### Task 6: Update card, channel and auto-check rows, ⚙ badge

**Files:**
- Modify:
  - `crates/app/src/settings.rs` (fields)
  - `crates/app/src/settings_window/general.rs` (card + two rows at the top of the page)
  - `crates/app/src/main.rs` (checker created and handed to the view)
  - `crates/app/src/workspace_view.rs` (launch action after `set_settings`; per-frame `take_finished` → settings + `settings_changed()`; `gear_badge`; `PageCx` construction)
  - `crates/app/src/settings_window/mod.rs` (`PageCx.updates`)
  - `crates/app/src/quota_popover.rs` (update row)
- Test: `general.rs` tests, `crates/app/src/group_tests.rs`

**Interfaces:**
- Consumes:
  - Task 5 (all of it).
  - Phase 3: `Settings`, `SharedSettings`, `WorkspaceView::set_settings`, `WorkspaceView::settings_changed`, `PageCx`, `rows::{section, card, segmented_row, toggle_row, button_row}`, `general.rs` `LABELS`, `SettingsWindow::open(Some(Page::General))`, `quota::needs_attention(usage, warn_pct)`.
  - `quota::refreshed_text` style.
- Produces:
  - Settings fields: `Settings.update_channel: UpdateChannel` (default `Stable`), `Settings.auto_update_check: bool` (default `true`), `Settings.last_update_check: Option<LastCheck>` (default `None`). None of them goes into `Prefs`: the page reads `cx.settings`, and the view reads the checker.
  - `PageCx<'a>` gains `updates: &'a UpdateChecker`. `general.rs` `LABELS` gains `"Updates"`, `"Update channel"` and `"Check for updates automatically"`.
  - Card copy (`x.y.z` is `RUNNING`; times like `refreshed_text`):

    | state | title | sub |
    |---|---|---|
    | `NotChecked` | "22nd vx.y.z" | "Not checked yet" |
    | `Checking` | "Checking for updates…" | — |
    | `UpToDate` | "22nd is up to date" | "vx.y.z · checked 17m ago" |
    | `Available` | "22nd <tag> is available" | "You have vx.y.z" |
    | `Failed` | "Couldn't check for updates" | "<CheckError> · checked …" (checked part only when `at_unix` is known) |

  - Buttons: "Check now" (disabled, reading "Checking…", while checking). "Download" appears only for `Available` and calls `ctx.open_url(OpenUrl::new_tab(DOWNLOAD_URL))`.
  - Rows:
    - "Update channel": segmented Stable / Preview, sub "Stable: releases for everyone" / "Preview: includes pre-releases".
    - "Check for updates automatically": toggle.
  - Behaviour:
    - Changing the channel starts a check at once.
    - At launch, `launch_action`: `Check` → `check`; `Restore` → `restore(last)`.
    - When a check finishes, `last_update_check` is written into `SharedSettings` and saved with `settings_changed()`.
  - Badge and popover:
    - `gear_badge` becomes `quota::needs_attention(&quota, prefs.quota_warning_level) || accounts.needs_attention() || updates.update_available()`.
    - The ⚙ popover gets a top row "Update available: <tag>" with a "Details" button that calls `settings_window.open(Some(Page::General))`.

- [ ] **Step 1: Write the failing tests.**
  - `general_card_states`: the five titles above.
  - `download_opens_the_download_page`: the output's `open_url` is `DOWNLOAD_URL`.
  - `check_now_runs_one_check`.
  - `channel_change_checks_preview_url`.
  - `auto_off_skips_launch_check`.
  - `due_launch_checks_once`.
  - `fresh_last_check_restores_without_a_request`.
  - `finished_check_is_saved_to_settings_json`.
  - `gear_badge_lights_for_update`.
  - `popover_update_row_opens_general`.
  - `unknown_channel_value_defaults_to_stable`: other fields are kept.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` and the light run. Expected: PASS.
- [ ] **Step 5: Commit** `settings: update card, channel and auto-check; ⚙ badge for updates`.

