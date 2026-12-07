### Task G5a: workspace shell: `WorkspaceCore` pump, groups, tab bars, panes, headers, dividers, zoom, mounts (XL)

**Files:**
- Create: `crates/app-gpui/src/shell/{mod.rs, pump.rs, groups.rs, tab_bar.rs, pane.rs, header.rs, dividers.rs, empty.rs, effects.rs}`
- Modify:
  - `crates/app-gpui/src/running.rs` (creates the `Shell`)
  - `crates/app-gpui/src/terminal/view.rs` (reads `core.terminal(id)`)
  - `crates/core/src/models/controls.rs` (new; moved from `crates/app/src/controls.rs`: `Action`, the plate / icon / tooltip table, the `PaneStatus → AgentState` table, on `Rgba`)
  - `crates/app/src/controls.rs` (re-export plus the egui drawing)
- Test: `crates/app-gpui/tests/{shell.rs, groups.rs, header.rs}`

**Interfaces:**
- Consumes:
  - C12a: `workspace::core::{WorkspaceCore, Tick}` (`new`, `tick(now, focused, window_focused) -> Tick`, `terminal`, `terminal_mut`, `terminal_ids`, `terminal_count`).
  - C12b: `WorkspaceCore::{run(Command) -> Effects, frame_mut() -> &mut FrameCache, focused_body, sidebar_model, status_model, tab_info, header_fit, HeaderFit, pane_header_right, pane_metrics, PaneMetrics, focus_pane, select, new_tab, split_group, close_group, group_action, sidebar_action, set_settings, settings_changed, set_accounts, poll_accounts, set_updates, start_update_check, daemon_row}`, `Effects`, `FrameCache`.
  - Also from C12b: the notify forwarder on `WorkspaceCore` that wraps `NotifyGlue::tick`. If C12b did not expose one, this task adds `WorkspaceCore::notify_tick(&mut self, now: Instant, window_focused: bool) -> Option<Instant>` in core (Main Gate).
  - C9b: `models::tabs::{TabInfo, Plan, VPlan, CapsuleLayout, TabAction, TabBarRects, TitleButtons, fit_widths, tools_mode, CAP_H, CAP_RADIUS, CAP_GAP, ICON_BOX, ACCENT_H, MIN_TAB_W, DOT_D}`, `models::group_geom::{bar_and_body, GroupGeom, BAR_H, SIDE_TABS_W}`, `models::frame::{frame_layout, FrameLayout, title_strip_height, toggle_rect, HIDDEN_STRIP_H, TRAFFIC_LIGHTS_WIDTH}`.
  - C3: `workspace::{groups, panes::{DIVIDER, DIVIDER_HIT, split_rect}, layout}`.
  - G2 / G3: `TerminalView`. G4: `sidebar`. G6: `status_line`, `QuotaPopover`, `chip_menu`. G9a: `settings_window::{open, SettingsHooks}`. G1: `waker_for`, `title_drag`, `SettingsStore`, `keymap`.
- Produces:
  - `shell::Shell` (entity):
    - `Shell::new(wiring: Wiring, paths: &Paths, window: &mut Window, cx: &mut Context<Self>) -> Self` builds `WorkspaceCore` the way egui's `start_view` does (`main.rs:96-140`): settings, update checker, epoch source, banner, in-process flag, `NotifyGlue::start`, and `AccountsPanel` plus the quota service when `wiring::accounts` gives a home. `backend.set_wakeup` goes to the shell's waker.
    - `core(&self) -> &WorkspaceCore`, `core_mut(&mut self) -> &mut WorkspaceCore`.
    - `views: HashMap<SessionId, Entity<TerminalView>>`.
  - `shell::pump::Pump`:
    - `on_wake(shell, cx)` and `on_timer` run `tick(Instant::now(), focused, window_active)` and the notify forwarder, drop the views in `tick.removed`, show `tick.messages`, then `cx.notify()`.
    - It keeps one pending timer at the earliest of `repaint_after`, the notify deadline and `Spinner::wants_frame`, never a periodic one.
    - `render` never calls `tick`.
  - `shell::effects::apply(shell, effects: Effects, window, cx)`:
    - `open_settings` → `settings_window::open`;
    - `font_step` → `set_font_size` on all views;
    - `open_launcher` / `toggle_changes` are recorded as `shell.pending_launcher` / `shell.pending_changes` flags, which G7 / G8 consume.
  - Every `Workspace`-context action → `command_of` → `core.run` → `apply`.
  - After layout, prepaint writes `core.frame_mut()`: pane areas, group bodies and bars, `tab_rects: TabBarRects` per group (one frame late, as in spike 4).
  - The title row is laid out by `frame_layout`: traffic-light room, sidebar toggle, the focused group's bar or title, eye with changes dot, ⌘, close group, `+`, all in `drag_area`.
  - Tab bars use `Plan` (horizontal; shrink to `MIN_TAB_W` 150, then scroll) or `VPlan` (Left / Right), with Always / OnHover / Hidden (12 px strip).
  - Panes are rounded in the gap, with the outline per setting and dimming per setting / theme. Dividers drag with clamping through core.
  - The pane header uses `header_fit` (buttons dropped in order), status text from `pane_header_right`, and the run age.
  - The empty state is a rounded card.
  - `SettingsHooks` are filled in.

