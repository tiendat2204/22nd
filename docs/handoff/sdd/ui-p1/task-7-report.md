# Task 7 report: sidebar restyle, footer, ACCOUNTS block removed

Status: DONE. Commit 5a6852c on ui-p1-t7 (worktree 22nd-ui-t7), base c26fecd.

## What
- sidebar.rs, mostly rewritten in the mockup v5 look:
  - `repo_hue(path)` = `t().repo_hues[fnv1a64(path bytes) % 8]`.
  - `side_regions(area)` → head / cols / list / counts / foot. No accounts block; the list runs down to the counts.
  - Repo row is 36 px: a 22 px square with 6 px radius in the repo hue, holding a white Folder glyph (ChevronRight when collapsed). The name is fg semibold and the language is faint on the right.
  - Worktree row is 30 px, with a fill inset 8/1 px and 6 px radius (`selection` when selected, `surface` on hover). It shows a GitBranch glyph in faint, the label, Δ text, and a status mark on the right. Under the pointer the trash plate takes the mark cell.
  - Δ colour comes from `delta_color` and is drawn as text: faint for Δ0 and for unknown (`–`), waiting when dirty. Clicking it when dirty still emits OpenChanges.
  - The old selection bar, the right border, the hatch spacer and the row rules are gone.
  - Counts block: a mark, Running/Waiting/Done in dim, and the count (Running in `running`, Waiting in `waiting`, Done in `fg`). When nobody is running, the Running mark shows as an idle dot, so no spinner spins.
  - Footer: the ⚙ button, with a `waiting` dot when `gear_badge`, the ? button, and then for each provider a logo (13 px) and name in faint, right-aligned.
  - Names are shared out with `fit_widths`: short entries keep their full width and the rest split what is left. Then `fit` cuts them with `…`.
  - `MIN_W = 200` is the narrowest width the sidebar is laid out for. It is not used outside tests yet.
  - New actions: `SidebarAction::OpenSettingsPopover` and `SidebarAction::Help`. `SidebarModel` gains `counts: StatusCounts`, `footer_accounts` and `gear_badge`. `WorktreeRow` gains `mark: Option<MarkKind>`; `state`/`attention`/`totals()` are kept for the status line.
- Sizing (R9): text sizes come from `fonts::side()` and `fonts::cap()`, so they follow the tokens. Caps labels (cols header, head meta) and counts labels use `dim`.
  - Row heights are raised. Compile-time checks: `ROW_H >= FONT_SIDE_LINE + 8` and `REPO_H >= SQUARE + 8`.
  - The head-meta fit now measures with the token caption font. `draw::CAPS`, `caps_width` and `fit_caps_left` were removed (no other users).
- pane_status.rs: `most_urgent(iter)` ranks Waiting > Running > Done > Idle > None. The `#[allow(dead_code)]` in main.rs is removed.
- workspace_view.rs: new `pane_tracker` and `pane_statuses` fields.
  - `update_pane_statuses()` runs every frame before the model is built. It calls `update` for every session; focus = the selected worktree's active tab's focused session. Sessions that are gone get `forget`.
  - `mark_of(wt)` gives the most urgent mark of the worktree's sessions; `status_counts()` counts across all sessions.
  - The sidebar is no longer given `accounts_h`, and `self.accounts.ui(...)` is no longer called.
  - ⚙ opens the Accounts screen for now, so accounts stay reachable until Task 9's popover. ? opens the launcher.
- accounts_panel.rs: new `footer_accounts()` gives one entry per installed provider: `system` for the system login, otherwise the account label. `ui()` and `height()` are kept with `#[allow(dead_code)]` for Task 9.
- quota.rs: `needs_attention(&[ProviderUsage])` (any window at or above BADGE_PCT) feeds `gear_badge`. BADGE_PCT's allow is removed.
- controls.rs: `dirty_badge` removed (its only user was the sidebar); the test was renamed to `sync_badges_follow_the_upstream`.
- Audit: the new look needs rounded rects and circles, which `assert_portfolio_shapes` forbids.
  - Full-frame tests now call `sidebar::assert_sidebar_shapes`, which audits shapes outside the sidebar strictly.
  - Inside the sidebar it still flags every violation except RoundedRect and Circle.
  - Changed in: visual_check::check, 3 group_tests and delete_band_focuses_cancel.

## Tests
New tests:
- In sidebar.rs:
  - repo_hue_is_stable_and_in_palette
  - regions_have_no_accounts_block
  - footer_truncates_at_min_width: at MIN_W, two "a-very-long-account-name" names end in `…`. Each name rect is ≤ MIN_W and right of the ? button, and the names do not overlap. Each logo sits between ? and its name.
  - gear_click_emits_open_settings_popover (also checks ? → Help)
  - gear_badge_dot_shows_only_when_asked
  - counts_show_done
  - caps_labels_use_dim (BRANCH, Δ, Running, Waiting, Done)
  - delta_text_reads_on_selected_and_hovered_rows: `dark()`/`light()` explicitly; Δ0/dirty/unknown against selection, surface and bg are all ≥ 4.5:1. The lowest is Dark faint on selection at 4.55.
  - fit_widths_shares_the_room
  - list_rows_fit_13_px_text
  - selected_row_has_rounded_fill
  - repo_square_takes_the_repo_hue
