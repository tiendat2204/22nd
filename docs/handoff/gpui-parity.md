# gpui parity record (phase 2, decision 6)

The plan's parity checklist (`docs/superpowers/plans/2026-12-06-gpui-p2-app.md`, "Parity
checklist") with a result for each row. It is the sign-off sheet for switching the macOS daily
build from the egui `22nd` to `22nd-gpui`.

- **T** rows P1–P46 were filled by G12a from the test runs on `gpui-port` at `e3754bf` (everything
  through G10 merged): `crates/app-gpui/scripts/cargo.sh test --no-fail-fast` gave **341 passed,
  0 failed** across 22 test binaries, and `cargo test -p twenty2nd-core --features test-util`
  gave **595 passed, 0 failed**. Every test named in P1–P46 is in one of those two runs and passed.
  "(core)" marks a core test; the rest are app-gpui tests (`crates/app-gpui/tests/*.rs` or a
  unit test in `crates/app-gpui/src`).
- **Rows P47–P58** (Rex adopt, `docs/superpowers/plans/2026-12-07-rex-adopt.md`) were added by
  X1h on Windows at `39d9200`. Every test they name exists in the code at that commit, except
  the five flow tests marked "(X1g, run on the Mac)", which X1g adds to `tests/flows.rs`. The
  sixth X1g flow test, `idle_renders_stay_flat`, already exists, and X1g extends it. Nothing gpui or Unix-only runs on Windows,
  so these rows read **Mac run** until X1's Mac gate (GPUI Gate and Main Gate) records the
  result. Crate markers: (core), (term), (daemon), (client), (notify), (accounts), (agent),
  (design); no marker means app-gpui, as above.
- **Rows P60–P72** (batches E, F and G, missing until then: KNOWN-GAPS G85, G117) were added after the Mac run of
  2026-12-08, with that run's test and hand-check results (`docs/handoff/2026-12-07-session-handoff.md`, "Mac run of
  2026-12-08: results"). "H n pass, m skipped" counts the background hand checks; a skipped check stays the owner's.
- **H** rows are the owner's hand checks. Each names its steps in [Owner hand checks](#owner-hand-checks)
  below; the result stays **owner** until the owner records it.
- Accepted differences from egui are listed in `crates/app-gpui/KNOWN-GAPS.md`; a row whose
  behaviour differs on purpose says so. The Rex-adopt gaps (for example shell marks in zsh only,
  Codex Blocked through the screen detector only) are in `docs/handoff/KNOWN-GAPS.md` (X1e).

Not covered here: G11 (cross-flow tests, `measure-rss.sh --app gpui`, budgets) runs in
parallel; P46's measurement is its result.

## Corrections to the plan's checklist

- **P30:** the plan listed "ahead / behind" on sidebar rows. Neither the egui app nor core draws
  it there (G4 review). Ahead / behind is a focused-pane fact in the status line
  (`core::models::status`, `sync_badges`), so it is checked under P31 and removed from P30.
- **P9:** the unfocused cursor is a hollow `faint` outline (G2 brief); egui draws a flat
  `surface` plate. Accepted difference, kept in the row.
- **P31:** the notify chip menu stays open after a click (kit switches); egui's checkbox menu
  closes. Accepted difference pending the owner's look (H-P31).
- **P34:** CHANGES colours follow egui (owner ruling UX1, replacing the decision-11 neutral
  plates): plates filled A `running` / M `waiting` / D `error` / R `fg` / ? `dim` with the
  theme's ink, per-file +N `running` / −N `error`, header summary `dim`.
- **P38:** no Tab between the Accounts bands' buttons (egui has it); "footer" is read as the
  Options card's last row.
- **UX1 title cell:** gpui's title cell drops the Doto `22nd` and the version (Rex); the
  version moved to the foot of Settings → General. The traffic lights are placed centred on
  the title row (`PLACED_LIGHTS_ORIGIN`, was y 16) with a wider room (`PLACED_LIGHTS_ROOM`
  76, egui keeps 62). egui still draws the wordmark and version. The eye / ⌘ / `+` stay in
  the title-row tab bar (P23), not moved to the sidebar column's edge as in Rex.
