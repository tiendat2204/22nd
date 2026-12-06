# Task 7 report — Accounts page

**Status:** DONE (with concerns, below)
**Worktree / branch:** `/Users/admin/WebstormProjects/22nd-p3-t7`, `ui-p3-t7` (base 4ffc6a7 = the 8a08a57 given)
**Commit:** `0be3120 settings: Accounts page from the accounts screen, quota options`

## What changed

- `accounts_screen.rs`: rewritten as the Settings Accounts page. `page(ui, &mut Rows, &ScreenModel) -> Vec<ScreenEvent>` draws only with `settings_window::rows`:
  - one section per installed tool ("Claude", "Codex"). Claude's sub is `refresh_note()`, built from `ServiceConfig::default().poll_interval`. Today that reads "quota refreshes every 15 minutes", not 5, so the real interval is shown as the brief asks.
  - one card per section: the `MCP_NOTE` `info_row`, then one block per account:
    - logo 16 px, name SemiBold, detail line (`status_text` or the shared folder);
    - on the right, "In use" (dim) or a "Use" button;
    - bars for every window, with the percent coloured by level and the reset time. Unknown or not tracked shows grey empty 5h and week bars, "—" and the reason. No `resets_at` means no reset text;
    - diverged notes, each with a "Re-share" button;
    - Log in / Log out / Remove… buttons.
  - the "Add account" `button_row` ("Log in…") → `ScreenEvent::Add`.
  - notices (`In progress`, `Login failed`, `Accounts unavailable`, `No tools found`) as `info_row`s.
  - Options card:
    - `toggle_row("Show quota in status bar")`;
    - `dropdown_row("Quota warning level", "Yellow dot on ⚙", 60/70/80/90%)`;
    - "Usage quota" and (macOS) "Read Claude token from Keychain" with `KEYCHAIN_NOTE`, both shown only when a usage service exists (no disabled rows);
    - `button_row("Quota", "updated hh:mm", ["Refresh"])`.
  - `LABELS` is exported and reused by `settings_window/accounts.rs`. `ScreenEvent::Back` is gone. New events: `ShowQuota` and `WarningLevel`. New struct: `QuotaOptions`.
- `accounts_panel.rs`:
  - `screen_ui` → `page_ui(ui, rows, &mut QuotaOptions)`. It builds the model, runs the events as `screen_event` did, then `dialog_ui(ctx, ui.clip_rect())`. The bands dock at the bottom of the visible Settings content.
  - Removed `screen_open`, `open_screen`, `close_screen` and the field (no dead-code allows remain).
  - `login_started` now clears the login problem.
  - Added `cancel_dialog`.
