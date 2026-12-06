### Task 5: Tab bar preferences applied

**Files:**
- Modify: `crates/app/src/tabs.rs` (`TabBarOptions`, capsule drawing, a vertical strip), `crates/app/src/group_view.rs` (`bar_and_body`, `drop_target`), `crates/app/src/chrome.rs` (title strip), `crates/app/src/workspace_view.rs` (`groups_ui`, `group_bar`, `tab_drop`), `crates/app/src/sidebar.rs` (audit only if a new radius appears)
- Test: `tabs.rs`, `group_view.rs`, `chrome.rs` tests, `group_tests.rs`

**Interfaces:**
- Consumes: Task 2 `Prefs { tab_bar_position, tab_bar_behaviour, status_on_tabs, coloured_tab_icons }`.
- Produces:
  - `TabBarOptions` gains `show_status: bool`, `icons: TabIcons`, `vertical: bool`. `status_on_tabs = false` → no status mark on capsules (close on hover stays). `TabIcons::ActiveOnly` → inactive capsules draw the plate in `t().surface` with a `t().faint` glyph; `Never` → every capsule does; `Always` = today (R16).
  - `pub const SIDE_TABS_W: f32 = 200.0;` `group_view::bar_and_body(rect: Rect, position: TabBarPosition) -> (Rect, Rect)` — Above: bar on top (today); Below: bar at the bottom; Left/Right: a `SIDE_TABS_W` column (clamped to 40 % of the group) beside the body, capsules stacked 30 px tall with 6 px gaps, full column width; drag-to-reorder and drop targets use y in vertical bars.
  - `chrome::title_strip_height(position: TabBarPosition, behaviour: Visibility, p: Platform, sidebar_hidden: bool) -> f32` — Above + Always/OnHover: the bar is the title row (today); Left/Right/Below: 36 px strip holding the sidebar toggle (Windows: at its left), the eye/⌘ buttons at its right and a drag area elsewhere (spec call 3: only the tabs move); Hidden: 12 px drag strip, except Mac with the sidebar hidden, where the strip stays 36 px for the traffic lights and toggle.
  - `Visibility::OnHover`: bar space reserved, capsules drawn only while the pointer is in the bar rect or a tab drag is active; otherwise the rect is a drag area. `Hidden`: no bars at all; shortcuts still switch tabs.
- Existing behaviour stays in every position: groups, drag to reorder and between groups, merge on group close, the `+` launcher, the corner eye/⌘ buttons.

- [ ] **Step 1: Write the failing tests** `status_mark_hidden_when_setting_off`, `icons_active_only_and_never`, `below_puts_bar_under_body`, `left_and_right_stack_capsules_vertically` (no overlap, 20 tabs scroll), `drag_reorder_works_in_vertical_bar`, `hover_bar_reserves_space_and_draws_on_hover`, `hidden_bars_keep_a_12px_drag_strip` (Mac sidebar shown → 12; Mac sidebar hidden → 36), `side_positions_keep_toggle_and_corner_buttons` (Mac and Windows), `drag_region_excludes_buttons_in_every_position`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `tabs: bar position and behaviour, status and icon colour from settings`.

