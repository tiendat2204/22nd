# Task 9 report: the ⚙ popover (Accounts & quota)

**Status:** DONE. Branch `ui-p1-t9`, commit `401e314` "app: accounts and quota move into the ⚙ popover" (in /Users/admin/WebstormProjects/22nd-ui-t9).

## What was built
- New `crates/app/src/quota_popover.rs`: `QuotaPopover { open }` with `ui(ctx, anchor, &mut AccountsPanel) -> PopoverOut { manage, open_settings }`, plus `is_open`, `toggle`, `close`.
  - Look: 330 px wide, `card` fill, 10 px corners, 1 px `rule` border, a soft black shadow. It sits 8 px above the ⚙ button (an Area pivoted LEFT_BOTTOM in the Foreground order, kept on screen).
  - Header: "Accounts & quota", then "refreshed …" (new `quota::refreshed_text`: just now / Nm / Nh / Nd ago / not refreshed yet) and a RefreshCw button that runs `AccountAction::Refresh`. Refresh now means quota and login states together, like the screen's refresh.
  - A busy line shows while an accounts job runs.
  - One section per installed provider: logo, name, and the active login on the right. With the picker usable, clicking that login opens the existing picker rows (inset 1 pt so they stay inside the border).
  - Under each section, every window in `ProviderUsage.all` gets a label line with "resets in …" (`reset_text`) and a full-width `draw_bar` with its percent in `level_color`. An unknown percent shows a grey bar and "—".
  - When `provider_usage` gives no report (quota off, or nothing fetched yet), the section shows one grey "quota" bar with "—".
  - "Manage accounts" opens the Accounts screen through `Command::OpenAccounts`. "Open Settings" is behind `SHOW_OPEN_SETTINGS = false`. If it were clicked it would open the Accounts screen too, until phase 3.
- Closing:
  - Esc closes the popover only when no accounts dialog is open. `AccountsPanel::dialog_ui` now takes the Esc itself and cancels the dialog; it runs before the popover in the frame.
  - A press outside the popover and outside ⚙ closes it, except while an accounts dialog is open, so clicks on the dialog don't close the popover.
  - ⚙ toggles it. Opening it folds the picker and closes the launcher, and the launcher closes it.
  - Manage, opening the screen with ⌘, and Settings all close it.
- Keyboard: the open popover holds the keyboard back from the terminal and the changes view, so its Esc and stray typing never reach the shell. When it is closed nothing changes. It never requests focus.
- Repaint: the popover asks for no repaint. The test shows the frame delay stays at the existing 1 s agent poll.
- `AccountsPanel`:
  - Removed: the old sidebar `ui()` and the `height` field and getter.
  - Added: `picker_ui`, `picker_open`, `toggle_picker`, `close_picker`, `can_pick`, `refresh_quota`, `quota_updated`, and a test-only `view_mut`.
- `AccountsView`:
  - The sidebar block (`ui`/`tool_ui`, header caption) became `picker_ui`, `is_open` and `close_picker`.
  - Removed as unused: the `busy` field and `set_busy`.
  - Its tests were moved over to `picker_ui`.
- Removed, now unused: `AccountAction::Manage` and the `controls::Action::{RefreshInline, ManageAccounts}` plates.

## Rulings
- **gear_badge:** `AccountsPanel` has no "needs attention" signal (I looked for banner, diverged and signed-out flags; none is exposed as attention). So `gear_badge` stays Task 7's single `quota::needs_attention(&active_usage())`, with any window at or above `BADGE_PCT` (80). There is no duplicate function.
- **Tests that went through the sidebar block:** none did. `manage_in_the_sidebar_opens_the_screen` called `act(Manage)` directly. I rewrote it as `manage_in_the_popover_opens_the_screen`, which clicks ⚙ and then "Manage accounts". Nothing was ignored, so there was nothing to un-ignore. The helper is `open_accounts(&mut Harness)` in `accounts_screen_tests.rs`, and `screen_harness` is now built on `accounts_harness(quota)`.

