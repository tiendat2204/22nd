### Task 10: Phase-4 check

- [ ] **Step 1:** All Global-Constraints commands are clean. Also run `scripts/icon/make-icon.sh --check`.
- [ ] **Step 2:** `git diff 35eb24f -- Cargo.lock`: no new `[[package]]` except `window-vibrancy` and its own needs (if Task 9 shipped), and `objc2*` versions unchanged.
- [ ] **Step 3:** Run `scripts/measure-rss.sh --idle 10` with a `settings.json` in its temp home: Classic, 22nd Dark. Expected: ≤ 150 MB, compared with phase 2's 120.0 MB; idle CPU within 0.5 pp of 0.40 % / 0.10 %. Repeat with Moss and with an imported theme selected. If Glass shipped: also with `interface_style = "glass"`, giving the RSS delta against Classic and idle GPU % (Activity Monitor). The total must still be ≤ 150 MB.
- [ ] **Step 4:** Check the update flow in a release build. "Check now" against GitHub shows "22nd is up to date" for v0.1.0, or Available if a newer release exists. A relaunch within a day starts no `curl` (`last_update_check` unchanged; no curl child in `ps`). Turn the network off → "Couldn't check for updates", no badge.
- [ ] **Step 5:** Screenshots from a temp `TWENTY2ND_HOME` with `settings.json` set:
  - Dark: 22nd Dark, High Contrast, Saigon Night, Moss, Amber.
  - Light: 22nd Light, Paper, Mint, Mist.
  - One imported Ghostty theme.
  - The Themes page and the General page (update card + icon tiles), in Dark and Light.
  - The Dock/taskbar with each app icon.
  - If shipped: Glass over a white and over a black desktop, checking that sidebar text reads.

  Compare with mockup v5 and list the differences for the owner.
- [ ] **Step 6:** Commit fixes only. Push only on the owner's go-ahead.

## Parallel batches (for the controller)

- **Batch A (start now; no phase-3 names):** Tasks 1, 2, 5, 8 in separate worktrees.
  - Shared files: `crates/ui/src/lib.rs` (Tasks 1 and 2 each add a `mod` line) and the root `Cargo.toml` (Task 8 only).
  - Merge 1 → 2 → 5 → 8.
- **Batch B (after phase 3 is merged into main, plus Batch A):** Tasks 3 (needs 1, 2), 6 (needs 5) and 7 in parallel. Files more than one task edits:
  - `crates/app/src/settings.rs`: Tasks 3, 6, 7 and later 9 add fields, per-key load entries and `Prefs` fields; additive, keep each task's fields in its own block.
  - `crates/app/src/main.rs`: Task 3 (store load; gate-stage `apply_with`), Task 6 (checker handed to the view), Task 7 (`with_icon`).
  - `crates/app/src/settings_window/general.rs`: Task 6 owns the top (update card and its two rows, `LABELS`); Task 7 adds the "App icon" section directly after it.
  - `crates/app/src/workspace_view.rs`: Task 3 (apply at the top of `ui`), Task 6 (launch action, `take_finished`, `gear_badge`, `PageCx`), Task 7 (`IconSync` after the apply).
  - `PageCx` in `settings_window/mod.rs`: Task 4 adds `themes`, Task 6 adds `updates`.
  - Merge 3 → 6 → 7.
- **Batch C:** Task 4 (needs 3) and Task 9 (needs Task 8 PASS and phase 3). Both edit `settings_window/interface.rs` (Task 4: tint row; Task 9: style row) and `settings.rs`. Merge 4 → 9. If Task 8 failed on both platforms, Task 9 is dropped and Task 8's Step 5 "failed" branch applies.
- **Then:** Task 10.
- **Phase-3 names consumed** (contract as refined by the phase-3 plan):
  - `Settings`, `Settings::load`, `Settings::save`, `Settings::prefs`, `Prefs`, `Prefs::dim_level`, `SharedSettings`, `theme::scheme_override`.
  - `WorkspaceView::{set_settings, settings_changed}`.
  - `SettingsWindow::open(Option<Page>)`, `Page::{Themes, General, visible, labels}`, `PageCx<'a>`.
  - `rows::{Rows, section, card, toggle_row, segmented_row, dropdown_row, button_row, info_row}`.
  - Page `show` + `LABELS` in `general.rs` / `interface.rs`.
  - `interface::glass_supported()`.
  - `quota::needs_attention(usage, warn_pct)`.
- **Refinements this plan makes on top of phase 3** (no phase-3 change needed; phase 4 edits these itself):
  - `PageCx` gains `themes: &ThemeStore` (Task 4) and `updates: &UpdateChecker` (Task 6).
  - `Settings` gains `dark_theme`, `light_theme`, `tint_with_theme` (Task 3); `update_channel`, `auto_update_check`, `last_update_check` (Task 6); `app_icon` (Task 7); `interface_style` (Task 9).
  - `Prefs` gains `themes: ThemePair` (Task 3), `app_icon` (Task 7) and `interface_style` (Task 9). `Prefs::dim_level`'s `None` case reads `Theme.inactive_dim` (Tasks 1 and 3).
  - `glass_supported()` delegates to `crate::glass::supported()` (Task 9).
  - The `Theme` struct gains `inactive_dim` (Task 1), so a phase-3 test that builds a `Theme` literal (none expected) would need it.
