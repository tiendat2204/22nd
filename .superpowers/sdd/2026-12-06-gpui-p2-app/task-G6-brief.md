### Task G6: status line, quota popover, notify chip menu (M-L)

**Files:**
- Create: `crates/app-gpui/src/{status_line.rs, popover/mod.rs, popover/quota.rs, popover/chip_menu.rs}`
- Modify:
  - `crates/core/src/accounts/quota.rs`: gains the pure helpers of `crates/app/src/quota_popover.rs` that the popover needs: tool names, section titles, the refreshed text.
  - `crates/app/src/quota_popover.rs` (imports)
- Test: in-file; `crates/app-gpui/tests/status_line.rs`

**Interfaces:**
- Consumes:
  - C9a: `models::status::{StatusModel, Segment, Part, segments, keep_by_priority, usage_items, choose_usage_detail, usage_tooltip, LOCATION_SHARE, NOTICE_SHARE}`, `models::measure::Measure`.
  - C10: `accounts::quota::{Bar, ProviderUsage, level_color, QuotaCell}`, `accounts::view::{AccountsView, PickerRow, picker_rows, AccountAction}`, `accounts::panel::AccountsPanel`, `notify::{NotifyChip, StatusAction}`.
  - G1b: kit, `GpuiMeasure`, `popover`.
- Produces:
  - `status_line::status_line(model: &StatusModel, theme: &Theme, on_action: Rc<dyn Fn(StatusAction, &mut Window, &mut App)>) -> impl IntoElement`, with segments dropped by `keep_by_priority` over `GpuiMeasure`.
  - `popover::quota::QuotaPopover` (entity):
    - `new(cx)`, `open(&mut self, anchor: Bounds<Pixels>)`, `close`, `is_open`;
    - `render_with(&mut self, panel: &mut AccountsPanel, view: &mut AccountsView, ...)`;
    - `Popover` context; the first Esc folds the picker, the second closes the popover;
    - emits `PopoverEvent::{Manage, OpenGeneral, Refresh}`.
  - `popover::chip_menu::chip_menu(chip: &NotifyChip, ...)`: the notify chip menu.

- [ ] **Step 1: Write the failing tests:**
  - `narrow_drops_lowest_priority_first`, `notice_outranks_everything`, `status_line_has_one_usage_part_per_provider`, `quota_hidden_from_status_bar_when_off`;
  - `popover_shows_every_window_of_the_active_account`, `popover_shows_a_dash_for_unknown_quota`, `popover_shows_a_grey_dash_when_quota_is_off`, `popover_picker_switches_the_account`, `first_esc_folds_the_picker_second_closes_the_popover`, `outside_click_closes_popover`, `popover_keeps_keys_from_the_terminal_and_idles` (`render_count` flat for 2 s while open), `a_long_picker_scrolls_inside_a_capped_popover`;
  - `chip_menu_toggles_keep_awake_and_notifications`.
  - Add the pairs to `contrast_pairs`.
- [ ] **Step 2: Run** `scripts/cargo.sh test status_line popover`. Expected: FAIL.
- [ ] **Step 3: Implement.** Move the popover helpers to core first, then run the Main Gate.
- [ ] **Step 4: Run** the tests (PASS), the GPUI Gate and the Main Gate.
- [ ] **Step 5: Commit** `app-gpui: status line, quota popover and chip menu`.