- [ ] **Step 1: Write the failing tests** (Harness with `FakeBackend`). Twins of `workspace_view.rs` / `group_tests.rs` / `tabs.rs`, with the same names:
  - Startup and lifecycle: `start_opens_one_shell_in_first_worktree`, `split_then_typing_reaches_only_focused_pane`, `new_tab_and_worktree_switch`, `groups_survive_a_restart_and_their_sessions_reattach`, `saved_ids_of_another_epoch_are_not_bound`.
  - Groups: `focus_moves_between_groups_and_the_status_line_follows`, `closing_a_group_moves_its_tabs_and_stops_nothing`, `closing_the_last_tab_of_a_group_collapses_it`, `group_dividers_resize_and_stay_clamped`, `divider_drag_in_gap_resizes`, `click_in_gap_selects_nothing`.
  - Zoom: `zoom_command_shows_only_the_focused_pane`, `exited_zoomed_session_clears_zoom`, `one_pane_tab_has_no_maximize`.
  - Sidebar toggle: `toggle_button_hides_and_shows_sidebar`, `hidden_sidebar_keeps_traffic_lights_room`, `drag_region_excludes_buttons_in_every_position`.
  - Header: `header_buttons_run_commands_on_this_pane`, `narrow_pane_drops_buttons_in_order`, `header_button_tooltips_carry_their_shortcut`, `hidden_header_gives_the_body_the_whole_pane`, `outline_follows_setting`.
  - Tab bars: `many_tabs_shrink_to_min_without_overlap`, `bar_buttons_degrade_to_a_menu_but_never_vanish`, `hidden_bars_keep_a_12px_drag_strip`, `left_and_right_stack_capsules_vertically`, `program_plate_is_neutral_and_glyph_follows_tab_icons` (decision 11 mapping).
  - Review Focus:
    - `pump_ticks_and_notifies_without_render`: the window never draws; a session goes Running → Waiting with the window inactive; advancing time past the hold gives one delivery on the fake notifier and `render_count` unchanged (Review Focus 2).
    - `gpui_saved_layout_round_trips_through_core`: load `crates/core/tests/fixtures/layout-v2.json` and quit (save) → the bytes equal the fixture (Review Focus 3).
    - `removed_sessions_drop_their_views`: a new epoch on the fake backend → the old views are gone, no panic (Review Focus 4).
  - Idle: `idle_shell_renders_stay_flat` (`render_count` unchanged over 5 s idle with three shells).
  - Add the pairs to `contrast_pairs`.
- [ ] **Step 2: Run** `scripts/cargo.sh test --test shell --test groups --test header`. Expected: FAIL.
- [ ] **Step 3: Implement**, in this order:
  1. the `controls` move, then the Main Gate;
  2. the pump and effects;
  3. the groups and panes;
  4. the tab bars and title row;
  5. the headers.
  Take the capsule from spike 2 and the group layout from spike 4.
- [ ] **Step 4: Run** the tests (PASS), the GPUI Gate and the Main Gate. Hand check with `scripts/run.sh`: open three shells in two groups, split, zoom, quit, and reopen with the layout restored.
- [ ] **Step 5: Commit** `app-gpui: workspace shell over WorkspaceCore`.