- **UX1 C, owner-visible deviations from egui (Rex-likeness):**
  - Sidebar head: 50 pt (`CALM_HEAD_H`): a small grey `Worktrees` label (Plex SemiBold 12,
    `dim`) with refresh at the right, over one 11 pt `faint` line `3 repos · 3 trees · …/root`
    (at least the root's last component; the full root in its tooltip);
    egui keeps the 26 pt Doto WORKTREES over the CAPS `03 REPOS · 03 TREES` line (78 pt head).
  - Status line agent counts: no filled green / amber blocks; the state glyph in its colour
    (Activity green, BellDot amber, CircleCheck green, idle faint) and the number neutral
    (`dim`, `faint` at 0) in the plain count type. egui keeps the filled CAPS badges.
- **UX1 radii:** every rounded corner in gpui comes from `radius.*` (`tests/radii.rs`,
  `kit::radius` nests); see KNOWN-GAPS "Corner radii" for where gpui now differs from egui.
- **P58 (Rex adopt G8) replaces the last sentence of "UX1 title cell":** with the sidebar shown,
  the eye / ⌘ / `+` now sit at the right edge of the sidebar's title cell, as in Rex, and the
  title-row tab bar keeps only its own `+` and close group. With the sidebar hidden, P23's
  placement comes back.
- **P20, P23, P28:** a few parts of these rows have no gpui test (the tab capsule's status mark
  and hover ×, the eye's changes dot, the empty-state card). They are marked **T + H** here
  and added to the owner's hand checks.

## Table

| # | Behaviour | Task | Check | Tests (pass) | Result |
|---|---|---|---|---|---|
| P1 | Main window 1280×800, min 800×500, title "22nd", transparent title bar, traffic lights in the title row, empty title space drags, double-click zooms | G1 | T + H | `main_window_options`, `drag_region_excludes_buttons_in_every_position`, `hidden_sidebar_keeps_traffic_lights_room`, `title_cell_has_only_the_lights_and_the_toggle`, `general_page_shows_the_version` (UX1) | T pass; H owner (H-P1) |
| P2 | Daemon unreachable: error band with Retry and "Run without daemon (terminals close when the app quits)", never a silent fallback; `--in-process` | G1 | T | `gate_retry_hands_over_wiring`, `gate_in_process_is_explicit` | pass |
| P3 | Quit: ⌘Q asks only when terminals are in-process; ⌘Q closes even with a dialog open | G1, G8 | T | `quit_in_process_asks_and_daemon_never_asks`, `cmd_q_closes_even_with_dialog_open`, `cmd_keys_are_not_typed_and_cmd_q_quits`, `cmd_q_in_settings_asks_the_main_window_to_close` | pass |
| P4 | One frontend at a time (instance lock) | G1 | T | `lock_refuses_second_holder` (core), `legacy_running_matches_exact_name` (core), `only_the_default_root_is_default` (core), `busy_message_names_the_other_app` (core), `legacy_egui_process_blocks_start`, `a_held_lock_blocks_start_and_names_the_holder`, `a_legacy_process_does_not_block_another_data_root` | pass |
| P5 | `TWENTY2ND_SCHEME` override; Auto follows the system appearance live; themes resolve before the first frame | G1 | T | `scheme_override_value` (core), `auto_scheme_follows_window_appearance`, `a_settings_change_applies_live` | pass |
| P6 | Restart: groups, tabs, splits, zoom and hidden sidebar come back; sessions reattach; another epoch's ids are not bound | G5a | T | `groups_survive_a_restart_and_their_sessions_reattach`, `saved_ids_of_another_epoch_are_not_bound`, `gpui_saved_layout_round_trips_through_core` | pass (zoom is not saved, as in egui) |
| P7 | First start opens one shell in the first worktree | G5a | T | `start_opens_one_shell_in_first_worktree` | pass |
| P8 | Terminal render: 256 / truecolour, bold (Plex Bold), underline, inverse, hidden, wide / CJK / emoji, NFC clusters | G2 | T + H | `plan_rows_merges_backgrounds_and_isolates_wide_cells`, `plan_rows_splits_runs_at_underlines_and_keeps_bold`, `plan_rows_hidden_cells_paint_nothing`, `plan_rows_inverse_and_dim_follow_core`, `plan_rows_current_match_over_selection`, `bundled_fonts_load`, `measure_cell_uses_m_advance` | T pass; H owner (H-P8) |
| P9 | Cursor block / bar / underline, hollow when unfocused; blink per setting, repainting only while focused | G2 | T | `cursor_shapes_and_focus`, `blink_off_requests_no_frames`, `blink_on_frames_only_while_focused`, `blink_frames_land_on_phase_changes` | pass (hollow unfocused cursor differs from egui's plate: KNOWN-GAPS) |
| P10 | Improve contrast; inactive pane dimmed (not cursor or selection); readable selection and match pairs | G2 | T | `plan_rows_inverse_and_dim_follow_core`, `plan_rows_current_match_over_selection`, `cursor_shapes_and_focus`, `contrast_pairs_meet_4_5` | pass |
| P11 | Resize once per grid change; pane padding; font size ⌘+ / ⌘− resizes once | G2, G5a | T | `resize_sent_once_per_change`, `font_size_changes_cell_and_resizes_once` | pass |
| P12 | Scrollback wheel: points become lines only when hovered | G3 | T | `wheel_points_become_lines_only_when_hovered`, `typing_while_scrolled_back_jumps_to_the_live_output` | pass |
| P13 | Keys: Ctrl letters, Shift+Enter = ESC CR, arrows, Option types text on macOS, ⌘ chords never typed | G3 | T | `plain_letter_is_sent_once_via_text`, `ctrl_letter_is_control_byte`, `shift_enter_is_esc_cr`, `arrow_up_is_ss3`, `mac_option_text_is_plain`, `cmd_keys_are_not_typed_and_cmd_q_quits`, `gpui_names_map_to_core_keys`, `modifiers_map_like_egui_on_mac`, `key_events_give_the_press_only` | pass |
| P14 | Telex / IME: inline underlined preedit, commit once, candidate window at the caret, composition ends on blur | G3 | T + H | `ime_commit_is_sent_once_even_with_matching_text`, `preedit_is_not_sent`, `telex_tieengs_vieetj_sends_exact_bytes`, `ime_commit_with_c0_is_filtered`, `blur_ends_composition_in_terminal`, `ime_candidate_window_sits_at_the_cursor`, `a_key_that_types_ends_the_composition_first`, `blur_ends_composition_in_field`, `telex_tieengs_space_vieetj`, `unmark_commits_once`, `japanese_preedit_then_commit`, `chinese_pinyin_commit` | T pass; H owner (H-P14, live Telex) |
| P15 | ⌘C copies and keeps the selection; ⌘V bracketed paste, CRLF as today; no selection: nothing | G3 | T | `mac_copy_keeps_the_selection`, `mac_copy_without_selection_sends_nothing`, `paste_uses_bracketed_mode`, `mac_bracketed_paste_keeps_crlf_as_m4` | pass |
| P16 | Mouse selection; copy after scrolling; a click focuses the pane | G3, G5a | T | `drag_selects_and_copy_takes_text`, `copy_after_scrolling_takes_the_selected_text`, `drag_outside_the_pane_selects_to_the_clamped_edge`, `unfocused_view_sends_nothing`, `split_then_typing_reaches_only_focused_pane` | pass |
| P17 | Exit message with code; missing screen placeholder | G2 | T | `exit_message_shown_on_exit`, `missing_screen_draws_placeholder`, `removed_sessions_drop_their_views` | pass |
| P18 | Find ⌘F: focus, Enter / ⌘G next, ⇧ previous, wrap, Esc closes, case, visible-only marker, "…" counter, 0.15 s debounce, highlights follow output, typing stays out of the PTY, IME in the field, clicking an unfocused pane's field focuses that pane | G7 | T | all 15 of `tests/find.rs`: `cmd_f_opens_and_focuses_the_field`, `typing_and_keys_in_the_bar_never_reach_the_pty`, `ime_composition_works_in_the_field`, `next_and_prev_wrap_around`, `matching_case_narrows_the_results`, `escape_closes_and_the_terminal_types_again`, `search_is_debounced_and_not_repeated_while_idle`, `counter_shows_an_ellipsis_until_the_reply_arrives`, `a_visible_only_backend_is_marked`, `a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back`, `text_committed_as_the_find_bar_closes_stays_out_of_the_shell`, `clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane`, `up_and_down_in_the_field_go_to_its_start_and_end`, `a_bar_on_a_tab_switched_away_and_back_gets_its_field_back`, `clicking_a_button_on_an_unfocused_panes_bar_focuses_that_pane` | pass |
| P19 | Launcher ⇧⌘P (Rex keys, batch 2; was ⌘T / ⌘K) / `+`, and ⌘K as the worktree picker: anchored under the focused group, Esc / outside click / dialog closes it, filtering, Enter spawns in the focused group, Claude / Codex account submenu, only installed tools, picking focuses, held keys fire once, no repaint loop | G7 | T | all 13 of `tests/launcher.rs`: `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it`, `cmd_t_hangs_under_the_focused_groups_plus`, `an_outside_click_and_a_dialog_close_it`, `typing_filters_tabs_worktrees_and_commands_across_worktrees`, `enter_on_terminal_spawns_one_shell_in_the_focused_group`, `enter_in_the_same_frame_as_typing_acts_on_the_new_rows`, `only_installed_tools_are_offered`, `picking_a_tab_or_worktree_focuses_it`, `typing_never_reaches_the_pty_and_ime_works`, `a_composition_open_in_a_pane_ends_where_it_was_typed_when_the_launcher_opens`, `held_launcher_and_agent_keys_fire_once`, `no_repaint_loop_while_open`, `claude_account_submenu_spawns_with_that_account_and_records_it`, `cmd_k_picker_selects_a_worktree_and_a_tab` | pass (held-key mechanism relies on gpui internals: KNOWN-GAPS) |
| P20 | Tab capsule: program glyph on a neutral plate, ellipsised title, status mark (`status_on_tabs`), close × on hover; tmux-style labels and session names | G5a | T + H | `program_plate_is_neutral_and_glyph_follows_tab_icons`, `many_tabs_shrink_to_min_without_overlap`, `short_titles_in_a_wide_bar_are_whole` (UX1 bug B), `labels_are_tmux_style` (core) | T pass; status mark and hover × have no gpui test: H owner (H-P20) |
| P21 | Many tabs shrink to 150 then scroll; narrow bars fold their buttons into a menu but never lose them | G5a | T | `many_tabs_shrink_to_min_without_overlap`, `bar_buttons_degrade_to_a_menu_but_never_vanish`, `bar_menu_takes_the_keyboard_and_esc_closes_it` | pass |
| P22 | Tab bar Above / Below / Left / Right; Always / OnHover / Hidden (12 px drag strip) | G5a | T | `hidden_bars_keep_a_12px_drag_strip`, `left_and_right_stack_capsules_vertically`, `hover_only_bar_stays_shown_while_a_tab_is_dragged`, `interface_changes_apply_live_and_persist` | pass |
| P23 | Title-row buttons: eye with changes dot, ⌘ launcher, close group, `+`; drag region excludes buttons in every position | G5a | T + H | `drag_region_excludes_buttons_in_every_position`, `toggle_button_hides_and_shows_sidebar`, `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it` | T pass; the eye's changes dot has no gpui test: H owner (H-P23) |
| P24 | Panes ⌘D / ⌘⇧D, focus ⌘] / ⌘[, tabs ⌘⇧] / ⌘⇧[ and ⌘1–9, close pane ⌘W / tab ⌘⇧W | G5a | T | `split_then_typing_reaches_only_focused_pane`, `new_tab_and_worktree_switch`, `header_buttons_run_commands_on_this_pane`, `every_listed_command_has_a_binding`, `every_binding_parses_back_to_core`, `actions_round_trip_and_view_keys` | pass |
| P25 | Groups ⌘\ / ⌘⇧\, focus ⌘⌥→ / ⌘⌥←, closing a group merges its tabs, the last tab closes its group, dividers resize clamped, minimum sizes | G5a | T | `focus_moves_between_groups_and_the_status_line_follows`, `closing_a_group_moves_its_tabs_and_stops_nothing`, `closing_the_last_tab_of_a_group_collapses_it`, `group_dividers_resize_and_stay_clamped`, `notification_focus_is_the_focused_groups_pane` (core) | pass |
| P26 | Zoom ⌘⇧↩ and the maximise button; an exited zoomed session clears zoom; a one-pane tab has no maximise | G5a | T | `zoom_command_shows_only_the_focused_pane`, `exited_zoomed_session_clears_zoom`, `exited_zoomed_session_clears_zoom` (core), `one_pane_tab_has_no_maximize` | pass |
| P27 | Pane header: icon, title, status text, run age, buttons with shortcut tooltips, buttons dropped in order when narrow, compact style, header Always / OnHover / Hidden, outline Accent / White / Off, dimming setting | G5a | T | `header_buttons_run_commands_on_this_pane`, `narrow_pane_drops_buttons_in_order`, `header_button_tooltips_carry_their_shortcut`, `hidden_header_gives_the_body_the_whole_pane`, `outline_follows_setting` | pass |
| P28 | Empty state card; rounded panes in the gap; a click in the gap selects nothing; divider drag in the gap | G5a | T + H | `click_in_gap_selects_nothing`, `divider_drag_in_gap_resizes`, `contrast_pairs_meet_4_5` (empty-state pairs) | T pass; the empty-state card has no behaviour test: H owner (H-P28) |
| P29 | Tab drag and drop: reorder, move to another bar, four edge splits, middle joins, gap targets the nearer group, dragging the last tab out collapses its group, Esc cancels, own slot / body is a no-op, vertical bars, release outside the window clears | G5b | T + H | all 13 of `tests/dnd.rs`: `dragging_a_tab_onto_another_bar_moves_it_there`, `dragging_the_last_tab_out_collapses_its_group`, `dragging_a_tab_onto_a_body_edge_splits_the_group`, `drop_on_middle_joins_group`, `gap_targets_nearer_group`, `escape_cancels_a_drag`, `dropping_a_tab_on_its_own_body_does_nothing`, `dropping_a_tab_on_its_own_slot_writes_nothing`, `dragging_a_tab_down_the_left_column_reorders_it`, `drag_reorder_still_works`, `release_outside_window_clears_drop_state`, `hover_only_bar_stays_shown_while_a_tab_is_dragged`, `window_deactivation_stops_a_drag` | T pass; H owner (H-P29, physical drag) |
| P30 | Sidebar: rows with branch, Δ, status mark; select, collapse, new worktree, trash, remove repo, Δ opens changes, add repo, refresh, counts block, gear (badge) and help, scrolls to the last worktree, truncates long names; ⌘/ (⌘B) hide with toggle; ⌘⌥↓ / ↑ (*ahead / behind removed: see Corrections*) | G4, G5a | T | all 18 of `tests/sidebar.rs` (`row_click_emits_select`, `delta_and_trash_have_separate_hit_areas`, `undeletable_rows_have_no_trash`, `gear_click_emits_open_settings_popover`, `gear_badge_dot_shows_only_when_asked`, `collapse_toggles_repo`, `plus_emits_new_worktree`, `right_click_offers_row_menus`, `head_refresh_and_add_repo_emit`, `layout_follows_side_regions_and_list_layout`, `long_names_truncate_before_columns`, `scroll_reaches_last_worktree`, `reveal_selected_scrolls_the_selected_row_into_view`, `large_text_keeps_the_sidebar_head`, `repo_plate_is_neutral`, `footer_accounts_fit_at_min_width`, `reading_a_running_mark_is_reported`, `esc_closes_row_menu_and_sends_nothing`), `colours_are_neutral_except_status`, `label_starts_after_the_branch_glyph`, `toggle_button_hides_and_shows_sidebar`, `new_tab_and_worktree_switch` | pass (calmer colours: owner sign-off, H-P30) |
| P31 | Status line: priority dropping, focused-pane facts (incl. ahead / behind), clock / uptime / diff, usage per provider (setting), notices (daemon upgrade banner), notify chip menu (keep-awake, notifications, Claude, Codex) | G6 | T + H | `narrow_drops_lowest_priority_first`, `notice_outranks_everything`, `status_line_has_one_usage_part_per_provider`, `quota_hidden_from_status_bar_when_off`, `chip_menu_toggles_keep_awake_and_notifications`, `chip_menu_closes_when_the_chip_is_dropped`, `diff_click_shows_changes`, `wide_keeps_everything_and_the_tabs`, `plan_drops_in_priority_order`, `usage_gives_up_reset_texts_before_the_group`, `sync_badges_follow_the_upstream` (core) | T pass; look owner (H-P31: chip menu stays open, hairlines, hatch) |
| P32 | Quota popover: every window of the active account, dash when unknown, grey dash when off, picker switches account, first Esc folds the picker and the second closes, outside click closes, refresh, long list scrolls, keys stay out of the terminal | G6 | T | `popover_shows_every_window_of_the_active_account`, `popover_shows_a_dash_for_unknown_quota`, `popover_shows_a_grey_dash_when_quota_is_off`, `popover_picker_switches_the_account`, `first_esc_folds_the_picker_second_closes_the_popover`, `outside_click_closes_popover`, `popover_buttons_emit_and_close`, `popover_keeps_keys_from_the_terminal_and_idles`, `a_long_picker_scrolls_inside_a_capped_popover`, `popover_redraws_a_cached_host_without_observe`, `closed_panel_has_no_sections` | pass |
| P33 | Dialog band: add repo ⌘O, new worktree ⌘N (selected with a shell), delete worktree (rechecks, refuses on losses, waits for closes and spawns), close confirm (keeps its target, asks again when agents appeared); the band blocks shortcuts and typing; Esc closes; Cancel focused | G8 | T | all 14 of `tests/band.rs` (`dialog_blocks_shortcuts_and_typing`, `cmd_q_closes_even_with_dialog_open`, `delete_band_focuses_cancel`, `created_worktree_is_selected_with_a_shell`, `close_band_keeps_its_target_when_tabs_shift`, `close_band_asks_again_when_more_agents_appeared`, `close_button_confirms_running_agent`, `a_group_with_an_agent_asks_before_its_tab_closes`, `add_repo_band_accepts_tilde_path`, `tab_walks_the_new_worktree_fields`, `esc_closing_a_band_gives_the_terminal_back`, `tab_to_delete_then_enter_deletes`, `esc_is_ignored_while_a_delete_stops_terminals`, `a_band_over_changes_gives_the_keyboard_back_to_changes`), `the_label_counts_the_terminals`, `rows_filter_by_any_case_and_mark_the_pick`, `a_valid_name_is_ready_unless_busy`, `a_blank_path_or_a_running_add_is_not_ready`, `destructive_band_is_red_and_primary_is_fg`, `the_ring_walks_both_ways_and_wraps`, `a_close_band_for_other_panes_is_another_dialog`, `write_field_fills_only_its_own_dialog` | pass |
| P34 | CHANGES ⌘⇧C / eye / Δ: statuses and counts, selecting loads the diff, binary and truncated notices, j / k scroll, r reload, Esc closes, follows the selected worktree, git never on the UI thread | G8 | T | all 11 of `tests/diff.rs` (`list_shows_statuses_paths_and_counts`, `selecting_a_file_loads_its_diff`, `binary_file_gets_a_notice`, `truncated_diff_has_a_notice_and_stays_virtual`, `escape_and_back_close_the_view`, `empty_worktree_says_no_changes`, `j_and_k_scroll_the_diff_and_r_reloads`, `a_settled_view_asks_for_no_repaint`, `changes_view_follows_the_selected_worktree`, `close_shortcuts_only_dismiss_changes_never_the_hidden_pane`, `held_cmd_w_with_changes_open_only_dismisses_changes`), `long_paths_keep_their_name`, `statuses_have_their_letters_and_counts_are_text`, `diff_click_shows_changes` | pass (colours as egui, UX1: `colours_follow_egui`) |
| P35 | Settings window ⌘, : one window 860×620 (min 640×420), focus on reopen, ⌘W closes Settings only, ⌘Q goes through main's guard, closing main closes Settings, typing stays in Settings | G9a | T | `window_options_are_860_by_620_at_least_640_by_420`, `open_twice_keeps_one_window_and_focuses_it`, `cmd_w_in_settings_closes_settings_only`, `cmd_q_in_settings_asks_the_main_window_to_close`, `closing_main_closes_settings`, `typing_in_settings_never_reaches_main` | pass |
| P36 | Settings nav: 7 pages, back / forward, search filters rows and jumps to the first hit, "No results", faint pages without hits, Esc clears search then closes, Esc on a dropdown keeps the window | G9a | T | `back_and_forward_follow_history`, `search_filters_rows_and_jumps_to_first_hit`, `search_outline_opens_interface`, `search_without_hits_keeps_page`, `search_with_no_drawn_hit_says_no_results_in_the_page`, `every_drawn_label_is_searchable`, `esc_closes_search_then_window`, `esc_on_an_open_dropdown_keeps_settings_open`, `plates_are_neutral_except_the_selected_one` | pass |
| P37 | Pages Interface, Terminal, Shortcuts, Notifications, General apply live and persist; daemon row text | G9a | T | `interface_changes_apply_live_and_persist`, `unreadable_settings_are_never_saved_over`, `toggle_and_segmented_change_their_value`, `dropdown_picks_from_its_list`, `general_auto_check_and_reopen_rows_write_settings`, `keep_awake_row_writes_notify_json`, `general_icon_tile_selects_variant`, `daemon_row_text`, `a_setting_changed_at_the_gate_is_saved_when_the_shell_starts`, `quitting_from_the_gate_saves_a_changed_setting` | pass |
| P38 | Accounts screen: tools and accounts, quota bars, log in opens a login tab and focuses main, use, remove needs the confirm band, switches, quota options, MCP note, footer | G9b | T | all 17 of `tests/accounts_screen.rs` (`cmd_comma_opens_the_screen_and_esc_returns`, `manage_in_the_popover_opens_the_screen`, `the_screen_lists_installed_tools_and_their_accounts`, `quota_shows_bars_where_known_and_a_dash_where_not`, `remove_needs_the_confirm_band`, `esc_closes_the_band_before_the_screen`, `leaving_the_page_cancels_the_band`, `add_band_takes_a_label`, `the_switches_call_the_service`, `quota_options_write_the_settings`, `log_in_on_the_screen_opens_a_login_tab`, `login_tab_focuses_main_window`, `a_login_that_cannot_start_leaves_the_screen_up_with_the_reason`, `use_button_selects_account`, `a_band_in_the_settings_window_leaves_the_main_keyboard_alone`, `the_claude_section_carries_the_mcp_note`), `unknown_report_shows_dash_bar`, `no_usage_service_draws_dashes_and_no_switches`, `a_banner_replaces_the_tools`, `leaving_the_accounts_page_cancels_its_band_at_once` | pass (no Tab in its bands; "footer" reading: KNOWN-GAPS) |
| P39 | Themes page: built-ins, select per scheme, in-use marker, imported after built-ins, import through a file picker and by drop, import error in the error colour, unsaved flag | G9b | T | all 8 of `tests/themes_page.rs` (`themes_page_lists_all_builtins`, `clicking_a_card_selects_it_in_its_list`, `in_use_marker_follows_the_resolved_scheme`, `imported_themes_appear_after_builtins`, `import_error_is_shown_in_error_colour`, `dropped_file_is_imported`, `unsaved_import_is_flagged`, `import_button_asks_for_one_file`), `page_text_contrast` | pass |
| P40 | Glass: sidebar and title row translucent, panes opaque, contrast ≥ 4.5 (alpha 168 / 140), one-step toggle without a flash, the row hidden when unsupported or failed | G10 | T + H | `sync_applies_once_per_change` (unit and Harness), `a_failure_latches_classic_and_settles`, `chrome_fill_is_bg_at_glass_alpha`, `glass_text_meets_4_5_over_alpha`, `glass_fills_only_sidebar_and_title`, `runtime_failure_hides_the_row` | T pass; H owner (H-P40, white and black desktops) |
| P41 | Dock icon per variant; Auto follows the scheme | G10 | T + H | `effective_icon_follows_scheme_for_auto` (unit and Harness), `tile_images_are_the_256_pngs_made_once`, `general_icon_tile_selects_variant` | T pass; Dock itself is faked in tests: H owner (H-P41) |
| P42 | Update check at launch (auto, channel), gear badge, popover update row opens General | G10 | T | `auto_off_skips_launch_check`, `gear_badge_lights_for_update`, `popover_update_row_opens_general`, `gear_badge_dot_shows_only_when_asked` | pass |
| P43 | Notifications only while the window or tab is not in front; bell; keep-awake while agents run | G10 | T + H | `focused_window_is_never_notified`, `pump_ticks_and_notifies_without_render`, `notification_focus_is_the_focused_groups_pane` (core), `chip_menu_toggles_keep_awake_and_notifications`, `keep_awake_row_writes_notify_json` | T pass; H owner (H-P43) |
| P44 | New sessions use the selected account through shims; the login command is typed after the prompt | G5a | T (core) + H | `login_flow_spawns_shell_and_types_command` (core), `login_without_worktree_uses_home` (core), `a_missing_shim_cancels_the_launch_and_records_nothing` (core), `shell_spec_adds_shim_env` (core), `shells_get_shim_env_only_after_install` (core), `startup_installs_then_shells_get_shims` (core), `claude_account_submenu_spawns_with_that_account_and_records_it`, `log_in_on_the_screen_opens_a_login_tab` | T pass; H owner (H-P44, real `claude` / `codex`) |
| P45 | Large UI text keeps the sidebar head; all text meets 4.5:1 in both themes | G4, all | T | `large_text_keeps_the_sidebar_head`, `contrast_pairs_meet_4_5`, `glass_text_meets_4_5_over_alpha`, `page_text_contrast`, `footer_accounts_fit_at_min_width` | pass |
| P46 | Idle: no repaint loop; RSS and CPU budgets | G11 | T + measure | `idle_renders_stay_flat`, `idle_shell_renders_stay_flat`, `no_repaint_loop_while_open`, `a_settled_view_asks_for_no_repaint`, `spinner_wants_frames_only_while_active_and_visible`, `blink_off_requests_no_frames` | T pass; budgets (quiet re-measure, `measure-rss.sh --idle 60`): RSS and CPU **pass**, start time **gap**. egui, 9 repos / 3 terminals: 128.1 MB, CPU 0.96% / 0.10%, first shell 1564 ms. gpui, 3 terminals: 121.8 MB, CPU 0.70% / 0.11%, first shell 1393 ms (overlapping run; a single-terminal run gave 101.6 MB, 0.18% / 0.06%). First shell takes over 1 s in both: an existing egui gap, not a gpui regression |
| P47 | OSC 7501 states and messages: a program's report (Idle / Working / Blocked with kind and message / Done / Error) sets the pane status in place of the screen detector; a blocked message becomes the tab title (ellipsised), the unfocused pane header's status text and a line in the sidebar row's tooltip; hostile input is dropped or cleaned, and the only bytes written back are the fixed feature reply | S1, S2, S6, S7, S8, G1 | T | `parses_spec_examples` (term), `query_is_query` (term), `rejects_control_chars_after_decode` (term), `strips_bidi_and_invisible` (term), `record_cap_evicts_least_recently_updated` (term), `view_prefers_root_then_urgency` (term), `osc7501_dispatches_to_parser` (term), `program_report_reaches_view` (term), `only_the_feature_reply_is_written_back` (term), `prompt_start_drops_working_keeps_done` (term), `exit_drops_blocked` (term), `client_sees_report_after_attach_and_change` (daemon), `terminal_report_and_notices_reach_client_bounded` (daemon), `report_overrides_detector_when_on` (core), `detector_used_when_off_or_no_report` (core), `blocked_carries_kind_and_msg` (core), `done_latches_until_focused` (core), `blocked_tab_shows_message_as_title`, `message_cleared_when_state_changes`, `vertical_bar_shows_blocked_message`, `unfocused_header_reads_blocked_message`, `sidebar_tooltip_lists_blocked_messages`, `tab_status_pairs_meet_4_5`, `blocked_report_reaches_tab_badge_and_notification` (X1g, run on the Mac) | Mac run |
| P48 | Agent hooks: 22nd's own Claude hooks (`22nd-daemon hook`, passed by the shim as `--settings`) report Working, Blocked ("Allow …?") and Done to the session that started them; nothing outside the data root is written; Codex reports Done only with the owner's opt-in; Settings → Accounts shows "Status hooks" (Installed / Outdated / Missing / Not 22nd's) with Install / Repair | S5, S7, S9, G9 | T + H | `claude_events_map_to_states` (agent), `permission_message_is_base64_and_sanitized` (agent), `report_parses_back` (agent), `hook_subcommand_is_silent_and_exits_zero` (daemon), `hook_subcommand_reports_to_a_running_daemon` (daemon), `hook_report_reaches_only_the_session_with_its_token` (daemon), `token_and_socket_are_exported_only_when_hooks_are_asked_for` (daemon), `shim_hooks_reach_the_client_working_blocked_done` (daemon), `install_writes_only_under_data_root` (accounts), `shim_adds_settings_for_claude_with_env` (accounts), `shim_ignores_hooks_path_outside_root` (accounts), `shim_without_env_execs_unchanged` (accounts), `shim_skips_listed_subcommands` (accounts), `codex_hook_needs_opt_in` (accounts), `feature_env_names_hook_file_only_when_on` (core), `codex_hook_env_needs_feature_and_opt_in` (core), `hook_row_shows_status`, `repair_rewrites_outdated_file`, `codex_toggle_needs_confirmation` | T Mac run; H owner (H-P48, live Claude permission prompt) |
| P49 | Error mark and progress pie: Error is a dot in the theme's error colour with a ring (ERR badge); a progress value (OSC 7501 `progress` or OSC 9;4) draws a static pie in the running colour instead of the spinner; neither asks for frames while idle | A0, S1, S2, S8, G1 | T | `error_maps_to_error_mark` (core), `error_status_and_urgency` (core), `error_badge_reads_err` (design), `progress94_maps_until_first_7501` (term), `osc9_4_states_and_clamp` (term), `progress_passed_through` (core), `error_mark_uses_error_colour`, `progress_draws_pie_not_spinner`, `progress_only_report_redraws`, `pie_starts_at_twelve_and_goes_clockwise`, `focused_tab_requests_no_spinner_frames`, `idle_renders_stay_flat` (X1g adds a Working record and a visible pie, run on the Mac) | Mac run |
| P50 | Dock badge: the number of tabs in the states whose Dock switch is on (by default Blocked, Error and unseen Done), no badge at 0, set only when the number changes | S8, N2, G2 | T | `phase_counts_match_panes` (core), `badge_counts_only_enabled_phases` (core), `badge_set_only_on_change`, `badge_zero_clears`, `badge_follows_matrix`, `blocked_report_reaches_tab_badge_and_notification` (X1g, run on the Mac) | Mac run (X1g also fixes G15: a badge set before its sink is attached; the real Dock tile is seen in H-P51) |
| P51 | Notification click (bundled build): the notification opens exactly the pane whose session raised it, in the current daemon epoch, and brings the window forward; a click from another epoch or for a closed pane only selects the worktree; a click never types into a terminal; an unbundled build keeps the `osascript` notifier | N2, G3 | T + H | `focus_session_selects_worktree_group_tab_pane` (core), `focus_session_of_unknown_id_is_false` (core), `unbundled_build_uses_osascript`, `bundled_notifier_posts_through_the_pump`, `click_focuses_pane_and_brings_window_front`, `click_from_other_epoch_only_selects_worktree`, `click_for_closed_pane_selects_worktree`, `click_with_a_foreign_tag_changes_nothing`, `epoch_change_drops_what_waits_for_delivery`, `epoch_changes_are_per_pump_and_keep_tagged_posts`, `worktree_fallback_closes_changes`, `blocked_report_reaches_tab_badge_and_notification` (X1g, run on the Mac) | T Mac run; H owner (H-P51, bundled) |
| P52 | Notification matrix, terminal notifications and sounds: Settings → Notifications → "Program activity" (Working / Blocked / Error / Done × Tab / Notify / Dock / Sound) and "Terminal notifications" (Off / Agent tabs / All tabs, default All tabs like Rex, for OSC 9 and 777, rate-limited) write `notify.json`; sounds are off by default and play once per event: "Ping" (Blocked), "Basso" (Error), "Glass" (Done), none for Working | N1, N2, N3, G3, G4 | T + H | `matrix_off_keeps_todays_policy` (notify), `blocked_notifies_with_msg_body` (notify), `error_notifies_once_then_debounced` (notify), `done_respects_matrix_switch` (notify), `notice_agents_only_drops_shell_sessions` (notify), `notice_flood_is_rate_limited` (notify and core), `notify_matrix_loads_per_field` (notify), `osc_notify_defaults_to_all` (notify), `osc9_text_is_notice` (term), `osc777_notify_title_body` (term), `notice_text_sanitized_and_cut` (term), `blocked_phase_notifies_with_msg` (core), `matrix_switches_respected` (core), `sounds_coalesce_and_default_off` (core), `suppressed_notification_plays_no_sound` (core), `notice_from_agent_session_notifies` (core), `notice_off_without_feature` (core), `matrix_grid_writes_notify_json`, `osc_dropdown_writes_notify_json`, `search_finds_program_activity_rows`, `each_phase_has_its_system_sound`, `sounds_coalesce_to_one_slot`, `blocked_plays_ping_once_when_matrix_on`, `no_sound_when_matrix_off` | T Mac run; H owner (H-P52, sounds) |
| P53 | Undo Close ⇧⌘T: closing a live pane or tab parks its session for "Undo close" seconds (Settings → Interface, default 30 s, Off = kill as before); ⇧⌘T brings back the newest one in its place (beside its neighbour, or the whole tab at its index) with the same session; the status line says "Closed … — ⇧⌘T to undo", "Nothing to undo" or "… is gone"; parked sessions are capped and killed at their deadline, at takeover and on a worktree delete; ⇧⌘T is never typed into the terminal | R1, R4, R5, G4, G5 | T | `place_of_left_and_right_children` (core), `restore_beside_neighbour_same_dir_and_side` (core), `cap_pushes_out_oldest` (core), `pop_skips_expired_and_other_epoch` (core), `close_parks_instead_of_kill_when_on` (core), `close_kills_when_off_or_zero_secs` (core), `undo_restores_pane_beside_neighbour` (core), `undo_restores_whole_tab` (core), `undo_twice_walks_back` (core), `undo_after_ttl_reports_gone` (core), `worktree_delete_never_parks` (core), `park_failure_falls_back_to_kill` (core), `new_epoch_clears_undo` (core), `undo_close_secs_defaults_and_clamps` (core), `parked_session_killed_at_deadline` (daemon), `seventeenth_park_kills_oldest` (daemon), `list_hides_parked` (daemon), `unpark_restores_info_and_screen` (daemon), `unpark_after_expiry_is_no_such_session` (daemon), `takeover_kills_parked_first` (daemon), `undo_close_dropdown_writes_settings`, `cmd_shift_t_restores_closed_pane`, `cmd_shift_t_not_typed`, `undo_notice_shown_then_cleared`, `close_pane_then_cmd_shift_t_brings_it_back`, `undo_close_round_trip_keeps_session` (X1g, run on the Mac), `no_keys_reach_ptys_from_new_chords` (X1g, run on the Mac) | Mac run (X1c: the undo notices show as dim Info text, no triangle; look checked on the Mac) |
| P54 | Rebuild after a daemon restart (`pkill 22nd-daemon`) or a reboot: groups, tabs and splits come back with a fresh shell in each pane's last directory (OSC 7), or the worktree root when that directory is gone; at most 32 terminals; the status line says "The daemon restarted: rebuilt N terminals (agents need restarting)" and names what it closed; old-epoch ids are never bound | R2, R6, S8 | T + H | `plan_covers_every_leaf_in_order` (core), `missing_cwd_falls_back_to_worktree` (core), `relative_or_missing_cwd_rejected` (core), `missing_worktree_skipped_and_listed` (core), `message_names_rebuilt_dropped_and_skipped` (core), `new_epoch_rebuilds_groups_tabs_and_splits` (core), `rebuild_uses_saved_cwd_or_worktree` (core), `rebuild_caps_and_reports` (core), `launch_with_foreign_epoch_rebuilds` (core), `rebuild_off_keeps_todays_behaviour` (core), `old_epoch_ids_never_bound` (core), `cwd_saved_per_pane_only_on_change` (core), `pane_cwd_pruned_to_live_leaves` (core), `rebuild_after_epoch_change_keeps_splits` (X1g, run on the Mac) | T Mac run; H owner (H-P54, `pkill 22nd-daemon` and a reboot) |
| P54a | Program resume (F1, Rex Session Restore / Resume Rules): a rebuilt pane that ran Claude Code or Codex types `<launcher command> --resume <id>` (Codex: `resume <id>`; a bare name as `/usr/bin/env 'claude'`, so no alias, function or fish abbreviation applies) into its shell, only once that shell reports (OSC 7, 22nd's zsh integration) its prompt in the recorded directory, else nothing within 10 s; with the account it was launched with (kept across an app relaunch); one attempt (the record is consumed), never as root, uuid ids only, no flags carried over; the status line says "(resuming N agents)". Setting "Resume agents" (Interface page, palette "Toggle resume agents"), on by default | F1 | T + H | `rebuild_resumes_a_recorded_agent_once_in_its_directory`, `rebuild_does_not_resume_with_the_setting_off`, `rebuild_does_not_resume_when_the_directory_is_gone`, `resume_records_follow_the_daemon`, `resume_is_dropped_when_the_prompt_never_shows_in_its_directory`, `rebuild_does_not_resume_when_the_shell_falls_back_at_spawn`, `resume_record_keeps_its_account_across_an_unknown_launch`, `typed_line_is_alias_proof_and_names_the_account`, `layout_pane_resume_round_trips_and_drops_bad_entries` (core); `conversation_id_is_reported_only_as_a_uuid`, `slot_follows_the_agent_in_the_foreground`, `unknown_slot_says_none_once_the_foreground_changes` (agent); `hook_sid_sets_and_clears_the_conversation`, `pty_scanned_sid_never_sets_the_conversation` (daemon, Mac); `resume_agents_toggle_writes_settings` (gpui, Mac) | T Mac run; H owner (start Claude, send a prompt, `pkill 22nd-daemon`: the pane resumes the conversation) |
| P55 | Palette (⇧⌘P; was ⌘T / ⌘K): a SETTINGS section lists the toggles ("Toggle status on tabs") and every value of the other settings ("Pane header: On hover", the current one marked); Enter applies and saves it; on open, tabs that need you (Waiting, Error, Done) come first with their blocked message; the six new commands are listed; ⌃J / ⌃N down, ⌃K / ⌃P up; Change Theme… (rx G7): "Theme: <name> (dark)" / "Theme: <name> (light)" for every theme, imported ones too, the one in use marked, Enter chooses it as a Themes page card does | P1, P2, G6, rx-G7 | T | `rows_default_equals_today` (core), `every_bool_and_enum_setting_has_entries` (core), `settings_fields_are_covered` (core), `apply_toggles_and_sets` (core), `empty_query_lists_needs_you_tabs_first` (core), `ties_break_by_status` (core), `palette_lists_gpui_only_commands` (core), `palette_lists_settings_and_gpui_commands_when_on` (core), `palette_off_equals_today` (core), `picking_a_setting_applies_and_saves` (core), `blocked_tab_row_shows_msg` (core), `typing_pane_header_lists_its_values`, `enter_on_setting_applies_it`, `needs_you_tabs_listed_first_on_open`, `ctrl_j_k_move_highlight`, `palette_pairs_meet_4_5`, `every_palette_command_has_an_action`, `palette_toggle_setting_then_activity_then_back` (X1g, run on the Mac), `theme_rows_list_every_theme_and_mark_current` (core), `apply_theme_sets_its_list_only` (core), `imported_theme_has_rows_and_applies` (core), `picking_a_theme_row_applies_and_persists` (core), `an_imported_theme_row_applies` (core), `egui_gets_no_theme_rows` (core), `single_words_keep_their_winners` (core), `picking_the_current_theme_is_a_no_op` (core), `enter_on_theme_row_applies_and_repaints` | Mac run |
| P56 | Prompt jumps ⌘↑ / ⌘↓ (zsh shell marks, OSC 133) scroll the previous / next prompt to the top; back / forward ⌥⌘[ / ⌥⌘] walk the panes you focused, across worktrees, skipping closed ones; none of these chords reaches a terminal | S3, P3, P4, R3, R7 | T + H | `zshenv_emits_marks_with_env` (accounts), `unix_shell_state_tracks_osc7_and_133` (term), `prompt_marks_survive_scrolling` (term), `jump_prev_then_next` (term), `no_marks_returns_false` (term), `prompt_ring_caps_and_jump_math` (term), `jump_prompt_moves_viewport_end_to_end` (daemon), `jump_prompt_unknown_session_is_ignored` (daemon), `in_process_jump_prompt_moves_to_the_prompt_above` (client), `prompt_jump_sends_to_focused_session` (core), `back_and_forward_walk` (core), `visit_after_back_truncates_forward` (core), `dead_spots_skipped_and_pruned` (core), `navigation_does_not_record` (core), `navigate_back_returns_to_previous_pane_across_worktrees` (core), `navigate_skips_closed_panes` (core), `nothing_without_features` (core), `every_palette_command_has_an_action`, `palette_toggle_setting_then_activity_then_back` (X1g, run on the Mac), `no_keys_reach_ptys_from_new_chords` (X1g, run on the Mac) | T Mac run; H owner (H-P56, prompt jumps in zsh) |
| P57 | Activity ⌘.: the sidebar list becomes the tabs that need you (Blocked, Error, Done, then Working; oldest first) with status mark, worktree / tab, message and age; click or Enter focuses the pane and stays in the mode; ↑ ↓ move; Esc leaves; "Nothing needs you" when empty; head and footer unchanged; no frames while idle | V1, G7 | T | `orders_blocked_error_done_working` (core), `idle_and_none_excluded` (core), `oldest_first_within_state` (core), `toggle_needs_the_feature` (core), `items_come_from_every_worktree_with_labels_msg_and_since` (core), `enter_focuses_the_pane_across_worktrees_and_stays` (core), `cmd_period_toggles_activity`, `rows_ordered_by_urgency`, `enter_focuses_pane_across_worktrees`, `esc_leaves_activity_mode`, `empty_state_text`, `activity_idle_renders_flat`, `watched_running_row_requests_no_spinner_frames`, `rows_are_neutral`, `activity_pairs_meet_4_5`, `palette_toggle_setting_then_activity_then_back` (X1g, run on the Mac) | Mac run |
| P58 | Title tools: with the sidebar shown, the eye / ⌘ / `+` sit at the right edge of the sidebar's title cell (tooltips name their shortcut) and the tab bar drops its eye and ⌘; the drag region excludes them; with the sidebar hidden, P23's placement comes back | U1, G8 | T | `tools_sit_at_the_right_edge` (core), `tools_never_cover_the_toggle` (core), `hidden_sidebar_gives_none` (core), `tool_tips_name_shortcuts` (core), `title_tools_at_sidebar_right_edge`, `bar_loses_eye_and_launcher_when_title_has_them`, `hidden_sidebar_restores_bar_buttons`, `drag_region_excludes_title_tools`, `plus_opens_new_tab_in_focused_group`, `title_tools_pairs_meet_4_5` | Mac run |
| P59 | Tabs in the sidebar (F2, Rex B2): under the selected worktree, one row per tab with the capsule's title and status mark (pie, still frame); the active tab has the selected fill; a click focuses the tab (CHANGES closes); other worktrees stay collapsed; long titles cut before the mark; setting `sidebar_tabs` (default on, not written at default), palette "Show or hide tabs in sidebar"; egui unchanged | F2 | T + H | `tab_rows_follow_the_selected_worktree` (core), `tab_cells_sit_under_the_branch_text` (core), `capsule_mark_is_the_status_while_status_on_tabs` (core), `sidebar_tabs_list_the_selected_worktrees_tabs_like_the_capsules` (core), `toggle_sidebar_tabs_flips_the_setting_only_with_the_feature` (core), `clicking_a_tab_row_focuses_that_tab` (core), `sidebar_tabs_defaults_on_and_is_not_written_on` (core), `tab_rows_sit_under_the_selected_worktree`, `tab_row_click_focuses_the_tab`, `long_tab_titles_stop_before_the_mark` | Mac run; H owner (look) |
| P60 | Balance Splits and Split Pane Best Fit (E3, palette-only): Balance Splits evens the active tab's pane splits (nested and mixed directions too) and the ratios persist; Best Fit splits the focused pane along its longer side; neither types into a terminal | E3 | T | `best_fit_follows_the_focused_panes_longer_side` (core), `balance_deep_chain` (core), `balance_nested_mixed_directions` (core), `balanced_ratios_persist` (core), `best_fit_split_and_balance_splits` (core), `palette_only_pane_commands_type_nothing` | pass (Mac run 2026-12-08: core `panes best_fit balance` 47 passed; gpui flows pass) |
| P61 | Files dropped on a pane (E4): their paths are typed backslash-escaped as one paste into the pane under the drop, which takes the focus; names with control characters are refused with a warning; a drop beside the pane types nothing; a tab dropped on a body moves no tab; the drop closes the launcher | E4 | T + H | `spaces_quotes_and_backslashes_are_backslash_escaped` (core), `every_shell_metacharacter_is_escaped` (core), `dropped_files_type_their_escaped_paths_as_one_paste`, `files_dropped_on_an_unfocused_pane_go_there_and_focus_it`, `a_drop_beside_the_pane_or_of_refused_names_types_nothing`, `files_dropped_on_a_body_type_paths_and_move_no_tab`, `a_refused_name_leaves_a_warning_and_types_nothing`, `a_drop_closes_the_launcher_as_an_outside_press` | T pass after f1089b1 (merged bcc7680): `a_drop_closes_the_launcher_as_an_outside_press` failed because the harness dropped with no pointer move, which gpui's hover rule ignores; H owner (drop a Finder file without first moving the pointer over the window) |
| P62 | Copy on selection (E5, off by default, not written off): releasing a drag copies the selection; off, a drag copies nothing; Settings → Terminal toggle | E5 | T | `copy_on_select_defaults_off_and_is_not_written_off` (core), `drag_copies_the_selection_with_copy_on_select`, `drag_copies_nothing_while_copy_on_select_is_off`, `copy_on_selection_toggle_writes_settings` | pass (Mac run 2026-12-08; hand check G4 4.2 also pass) |
| P63 | Ports chip (F6): the pane header shows the first listening port of the pane's processes and a count, and drops it when the port closes; ports come in `DaemonMsg::Ports` (variant 15), polled every 2 s; clients skip undecodable frames | F6 | T + H | `socket_info_fixture_reads_listeners_only` (agent), `normalize_sorts_dedups_drops_zero_and_caps` (agent), `own_listener_is_found_and_a_connection_is_not` (agent), `poll_finds_a_child_listener_and_broadcasts_changes_once` (daemon), `listening_port_reaches_attached_clients` (daemon), `daemon_client_keeps_ports_of_known_sessions` (client), `unknown_variant_is_skipped_and_the_connection_stays` (client), `ports_follow_the_latest_set_and_are_forgotten_with_the_session` (client), `undecodable_frame_leaves_the_stream_framed` (proto), `pane_ports_need_the_feature` (core), `ports_chip_text_and_url` (core), `ports_chip_fits_only_beside_a_whole_title` (core), `ports_chip_shows_first_port_and_count` | agent, daemon, client and core pass; gpui **fail, fixed**: the pump's `Seen` left out ports, so the chip came or went only on the next unrelated redraw (f10a189, merged bcc7680); H owner (`python3 -m http.server` in an idle pane: the chip shows at once and goes when it stops) |
| P64 | Copy mode ⇧⌘X (F3): vim motions over screen and scrollback, `v` / `V` select, `y` / Enter / ⌘C yank, `/` `?` hand off to find; keys never reach the session; keys typed before a scroll lands queue and replay; a yank it cannot finish copies nothing and warns; an exited pane can be copied; at most 10,000 lines | F3 | T + H | `a_history_trimmed_a_page_at_a_time_still_yanks_in_full` (core), `shift_cmd_x_enters_copy_mode_and_marks_the_header`, `copy_mode_starts_at_the_terminal_cursor_and_moves`, `copy_mode_keys_never_reach_the_session`, `a_yank_it_cannot_finish_copies_nothing_and_warns`, `shift_cmd_x_from_the_find_field_gives_the_keys_to_copy_mode`, `an_ended_pane_can_be_copied`, `copy_keys_from_key_presses`, `plan_copy_cursor_is_a_block_at_its_cell` | pass (Mac run 2026-12-08: `--test copy_mode` 17 and the two lib tests); copy mode also held in hand checks G1 4, G2 2.9 and G5 6a / 6c |
| P65 | Quick Terminal (F5): a global hotkey (`quick_terminal_hotkey`, off until set) or the palette shows a top-pinned, non-activating panel with one kept-alive shell in `$HOME`; it is in no tab, sidebar row, Activity, badge or `layout.json`; focus loss hides it; a new daemon lineage gets a new view | F5 | T + H | `quick_terminal_hotkey_defaults_off_and_is_not_written_off` (core), `the_toggle_shows_a_shell_in_home_and_hides_it_alive` (core), `it_is_in_no_layout_sidebar_or_layout_file` (core), `the_palette_toggles_a_window_with_the_quick_shell`, `keys_typed_there_reach_the_quick_shell_only`, `a_new_daemon_lineage_gets_a_new_terminal_view`, `focus_loss_hides_it_and_the_next_toggle_shows_it`, `the_hotkey_follows_the_setting`, `the_main_window_never_shows_it` | gpui **fail, fixed**: all 6 `--test quick` tests hit `quick_mac::native()`'s `debug_assert!` off the main thread (debug builds and tests only), fixed by checking `MainThreadMarker` (93e36ef, merged bcc7680); H owner (the real panel and the Carbon hotkey, G96; G3 3.20 skipped) |
| P66 | macOS text-editing keys (G1): ⌘← types ^A, ⌘→ ^E, ⌘⌫ ^U, ⌥← ESC b, ⌥→ ESC f; a chord bound to a command wins; copy mode owns them while on; `Features::text_edit_keys` | G1 | T + H | `the_chords_map_to_their_bytes` (core), `a_user_bound_chord_wins` (core), `no_default_command_takes_a_text_edit_chord` (core), `with_the_flag_off_nothing_changes` (core), `text_edit_keys_reach_the_focused_pty`, `no_keys_reach_ptys_from_new_chords` | core pass; gpui `text_edit_keys_reach_the_focused_pty` failed on a test assumption (a 4th column is too narrow to split), fixed f1089b1 (merged bcc7680); H 5 pass, 1 skipped (Reload Keybindings through the palette). Finding F1: the first ⌘← after a reload is swallowed (being fixed). In vim ⌘← sends ^A and ⌥→ ESC f (G136) |
| P67 | Paste files and images (G2): ⌘V with Finder files types their escaped paths; an image-only clipboard is saved to `$TMPDIR/22nd-paste/paste-<ms>.<ext>` (dir 0700 and ours, parent not group- or world-writable unless sticky, file 0600, 50 MB cap, swept after 24 h) and its path is typed; text wins over an image; nothing in copy mode or an ended pane | G2 | T + H | `paths_win_over_an_image` (core), `text_wins_over_an_image` (core), `the_dir_is_0700_and_the_file_0600` (core), `a_symlinked_dir_is_refused` (core), `a_world_writable_parent_needs_the_sticky_bit` (core), `a_group_writable_parent_needs_the_sticky_bit` (core), `the_sweep_removes_pasted_images_older_than_24_hours_only` (core), `a_finder_copy_pastes_its_escaped_paths_not_the_names`, `a_pasted_refused_name_types_the_rest_and_tells_the_owner`, `a_pasted_image_types_its_temp_path_unless_the_session_ended`, `copy_mode_keys_never_reach_the_session` | pass after cea094c (the fixtures needed a 0700 dir) and 8c2b0b0 (group-writable parent refused); H 14 pass, 2 skipped (fish not installed, a root-owned dir needs sudo). Path-based checks: G130 |
| P68 | Clickable URLs (G3): with ⌘ held, `http(s)://`, `file://` and `mailto:` URLs underline (wrapped rows too, balanced parentheses kept) and show a hand; ⌘-click opens the underlined one; web links always open; file and mailto follow `links_open_apps` (Ask band with the decoded path and a runs-code warning, Always, Never with a warning); a plain click still selects | G3 | T + H | `finds_each_scheme_with_its_cells` (core), `keeps_balanced_parens_and_brackets_only` (core), `joins_soft_wrapped_rows` (core), `web_links_always_open_and_app_links_follow_the_setting` (core), `ask_message_shows_the_decoded_file_path` (core), `cmd_hover_marks_a_link_only_while_cmd_is_held`, `cmd_click_opens_a_web_link_and_a_plain_click_still_selects`, `cmd_click_on_a_wrapped_link_opens_the_whole_url`, `cmd_click_on_an_app_link_follows_links_open_apps`, `cmd_click_opens_the_underlined_link_not_a_newer_screens`, `open_link_band_opens_on_enter_and_not_on_esc`, `an_open_link_band_asks_with_the_url_and_enter_opens`, `links_open_apps_dropdown_writes_settings` | T pass, except `links_open_apps_dropdown_writes_settings` (the row is below the test window's visible area), fixed f1089b1 (merged bcc7680); H 10 pass, 10 skipped (held-⌘ hover, and anything that would open the browser, Finder or Mail) |
| P69 | Double- and triple-click (G4): a double-click selects a word (paths, URLs, `user@host` whole), a triple-click the logical line (soft wraps joined); a drag extends by word or line; copy on select copies on release; a double-click in copy mode leaves it | G4 | T + H | `word_at_takes_paths_and_urls_whole` (core), `word_at_joins_soft_wrapped_rows` (core), `line_at_takes_the_logical_line` (core), `word_selection_extends_by_words` (core), `double_click_selects_a_word`, `triple_click_selects_the_line`, `drag_after_a_double_click_extends_by_words`, `a_double_click_in_copy_mode_leaves_it_and_selects_the_word` | pass; H 6 pass on both engines, 3 skipped (drags after a multi-click, the system double-click speed). A wide character at the wrap: Ghostty selects across, alacritty stops at the row end (G106) |
| P70 | Standard chords (G5): ⌘PgUp / ⌘PgDn a page, ⌘Home / ⌘End top and bottom, ⌘0 resets the text size to 14, ⌃⌘F full screen, ⌃Tab / ⌃⇧Tab next and previous tab, palette "Select all in pane"; each leaves copy mode first; View → Reset Font Size | G5 | T + H | `page_keys_scroll_the_focused_pane_by_a_screen` (core), `top_and_bottom_scroll_all_the_way` (core), `reset_font_size_goes_back_to_the_default` (core), `toggle_full_screen_asks_the_frontend` (core), `select_all_in_pane_selects_the_visible_screen` (core), `scrolling_leaves_copy_mode` (core), `ctrl_tab_steps_tabs_and_types_nothing`, `select_all_in_pane_leaves_copy_mode_and_cmd_c_copies_the_screen`, `menu_tree_is_pinned`, `no_keys_reach_ptys_from_new_chords` | T pass, except `keymap::tests::every_binding_parses_back_to_core` (⌃Tab has no ⌘, so `mac_command` is None; the app is fine), fixed f1089b1 (merged bcc7680); H 11 pass, 3 skipped (fn chords, ⌃⌘F, the palette's Select all in pane) |
| P71 | Rename Tab and Rename Pane (G6): a one-line palette prompt; labels live in `layout.json`, win over the program title, OSC title and session name, clear when empty, cap at 64 characters, and survive restart, rebuild and Undo Close; a renamed tab is still found by its name | G6 | T + H | `user_label_beats_every_automatic_title` (core), `labels_are_cleaned_and_capped` (core), `labels_save_and_load_with_the_layout` (core), `labels_survive_undo_close` (core), `escape_cancels_and_empty_clears` (core), `a_renamed_tab_is_still_found_by_its_name` (core), `rename_tab_and_pane_through_the_prompt` | T pass (core filters 25, gpui launcher); H owner: all 7 skipped, typing into the palette needs the foreground |
| P72 | Autobalance splits (G8, Settings → Interface, off by default, not written off): a split or a closed pane evens the tab's panes; dragged dividers (`user_sized`) stay where they are, nested ones and through Undo Close too; off, a split halves the focused pane; Balance Splits evens everything and clears the marks | G8 | T + H | `autobalance_splits_defaults_off_and_is_not_written_off` (core), `autobalanced_splits_give_thirds` (core), `plain_splits_still_halve_the_focused_pane` (core), `a_nested_dragged_divider_stays_put_when_a_pane_opens` (core), `a_nested_dragged_divider_stays_put_when_a_pane_closes` (core), `manual_balance_clears_drag_marks` (core), `drag_marks_round_trip_and_are_optional` (core), `autobalance_splits_evens_on_split_and_close_keeping_dragged_dividers` (core), `undo_close_keeps_a_dragged_divider_beside_the_restored_pane` (core), `autobalance_splits_toggle_writes_settings` | core pass; gpui `autobalance_splits_toggle_writes_settings` (row off screen) and `search_filters_rows_and_jumps_to_first_hit` (the new row puts a "split" hit on Interface) failed on test assumptions, fixed f1089b1 (merged bcc7680); H 9 pass, 2 skipped (a kill from a second client, the palette's Balance Splits) |
| P73 | Rex keys (batch 2, spec §5 / G15-G17): ⌘T New Tab (end of the selected worktree, focused pane's directory, as the title `+`); ⌘K Change Worktree… (the launcher as a picker: worktrees in sidebar order, each followed by its tabs, the current one ✓, New worktree ⌘N last, "Filter or create…"); ⇧⌘P the full palette; ⌘/ the sidebar (⌘B kept); ⇧⌘S Toggle Toolbar Layout (Left ↔ Above, saved); ⌥⌘W Close Tab (⇧⌘W kept); ⌥⌘U Mark as Unread. Every chord is rebindable in `keybindings.json`, none types into a PTY; egui keeps ⌘T / ⌘K = launcher. Menu: File → New Tab ⌘T, New Worktree ⌘N, Change Worktree…, Command Palette…; View → Toggle Toolbar Layout | rx2-K | T | `default_keymap_has_rex_keys` (core), `rex_chords_rebind_and_unbind` (core), `change_worktree_picks_a_worktree_and_a_tab` (core), `change_worktree_filters_and_offers_new_worktree` (core), `toggle_toolbar_layout_swaps_and_persists` (core), `gpui_only_commands_have_mac_chords` (core), `egui_chords_unchanged` (core), `rex_chords_run_their_commands_and_type_nothing`, `no_keys_reach_ptys_from_new_chords`, `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it`, `cmd_k_picker_selects_a_worktree_and_a_tab`, `command_bindings_follow_the_keymap`, `menu_tree_is_pinned`, `menu_chords_come_from_the_keymap`, `chordless_items_run_their_commands` | T pass; H owner (muscle memory: ⌘T no longer opens the launcher) |
| P74 | Activity unseen (Codex #5): a Blocked / Error / Done counts as seen only while the 22nd window has the keyboard (focused pane or the open Activity list); in a background window the eye keeps its blue dot | rx2-K | T | `activity_dot_needs_the_window_focused` (core), `activity_dot_clears_once_seen_and_returns_on_a_new_status` (core), `activity_dot_clears_while_the_list_shows` (core) | T pass |

**Count:** 73 rows (P1–P72 and P54a). P1–P46 have their automated part passing (P46's budgets: RSS and CPU pass, start time is a gap shared with egui).
P47–P58 (Rex adopt) wait on the Mac run of their tests (X1 Step 3).
P60–P72 (batches E, F and G; KNOWN-GAPS G85, G117) carry the results of the Mac run of 2026-12-08; G7's theme rows are
in P55. The gpui-lane fixes they cite are on branch `mac-gpui` and were not yet merged into `gpui-port` when written.
**18 rows wait on the owner:** P1, P8, P14, P20, P23, P28, P29, P30 (colour sign-off), P31
(look), P40, P41, P43, P44, P48 (hooks), P51 (notification click), P52 (sounds), P54 (rebuild),
P56 (prompt jumps), plus the cross-cutting checks H-X1–H-X4 below; P46's budgets are measured
(see its row).

## Owner hand checks

Launch with `crates/app-gpui/scripts/run.sh` (temp `TWENTY2ND_HOME`, builds the release daemon
and app; put a `repos.json` in the temp home, e.g.
`{"version":1,"repos":[{"name":"x","root":"/path/to/repo","kind":"git"}]}`, or add one with ⌘O),
or `crates/app-gpui/scripts/run.sh --real-home` with the egui 22nd closed, or the bundle from
`scripts/bundle.sh --frontend gpui`. Record each result in the Result column above
(`pass` / `fail: …`). On this machine, export
`GPUI_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target` before bundling or running, so the
build reuses the shared gpui target instead of a cold rebuild into `~/.cache`.

### H-P1 — window chrome (G1, G5a)
1. Drag the empty title space: the window moves. Double-click it: the window zooms.
2. Click the red close button: with in-process terminals it asks first (`--in-process`),
   with the daemon it quits at once.
3. The sidebar toggle after the traffic lights (and ⌘B) hides the sidebar; the title cell keeps
   the traffic lights' room.
4. (UX1, as Rex) The title cell shows only the traffic lights and the sidebar toggle: no
   `22nd` wordmark, no version. The toggle sits on the lights' vertical centre with a clear
   gap after the green light (macOS 26 spacing), sidebar shown and hidden. Settings → General
   ends with `22nd v… (gpui)`.

### H-P8 — terminal render (G2)
1. `ls -la --color` (or `ls -G`): colours match egui. Shrink and grow the window: text reflows,
   and the shell gets one SIGWINCH per column change
   (`trap 'echo WINCH $COLUMNS' WINCH`).
2. `top`: the alt screen draws cleanly.
3. A 256-colour script: `for i in $(seq 0 255); do printf "\e[48;5;%sm%4s" $i $i; done; echo`.
4. `yes | head -n 200000`: no stall; the prompt comes back at once. The wheel then scrolls the
   scrollback.
5. Switch to another app and back: the cursor stays solid (blink is off by default); the
   unfocused cursor is a hollow outline.
6. Light scheme (`TWENTY2ND_SCHEME=light`): the terminal follows the light theme's colours.

### H-P14 — live Telex (G1b, G3, G5a, G7)
1. Simple Telex: `echo tieengs vieetj` then Return prints `tiếng việt`. An underlined inline
   preedit shows while composing; the candidate window opens at the cursor.
2. Compose `vie`, then ⌘-Tab away and back, type `e`: `vie` was committed once, no `viêe`,
   nothing doubled.
3. Compose `vie` in a pane, click another pane, type `e`: the first pane keeps `vie`, the
   second starts a fresh word.
4. Compose `vie`, press ⌃C: the shell gets `vie` then `^C`. Separately compose, then click in
   the same pane, then type: fresh word.
5. Compose in a pane, press ⇧⌘P: the word is committed once in the pane; the launcher's field
   starts empty.
6. In the find field (⌘F), compose `vie`, then click another field or pane, then type `e`: no
   `viêe`, nothing doubled. Compose in the field, ⌘-Tab away and back, type.
7. Type a label with Telex in the ⌘O band's field and in the Settings search field.

If AppKit carries the marked text across a focus change, that is the `discardMarkedText` gap
(KNOWN-GAPS.md).

### H-P20 — tab capsules (G5a)
1. Run an agent (or a long command) in a tab: the capsule's status mark shows (per
   `status_on_tabs`), and the spinner animates while the window is active.
2. Hover a capsule: the close × appears; click it closes that tab.
3. Look: program glyph on a neutral plate, glyph emphasis per `coloured_tab_icons`, capsule
   raise and shadow (compare egui and Rex).

### H-P23 — title-row buttons (G5a)
1. With uncommitted changes in the selected worktree, the eye shows its changes dot; the eye
   opens CHANGES.
2. ⌘ (launcher), close group and `+` work in every tab-bar position; dragging empty title space
   between them moves the window.

### H-P28 — empty state (G5a)
1. A group with no tabs shows the empty-state card (`➜ ~` prompt, path, hints "⌘O add a repo",
   "⌘T new tab"…) inside a rounded pane.

### H-P29 — physical tab drag (G5b)
1. ⌘T for a second tab, ⌘\ for a second group. Drag a tab with the mouse: within its bar the
   2 px mark follows the slot; onto the other bar; onto each of the four body edges (tinted half
   with `+` marks); onto the middle of the other group (whole body tinted); into the gap between
   groups (the nearer group's edge, or its bar when level with the bars). The ghost capsule
   follows the pointer over live terminals.
2. Drag the last tab of a group out: the group collapses.
3. Start a drag, press Esc while holding the button: the zone goes, nothing types into the
   terminal, the release does nothing.
4. Drag a tab off the window and release outside: no zone is left and nothing moves.
5. Settings → Interface → tab bar Left / Right: drag down the column. Tab bar On hover: drag
   onto a hidden bar.
6. Drop a tab onto its own slot, quit and reopen: the layout is unchanged.
7. Look: ghost and zone against Rex and egui (neutral fills; only the `fg` mark, tint and glyph
   emphasis).

### H-P30 — sidebar look and colours (G4) — decision 11 sign-off
1. The sidebar reads calm: neutral repo plates, grey Δ (`faint` at 0), monochrome account logos,
   grey zero counts. Sign off or ask for egui's colours.
2. The selected row's rounded fill sits inset 8 pt. Hover a worktree row: the trash replaces
   the mark. Hover a repo: `+` replaces the language. Δ > 0 opens CHANGES. Right-click menus
   work; Esc closes them.
3. A Running mark's spinner animates in a sidebar row.
4. Settings → Interface → Large text: the sidebar head stays intact.

### H-P31 — status line and popover look (G6)
1. The notify chip menu sits above the status line and **stays open after a click** (egui's
   closes): accept or reject.
2. Group separators are hairlines (egui: a "│" glyph); the usage hatch pattern is not
   window-anchored.
3. The quota popover: logo crispness at 1x / 2x, picker row badges; the status line at narrow
   widths drops parts in priority order.
4. CHANGES colours (UX1, as egui): coloured A / M / D / R / ? plates with dark ink, per-file
   +N green / −N red (zero too), the header's `n files +N −N` dim. Compare side by side with egui.

### H-UX1-C — calmer sidebar head and status counts (UX1)
1. The sidebar head: `Worktrees` small and grey with refresh at the right, under it one small
   line of counts and the root (its last folder at least; hover it for the full path); no Doto
   title. Large text: nothing spills out of the head.
2. The status line's running / waiting / done counts are a coloured glyph and a grey number,
   no filled blocks. Start an agent: its glyph stays coloured, the number turns from faint to
   dim.

### H-UX1-R — corner radii (UX1)
1. Look over the window next to Rex: panes, popovers, dropdown menus, Settings cards, the
   launcher and the find bar share one medium radius (10); buttons, icon buttons, fields and
   menu rows one small radius (6); badges 4 (CHANGES status plates square, as egui); capsules, the selected / hovered
   sidebar row, toggles and bars are pills. Rows inside a menu look concentric with it.

### H-P40 — Glass (G10)
1. Over a white desktop and over a black one: Settings → Interface → Interface style, switch
   Classic ↔ Glass several times. No flash, panes unchanged, sidebar and title row blurred and
   tinted, text readable on both desktops.
2. Flip Dark / Light while Glass is on: the effect's appearance follows.

### H-P41 — Dock icon (G10)
1. Settings → General → App icon: each tile shows its PNG and changes the Dock icon.
2. With Auto, switching the scheme flips Night ↔ Paper.

### H-P43 — notifications (G10)
1. With 22nd in the background (another app in front), let an agent finish or wait: one macOS
   notification arrives. With 22nd in front on that tab: none.
2. With 22nd in front but another worktree selected: the notification arrives.
3. While an agent runs the Mac stays awake (keep-awake switch in the chip menu). `printf '\a'` in a background tab: the bell behaves as in egui.

### H-P44 — accounts with real sessions (G5a, G9b)
1. With real Claude / Codex logins: ⌘⌥T / ⌘⌥C and the launcher's account submenu start the
   agent with the selected account (check `which claude` resolves to the shim in that tab).
2. Settings → Accounts → Log in: the main window comes forward with a login tab; the login
   command is typed after the shell prompt appears. Settings stays open behind it.
3. Remove: the band docks at the bottom of the Settings page; Esc closes the band, then
   Settings. Add: type a label (Telex too), Enter adds.

### Rex-adopt hand checks (P47–P58)

Use the bundle (`scripts/bundle.sh --install`, then open `/Applications/22nd.app`): the native
notifications and their clicks (P51) need a bundled build. Before you open 22nd, quit every
other Claude Code session and note the dates of `~/.claude/settings.json`, `~/.claude.json`
and `~/.codex/config.toml` (`ls -l`).

### H-P48 — agent hooks (S9, G9)
1. Settings (⌘,) → Accounts: the Claude card ends with "Status hooks: Installed". If it says
   Missing or Outdated, click Install or Repair; it then says Installed.
2. Before you start any Claude session, compare the three dates with the ones you noted: all
   three are unchanged, so 22nd wrote nothing outside its data root. Do it now, because Claude
   Code rewrites `~/.claude.json` itself every time it starts.
3. ⌘⌥T for a Claude tab. Ask Claude to do something that needs your permission (for example,
   run a shell command it has no rule for). While it waits, the tab's title reads Claude's
   question ("Allow …?") next to the Blocked mark. Click another pane: the waiting pane's header
   shows the question, and hovering its sidebar row shows it in the tooltip.
4. Approve it: the tab goes back to Working, then shows Done when Claude finishes.
5. Codex (optional): the Codex card's opt-in asks for confirmation first. With it on, a finished
   Codex turn shows Done. Codex Blocked comes only from the screen detector (KNOWN-GAPS).
6. After the sessions, `~/.claude/settings.json` and `~/.codex/config.toml` still have their
   noted dates. Skip `~/.claude.json` here: Claude updates it itself.

### H-P51 — notification click and Dock badge (G2, G3)
1. Start Claude in worktree A, then select worktree B (or bring another app to the front). Make
   Claude ask for permission. macOS asks once whether 22nd may send notifications: Allow. One
   notification arrives with the question, and the Dock icon shows a badge "1".
2. Click the notification: 22nd comes to the front with worktree A, its group, tab and pane
   focused. Nothing is typed into the terminal.
3. Approve in Claude, go back to B and let Claude finish: the badge counts the finished tab until
   you look at it, then it goes away (no badge at 0).
4. `pkill 22nd-daemon` from a terminal outside 22nd, wait for the rebuild (H-P54), then click an
   older notification: only its worktree is selected.

### H-P52 — sounds (G3, G4)
1. Settings → Notifications → Program activity: turn on Sound for Blocked, Error and Done.
2. With the agent's tab not in front: a Blocked agent plays "Ping" once and a finished one
   "Glass" once. For Error, run `sleep 3; printf '\e]7501;state=error:app=claude\e\\'` in a pane
   and switch to another tab within 3 s: "Basso" plays once. Working never plays a sound.
3. With the tab in front and focused, no notification and no sound.
4. Turn the Sound switches off again: silence.

### H-P54 — rebuild after a daemon restart and a reboot (R6)
1. Open two worktrees with two groups, a few tabs and a split. In one zsh pane `cd` into a
   subfolder.
2. Run `pkill 22nd-daemon` from a terminal outside 22nd. 22nd reconnects to a fresh daemon; the
   status line says "The daemon restarted: rebuilt N terminals (agents need restarting)". Every group,
   tab and split is back, each pane with a fresh shell, and the zsh pane is in the subfolder.
3. Delete that subfolder, `pkill 22nd-daemon` again: that pane comes back in its worktree root.
4. Reboot the Mac (or log out and in), open 22nd: the same rebuild happens at launch.

### H-P56 — prompt jumps in zsh (S3, P3)
1. In a new tab's own zsh (not a nested shell) run `seq 1 200` three times. ⌘↑ scrolls so the
   previous prompt sits at the top; press it again to go further up; ⌘↓ walks back down.
   Nothing is typed into the shell.
2. In a new tab run `bash` (or fish), then `seq 1 200` a few times: ⌘↑ skips every bash prompt
   and can only reach the zsh prompt from before `bash` (no shell marks outside zsh:
   KNOWN-GAPS).

### Cross-cutting checks
- **H-X1 Settings window (G9a, G9b):** the look against Rex and the egui window; native close
  button; Themes → Import… opens the Open panel (files only); dragging a `.theme` file from
  Finder imports it; the in-use mark follows the system appearance under Auto; Accounts bar
  widths and reset text truncation at 640 pt.
- **H-X2 Workspace (G5a, G7, G8):** ⌘D / ⌘⇧D splits, header buttons and tooltips; ⌘\ groups,
  clicking moves focus, the focused bar's top rule; dividers clamp at minimum widths; ⌘⇧↩ zoom;
  Interface settings apply live and `settings.json` is written ~0.5 s later; many tabs shrink
  to 150 pt then scroll; three narrow groups fold bar buttons into `…` (Esc closes it, typing
  goes back to the pane); quit and reopen restores groups, tabs, splits and the hidden sidebar;
  egui → gpui → egui keeps the layout; at the daemon gate a changed setting is saved on quit.
  Find: bar top-right, ~0.15 s highlights, Enter / ⇧Enter / ⌘G, `Aa`, Esc, ⌃C in the field
  does not interrupt `cat`. Launcher: opens under the focused group's `+`, outside click /
  ⌘-Tab closes it, agent rows open their submenu, holding ⇧⌘P opens once without flicker,
  holding ⌘W over 3 panes closes exactly one, ⌘ held + T tapped twice opens then closes.
  Bands: ⌘O (dimmed window, Enter adds and selects), ⌘N (existing-branch toggle, filter, a bad
  name warns), delete (Cancel focused, Tab to Delete, busy labels), close with an agent asks;
  ⌘T / ⌘D / typing do nothing under a band, ⌘Q quits. CHANGES: list, diff, ↑/↓, j/k, r, Esc,
  ← BACK, follows the selected worktree after ~0.2 s, ⌘W only dismisses it.
- **H-X3 Keys and clipboard (G3):** ⌃C interrupts `cat`; ↑ recalls history; Option+b types
  `∫`; ⌘K types nothing; holding `a` repeats (no accent picker); drag-select then ⌘C pastes
  elsewhere; ⌘V of two lines in zsh is a bracketed paste; typing while scrolled back jumps to
  live output.
- **H-X4 Daily use:** a day of normal work on the gpui bundle (`scripts/bundle.sh --frontend
  gpui --install`), with the egui 22nd closed.

## Sign-off

| Item | Owner result |
|---|---|
| All H rows above | owner |
| A day of daily use | owner |
| OK to flip `scripts/bundle.sh`'s default to `gpui` (G12 Step 6, second commit) | OK 2026-12-07: "macOS dùng gpui ngay"; remaining H rows are checked during daily use |