## Tests
I ran them first and saw them fail: compile errors because `popover` and `view_mut` did not exist yet. All of these are new and passing:
- `gear_opens_and_esc_closes_popover`
- `outside_click_closes_popover` (a click inside keeps it, a click on the panes closes it, ⚙ again closes it)
- `esc_with_account_dialog_closes_dialog_first` (review focus)
- `an_account_dialog_still_works_with_the_popover_open` (type a label and press Enter in the add band while the popover is open; the account gets added)
- `popover_shows_every_window_of_the_active_account` (5h, 42%, resets in 2h, refreshed, no Codex)
- `popover_shows_a_dash_for_unknown_quota`
- `popover_shows_a_grey_dash_when_quota_is_off`
- `popover_picker_switches_the_account`
- `popover_refresh_goes_through_the_service`
- `popover_keeps_keys_from_the_terminal_and_idles`
- `manage_in_the_popover_opens_the_screen`
- `quota::refreshed_text_cases`
- `quota_popover::popover_text_contrast_on_card` (fg, dim, faint, running, waiting, error on `card`, ≥ 4.5:1, in both themes)
- `toggle_opens_then_closes`
- `only_the_open_tool_draws_its_rows`

There is also an ignored `popover_screen` test that writes a PNG (`TWENTY2ND_SCREENS=<dir> cargo test -p twenty2nd popover_screen -- --ignored`). I looked at the render: it matches the mockup layout.

Verification:
- `cargo test --workspace`: green (twenty2nd 512 passed, 3 ignored).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 512 passed.
- `cargo clippy --workspace --all-targets -D warnings` on macOS and on `--target x86_64-pc-windows-msvc`: clean.
- `cargo fmt --check`: clean.
- No daemon left running.

## Concerns / notes
- Rounded corners and the shadow follow the brief, but they would trip `assert_portfolio_shapes` if a future whole-app shape audit runs with the popover open. No current test does that.
- In real use, no popover action opens an add/remove/log-out band (the picker only selects). So the dialog-over-popover tests open the band with the test hook `view_mut().start_add`.
- A side fix: before this change, an accounts band on the workspace had lost its Esc once Task 7 stopped drawing the sidebar picker. `dialog_ui` now handles that Esc.
- The quota-off bar label is "quota". It doesn't say whether quota is turned off or simply not fetched yet.

## Fix round 1

Commit `253d97f` is the fix commit, on top of the controller's merge baad3de. No rebase or reset.

- **Important 1 (one Esc closed both a band and the popover):**
  - `WorkspaceView::popover_ui` now closes the popover, and folds the picker, whenever the launcher, a workspace band (`self.dialog`) or an accounts band is open. That also settles the stacking, since both are in `Order::Foreground`.
  - New test: `a_dialog_band_closes_the_popover_and_esc_closes_only_the_band`. It opens the popover, presses ⌘O (add repo), and checks the band is open and the popover closed. Then one Esc closes the band and nothing else.
- **Important 2:** the accounts-band tests became `guard_an_accounts_band_closes_the_popover_and_takes_the_esc` and `guard_an_accounts_band_still_works_after_the_popover`. Their doc comments say the state can't be reached in normal use, because `close_screen` cancels the bands. They now expect the band to take over: the popover closes and Esc closes the band.
- **Codex A (no height cap):**
  - The popover height is capped to the space above ⚙, minus the 8 px gap and an 8 px margin. The provider sections sit in a vertical `ScrollArea` (minimum 60 pt). The header, busy line and "Manage accounts" row stay outside it, so they're always visible.
  - `QuotaPopover::rect()` (test only) exposes the drawn rect.
  - New test: `a_long_picker_scrolls_inside_a_capped_popover`. With 16 accounts plus System at 800×500, the popover stays on screen, the header and buttons are visible, Team16 starts out of view, and scrolling brings it into the popover.
  - The test harness got a `size` field (default 1280×800).
- **Codex B (refresh time):** "refreshed …" now uses the new `quota::last_success`, the newest `last_ok` (or an Ok `latest`). The bars still use `latest`. `quota::last_updated` is unchanged; the Accounts screen still uses it. New test: `last_success_survives_a_later_failure`.
- **Minor 4:** `popover_text_contrast_on_card` now also checks fg and dim on `surface` in both themes.
- **RED check:** the new tests first failed to compile (`rect`, `last_success`). I then ran them with each fix taken out: `a_dialog_band…`, `a_long_picker…` and one guard test failed. With the fixes back in, all pass.
- **Verification:**
  - `cargo test --workspace`: green (twenty2nd 520 passed, 3 ignored).
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 520 passed.
  - clippy -D warnings, macOS all-targets and x86_64-pc-windows-msvc: clean.
  - fmt: clean.
  - No daemons left.