- `settings_window/accounts.rs`: copies `show_quota_in_status_bar` and `quota_warning_level` into `QuotaOptions` and back, so the window's change detection saves them. The Keychain row is shown on `Platform::Mac` only. `PageCx.accounts` lost its dead-code allow.
- `settings_window/rows.rs` (Task 3's file; small additions):
  - `section_sub` (a section title with a faint note);
  - `block` (a free-form row that searches by label and keeps the card's rules);
  - **a bug fix in `dropdown_row`**: `scope_builder` left the cursor at the control's bottom, so the next row overlapped a dropdown that has a sub line. Regression test: `dropdown_row_leaves_the_cursor_under_the_row`.
- `quota.rs`: `BADGE_PCT` removed; `needs_attention(usage, warn_pct)`.
- `status_line.rs`: `StatusModel.show_quota`; when it is false, no provider groups are drawn.
- `workspace_view.rs`:
  - the gear badge uses `prefs.quota_warning_level`;
  - `m.show_quota = prefs.show_quota_in_status_bar`;
  - `poll_accounts(ctx)`: a started login sends `ViewportCommand::Focus` to `ViewportId::ROOT`, and Settings stays open;
  - the main-window `accounts.dialog_ui(panes_area)` is removed. After the Settings pass, an open accounts band is cancelled unless Settings is open on the Accounts page. This is what `close_screen` used to do.
- `notify_glue.rs`: the `screen_open()` check in `focused_session_now` is removed. Settings is a separate native window, so when it has focus the main window's `viewport().focused` is false, which callers already check. Nothing replaces it.
- `controls.rs`: the plate actions only the old screen used are removed (LogIn, Reshare, AddAccountRow, LogInInline, SetDefault, LogOutInline, BackFromScreen, RefreshQuota, RemoveAccountInline). `chrome::traffic_lights_width` is now `#[cfg(test)]`, because its only non-test caller was the old screen.

## Gate (Task 3 review)

All flows are reachable on the Accounts page: log in, Use / In use, the picker (it stays in the ⚙ popover; "Manage accounts" opens Settings on Accounts), manage, remove (confirm band), log out (band when agents are at risk), relink (Re-share), and the login failure reason ("Login failed" row).

The 13 ignored tests in `accounts_screen_tests.rs` all now run, under the same names:

| Test | How it was ported |
|---|---|
| cmd_comma_opens_the_screen_and_esc_returns | ⌘, opens Settings on Accounts; the workspace is still drawn; Esc closes it |
| the_back_button_returns | **deleted** (a Back test, as the brief says) |
| manage_in_the_popover_opens_the_screen | Manage accounts → Settings on Accounts, popover closed |
| the_screen_lists_installed_tools_and_their_accounts | Claude section with the 15-minute sub, Work, System, Add account, no Codex, Options rows, In use / Use |
| quota_shows_bars_where_known_and_a_dash_where_not | 5h 42%, resets in 2h, "—", network error |
| remove_needs_the_confirm_band | Remove… → band → CANCEL keeps it → REMOVE removes; Settings stays open |
| esc_closes_the_band_before_the_screen | Esc closes the band, Settings stays; the next Esc closes Settings |
| the_switches_call_the_service | clicks the Keychain and Usage quota toggles (search brings the rows below the fold into view) |
| quota_refresh_goes_through_the_service | Refresh button |
| log_in_on_the_screen_opens_a_login_tab | new active tab; Settings stays open |
| a_login_that_cannot_start_leaves_the_screen_up_with_the_reason | Settings open; reason shown |
| the_screen_passes_the_square_shape_audit | every rounded rect inside the page uses an approved radius (0, 3, 6, 7, 8, 10, 16; sheet host so the rect is known) |
| the_claude_section_carries_the_mcp_note | MCP note shown |

Other test changes:
- Guard tests (`guard_an_accounts_band_*`) now open Settings on Accounts first, since bands belong to the page.
- `a_dialog_band_closes_the_popover...` now asserts Settings did not open.
- `group_tests::a_run_ending_behind_the_accounts_screen_stays_done_until_seen` → `a_run_ending_while_settings_is_open_is_seen`.
- `settings_view_tests::the_accounts_screen_does_not_replace_the_window` deleted (it used `open_screen`).
- `settings_window/tests.rs::every_drawn_label_is_searchable` skips its "listed but never drawn" direction for Accounts, whose rows depend on account state. `every_accounts_label_is_drawn` covers that direction.

**Ignored count after the change:** 3 in `twenty2nd`. All are pre-existing "writes PNGs; run by hand" tests: `popover_screen`, one in `group_tests`, one in `launcher_tests`. None names Task 7.

## New tests (brief)

- `bands_dock_inside_settings_content`: the band text and CANCEL sit inside the sheet's content rect, in its lower half. Closing Settings cancels the band.
- `use_button_selects_account`
- `unknown_report_shows_dash_bar`: drives `accounts_screen::page` directly. "—" is shown, no "resets" text without `resets_at`, and only the known bar is filled.
- `warning_level_moves_the_gear_badge`: 79 % at 80 → no dot; 70 % at 70 → dot.
- `quota_hidden_from_status_bar_when_off`: a `status_line` unit test. There is also a view-level `quota_leaves_the_status_bar_when_the_option_is_off`.
- `login_tab_focuses_main_window`: Focus goes to ROOT once, on the pass that starts the tab.
- Extras:
  - `quota_options_write_the_settings` (the toggle and the dropdown write `settings.json` and arm the save);
  - `every_accounts_label_is_drawn`;
  - `quota::gear_badge_at_the_warning_level`;
  - the `rows` dropdown regression test.

## TDD evidence

- **RED:** with the tests written first, `cargo test -p twenty2nd --no-run` failed to compile, which is what the missing API should cause:
  - unresolved `accounts_screen::page`;
  - `ScreenModel` has no `options`;
  - `StatusModel` has no `show_quota`;
  - `needs_attention` takes 1 argument;
  - `poll_accounts` takes 0 arguments.
- **GREEN, first run of the targeted suites:** 102 passed, 1 failed (`the_switches_call_the_service`, toggles below the fold). Fixed in the test by using the Settings search.
- **GREEN, after that:** `every_drawn_label_is_searchable` failed (the conditional Accounts rows), fixed as described above.

## Verification

- `cargo fmt --all -- --check`: clean.
- The three clippy runs (all targets, lib/bin, `x86_64-pc-windows-msvc --all-targets`): clean. The Windows run first caught three Unix-only test helpers; they are now `#[cfg(unix)]`.
- `cargo test --workspace --no-fail-fast`: all pass except one known flake, `term tests/session.rs::combining_marks_kept`, a timeout under load. It passed when rerun (23/23).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 678 passed, 0 failed, 3 ignored.
- Environment note: this worktree's `target/` was copied from `22nd-p3-t3`. The daemon and term test binaries had that worktree's path baked in, which caused "spawn daemon: NotFound" even after `cargo build -p twenty2nd-daemon`. I fixed it with `touch crates/daemon/tests/*.rs crates/term/src/lib.rs` (mtime only) to force a rebuild. It is not a code problem.
- Visual check: I rendered the page and the add band through the sheet host at 2×; both look right. Since then, the dropdown fix stopped the "Quota warning level" row from overlapping the next row.

## Concerns

1. **Main-window keyboard while a band is open in Settings.** The main window still gates its shortcuts and terminal keyboard on `accounts.has_dialog()`. So while an add/remove band is open in the Settings window, typing in the main window reaches neither the terminal nor the shortcuts until the band is closed. Before, the band was modal over the whole window, so this was consistent. The fix would be to gate only on bands drawn in the main window, but headless tests embed the viewport and share input, so I left it. Worth a ruling.
2. **Band layout at the 640 pt page width.** The add band's caption ("esc cancels · enter …") runs under the CANCEL / ADD AND LOG IN buttons. This is `accounts_view` band layout I did not restyle (restyle-only scope).
3. **I edited Task 3's `rows.rs`:** `section_sub`, `block`, and the `dropdown_row` cursor fix. Task 9 also draws with `dropdown_row` and benefits from the fix. There may be a small merge overlap if Task 9 touches `rows.rs`.
4. **The Claude sub reads 15 minutes, not the mockup's 5**, because the poll interval is 15 minutes today. The brief anticipated this.
5. **The Keychain row** is shown when `cx.platform == Platform::Mac`. Before, it was shown on every platform.

## Fix round 1

**Commit:** `settings: accounts bands no longer block the main window` (on top of 0be3120)

### Changes
- **Important — main-window keyboard.**
  - New `WorkspaceView::accounts_band_here()`: true only when an accounts band is open *and* the Settings window is hosted as the in-window sheet. It uses the new `SettingsWindow::host()`, i.e. the instance's host, so sheet-host tests keep today's behaviour.
  - It replaces `accounts.has_dialog()` at four sites:
    - command intake (all shortcuts);
    - `launcher_ui` (the launcher is no longer closed);
    - the CHANGES keys;
    - the terminal `keyboard` flag (computed before the `views.entry` borrow).
  - With the production `Host::Viewport`, a band in Settings now leaves the main window's typing and shortcuts alone.
  - `popover_ui` still closes the ⚙ popover when a band opens (unchanged).
- **Stale login failure.** The "Login failed" notice is now a `button_row` with a "Dismiss" button → `ScreenEvent::DismissProblem` → `problem = None`. This clears the row and the ⚙ dot. A started login still clears it too (`login_started`). I did not clear it when Settings opens, because that would hide the reason exactly when the owner comes to read it.
- **Wording.** The "Add account" row's button now reads "Add…".
- **Formatting of `accounts_screen_tests.rs`** (an `include!`): ran `rustfmt --edition 2021` on the file. That removed the blank line after `fn a_running_pane_keeps_…` opened and the trailing blank line, and wrapped every line over 100 characters. `rustfmt --check` on the file is clean.
- **Test adjustment.** `guard_an_accounts_band_still_works_after_the_popover` now uses the sheet host. Headless, the embedded Settings viewport shares the main window's input, and the terminal, no longer blocked, would take the typed label.

### Tests (written first; RED, then GREEN)
- `a_band_in_the_settings_window_leaves_the_main_keyboard_alone`:
  - with Viewport and the remove band open, `Event::Text("x")` reaches the terminal, ⌘T opens the launcher, and the band stays open;
  - with the sheet host, the band keeps the keys.
  - RED: "typing reaches the terminal" failed.
- `a_login_failure_dot_clears_when_dismissed`: `login_failed` → dot plus reason shown → clicking Dismiss → dot and reason gone. RED: no "Dismiss" on screen.
- `the_screen_lists_installed_tools_and_their_accounts` now also asserts "Add…". RED: "its button".

### Commands and output
- `cargo test -p twenty2nd`: 680 passed, 0 failed, 3 ignored (the hand-run PNG tests).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 680 passed, 0 failed, 3 ignored.
- `cargo fmt --all -- --check` and `rustfmt --edition 2021 --check crates/app/src/accounts_screen_tests.rs`: clean.
- The three clippy runs (all targets; lib/bin; `x86_64-pc-windows-msvc --all-targets`) with `-D warnings`: clean.
