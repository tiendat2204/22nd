# Task G6 report: status line, quota popover, notify chip menu

**Status:** DONE (with concerns below). Worktree `../22nd-gp-g6`, branch `gp-g6`, base 4b9922f.
**Commit:** 5c62c1c `app-gpui: status line, quota popover and chip menu` (one commit: the WIP left by the stopped agent plus this run). Not pushed or merged.

## Main workspace (moves; egui unchanged in behaviour)
- `core::accounts::quota::popover` (new module): the popover's width, every texts constant (title, refresh tip, Manage accounts, Open Settings, Details, the no-tools text, the `quota` label), `tool_name`, `update_text`, `section_bars`, `percent`, `bar_line`, plus the geometry constants (PAD, HEAD_H, BUSY_H, UPDATE_H, TOP_H, LABEL_H, BAR_ROW_H, BAR_H, PCT_W, BTN_H, BUTTONS_H, MARGIN, MIN_SECTIONS_H, LOGO, GAP, TICK) and `sections_height`. egui's `quota_popover.rs` now imports all of them; its own constants are gone. A new test is `popover_texts_and_section_bars`.
- `core::accounts::view`: `account_badge` moved here from `app/controls.rs` (re-exported there). Its test `account_badge_per_status` moved 1:1. Also new: `PICKER_PAD`, `PICKER_ROW_H` (moved from `app/accounts_view.rs`) and `PICKER_NAME_X`.
- `design::status`: `BadgeFill`, `BadgeFont`, `BadgeLook` and `badge_look_in` (the badge look table) moved here from `ui/badge.rs`. `ui::badge::badge_look_in` converts the table to egui colours, so the egui output is identical. The new design test is `badge_caps_follow_their_font`.
- `core::notify::NotifyChip::menu_items` (the chip menu's four rows) moved from egui's `status_line::chip_menu`, with the new test `chip_menu_items_follow_the_chip`.
- Files touched in `crates/app`: `controls.rs`, `quota_popover.rs`, `accounts_view.rs`, `status_line.rs` (imports and table moves only). None of them is a C12a file. `controls.rs` is also G5a's file; my only change there is the `account_badge` re-export.

## app-gpui (new)
- `src/status_line.rs`:
  - `status_line(model, theme, on_action) -> StatusLine` (RenderOnce), with the builders `.on_diff(f)` ("Show changes" click), `.width(w)` and `.now(t)`.
  - The pure `plan(model, measure, theme, width, now)` is egui's layout algorithm. It cuts the location to LOCATION_SHARE and the notices to NOTICE_SHARE, keeps segments with `keep_by_priority`, steps the usage detail down with `choose_usage_detail`, and shows the tab list only when it fits.
  - Segments carry debug selectors (`status-clock`, `status-pid`, `status-quota-claude`, …).
  - Also here: `bar()` for usage bars and `logo()` for provider logos (cached `RenderImage` built from design's rasters, BGRA).
  - The chip's menu state lives with the chip (`window.use_keyed_state`). The status line stays a function of the model.
- `src/badge.rs`: the 18 pt badge over design's look table: solid, none, or hatched fill (gpui `pattern_slash` over `hatch_base` with a rule border); glyph, signed-in square, CAPS letter spacing. `badge_width` follows egui's formula.
- `src/popover/quota.rs`, `QuotaPopover` entity:
  - API: `new(cx)`, `open(anchor)`, `close()`, `toggle`, `is_open`, `render_with(panel, usage, update, window, cx) -> AnyElement`, `last_model()`, `scroll_handle()`. It emits `PopoverEvent::{Manage, OpenGeneral, OpenSettings, Refresh}`.
  - The pure `model()` builds the `PopoverModel`: sections, bars with `—` / `faint`, picker rows with badges.
  - Keyboard: it takes the focus in the `Popover` context while open and restores it when it closes. The first Esc folds the picker; the second closes the popover.
  - Clicks: an outside click closes it. Sections scroll inside the capped height (`sections_height` of the room beside the anchor).
  - Idle: a 60 s tick runs only while open.
- `src/popover/chip_menu.rs`: `chip_menu(chip, anchor, focus, on_action) -> Popover`. It has one kit `toggle` per `menu_items` row and stays open so several rows can be flipped. Esc and outside click close it.
- `palette::contrast_pairs`: 23 G6 pairs appended. All pass 4.5:1 in Dark and Light.
- Deps: `twenty2nd-accounts` (path; already in core's graph) and `image = 0.25` (no default features; the version gpui already builds) for logo frames.

## Tests
- `tests/status_line.rs` (14):
  - status line: `narrow_drops_lowest_priority_first`, `notice_outranks_everything`, `status_line_has_one_usage_part_per_provider`, `quota_hidden_from_status_bar_when_off`, `chip_menu_toggles_keep_awake_and_notifications`;
  - popover: `popover_shows_every_window_of_the_active_account`, `popover_shows_a_dash_for_unknown_quota`, `popover_shows_a_grey_dash_when_quota_is_off`, `popover_picker_switches_the_account`, `first_esc_folds_the_picker_second_closes_the_popover`, `outside_click_closes_popover`, `popover_keeps_keys_from_the_terminal_and_idles` (host render count flat over 2 s of fake clock while open), `a_long_picker_scrolls_inside_a_capped_popover` (41 rows, 600 pt window), plus an extra `popover_buttons_emit_and_close`.
  - The popover tests run a real `AccountsPanel` on a temp root and a fake `$HOME` (probe → no PATH, `Waker::noop`). Quota comes in as `ProviderUsage`; no usage service, no network.
- In-file unit tests: `badge::widths_follow_egui_s_formula`; `status_line::{wide_keeps_everything_and_the_tabs, plan_drops_in_priority_order, usage_gives_up_reset_texts_before_the_group}`; `popover::quota::closed_panel_has_no_sections`.
- GPUI Gate, all clean: fmt, `clippy --all-targets -D warnings`, `cargo test` (53 lib + 1 + 12 + 10 + 14 + 8 = 98), the `tree` egui/winit check (empty), and the one-gpui check (empty). `build --release` was skipped (no release builds unless for a screenshot, per the dispatch rules).
- Main Gate, all clean: fmt, the three clippy lines including Windows, `cargo test --workspace --no-fail-fast` = 1672 passed. The light scheme (`-p twenty2nd`) gives 436 passed, 3 ignored. `check-standalone` is ok, and core/design have no egui in `cargo tree`.
- Flake: the `twenty2nd-ui` doctest failed twice on a missing or stale design/core rlib. That was the shared target being rebuilt by another worktree (it named a `BadgeFill` from a different build). After a touch and a rerun of `-p twenty2nd-ui --doc` it passed.

## Concerns / deviations
1. **TDD order.** The previous agent's main-workspace moves were already WIP. The gpui view tests were written after the views, not before. Every brief test exists and passes, but the "Expected: FAIL" run was not observed.
2. **`render_with` signature.** It takes `panel: &mut AccountsPanel`, not `(panel, view)`: the `AccountsView` lives inside the panel (`view_mut`), so passing both would be a double mutable borrow. It also takes `usage` and the update tag.
   - Panel changes from clicks are queued and run at the next `render_with`, so **the owner must `cx.observe(&popover, |_, _, cx| cx.notify())`** (documented in the module; G5a / G9b must do this).
3. **An extra `PopoverEvent::OpenSettings`.** It is needed for parity: egui's "Open Settings" opens the last page, and "Details" maps to `OpenGeneral`.
4. **Not exact pixel copies of egui.**
   - Group separators are a `rule` hairline instead of a `COLOR_G3` "│" glyph (G3 on bg is below 4.5:1). They keep the glyph's width.
   - The hatch uses gpui's `pattern_slash`, which is not window-anchored like egui's.
   - The chip menu uses kit switches and stays open after a click (egui's checkbox menu); owner to judge.
5. **Diff click.** The status line signature has no diff callback, so `.on_diff()` was added as a builder. The CHANGES hookup is G8 / G5a.
6. **Carry check: spinner in `.cached()` views.** No spinner is used here (the busy row shows a static LoaderCircle glyph, like egui), so the carry does not apply.
7. **Hand check (owner):** look at the popover (logo crispness at 1x/2x, picker row badges), the chip menu position above the status line, and the status line at narrow widths.
8. **G5a conflict risk.** `controls.rs` is also G5a's file; my change there is a single `pub use` line.

## Fix round 1

Commits:
- 71eb815 merges gpui-port 0d32db1 (G3, G4, C12a). Conflicts were in palette.rs (resolved to the union: G6 pairs, the G3 pair, then `pairs.extend(sidebar::contrast_pairs)`), Cargo.toml (gpui-port's `image` + `smallvec` kept) and Cargo.lock (taken from gpui-port, then regenerated). workspace_view.rs was not touched.
- The fixes are in the "fix round 1" commit on top of it (`git log -1`).

Important:
1. **The popover now notifies its host itself.**
   - `render_with` stores `window.current_view()`. Every handler, the Esc fold or close, the outside-click dismiss and the minute tick call `poke`, which notifies the popover entity and that host view. Owners no longer need `observe`.
   - Account actions apply at once: a picked login emits `PopoverEvent::Act(AccountAction::Select(..))` and refresh emits `PopoverEvent::Refresh`. The host runs `panel.act(..)` in its subscription. Only the picker fold/unfold (view state) is still queued, and it lands on the poked redraw.
   - `PopoverEvent` is now `Clone`, not `Copy`.
   - Every popover test host now has no `observe` and is drawn through `AnyView::cached`. The new test `popover_redraws_a_cached_host_without_observe` covers the minute tick, the picker unfold, the Esc fold and close drawn, and the focus back on the terminal.
   - Check: with the host notify disabled, 3 tests fail (that one, `first_esc_…` and `popover_keeps_keys_…`).
   - `popover_picker_switches_the_account` asserts the Select reached the panel right on the click.
2. **Logos are monochrome.** LogoImages, logo and logo_image are deleted. Both views use G4's `kit::logo::logo` tinted `dim` (status line) or `fg` (popover section). The `image` dep stays because kit::logo uses it.

Minors:
4. **Chip menu focus.**
   - Closing it gives the focus back, or blurs when there was nothing to give it back to.
   - Its state now lives at status-line level, so a chip dropped at a narrow width closes its menu and restores focus.
   - Tests: `chip_menu_closes_when_the_chip_is_dropped`, and `chip_menu_toggles_…` now checks typing is kept from the terminal while the menu is open and reaches it after Esc.
5. Each segment's id is `NamedInteger(selector, index)`, so notices are unique.
6. The Refresh docs are corrected. `popover_buttons_emit_and_close` asserts the host ran `AccountAction::Refresh` on the panel.
7. egui `accounts_view.rs` uses core `PICKER_NAME_X`. The unused `quota::popover::bar_line` and its test line are removed.
8. New test `diff_click_shows_changes` covers the on_diff click.

Gate (same rules):
- Main: fmt, clippy ×3 and check-standalone are clean. `cargo test --workspace` = 1681 passed, 0 failed. The light scheme gives 428 passed, 3 ignored; it was 436 before the merge, and the drop comes from C12a moving app tests to core.
- app-gpui: fmt, clippy and both tree checks are clean. `cargo test` = 164 passed (status_line 17).
- No flakes this round.

Not changed (carried, owner calls): the chip menu stays open with switches (P31); the hairline separator and the pattern hatch (G12 hand check).
