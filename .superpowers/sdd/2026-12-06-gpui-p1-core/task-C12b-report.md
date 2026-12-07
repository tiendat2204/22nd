# Task C12b report: `WorkspaceCore` part 2

**Status:** DONE_WITH_CONCERNS (see "Concerns"). Branch `gp-c12b` in `/Users/admin/WebstormProjects/22nd-gp-c12b`, base `9ad2b22`. Not pushed or merged.

Commits (each passed the Gate before it was made):
1. `331937b` core: WorkspaceCore frame cache and minimum sizes (C12b 1/3)
2. `c0ee6d9` core: WorkspaceCore runs commands, tab/group/pane ops and dialogs (C12b 2/3)
3. `1333b65` core: WorkspaceCore runs commands and builds models; WorkspaceView renders only (the brief's message)

All three end with the `Co-Authored-By: Claude Opus 5.5` trailer.

## What moved (new files in `crates/core/src/workspace/`)

- `frame_cache.rs`: `FrameCache { panes_area, groups_area, group_bodies, group_bars, pane_areas, frame, tab_rects }` (all `geom`), `frame()` / `frame_mut()` / `focused_body()`, `PANE_HEAD_H`, `MIN_PANE`, `MIN_GROUP_W`, `MIN_GROUP`, `min_group`, `min_group_w`, `min_extent_ratio`.
  - **C9b carry:** each group bar's `TabBarRects` is replaced as a whole every frame the bar is processed (`TabBarRects::default()` while bars are hidden, i.e. `new_plate: None`), never field-patched. Bars not drawn keep their entry, exactly as egui memory did, so the launcher anchor is byte-identical.
- `commands.rs`: `Effects`, `run`, `run_shortcut` (the epoch-pending and launcher-open gate that `ui` applied to shortcuts), `open_launcher`, `launcher_anchor` (from `FrameCache.tab_rects` instead of egui memory), `launcher_live`, `launcher_outcome`, `launcher_pick`, the C8 helpers `launcher_rows` / `launcher_set_query` / `launcher_key` / `launcher_accept`, CHANGES (`open_changes`, `close_changes`, `changes_follow`), `sidebar_action`, `popover_opened`, `sync_agent_counts`, `set_accounts`, `accounts_band_here`, `poll_accounts`, `login_tab`, `sidebar_hidden`, and the settings and update check: `set_settings`, `refresh_prefs`, `set_updates`, `start_update_check`, `save_finished_update_check`, `set_in_process`, `settings_changed`, `save_settings_now`, `maybe_save_settings`, `set_glass`, `glass_wanted`. Also `lock_settings`, `CHANGES_DEBOUNCE`, `SETTINGS_SAVE_DEBOUNCE`, `SETTINGS_SAVE_RETRY`, `LAUNCHER_INSET`.
- `tabs_ops.rs`: everything on the brief's list, plus `pane_clicked`, `drag_group_divider` (the min-size clamp), `drag_pane_divider`, and `drag_source_group`. `new_tab`, `open_shell_tab`, `select`, `initial_selection` and `worktree_order` were moved by C12a and are not duplicated.
- `dialogs_flow.rs`: `Dialog` (+ `Dialog::busy`), `DialogOutcome` (+ a new `Submit` variant), `dialog` / `dialog_mut`, `open_add_repo`, `open_new_worktree`, `open_delete`, `terminals_in`, `confirm_delete`, `delete_verified`, `terminals_stopped`, `poll_dialog` (the job polling that used to sit inside the band closure and the widget fns), and `apply_dialog_outcome`.
- `models.rs`: everything on the brief's list (`sidebar_model`, `status_model`, `tab_info`, `focus_facts`, `launcher_input`, `header_parts`, `name_of`, `mark_of`, `pane_badge`, `status_counts`, `want_diff`, `launched_account`, `daemon_row`, `HeaderButton`, `HeaderFit`, `header_fit`, `pane_header_right` → `Rgba`, `reserved_status`, `short_age`, `RUNNING_TEMPLATE`, `PaneMetrics`, `pane_metrics`, all `HEADER_*`). Also:
  - `status_line_model` (`status_model` plus the chip, focus facts, quota and clock)
  - `pane_header_status`, `bars_in_title_row`, `changes_dot`, `dir_name`, `agent_badge`, `DIFF_MAX_AGE`
  - the notification glue's logic: `set_notify`, `notify_tick`, `focused_session_now`, `focused_pane_session`, `worktree_label`, `notify_status_actions`
- New `WorkspaceCore` fields:
  - `cache`, `settings`, `settings_root`, `prefs`, `scheme_override`, `settings_changed_at`
  - `updates`, `in_process`, `glass`, `settings_sheet`, `reveal_selected`
  - `dialog`, `launcher` (the core `launcher::Launcher` model), `launcher_group`
  - `changes`, `changes_gen`, `changes_opens`, `changes_jobs`, `changes_retarget`
  - `diff`, `diff_job`, `notify`
- `Drop` now saves a pending layout, then pending settings (the old `WorkspaceView::drop` order). `WorkspaceView` no longer implements `Drop`.

### Carries (controller ledger)
- **C12a early moves:** `select`, `initial_selection`, `worktree_order`, `other_keys`, `new_tab`, `open_shell_tab`, the fields `accounts` / `started` / `pending_select` / `removing`, and `maybe_start`, `clock(at)`, `terminal_or_insert` were already in core. They are reused here and not duplicated.
- **`tick` polls accounts.** `tick` now runs the egui frame's order:
  1. `tick_jobs`, then `poll_accounts`, then focus-gained (which tells the accounts and forces a refresh)
  2. `tick_sessions`, then `notify_tick`, then `maybe_start`
  3. `sync_agent_counts`, then `update_pane_statuses`
  4. `save_finished_update_check`, then the settings save, then the layout save

  `Tick` gained `effects: Effects` (a login tab asks to raise the window). New test `tick_polls_the_accounts_so_a_tick_only_frontend_starts` uses a real `AccountsPanel` over a temp `AccountsHome` and an empty login PATH, and drives `tick` alone. Red was confirmed: with `poll_accounts` removed from `tick`, it times out. egui still calls the pieces in place, in the same order as before.
- **C7 carry:** `FindBar::visible_only_mut()` had no caller anywhere (core, app, app-gpui), so it is removed. Being unused, neither the test-only nor the `pub(crate)` form would compile without a dead-code warning.
- **C8 carry:** the core now owns the launcher model. Frontends that drive it through `WorkspaceCore` get `rank` enforced: `launcher_set_query` ranks immediately, and `launcher_key` / `launcher_accept` rank before keying or accepting. egui's widget (`crates/app/src/launcher.rs`, now `Launcher<'a>` over `&mut model::Launcher`) keeps its existing order, unchanged.

## WorkspaceView after C12b (`crates/app/src/workspace_view.rs`)

- **Fields:** `core`, `platform`, `icon_sync`, `views`, `changes: Option<DiffView>` + `changes_seen`, `popover`, `settings_window`, `ctx`.
- **Methods:**
  - drawing and input: `ui`, `settings_window_ui`, `launcher_ui`, `changes_ui`, `popover_ui`, `title_strip_ui`, `groups_ui`, `group_bar`, `group_dividers`, `tab_drop`, `panes`, `pane_header`, `status_line`, `dialog_ui` and the dialog widget fns
  - free fns: `divider_drag`, `outline_pane`, `empty_state`, `gap_strips`, `pane_area`, `take_commands`
  - adapters: `apply_effects` (`Effects` → popover / Settings / window focus / repaint), `sync_changes` (the `DiffView` follows `core.changes_gen`), `run` (wrapper), `maybe_save` (repaint deadlines), `pane_header_right` (`Rgba` → `Color32`)
  - forwarders called by `main.rs`
- Each frame `groups_ui` writes `core.frame_mut()`: `groups_area`, then each bar's `tab_rects`, then bodies, bars and pane areas, all before any action runs. `ui` writes `frame` and `panes_area`.
- `notify_glue.rs` keeps only the forwarders `set_notify`, `notify_tick` (egui focus in, repaint out) and `focused_session_now` / `focused_pane_session`.
- `grep -c "fn " crates/app/src/workspace_view.rs`: **226 → 194**. Most of the remaining count is the tests module (about 110) and `#[cfg(test)]` forwarders.

## Behaviour-preservation notes

- The moved fn bodies are textually the original apart from:
  - `self.core.` → `self.`
  - `to_core` / `to_egui` dropped where the values are now core geometry
  - `self.changes = None` → `self.close_changes()`
  - `self.popover.close()` and `self.settings_window.open(..)` → `Effects`
  - `self.views.remove` → handled by `sync_views` right after `apply_dialog_outcome`
  - `ctx.send_viewport_cmd_to(Focus)` → `Effects.focus_window`
- **Dialogs.** The polling that ran inside the band closure now runs right before it in the same pass (`poll_dialog`). The closure returns that outcome without drawing the body, exactly as before. Submit (Enter or the button) now returns `DialogOutcome::Submit`, and the core spawns the add/create job right after the band, in the same pass. Esc-cancel cannot fire on a Submit frame, which matches the old behaviour, where `busy` was already set.
- **CHANGES.** `core.changes` is the source of truth. The app's `DiffView` is rebuilt whenever `core.changes_gen` moves, once per open or close, matching the old `DiffView::open` points. A view a test injects directly (`visual_check::changes_state`) is left alone until the core changes it.
- **Popover.** `sidebar_action(OpenSettingsPopover)` returns `toggle_popover`. The app toggles the popover and, when it opens, calls `popover_opened`: the same steps in the same order as before.
- `accounts_band_here` reads `core.settings_sheet`. `ui` sets it from `settings_window.host()` at the top of every frame, before any reader runs.
- `start_update_check` takes the `wake` closure, so egui keeps `request_repaint_of(ROOT)` exactly.
- `daemon_row`, `status_model` and the rest read the same fields as before.

## Tests

- **Count:** `cargo test --workspace -- --list | grep -c ': test$'`
  - Before: **1687** (measured on the base at the start).
  - After: **1781 (+94: 2 in `frame_cache.rs`, 92 in `workspace/tests/`)**.
  - After commit 1 it was 1689 (2 `frame_cache` unit tests). One gate run printed 1683 while a parallel task was rebuilding the shared target. A rerun printed 1689/1691. That number is noise from the shared `CARGO_TARGET_DIR`; the per-file `#[test]` diff below is exact.
- **New core tests:** 92 in `crates/core/src/workspace/tests/{commands,dialogs,groups,models}.rs` (shared rig in `tests/rig.rs`), plus 2 in `frame_cache.rs`.
  - 81 of them carry the same name as an app test and assert the same values, driven through `run`, `tabs_ops`, `drop_tab`, `apply_dialog_outcome`, `launcher_*`, `sidebar_action` or `tick`.
  - The others are new: `tick_polls_the_accounts_so_a_tick_only_frontend_starts`, `add_repo_submit_adds_and_selects_it`, `new_worktree_submit_creates_the_branch_and_selects_it`, `cancel_closes_the_dialog`, `changes_hide_the_watched_pane`, `sidebar_actions_select_collapse_and_open_the_popover`, `sidebar_model_lists_repos_selection_and_deletable_worktrees`, `status_model_names_the_place_the_tabs_and_the_notices`, `focus_facts_follow_the_selected_worktree`, `notify_tick_tracks_the_sessions_and_the_focus`, `split_refuses_a_pane_too_small_and_says_so`.
- No app test was removed or weakened. Edits to app tests are harness paths only:
  - fields → `view.core.<field>`
  - frame-cache fields → `view.group_bodies()` etc. (test accessors in egui rects)
  - `MIN_GROUP.to_core()` → `MIN_GROUP`
  - test-module imports
- **TDD.** The core implementation moved before the new tests were written, so I could not show a red step for most of them; `tick_polls…` is the exception (red confirmed). Instead I ran mutation checks; each is caught by at least one test:
  - `tick` without `poll_accounts`
  - `launcher_set_query` without `rank`
  - a Join on the tab's own group
  - `close_confirmed` without its epoch check
  - the CHANGES debounce removed
  - a delete that ignores spawns in flight
  - `focused_session_now` ignoring CHANGES
  - `step_worktree` without `reveal_selected`
  - Close shortcuts not dismissing CHANGES

  Two tests were too weak at first and were strengthened so they caught their mutant: `close_band_from_another_epoch_does_nothing` now waits for the kills, and `close_shortcuts_only_dismiss_changes…` settles before comparing calls. One mutant survived: `poll_dialog` without its own epoch check. The scoped backend already fails the stop job across lineages, so the check is defence in depth; the app test has the same property.

### App tests not re-expressed in core (82 of 163)
- **Rendering, shape, pixel or egui-input only.** These assert painted shapes, text, rects, tooltips, ids, the pointer path or key events:
  - `two_groups_have_their_own_bars_without_id_clash`, `escape_cancels_a_drag`, `dragging_a_tab_down_the_left_column_reorders_it` (egui drag geometry); the core equivalents are the `drop_tab` tests
  - `group_screens`, `launcher_screens`, `launcher_passes_the_shape_audit`, `large_text_keeps_the_sidebar_head_and_passes_the_audit`, `harness_runs_dark_through_settings`
  - `toggle_button_hides_and_shows_sidebar`, `hidden_sidebar_keeps_traffic_lights_room`, `drag_region_excludes_toggle`, `drag_region_excludes_buttons_in_every_position`, `side_positions_keep_toggle_and_corner_buttons`, `hidden_bars_keep_a_12px_drag_strip`, `hover_bar_reserves_space_and_draws_on_hover`, `title_bar_shows_eye_and_command_buttons`, `windows_toggle_stays_reachable_over_changes`
  - `header_shows_icon_title_status_and_buttons`, `long_title_is_cut_before_buttons`, `idle_pane_header_shows_no_mark`, `inactive_pane_text_meets_contrast_in_both_themes`, `compact_style_shrinks_header_and_padding`, `hover_header_reserves_its_row`, `hidden_header_gives_the_body_the_whole_pane`, `outline_follows_setting`, `dimming_setting_overrides_theme_default`, `header_buttons_still_work_in_compact`
  - `rounded_panes_sit_in_the_gap_on_the_window_background`, `empty_state_is_a_rounded_card_in_the_pane_area`, `a_minimum_group_with_a_side_column_still_holds_a_minimum_pane`, `divider_drag_in_gap_resizes`, `click_in_gap_selects_nothing`, `active_outline_uses_accent`, `sidebar_scrolls_to_reach_last_worktree`, `delete_band_focuses_cancel`, `changes_view_opens_over_the_panes_and_esc_closes_it`
  - `cmd_q_closes_even_with_dialog_open`, `option_changed_logical_key_still_runs_the_shortcut_by_its_physical_key`, `windows_alt_command_drops_its_text`, `mac_commands_leave_text_alone`, `held_launcher_and_agent_keys_fire_once`, `typing_never_reaches_the_pty_and_ime_works`, `split_then_typing_reaches_only_focused_pane`, `clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane`
  - `cmd_t_hangs_under_the_focused_groups_plus` (its anchor logic is covered by `launcher_anchors_at_the_group_top_in_every_bar_position`), `an_outside_click_and_a_dialog_close_it`, `no_repaint_loop_while_open`, `launch_time_open_focuses_settings_on_the_second_pass`, `ctrl_comma_opens_settings_on_windows`, `popover_update_row_opens_general`
- Also re-expressed (added late): `a_run_ending_in_the_background_is_done`, `a_run_ending_behind_changes_is_done`, `quiet_agents_after_unwatched_runs_are_done_everywhere`, `an_attention_agent_is_wait_everywhere`, `stored_result_of_another_channel_is_not_shown`, `gear_badge_lights_for_update`, `exited_zoomed_session_clears_zoom`, `start_opens_one_shell_in_first_worktree`. Still not re-expressed, model-adjacent: `a_run_ending_while_settings_is_open_is_seen` (Settings window focus is the frontend's).
- **Part-1 behaviour (sessions, epoch, spawn, kill, details, typing).** These are covered by C12a's `tests/sessions.rs` and `tick` tests, not repeated here:
  - `saved_ids_of_another_epoch_are_not_bound`, `saved_ids_of_the_same_epoch_are_bound`, `new_daemon_epoch_drops_old_sessions_and_respawns`, `session_commands_go_through_the_views_epoch`, `groups_survive_a_restart_and_their_sessions_reattach`
  - `slow_daemon_never_blocks_a_frame_on_spawn`, `a_just_spawned_terminal_counts_before_the_refresh_lists_it`, `slow_daemon_never_blocks_a_frame_on_delete`, `slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed`, `refused_kill_keeps_the_pane_and_says_so`, `closing_a_pane_waits_while_epoch_is_unknown`
  - `session_detail_is_fetched_off_the_ui_thread_and_follows_changes`, `session_detail_is_dropped_when_the_epoch_changes`, `run_age_comes_from_the_process_start`, `a_new_daemon_epoch_forgets_every_launch_record`, `agents_running_at_startup_count_in_the_warnings_before_the_first_poll`
- **Model-state but not re-expressed (gap).** These need a real `AccountsHome` with fake shims and tools on a login PATH (unix-only harness pieces):
  - `shells_opened_during_a_slow_install_still_get_the_shims`, `spawned_shells_carry_the_shim_env`
  - `login_flow_spawns_shell_and_types_command`, `log_in_opens_a_focused_tab_in_the_selected_worktree`, `login_without_worktree_uses_home`, `a_panicked_accounts_install_still_opens_a_plain_shell`, `login_command_waits_for_the_prompt`, `login_command_is_typed_anyway_after_the_wait`
  - `account_ids_are_quoted_in_the_launch_line`, `a_picker_change_after_launch_changes_neither_the_line_nor_the_record`, `an_explicit_account_runs_the_shim_by_its_absolute_path`, `a_missing_shim_cancels_the_launch_and_records_nothing`, `deferred_accounts_are_quiet_and_agents_run_with_the_system_login`
  - `claude_account_submenu_spawns_with_that_account_and_records_it`, `quick_open_rows_and_shortcuts_use_the_current_account`

  All of these still pass through the egui harness against the moved core code. A core rig for accounts is follow-up work.

## Gate (final tree, R2 touch, shared target, CARGO_INCREMENTAL=0)
1. clippy `--workspace --all-targets -D warnings`: clean
2. clippy `--workspace -D warnings`: clean
3. clippy `--target x86_64-pc-windows-msvc --all-targets -D warnings`: clean (an earlier run caught unix-only test forwarders, `login_in_new_tab` / `poll_accounts` / `launched_account`, now `cfg(all(test, unix))`)
4. `cargo fmt --all -- --check`: clean
5. `cargo test --workspace --no-fail-fast`: 1773 passed, 0 failed, 8 ignored (no flakes this run)
6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 434 passed, 0 failed, 3 ignored
7. `cargo tree` egui/eframe/winit/epaint/gpui/unicode-properties check (core, design): empty
8. `bash scripts/check-standalone.sh`: ok
9. Test count 1781 ≥ 1687
10. `crates/app-gpui` `cargo check --all-targets` (its own target dir): ok

## Concerns / deviations (for review)
1. **Re-expressed test count is 92, against a target of about 150.** The gap is the accounts and login family listed above, which needs an accounts rig in core.
2. **Files that G6 also touches (minimal edits):**
   - `crates/app/src/controls.rs`: `agent_badge` and its two imports are now `#[cfg(test)]`. The workspace uses a twin, `core::workspace::models::agent_badge`. These are 3 small hunks. Dedupe later, by re-exporting core's.
   - `crates/app/src/status_line.rs`: the re-export line was split. `clock_text`, `diff_text`, `uptime`, `Focus` and `Notice` are now `#[cfg(test)]`, and the unused `changed_text` is dropped.

   Both edits were needed only to keep `-D warnings` clean once the logic left the app.
3. **Other edits outside the brief's file list:** warning-only `#[cfg(test)]` gates on now test-only items:
   - `chrome::frame_layout`, `tabs::new_plate` / `tab_icon`, `DiffView::worktree`, `group_view::BAR_H`
   - `theme::Scheme`, `settings_window::DaemonState`
   - `mod layout` and `mod session_accounts` in `main.rs`
4. **`Effects` has more fields than the brief listed:** `close_popover`, `toggle_popover` and `focus_window`, because the popover and the main window are the frontend's. `toggle_changes` means "CHANGES opened, moved or closed: follow `core.changes`". `repaint` is set by nothing yet; it is kept for frontends.
5. **`DialogOutcome` has a new `Submit` variant,** so the add and create jobs are started by the core and no longer by the egui widget fns.
6. **`focused_body()` returns `Rect`, not `Option<Rect>`.** It keeps the original fallback to `panes_area`.
7. **Two logins accepted in one poll** now send one `Focus` viewport command instead of two. The effect is the same.
8. `tick`'s `focused` argument is kept for C12a API compatibility; frontends should pass `core.focused_session_now()`.

## Public `WorkspaceCore` API for G5a (summary)

- **Construction and wiring:**
  - `new(backend, ws, layout_path, reopen, waker)`
  - `set_epoch_source`, `set_banner`, `set_accounts`, `set_settings(shared, root)`, `set_updates`, `start_update_check(now_unix, wake)`, `set_in_process`, `set_notify`, `set_glass`
  - the fields `scheme_override` and `settings_sheet`
- **Per frame:**
  - `tick(now, core.focused_session_now(), window_focused) -> Tick { repaint_after, removed, messages, effects }`, or the egui-style pieces: `tick_jobs`, `poll_accounts`, `tick_sessions`, `notify_tick`, `maybe_start`, `sync_agent_counts`, `update_pane_statuses`, `maybe_save_settings`, `maybe_save`
  - `refresh_prefs()` (then read `prefs`)
  - `frame_mut()`: write `FrameCache` after layout (`groups_area` before the bars; each bar's `tab_rects` replaced whole)
- **Intent:**
  - `run(Command) -> Effects` and `run_shortcut(Command) -> Effects` (the gated one for key chords)
  - `group_action(GroupId, TabAction) -> Effects`, `pane_clicked(group, pane, Option<Command>) -> Effects`
  - `drop_tab(&TabDrag, Drop)`, `drag_source_group`, `drag_group_divider(path, dir, area, ratio)`, `drag_pane_divider(group, path, ratio)`
  - `sidebar_action(SidebarAction) -> Effects` (+ `popover_opened()` when the popover opens)
  - the launcher: `open_launcher(group)` / `launcher_live()` / `launcher_rows()` / `launcher_set_query(q)` / `launcher_key(k, caret_at_end) -> Effects` / `launcher_accept() -> Effects` / `launcher_outcome(..)` / `launcher_pick(Pick) -> Effects` / `launcher_input()`
  - CHANGES: `open_changes()`, `close_changes()`, `changes_follow(now) -> Option<Duration>`; read `changes: Option<ChangesTarget { worktree, label, jobs }>` and `changes_gen`
  - dialogs: `dialog()` / `dialog_mut()`, `open_add_repo`, `open_new_worktree(root)`, `open_delete(repo, wt)`, `poll_dialog() -> Option<DialogOutcome>` before drawing, `apply_dialog_outcome(DialogOutcome)` after (`Submit`, `Cancel`, `DeleteConfirmed`, `CloseConfirmed`, …), `Dialog::busy()` for Esc
  - settings: `settings_changed()`, `save_settings_now()`, `lock_settings(&core.settings)`
- **Models:**
  - `sidebar_model()`, `status_model(&sidebar)`, `status_line_model(&sidebar, now_unix, (h, m))`, `focus_facts(now_unix)`, `tab_info(&Tab)`, `launcher_input()`, `daemon_row()`
  - `header_parts(wt)`, `changes_dot()`, `bars_in_title_row()`, `pane_header_status(session)`, `pane_badge(id)`, `mark_of(wt)`, `name_of(id)`, `run_age(session, clock, now_unix)`, `want_diff(wt, window_focused)`
  - free fns `header_fit`, `pane_header_right` (→ `Rgba`), `reserved_status`, `pane_metrics`, `HeaderButton::spec`
  - `focused_body()`, `focused_session_now()`, `focused_pane_session()`, `accounts_band_here()`, `glass_wanted()`, `sidebar_hidden()`, `terminal_count()`
- **Terminal state:** `terminal(id)` / `terminal_mut(id)` / `terminal_or_insert(id, platform)` / `terminal_ids()`.

## Fix round 1

Commits:
- `e116337`: merge of `gpui-port` @ `04b46c0` (G3, G4, G6, G9a).
  - The one conflict was the `controls.rs` import line. I kept G6's `pub use twenty2nd_core::accounts::view::account_badge` and dropped the now-unused `AgentState` import.
  - The `snapshot::tilde` re-export became unused after the merge, so I removed it.
- `a50a247`: the fixes.

1. **`agent_badge` moved, not copied.**
   - The app copy and its `#[cfg(test)]` imports are deleted from `controls.rs`.
   - The test `agent_badge_per_state` moved 1:1 into `core/src/workspace/tests/models.rs`.
2. **Twins for the session/epoch and account families.**
   - `tests/epoch.rs` holds the 16 twins of the session/epoch family:
     - `saved_ids_of_another_epoch_are_not_bound`
     - `saved_ids_of_the_same_epoch_are_bound`
     - `groups_survive_a_restart_and_their_sessions_reattach`
     - `new_daemon_epoch_drops_old_sessions_and_respawns`
     - `session_commands_go_through_the_views_epoch`
     - `slow_daemon_never_blocks_a_frame_on_spawn`
     - `a_just_spawned_terminal_counts_before_the_refresh_lists_it`
     - `slow_daemon_never_blocks_a_frame_on_delete`
     - `slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed`
     - `refused_kill_keeps_the_pane_and_says_so`
     - `closing_a_pane_waits_while_epoch_is_unknown`
     - `session_detail_is_fetched_off_the_ui_thread_and_follows_changes`
     - `session_detail_is_dropped_when_the_epoch_changes`
     - `run_age_comes_from_the_process_start`
     - `a_new_daemon_epoch_forgets_every_launch_record`
     - `agents_running_at_startup_count_in_the_warnings_before_the_first_poll`
   - `tests/accounts.rs` holds the 6 account twins:
     - `login_flow_spawns_shell_and_types_command`
     - `log_in_opens_a_focused_tab_in_the_selected_worktree`
     - `login_without_worktree_uses_home`
     - `account_ids_are_quoted_in_the_launch_line`
     - `a_missing_shim_cancels_the_launch_and_records_nothing`
     - `deferred_accounts_are_quiet_and_agents_run_with_the_system_login`

     The first five are Unix-only, as in the app. The last runs on every platform.
   - The rig gained `rig_seeded(ws, accounts, seed)`, `RigAccounts`, `temp_accounts`, `Rig::with_accounts` and `wait_writes`. Accounts are a real `AccountsPanel` over a temp `AccountsHome`, with a login PATH of an empty or fake bin.
   - Everything is driven through `Rig` + `tick` only, with the same names and the same assertions, except in three places where an egui step or check has no core form:
     - **`new_daemon_epoch…`.** The egui keystroke `Text("x")` is dropped (typing is a frontend concern). The final typed `y` is written through `core.scoped`, the path the frontend's terminal writes take.
     - **`run_age…`.** The painted `running · 2h 0m` / `4m` texts are asserted as `short_age(run_age(..))`.
     - **The two `slow_daemon` tests.** `prompt` bounds each `tick` and `poll_dialog` call.
4. **`Effects.toggle_changes`.** Its doc now says it means "re-read `core.changes`": it is not a toggle, and it is set even when the operation closed an already-closed view (`launch_agent`).
5. **`tick(now, window_focused)`.** The `focused` argument is gone. `tick` watches `focused_session_now()` (only while the window is focused). egui never calls `tick`, so no override is needed. The C12a `sessions.rs` tests and the rig were updated to the new signature.
6. **The `tick` doc now lists what it does not run.** The frontend must wire these itself:
   - `changes_follow`
   - `poll_dialog` / `apply_dialog_outcome`
   - `want_diff`
   - `launcher_live`
   - `frame_mut` after layout, and `refresh_prefs` at the top of a frame
7. **The surviving mutant is killed.** New test `stopped_terminals_of_another_lineage_never_reach_git`:
   - an unscoped backend (`identity_scope`), so the stop succeeds across lineages;
   - the fake's `kill_delay` holds the kill;
   - the epoch moves to 2 mid-kill.

   It asserts that the kill happened, that `error == DAEMON_CHANGED` with no `busy` (so no `TerminalsStopped` and no git), and that the worktree still exists. Red was confirmed with the check removed (`Ok(_) if false`).

Accepted, no change:
- one window raise per poll (#3)
- `accounts_band_here` reads `settings_sheet` (#8)
- `focused_body` returns a `Rect` (#9)

G5a API notes (additions to the summary above):
- `tick(now, window_focused) -> Tick` is the per-frame entry.
- The frontend must call these itself:
  - `refresh_prefs()` at the top of a frame
  - `frame_mut()` after layout
  - `launcher_live()` before drawing the launcher
  - `poll_dialog()` before drawing the dialog, then `apply_dialog_outcome(..)`
  - `changes_follow(now)` while CHANGES shows, then follow `changes_gen`
  - `want_diff(selected, window_focused)` while drawing the status line

Gate (the R2 touch, shared target):
- clippy ×3:
  - The first run of the Windows clippy flagged Unix-only test imports in `tests/accounts.rs` and the `with_accounts` rig helper. They are now `cfg_attr(windows, allow(...))`, and the re-run is clean.
  - The other two runs were clean.
- fmt: clean.
- `cargo test --workspace --no-fail-fast`: 1800 passed, 0 failed, 8 ignored.
- light scheme: 426 passed. G6 moved some app tests to core.
- `cargo tree` check: empty.
- check-standalone: ok.
- app-gpui `cargo check --all-targets`: ok.
- Test count: **1808** (was 1781 before this round; the merge and the 24 new tests account for the rise).
