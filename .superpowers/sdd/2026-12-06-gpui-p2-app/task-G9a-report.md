# Task G9a report: Settings window (nav and search, row kit, five pages)

**Status:** DONE, gates green. One commit, `aab31bf` on `gp-g9a` (base `4b9922f`), in `/Users/admin/WebstormProjects/22nd-gp-g9a`. Not pushed and not merged.

A session restart stopped the work once, partway through. The work resumed from the uncommitted WIP (the core moves and the egui re-exports). Nothing was lost.

## What was built

### app-gpui `src/settings_window/`
- **`mod.rs`**
  - `install(data_root, cx)`: the key bindings, the global `OpenSettings` handler (`cx.on_action`), the window-closed observer and the saver.
  - `open(cx, Option<Page>)`: a single instance kept in a `Host` global, with an `opening` guard while `open_window` runs. Reopening brings the window to the front, and a page switches the window that is already open.
  - `window_options`: `WINDOW_SIZE` 860×620 centred, min `MIN_SIZE` 640×420, transparent title bar, traffic lights at (14, 14), `is_minimizable: false`, title "Settings".
  - `handle`, `close`, `refresh`.
  - `SettingsView`. Its key context is `SettingsWindow`:
    - ⌘W closes the window.
    - Esc clears the search, then closes the window.
    - ⌘[ and ⌘] go back and forward; ⌘F focuses the search.
    - ⌘Q activates main, then calls `app::request_quit`, so it goes through the main window's guard.
  - The view resolves the theme itself from the store and its own window appearance.
  - Core's `Nav` sits in an `Rc<RefCell>` shared with the global. The window therefore reopens on the page it last showed, and closing clears the search.
  - The search field (the G1b `TextField`) has focus when the window opens.
- **`nav.rs`**
  - Left column: search field, "No results", the daemon row, and the 7 page rows with plates. Rows are 30 px apart with a gap of 2, plus 10 at each group break. Pages without a hit are drawn `faint`.
  - Header: the back / forward pill and the page title.
  - Page body: scrollable. It says "No results" when the search hits labels the page does not draw.
- **`rows.rs`**
  - `Rows` (search, recorded labels, hits), `section` / `section_sub` / `section_marked`, `card`, `row`, `toggle_row`, `segmented_row`, `dropdown_row`, `button_row` (+`ButtonKind`), `info_row`, `block`.
  - `Dropdowns`: one cache of kit `Dropdown<usize>` entities per row label, kept across frames because a dropdown holds its open state and focus.
  - Rows are at least 42 px high with `rule2` lines between them, and are hidden when the search does not match. A card with no rows draws nothing, and its section title goes with it.
- **`pages/{interface, terminal, shortcuts, notifications, general}.rs`**
  - Settings writes go through `SettingsStore::update`.
  - Notify writes, update checks and the daemon row go through hooks.
  - Accounts and Themes draw nothing until G9b. The search still finds them, so "No results" shows in the page body.