- Updated: delta_and_trash_have_separate_hit_areas, long_names_truncate_before_columns, sidebar_passes_audit.
- Elsewhere:
  - pane_status: most_urgent_ranks_waiting_running_done_idle_none
  - quota: gear_badge_at_80_percent
  - accounts_screen_tests: footer_names_the_active_login_per_provider (unix)
  - group_tests: an_unwatched_run_marks_its_worktree_done_and_is_counted. This is the wiring test: Running, then Done in an unfocused pane (counted), then Idle once focused.
- Adjusted for new geometry: sidebar_scrolls_to_reach_last_worktree, and the visual_check context-menu row position.

TDD evidence:
- RED: `cargo test -p twenty2nd sidebar` failed to compile, 67 errors (missing repo_hue, StatusCounts, footer_buttons, fit_widths, delta_color, MIN_W, regions.foot/counts, SidebarAction::Help/OpenSettingsPopover, …).
- GREEN after implementing.
- The wiring test first failed on a wrong test assumption (it picked an inactive tab's session); fixed in the test.

Verification:
- `cargo test --workspace`: 1223 passed, 7 ignored, 0 failed. That run came before the last wiring test was added; `-p twenty2nd` was rerun after it: 496 passed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: pass.
- Clippy `-D warnings`, macOS all-targets and x86_64-pc-windows-msvc: clean. fmt clean. No leftover daemons.
- Visual check: a group_screens PNG at 2x looks like mockup v5. That harness has no accounts, so the footer shows only ⚙ and ?.

## Ignored tests list
None. No existing test clicked the sidebar ACCOUNTS block; every accounts test drives the panel through `act()` or the Accounts screen, and all pass. Task 9 has nothing to un-ignore from this task.

## Self-review / concerns
- The repo square glyph is `Color32::WHITE`, which is not a theme colour. The brief and mockup ask for white (`.fi{color:#fff}`), and it is a glyph, not text.
- The sidebar still fills `t().bg`. Mockup v5 has a transparent sidebar over `window`; I left that to the phase-2 frame work.
- ⚙ opens the Accounts screen as a stand-in. Task 9 should map OpenSettingsPopover to the popover. Task 9's own badge logic can replace `quota::needs_attention`.
- ? opens the launcher as a stand-in help.
- Focus for the tracker ignores OS window focus: a run that finishes while the window is in the background but the pane is selected ends as Idle, not Done. Task 6's tracker semantics say "pane has keyboard focus"; adding `viewport().focused` would be a one-liner if wanted.
- Pane statuses are not updated while the Accounts screen covers the window (that frame returns early).
- The counts spinner repaints only while Running > 0 and it is visible. That is the same path as the existing AGENT_POLL repaint, so idle CPU is unchanged.
- MIN_W (200) is my own choice. The sidebar is fixed at 300 today (window minimum 800).

## Files
crates/app/src/{sidebar,workspace_view,accounts_panel,accounts_screen_tests,pane_status,quota,controls,draw,group_tests,visual_check,main}.rs

## Fix round 1 (commit 62f28df)
- Important 1: removed the duplicate `focused_session` in workspace_view.rs. `update_pane_statuses(ctx)` now uses `self.focused_session_now()`, which returns nothing behind CHANGES or the Accounts screen. It is filtered by `ctx.input(|i| i.viewport().focused).unwrap_or(true)`, the same check notify_glue uses. It is called before the Accounts-screen early return, so it runs on every frame, including while that screen is open.
  - RED first, in group_tests (helpers `frame_window`, `set_agent`, `selected_mark`, `running_selected_pane`):
    - `a_run_ending_in_the_background_is_done`: Idle≠Done before the fix; after it, Done, then Idle once the window is focused again.
    - `a_run_ending_behind_changes_is_done`: Idle≠Done before the fix.
    - `a_run_ending_behind_the_accounts_screen_stays_done_until_seen`: Running≠Done before the fix. After it, the mark is Done after the screen closes, and Idle after the first frame showing the pane.
  - All three pass after the fix.
- Minor 2: `assert_sidebar_shapes` now infers the screen as the union of clip rects and takes the sidebar rect from `chrome::frame_layout(screen, Platform::CURRENT)`.
  - Shapes count as sidebar shapes only if their clip rect lies inside that rect (x and y, 0.5 slack).
  - Inside it, only rects rounded by exactly RADIUS are squared for the audit; status-mark circles are allowed. Everything else is audited strictly.
  - `assert_shapes_with_sidebar(shapes, rect)` is the explicit variant the sidebar's own test uses.
  - Test: `sidebar_audit_allows_only_its_radius_inside_the_sidebar` (radius 3 in the sidebar fails; radius 6 below the sidebar fails; radius 6 in it passes).
- Minor 4: the counts block shows the faint idle dot for any zero count (Running, Waiting or Done).
  - Test: `zero_counts_get_the_idle_dot`. It was written after the change; against the old code it would fail, since Waiting and Done drew coloured dots.
- Verification:
  - Focused tests ok. `cargo test --workspace`: 1229 passed, 7 ignored, 0 failed. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 501 passed.
  - Both clippy commands clean, fmt clean, no daemons left.
  - Only workspace_view.rs (`update_pane_statuses` and its one call site), sidebar.rs and group_tests.rs (new tests appended) changed.
