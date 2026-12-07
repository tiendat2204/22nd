# Task G5a report: workspace shell over `WorkspaceCore`

**Status:** DONE_WITH_CONCERNS (see Concerns). Branch `gp-g5a` in `/Users/admin/WebstormProjects/22nd-gp-g5a`, base `706f586`, with `gpui-port` (FW1) merged in. Nothing was pushed or merged.

Commits (first-parent order), each ending with the Co-Authored-By trailer:
1. `2316ab2` core: controls table, pane gap and divider geometry, settings_shown and take_reveal
2. `1507151` Merge gpui-port (FW1) into gp-g5a. It merged cleanly; the expected `core.rs` doc conflict did not occur.
3. `167c31f` app-gpui: terminal view reads and writes its state in the core
4. `cb192b7` app-gpui: workspace shell over WorkspaceCore (the brief's message)
5. `ce4958f` core: assert! for the divider hit test (clippy)
   - Clippy flagged a test assertion in commit 1, but only after a forced rebuild in the final gate.
   - Commit 1 therefore is not clippy-clean on its own. I fixed it with a new commit and did not rewrite history across the merge.

## Main workspace (moves; egui unchanged)

**`core::models::controls` (new), moved from `crates/app/src/controls.rs` and `crates/ui/src/plate.rs`:**
- The plate `Variant` enum. `ui::plate` re-exports it.
- `Action`, `spec` (variant, icon and label) and its two tests (`variants_follow_the_readme_table`, `only_losing_actions_are_red`).
- `close_action`, moved from `app/tabs.rs`.
- The tab bar's button table:
  - `Tool` and `bar_tools(close_plate, title_buttons, platform)`, which carry the tooltips with their shortcuts;
  - `new_tab_tool`;
  - `CLOSE_TAB_TIP`, `NEW_TAB_TIP`, `GROUP_MENU_TIP`.
- egui's `controls.rs` and `tabs.rs` re-export and call these.
- The `PaneStatus → AgentState` table already lives in core (`workspace::models::agent_badge`, moved by C12b).
- Not moved: the plate colour palette (`ui::plate_look`). It is egui-`Theme` based, and the gpui shell needs only the variant.

**`core::models::group_geom`, moved from egui's `workspace_view.rs`:** `pane_area`, `gap_strips`, `divider_hit` and `divider_ratio`. egui calls them through `to_core` / `to_egui`. Two new tests cover them.

**Coordinator scope addition (frame-pump steps only egui performed):**
- `WorkspaceCore::settings_shown(sheet, page)` owns `settings_sheet` and the rule that cancels an accounts band away from the Accounts page.
  - egui calls it at the top and at the end of its frame, where it used to assign `settings_sheet` and cancel the band.
  - The top call cannot cancel anything: the state there is the previous frame's end.
- `WorkspaceCore::take_reveal()` makes the sidebar scroll a one-shot. egui calls it where it reset the flag.
- `tick`'s doc now lists `run_shortcut` (for chords), `take_reveal`, `settings_shown` and `popover_opened` beside the other pieces the frontend runs.
- New core tests: `the_sidebar_reveal_is_taken_once` and `settings_shown_owns_the_sheet_and_cancels_a_band_off_the_accounts_page`.
- The gpui shell calls all of these:
  - `run_shortcut` for every `Workspace` action;
  - `take_reveal` after `sidebar_model` in `render`;
  - `settings_shown(false, settings_window::shown_page)` in each pump turn;
  - `popover_opened` in `effects`.

## app-gpui

### `shell/` (new)

- **`mod.rs`: `Shell`, an entity.**
  - `Shell::new(wiring, paths, window, cx)` follows egui's `start_view`:
    - settings from the `SettingsStore`, then `UpdateChecker` and `start_update_check`;
    - epoch source, banner and in-process flag;
    - `NotifyGlue`, plus `AccountsPanel` and the quota service when there is a home;
    - `backend.set_wakeup` is installed once and fans out to the views.
  - What it starts comes from a `ShellServices` global. The default is production. The Harness sets `offline()`: no accounts, `NoSource`, an inert notifier.
  - It holds `views: HashMap<SessionId, Entity<TerminalView>>`, `pending_launcher` and `pending_changes`.
  - Actions:
    - Every command action is bound with `on_boxed_action` → `run_shortcut`. While a dialog or an accounts band is open, actions are held.
    - Buttons go through `Intent` → `Shell::act`, then `effects::apply`.
    - `TerminalEvent::Pressed` → `pane_clicked`.
  - `SettingsHooks` are filled in: daemon row, update state, check now, notify chip, notify edit.
  - `cx.on_app_quit` saves a pending layout and pending settings, in the order the core's `Drop` uses.
  - The `SettingsStore` observer calls `core.settings_changed()` and wakes the pump.
  - **Deviation:** `core()` and `core_mut()` return `Ref` / `RefMut`. The core is a `SharedCore = Rc<RefCell<WorkspaceCore>>` because the terminal views' states live in it. It is never borrowed across a view update.
- **`pump.rs`: one pump turn per wake or timer.** `render` never calls `tick`. A turn:
  1. calls `tick(executor now, window_active)`, then `poll_dialog` → `apply_dialog_outcome`, `changes_follow`, `want_diff` and `settings_shown`;
  2. drops the views of states the core removed;
  3. applies `tick.effects`.
  - It keeps one pending timer, at the soonest of `repaint_after` and `Spinner::wants_frame`.
  - It notifies only when a fingerprint of what the window shows has changed. The fingerprint covers the layout, infos, statuses, the sidebar and status-line models (the clock only while the window is active), the dialog, the launcher, the changes generation and the terminals.
  - It calls `settings_window::refresh` when the update state or the daemon row changes.
- **`groups.rs`: the layout pass.**
  - It calls `frame_layout_with` and decides between the title row and a title strip.
  - Per group: `bar_and_body`, the top-row adjustment and `pane_area`.
  - Per pane: rect, body, header row, fill and dim level.
  - Group and pane dividers.
  - It writes the `FrameCache`: frame, panes and groups areas, bodies, bars, pane areas, and each bar's `TabBarRects` replaced whole (default while bars are hidden).
  - **Deviation:** the cache is written during `render`, because the shell computes every rect from core geometry and places elements absolutely, so render is the layout. The values are the ones the frame draws.
- **`tab_bar.rs`:**
  - Horizontal bars use `Plan`: tabs at their natural width, shrinking to `MIN_TAB_W`, then scrolling with the wheel and following the active tab, as egui does. The `+` merges into the `…` menu when the bar is narrow.
  - Left / Right bars use `VPlan`, with a footer row holding `+` and the tools.
  - OnHover keeps only the eye and ⌘. Hidden gives a 12 px strip (36 px with the sidebar hidden).
  - Capsules follow spike 2.
  - Decision 11: a `Palette::plate` icon square; a monochrome glyph that is `fg` or `dim` by `coloured_tab_icons`; neutral capsule fills.
  - The focused group's bar gets a 2 px accent rule.
- **`pane.rs`:**
  - Rounded cards; the outline is Accent / White / Off, 1.5 pt.
  - The level comes from `dim_level` and goes into `state.set_pane`.
  - The gap strips swallow presses. Panes still starting show "starting…".
- **`header.rs`:** placed right to left with egui's metrics (`header_fit`, `reserved_status`, `pane_header_right`, run age), so the title is cut at the same width as egui. Button tooltips come from `HeaderButton::spec`.
- **`dividers.rs`:** a hit strip; the drag runs on the shell root through `divider_ratio`, then `drag_group_divider` or `drag_pane_divider`, which clamp.
- **`empty.rs`:** the empty-state card.
- **`effects.rs`:** applies every `Effects` field.
  - `open_settings` → the Settings window (deferred);
  - `font_step` → `set_font_size` on all views, and the store is notified;
  - `open_launcher` / `toggle_changes` → the pending flags;
  - popover close / toggle (+ `popover_opened`);
  - `focus_window` → activate; `repaint` → notify.
- **Mount slots:** G7 (the launcher) and G8 (the band and CHANGES) consume the pending flags in `effects.rs` and mount at the marked spot in `Shell::render`; G9b uses the hooks; G10 Glass.

### Other app-gpui files

- **`terminal/view.rs`:** the state lives in a `Home`: its own (standalone) or `Core(SharedCore)`, read as `core.terminal(id)`.
  - Helpers take `&mut TerminalState`, so there is no nested borrow.
  - `state()` returns a `StateRef`.
  - `find` is now `state.find` (`set_find`, `has_find`); `find()` / `find_mut()` are gone. G7 must use these.
  - FW1: the shell calls `FindBar::hidden()` when a pane leaves the screen.
- **`running.rs`:** builds the `Shell`. The `TWENTY2ND_GPUI_DEMO` hook is removed. `Root::shell()` was added.
- **`settings_window`:** `save.rs` is removed (the core saves now). `shown_page(cx)` was added. The settings tests use `advance_synced` and core's `SETTINGS_SAVE_DEBOUNCE`.
- **`palette.rs`:** 17 G5a pairs, all ≥ 4.5:1. The empty-state hint is `dim` (egui uses `faint`).

### Harness additions (append only)

- `memory_ws`, `wiring_on`, `open_workspace`, `open_rig`, `shell`, `core`, `core_mut`, `frame`, `layout`, `wait_core`, `settle`, `groups`, `button`, `click_rect`, `command`, `stop_drawing` (gpui's `skip_drawing`), `shell_renders`, `set_settings`, `drag_pos`, and `sel()`.
- **`advance_synced(d)`:** it first advances the fake clock by the real time that went by. The core stamps changes with `Instant::now()` while the pump runs on the executor clock, so without this the debounces would never fall due in tests.

## Tests

- `tests/shell.rs` (9):
  - `start_opens_one_shell_in_first_worktree`, `split_then_typing_reaches_only_focused_pane`, `new_tab_and_worktree_switch`, `groups_survive_a_restart_and_their_sessions_reattach`, `saved_ids_of_another_epoch_are_not_bound`
  - `pump_ticks_and_notifies_without_render`: drawing is off; a Running agent goes Waiting in an inactive window; past the hold there is one delivery on the fake notifier and the render count is unchanged.
  - `gpui_saved_layout_round_trips_through_core`: `layout-v2.json` with live sessions at epoch 65261; ⌘B twice, then a save gives byte-identical output.
  - `removed_sessions_drop_their_views`, `idle_shell_renders_stay_flat`
- `tests/groups.rs` (17):
  - `focus_moves_between_groups_and_the_status_line_follows`, `closing_a_group_moves_its_tabs_and_stops_nothing`, `closing_the_last_tab_of_a_group_collapses_it`, `group_dividers_resize_and_stay_clamped`, `divider_drag_in_gap_resizes`, `click_in_gap_selects_nothing`
  - `zoom_command_shows_only_the_focused_pane`, `exited_zoomed_session_clears_zoom`, `one_pane_tab_has_no_maximize`
  - `toggle_button_hides_and_shows_sidebar`, `hidden_sidebar_keeps_traffic_lights_room`, `drag_region_excludes_buttons_in_every_position` (4 positions × 3 behaviours × sidebar shown / hidden)
  - `many_tabs_shrink_to_min_without_overlap`, `bar_buttons_degrade_to_a_menu_but_never_vanish`, `hidden_bars_keep_a_12px_drag_strip`, `left_and_right_stack_capsules_vertically`, `program_plate_is_neutral_and_glyph_follows_tab_icons`
- `tests/header.rs` (5): `header_buttons_run_commands_on_this_pane`, `narrow_pane_drops_buttons_in_order`, `header_button_tooltips_carry_their_shortcut`, `hidden_header_gives_the_body_the_whole_pane` (also covers OnHover and Compact), `outline_follows_setting` (also covers dimming).
- `contrast_pairs_meet_4_5` covers the G5a pairs.
- **TDD caveat:** the shell was written before these tests, so a red step was not seen for most of them. Instead I ran mutation checks:
  - pump without its timer: the pump test fails;
  - pump that always notifies: the idle test fails;
  - `drop_views` as a no-op: `removed_sessions…` fails.

  All files were restored afterwards.

### Gates (final tree)

- **GPUI Gate:**
  - fmt: clean.
  - `clippy --all-targets -D warnings`: clean. `clippy --lib --bins` without `test-support`: clean.
  - `cargo test`: **218 passed** (lib 76, groups 17, harness 1, header 5, kit 12, settings 22, shell 9, sidebar 18, smoke 10, status_line 17, terminal 8, terminal_input 23).
  - Both `tree` greps print nothing.
  - `build --release`: OK. It was built for the hand check; app-gpui is unchanged since.
- **Main Gate:**
  - fmt: clean; clippy ×3 (including Windows): clean; `check-standalone`: ok; the core/design `cargo tree` check: empty.
  - `cargo test --workspace --no-fail-fast`: **1806 passed, 0 failed, 8 ignored**.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed.
  - No flakes this run.

## Owner hand checks

- **Launch:** from `crates/app-gpui`, run `scripts/run.sh`. It uses a temp `TWENTY2ND_HOME` and builds the release daemon and app.
  - Add a repo with ⌘O. The band is G8; until then, put a `repos.json` in the temp home: `{"version":1,"repos":[{"name":"x","root":"/path/to/repo","kind":"git"}]}`.
  - Or run `scripts/run.sh --real-home` with the egui app closed.
- **What to click:**
  1. The first worktree opens one shell. ⌘D and ⌘⇧D split. The header buttons split, zoom and close their own pane, and their tooltips show the keys.
  2. ⌘\ opens a second group. Clicking a pane or tab moves the focus, and the focused bar gets its top rule. Drag the gap between groups and between panes; groups stop at their minimum width.
  3. ⌘⇧↩ zooms; zoom again restores.
  4. The toggle after the traffic lights (and ⌘B) hides the sidebar. The title cell keeps the traffic lights' room. Dragging empty title space moves the window; double-click zooms it.
  5. Settings → Interface: tab bar Left / Right / Below / On hover / Hidden, pane header and outline. Each applies live, and `settings.json` is written after about 0.5 s.
  6. Open many tabs: they shrink to 150 pt and then scroll with the wheel. Narrow the window with three groups: the bar buttons fold into `…`.
  7. Quit with ⌘Q and reopen: groups, tabs, splits and the hidden sidebar come back. Zoom is not saved, as in egui. Also check egui → gpui → egui.
  8. The Telex focus-change checks from G1b / G3, now with real panes: compose, then click another pane.
- **Look:** compare against Rex and egui (decision 11): neutral program plates, glyph emphasis, capsule raise and shadow.
- **Screenshot:** none. The Mac's screen was locked during this run, so `screencapture` and `orca computer` could not capture the window. Headless, the release app ran from a temp home: the daemon spawned one zsh, and `layout.json` held the first worktree's tab. I then stopped it and removed the temp dirs.

## Concerns

1. **`core()` returns `Ref`, not `&WorkspaceCore`**, because of the shared core. Any code that holds a core borrow while it updates a terminal view will panic with a double borrow. The shell is written to avoid this; later tasks (G7 especially) must follow the same rule.
2. **The FrameCache is written in `render`**, not in prepaint (see `groups.rs`). The values are identical, because layout is computed from core geometry.
3. **Clocks:** the pump runs on the executor clock, while the core stamps some changes with `Instant::now()`. Production is unaffected. Tests use `advance_synced`.
4. **The pump follows the spinner,** as the brief asks: a core tick every 50 ms while a Running mark is visible in an active window.
5. **The empty-state hint is `dim`,** not egui's `faint`, for contrast.
6. **The `ShellServices` global was added** so tests never touch `$HOME`, the network or the real notifier.
7. **Commit 1 alone fails clippy** (fixed by `ce4958f`).
8. **Commit, not drop, on a focus change:** a pane that loses focus commits its open composition (G3's rule). The platform-side `discardMarkedText` gap is still an owner check.

## Fix round 1

Commit `d8187d4` on `gp-g5a`: "app-gpui: G5a fix round 1 (gate settings saved, SharedCore rule, Esc stand-ins)". Only app-gpui files changed.

### Important 1: settings changed at the daemon gate are saved
- `SettingsStore` now keeps an `unsaved` flag. It is set by `update` and taken by `take_unsaved`.
  - `Shell::new` takes the flag and calls `core.settings_changed()`, so the core saves the change after its debounce.
  - The shell's store observer takes the flag on every change, because the core owns the save from then on.
- `SettingsStore::install(shared, root, cx)` registers a quit handler. When the flag is still set (no shell took it), quitting saves through `Settings::save` (an atomic write) and never over an `unreadable` file, which are the core's rules.
- New tests in `tests/shell.rs`:
  - `a_setting_changed_at_the_gate_is_saved_when_the_shell_starts`: change a setting at the gate, Retry, and `settings.json` holds it.
  - `quitting_from_the_gate_saves_a_changed_setting`: change a setting at the gate, quit (the Harness's new `shutdown`), and `settings.json` holds it.
  - Red check: with the takeover and the quit save disabled, both tests fail.

### Minors
- **#3 `SharedCore` (new `src/shared_core.rs`):**
  - A newtype exposing only `with` / `with_mut`. Both use `try_borrow`, with a `#[track_caller]` panic whose message names the rule.
  - The rule is documented on the type for G7 / G8: inside `with` or `with_mut`, never update a terminal view or call into gpui. Take out what you need, end the closure, then act.
  - The shell, the effects, the pump, the hooks, `running.rs` and the terminal view's `with_state` / `read_state` all go through it.
  - `Shell::core()` / `core_mut()` and `TerminalView::state()` are now `cfg(any(test, feature = "test-support"))`.
  - Unit test: `a_nested_borrow_names_the_rule`.
- **#4 (TODO(G7) / TODO(G8)):** Esc on the shell closes `core.launcher`, and cancels `core.dialog` when the dialog is not busy, while neither has a UI. With nothing open, Esc still reaches the terminal. Test: `esc_closes_an_unseen_launcher_or_dialog`.
- **#5:** the narrow bar's `…` menu takes the keyboard. It has its own `FocusHandle` (`track_focus`); Esc dismisses it through the kit popover, and focus goes back to where it was (or blurs). Test: `bar_menu_takes_the_keyboard_and_esc_closes_it`.
- **#6:** `SettingsHooks.shown_changed` is new. The Settings view calls it when its page changes, and `forget` calls it when the window closes; the shell's hook wakes the pump. Test: `leaving_the_accounts_page_cancels_its_band_at_once` (no clock moves; the band is cancelled by the wake alone).
- **#7:** `shell/groups.rs` documents that the `FrameCache` is written in `render`, so it would go stale if the shell, or a subtree that runs the pass, were ever drawn through `.cached()`.
- **#2 (deviation from the brief):** the pump's timer now follows only `repaint_after`. The spinner asks for its own frames, so the core is no longer ticked every 50 ms while a Running mark shows.
- **#10:**
  - `drop_views(&removed)` now uses `tick.removed`, plus whatever a dialog outcome dropped.
  - The pump's fingerprint ignores `reveal_selected`, so a keyboard reveal no longer causes a second render.
- **Carried, no action:**
  - #8: the whole shell rebuilds on every terminal frame, for G11 to measure.
  - #9: the shell tests depend on wall time (real job threads, `advance_synced`).
  - #11: history.

### Hand checks added
- With the launcher (⌘T / ⌘K) or a dialog (⌘O / ⌘N) open, nothing is drawn until G7 / G8. Esc closes it, and the shortcuts work again.
- Narrow window with three groups: `…` opens the menu, Esc closes it, and typing goes back to the pane.
- At the daemon gate, change a setting in Settings, then quit: `settings.json` holds the change.

### Gates
- **GPUI:**
  - fmt: clean.
  - `clippy --all-targets -D warnings` and `clippy --lib --bins`: clean.
  - `test`: **224 passed** (6 new).
  - Both tree greps print nothing.
  - `build --release`: OK.
- **Main:** fmt, clippy ×3 and `check-standalone` are clean. The workspace and light-scheme test results are below.
- **Main test runs:**
  - `cargo test --workspace --no-fail-fast`: 1805 passed, 1 failed, 8 ignored. The failure was egui's `group_tests::exited_zoomed_session_clears_zoom`, a timing flake: no main-workspace file changed in this round, the test passed on a rerun, and it also passed in the light-scheme run.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed.