- **`hooks.rs`**: `SettingsHooks` (a `Global`; the defaults do nothing). It has five fields:
  - `daemon_row`
  - `update_state`
  - `check_updates_now`
  - `notify_chip`
  - `notify` (a `Box<dyn FnOnce(&mut NotifyConfig)>` edit, for G5a's `NotifyGlue::update_config`).
- **`save.rs`**: saves `settings.json` after the 500 ms debounce, the same as egui:
  - It writes through `Settings::save`, which is the atomic temp-file write.
  - It never saves while `unreadable` is set.
  - It retries after 5 s when a write fails, and flushes on `on_app_quit`.

### Other files
- **app-gpui `app.rs`**: the stub `OpenSettings` handler is replaced by `settings_window::install(&paths.root)`.
- **`lib.rs`**: `pub mod settings_window;` appended at the end.
- **`palette.rs`**: 21 G9a pairs appended. They pass 4.5:1 in Dark and Light.
- **`Cargo.toml`**: adds the `twenty2nd-notify` path dependency. It was already in the lock through core; the lock gains one dependency line.
- **Harness**: four methods appended in a new `impl Harness` block: `use_window`, `main_handle`, `app`, `active_window`.

### Main workspace (moves, never copies; egui behaviour unchanged)
- **`core/settings_nav.rs`**
  - `WINDOW_SIZE` and `MIN_SIZE`, as the brief asks. egui's `host.rs` now uses them.
  - Pure page helpers moved out of egui, under the global constraint "Move, never copy":
    - Shortcuts: `SHORTCUT_GROUPS`, `ShortcutKeys`, `shortcut_keys_text`
    - Font size: `FONT_SIZES`, `font_hint`, `font_size_options`
    - Inactive-pane dimming: `DIM_LEVELS`, `readable_dim_levels`, `dimming_options`
    - Update card: `checked_text`, `update_card_text`
    - Data folder: `data_folder_text`
  - egui's `shortcuts.rs`, `terminal.rs`, `interface.rs` and `general.rs` import them under their old names.
- **`core/workspace/dialogs.rs`**: `tilde` moved here, next to `expand_tilde`. egui's `workspace_view.rs` now has `pub use …::tilde;` in place of the function.
- **Test**: a new core test, `window_is_860_by_620_at_least_640_by_420`.

## Tests
- **`tests/settings_window.rs`**: 22 tests.
  - The brief's list: `open_twice_keeps_one_window_and_focuses_it`, `cmd_w_in_settings_closes_settings_only`, `cmd_q_in_settings_asks_the_main_window_to_close`, `closing_main_closes_settings`, `typing_in_settings_never_reaches_main`, `back_and_forward_follow_history`, `search_filters_rows_and_jumps_to_first_hit`, `search_outline_opens_interface`, `search_without_hits_keeps_page`, `search_with_no_drawn_hit_says_no_results_in_the_page`, `every_drawn_label_is_searchable`, `esc_closes_search_then_window`, `esc_on_an_open_dropdown_keeps_settings_open`, `interface_changes_apply_live_and_persist`, `toggle_and_segmented_change_their_value`, `dropdown_picks_from_its_list`, `general_auto_check_and_reopen_rows_write_settings`, `keep_awake_row_writes_notify_json`, `general_icon_tile_selects_variant`, `daemon_row_text`.
  - Two extras: `window_options_are_860_by_620_at_least_640_by_420` and `unreadable_settings_are_never_saved_over`.
- **GPUI Gate**: fmt is clean and `clippy --all-targets -D warnings` is clean. `cargo test` passes 101 tests: 48 lib, 1, 12, 22 settings, 10, 8. Both tree checks print nothing.
- **Main Gate**:
  - fmt and the three clippy runs (including Windows `-D warnings`) are clean.
  - `cargo test --workspace --no-fail-fast`: 1671 passed, 0 failed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 437 passed, 3 ignored. The count of `#[test]` in `crates/app` is unchanged at 440 against base.
  - `check-standalone.sh`: ok.
  - Flake: the `twenty2nd-ui` doctest failed once on a stale core rlib in the shared target (`blink_visible` missing, from another worktree's build). After a touch and a rerun it passed.

## Deviations and concerns (for the owner / reviewer)
1. **TDD order.** I wrote the implementation draft before the tests, across the session restart, so I did not see the tests fail first. Three tests did fail on the first run and caught real issues:
   - Main's close closed Settings while the window-closed observer was already running, so the handle went stale. Fixed: `close` forgets the handle itself, and `handle()` checks the window still exists.
   - Two test setup errors: ⌘T is the launcher, and the quit guard asks only when there are terminals.
2. **Saver in app-gpui (TODO(G5a)).** `WorkspaceCore`'s settings debounce (C12b) is not merged, so `settings_window/save.rs` stands in, with egui's exact rules. G5a should drop it when `WorkspaceCore::settings_changed` takes over; otherwise the file is saved twice, which is harmless but redundant.
3. **Hooks shape.** `check_updates_now` and `notify` are `Rc<dyn Fn>` so they can be called with `&mut App`. I added `update_state` and `notify_chip`, which the update card and the switches need. The brief named only `daemon_row`, `check_updates_now` and `notify`. G5a must call `settings_window::refresh(cx)` when an update check ends, so the card redraws.
4. **App icon tiles** draw neutral stand-in previews (a `surface` plate with the terminal glyph; Auto is two halves) until G10 moves the PNGs into `design`. Selection and saving are real.
5. **Extra main-workspace moves** beyond the window sizes: the shortcut table, font, dimming, update-card and data-folder helpers, and `tilde`, under the "Move, never copy" constraint. The egui diff is re-exports and imports only.
   - **Merge risk:** C12a also edits `crates/app/src/workspace_view.rs`. My change there is the 13-line `tilde` body becoming one `pub use`, a trivial conflict if one comes up.
6. **Page plates** keep the mockup's per-page colours, and the daemon avatar keeps the running / waiting colour. Both carry meaning: page identity and status. If the owner wants the plates neutral under decision 11, it is a one-function change (`nav::plate`).
7. **Visuals not hand-checked.** I took no screenshot and made no release build (the brief allows release builds only for a screenshot). Still needed by hand:
   - the look against Rex and the egui window
   - live Telex in the search field
   - native close-button behaviour
8. **Primary button on hover**: the ink is `ink_on(accent)` over `primary_hover`; egui computes the ink on the hover fill. A minor difference.

## Fix round 1

Commits on `gp-g9a`:
- **`a2ac487`**: merge of `gpui-port` 0d32db1 (C12a, G3, G4). Conflicts resolved as follows:
  - `palette.rs`: union kept, with G4's trailing `pairs.extend(crate::sidebar::contrast_pairs(theme)); pairs`.
  - `lib.rs`: both mod lines.
  - `Cargo.toml`: `twenty2nd-accounts` and `twenty2nd-notify`.
  - `workspace_view.rs`: gpui-port's side, with main's re-export of `tilde` from `core::workspace::snapshot`.
- **`7ddaa92`**: the fixes.

### Important
1. **`tilde` duplicated.** `dialogs::tilde` is removed (there was no test copy of it), and `settings_nav` uses `crate::workspace::snapshot::tilde`. The diff of `core/src/workspace/` against gpui-port is now empty.
2. **Page plates (decision 11).** `nav::plate` is replaced by `plate_icon(page)` and `plate_colors(selected, theme)`:
   - Every page's plate is neutral: a `dim` glyph on `card` with a `rule` border, so it stays visible on the selected row's `surface`.
   - Only the selected page's plate is `accent`, with an `ink_on(accent)` glyph.
   - The daemon avatar, the tile selection outline and the primary button are unchanged.
   - New test: `nav::tests::plates_are_neutral_except_the_selected_one`.
   - New contrast pairs: "settings page plate glyph" (dim on card) and "settings selected plate glyph".

### Minors
- **`settings_store.rs` doc:** now points at `settings_window/save.rs` until G5a.
- **`SettingsHooks` doc:** states the redraw contract. The shell calls `settings_window::refresh(cx)` whenever the update state or the daemon row changes (Reconnecting and terminal count included). Notify writes redraw by themselves.
- **Data folder:**
  - egui's `reveal_command` and `reveal` moved to `core::settings_nav`, and egui re-exports them.
  - The gpui page now calls `reveal(root)`, which runs `open <dir>`, the folder itself. Before, it used `cx.reveal_path`, which opened the parent with the folder selected.
- **Dimming:** `readable_dim_levels(&Theme)` and `dimming_options(current, &Theme)` take the theme. egui and gpui pass `twenty2nd_design::theme::t()`.
- **Palette pairs added:**
  - primary hover ink: `ink_on(accent)` on `primary_hover`
  - tile name: `dim` on `card`, and `fg` on `card` when selected
  - tile caption: `faint` on `card`
- **Moved helpers' tests moved 1:1 to `core::settings_nav::tests`:**
  - `labels_are_the_groups_rows`, `every_row_has_keys_on_both_platforms` and `listed_commands_keep_their_labels`. The whole egui shortcuts test module moved.
  - `dimming_levels_stay_readable`. It now checks the offered levels in both themes, where egui's checked only the current one.
  - `data_folder_text_per_platform` and `reveal_command_per_platform`.
  - Tests that mix helpers with egui drawing stay in egui: `general_card_states`, `font_size_outside_list_is_shown` and `dimming_default_and_off_map_to_none_and_100`.

### Gates (after the merge)
- **app-gpui:**
  - fmt is clean, `clippy --all-targets -D warnings` is clean, and both tree checks print nothing.
  - `cargo test`: 165 passed. Settings is 22.
- **Main workspace:**
  - fmt is clean.
  - clippy is clean in all three runs. I ran each one separately and explicitly: in round 0 a zsh `for` loop did not split the arguments. `--workspace --all-targets` also ran on its own then, but the other two runs from that round are not verified.
  - `cargo test --workspace --no-fail-fast`: 1677 passed, 0 failed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 428 passed, 3 ignored. The egui crate is lower by the 6 tests moved to core, plus C12a's own moves; the workspace total does not drop.
  - `check-standalone`: ok.

Not fixed: nothing.
