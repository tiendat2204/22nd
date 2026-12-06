# Final fix wave (phases 3+4): report

Worktree `/Users/admin/WebstormProjects/22nd-p34-fixw`, branch `ui-p34-fixw`, base `5064126`. Not pushed, not merged.

## Commits

| SHA | Subject | Items |
|---|---|---|
| 82d28ac | settings: never overwrite an unreadable settings.json; Esc on a dropdown keeps Settings open | A1, A2, A8 |
| a45744d | settings: search shows No results, centred field, quota levels, save retry | A3, A4, A5, A6, A7, A9, A10 (A8 went in 82d28ac) |
| ac98673 | tabs: Windows hidden bars keep the sidebar toggle; launcher anchors in every bar position | B1, B2, B5, B6 |
| 4acb923 | chrome: Large text fits the sidebar header; side tab column minimum | B3, B4 |
| c1b0b0a | glass: spike builds standalone; retry raise after surface recreate | C1, C2 |
| 4a0738c | icon: startup icon follows an explicit scheme | C3, the deferred list's IconSync::started_with removal |
| 860ee0d | themes: named colours, unreadable-file reason, no relative store | C4, C5, C6, C7, R11 |
| 41e040c | chrome: drop the unused TabBarPosition import | follow-up to B6 (non-test build warning) |
| 64a94d5 | glass: NotYet is macOS-only on non-test builds | follow-up to C2 (Windows clippy dead_code) |

## Per item

### A1: unreadable settings.json is never overwritten
- What changed: `Settings::load` reads bytes (`fs::read`). NotFound gives the plain defaults. Invalid UTF-8 or bad JSON goes through `from_slice` and moves the file to the existing `settings.json.bad` path. Any other io error gives the defaults with a new `#[serde(skip)] unreadable: bool` set. `save_settings_now` returns without writing when `unreadable` is set, after the debounce and on drop alike, and never retries.
- Tests: `settings::tests::non_utf8_file_is_moved_to_bad`, `settings::tests::unreadable_file_gives_defaults_marked_unreadable` (a folder stands in for settings.json, so it works on both OSes), `workspace_view::tests::unreadable_settings_file_is_never_overwritten`.
- RED: I ran the two load tests against the old `read_to_string` body: both failed (rows 612 and 624). The view test failed at its file-content assert (line 6548, the file was overwritten). GREEN: settings 14/14, view tests pass.
- Call: I put the flag on `Settings` (serde-skipped) rather than on the view. The view reads it from the shared settings, so no new wiring was needed through main.rs.

### A2: Esc on an open dropdown keeps Settings open
- What changed: `Nav::ui` reads `egui::Popup::is_any_open(ctx)` before the pages draw and skips its own Esc while a list is open.
- Test: `settings_window::tests::esc_on_an_open_dropdown_keeps_settings_open` opens Terminal → Cursor style, presses Esc, checks the list closed and the window stayed open, then a second Esc closes the window.
- RED: panicked "and left the window open". GREEN: all `esc_` tests pass (10).

### A3: search with no drawn hits shows "No results"
- What changed: after `page.show`, `page_ui` draws "No results" (mono 13, `t().faint`) in the page body when the query is non-empty and `rows.hits == 0`.
- Test: `search_with_no_drawn_hit_says_no_results_in_the_page`. The query is "keychain" on Accounts with no usage service, so the label is in LABELS but not drawn. A query with drawn hits has no such line.
- RED: "the page body says No results" failed with hits == 0. GREEN: settings_window 68/68.

### A4: search field text is vertically centred
- What changed: the TextEdit gets `.min_size(text_rect.size())` and `.align(Align2::LEFT_CENTER)`. egui 0.38 deprecates `vertical_align` in favour of `align`.
- Test: `search_text_is_vertically_centred` checks the hint's and the typed text's centre is within 1 px of the field's centre.
- RED: hint centre 137.5 vs field 145. GREEN: pass.

### A5: TWENTY2ND_OPEN_SETTINGS opens Settings in front
- What changed: new `SettingsWindow::open_at_launch()` and `HostState::focus_after_first_pass()`. After the pass that creates the viewport, the host sets `focus` and requests one repaint, so the second pass sends `ViewportCommand::Focus`. `WorkspaceView::new` uses it for the env open.
- Test: `settings_view_tests::launch_time_open_focuses_settings_on_the_second_pass` (native viewports): Focus is sent 0 times on pass 1, once on pass 2 and 0 times on pass 3.
- RED: compile error only (the method did not exist). GREEN: pass, along with the existing cmd-comma and host tests (14).

### A6: quota warning levels
- What changed: `accounts_screen::warning_options(current)` lists the offered levels plus a stored level that is not offered, as its own sorted entry (the dimming pattern). `QUOTA_MAX` is now 90, the largest level offered. The out_of_range test expects 300 → 90.
- Test: `quota_warning_dropdown_shows_a_stored_level_not_offered` covers 80 / 55 / 75 and that 300 clamps to `max(WARNING_LEVELS)`.
- RED: compile error (no fn). GREEN: quota and settings tests pass (27).

### A7: reveal test is case-insensitive
- What changed: `reveal_command_per_platform` lowercases the program before checking `\explorer.exe` and `windows`.
- RED: none on this Mac host. The failure only happens on a `C:\WINDOWS` host.

### A9: stale allows removed
- What changed: removed the five `allow(dead_code, reason = "tasks 7 to 9…")` in rows.rs (toggle, segmented, dropdown, ButtonKind, button_row) and the two on `PageCx.notify` / `data_root`. Removed `Page::visible()`: the nav loop, `hit` and three tests no longer use it. Both clippy runs are clean with no new allows.

### A10: data folder row
- What changed: `general::data_folder_text(root, home, platform)` gives `~/…` on the Mac and the plain path on Windows. `info_row` cuts a value that does not fit beside its label with `sidebar::fit` (`…` at the end).
- Tests: `data_folder_text_per_platform` and `rows::tests::info_row_elides_a_long_value`. The second checks the value ends in `…`, stays inside the card, sits right of the label, and that the label is one line.
- RED: the elision test failed (full 300-character value drawn). The platform test was a compile error. GREEN: pass.

### A8: failed settings save is retried
- What changed: on a save error, `save_settings_now` sets `settings_changed_at` so the next try comes after `SETTINGS_SAVE_RETRY` (5 s). That is one scheduled wake, not a repaint loop.
- Test: `failed_settings_save_is_retried`. The root points at a missing folder, so the save is still pending. Then the folder is created and the next due frame saves.
- RED: "the save is still pending" failed. GREEN: pass.

### B1: Windows, bars Hidden and sidebar hidden (ruling R7)
- What changed: `title_strip_height(behaviour, sidebar_hidden)` returns 36 whenever the bars are Hidden and the sidebar is hidden, on Mac and Windows. In `title_strip_ui`'s Hidden branch, Windows with the sidebar hidden draws `chrome::sidebar_toggle` in `bar_toggle_slot(strip)`, and the drag area starts right of the slot.
- Test: `hidden_bars_keep_a_12px_drag_strip` now expects 36 for both platforms. A Windows block checks main starts at 36, the PanelLeft glyph is at the toggle, the frame audit passes idle and hovered, the rest of the strip still drags, and a click shows the sidebar.
- RED: left 12 / right 36 at the strip assert. GREEN: pass. The shape whitelist already allowed the toggle plate at `toggle_slot(frame)`.

### B2: launcher anchor
- What changed: `open_launcher` hangs the list under the `+` only when the bar is horizontal, the bars are not Hidden, and the plate's centre is above the middle of `groups_area`. Otherwise it anchors 12 px inside the top-left of the group's body (new const `LAUNCHER_INSET`), or the old column fallback before anything is drawn. New `tabs::forget_new_plate`, called in `show_idle` and in the hidden-bars path of `groups_ui`.
- Test: `launcher_anchors_at_the_group_top_in_every_bar_position` covers Above, Below, Left and Right (Always), plus Above and Below then Hidden. It checks the top is in the upper half, the list is not shorter than the Above one, and it is not over the bar column.
- RED: Below placed the list at y 681–800 (window bottom). GREEN: pass, and the launcher tests (27) pass.

### B3: Large text clips the sidebar header (T10)
- What changed (layout call): the head's meta line ("01 REPOS · 04 TREES · root") keeps the token caption size, `FONT_CAP_SIZE` through `head_font()`, whatever the UI text size. This matches the head's Doto title and the title cell's version label, which already ignore the size. The head is a fixed 78 px block, and Large text cut the root to a few letters. Column captions and rows still follow the size. `caption*` helpers take the font.
- Lock (R1 pattern done properly): a static `TEXT_SIZE_LOCK: RwLock<()>` lives in the workspace_view tests. Every `Harness::frame` takes the read lock. `Harness::ui_text_size(size)` takes the write lock for the harness's lifetime and sets the size in its settings. After each of its frames, the process-wide size goes back to Medium.
- Test: `large_text_keeps_the_sidebar_head_and_passes_the_audit`. A repo is under `/w/WebstormProjects`, so Medium shows `…PROJECTS`. Large must show the same line, inside the sidebar padding. `assert_frame_shapes` passes and Medium is restored after the frame.
- RED: Large drew `01 REPOS · 01 TREES · …JECTS` vs `…PROJECTS` (the T10 finding reproduced). GREEN: pass.

### B4: minimum group with a side column
- What changed: `min_group(position)` and `min_group_w(position)`. Left/Right use x = `MIN_GROUP.x / (1 − SIDE_TABS_MAX)` (313 px, column 125 px) and drop the bar height from y. They are used for split, tab-drop split and divider drag. `SIDE_TABS_MAX` is now pub.
- Test: `a_minimum_group_with_a_side_column_still_holds_a_minimum_pane`: for each position, the body is at least a minimum pane plus gaps and the column is at least 120 px.
- RED: compile error (new fns). The arithmetic also shows the old bug: 188 px gave a 113 px body. GREEN: pass.

### B5: eye and ⌘ shown in every position
- What changed: `tabs::show_idle` (OnHover with the pointer elsewhere) now draws the title row's eye and ⌘ (`opts.title_buttons`, not the close-group button) at the right end and returns their click. The drag area covers the rest. `group_bar` uses the returned action.
- Test: `hover_bar_reserves_space_and_draws_on_hover` now asserts both glyphs off-hover, the frame audit, and that a click on ⌘ opens the launcher.
- RED: "Eye off-hover". GREEN: group and launcher tests pass (91).

### B6: unused `_position` parameter
- What changed: the parameter is dropped, and the platform parameter with it, since B1 makes the result platform-independent. The non-test build then warned about an unused `TabBarPosition` import, fixed in 41e040c.

### C1: glass spike builds standalone
- What changed: `spikes/glass/Cargo.toml` gets an empty `[workspace]` table and `[patch.crates-io] winit = { path = "../../vendor/winit" }` (the same IME patch as the app). `[lints] workspace = true` is gone. The spike has its own `Cargo.lock`, seeded from the root lock and pruned by cargo, plus `.gitignore` `/target`. README: all commands use `--manifest-path spikes/glass/Cargo.toml`, the binaries are under `spikes/glass/target/release/`, and the stale `git checkout ui-p4-t8` is replaced by a note that `main` holds the spike once phase 4 merges.
- RED: `cargo metadata` in spikes/glass failed with "current package believes it's in a workspace when it's not". GREEN: `cargo build --manifest-path spikes/glass/Cargo.toml` → Finished. The root `Cargo.lock` is unchanged and the root workspace build is unaffected.

### C2: retry the raise after a surface is recreated
- What changed: `Vibrancy::apply` returns `Result<(), ApplyError>`, with `ApplyError` being `Unavailable` or `NotYet`. On macOS, a re-apply that finds the effect view already there but no Metal layer to raise returns `NotYet` and keeps the effect. `GlassSync` keeps `retries`: while on, `NotYet` retries on the next frames (one repaint request each) up to `RETRY_FRAMES` = 30, then fails closed. A first apply that fails still fails at once.
- Test: `reapply_not_ready_retries_and_keeps_glass` covers 2× NotYet then success with Glass kept, a layer that never comes (bounded, fails closed), and a first apply NotYet that fails.
- RED (behavioural, NotYet arm disabled): "still not: another frame". GREEN: glass 9/9.
- Follow-up: 64a94d5 allows `NotYet` as dead code on non-test, non-macOS builds (Windows clippy).

### C3: startup icon follows an explicit scheme
- What changed: `app_icon::startup_variant(icon, scheme)`. `startup_icon` uses `TWENTY2ND_SCHEME`, else the saved scheme. Light gives Paper for Auto. Only Auto assumes dark.
- Test: `startup_variant_follows_an_explicit_scheme`. RED: compile error. GREEN: app_icon 7/7.
- Also deleted `IconSync::started_with` and its test, which the deferred list marked "delete it in this wave".

### C4: no relative themes/ store
- What changed: `ThemeStore.dir` is an `Option`, with a new `ThemeStore::none()`. With no folder, `load_all` returns 0 and `write` errors, so an import is registered for this run with `stored = false`. `settings_window_ui` uses `none()` when `settings_root` is None.
- Test: `store_without_a_root_touches_no_folder`. RED: compile error. GREEN: pass.
- Call: "no import" became "import for this run, nothing written", the existing `stored = false` path. It is never a relative write.

### C5: "Couldn't read the file."
- What changed: `ImportError::Unreadable` in the ui crate, displayed as "Couldn't read the file.". `ThemeStore::import` maps metadata and read errors to it. A folder is still `NotATheme`.
- Test: `unreadable_file_says_it_could_not_be_read` covers a missing file, a 0o000 file (checked only when the read really fails) and a folder. RED: compile error. GREEN: pass.

### C6: a picked file repaints the main window
- What changed: `repaint_after_pick` repaints the asking viewport and ROOT.
- Test: `answer_repaints_the_asker_and_the_main_window` uses a repaint callback.
- RED (with the old one-viewport body): only the Settings id was seen. GREEN: file_pick 4/4.

### C7: builtins_need_no_correction (ruling R6)
- What changed: `themes::derive` = `derive_uncorrected` + correct + fill states + dim level. `builtin_seeds()` and `derive_uncorrected` are now pub.
- Finding (conflicts with the ruling's premise): every derived built-in leans on the correction. 26 text colours are moved, for example High Contrast faint 0x94 → 0x9f, every theme's error, and Paper / Mint / Mist status colours. So "equal their uncorrected derivation" cannot hold without redesigning seven approved themes.
- Call: the test now compares each built-in's fg, dim, faint, running, waiting, error and accent_text with `derive_uncorrected`. It pins the moved set per theme: a listed colour must differ, every other must be equal. Any change to the seeds or mixes that moves another colour, or stops needing a move, fails.
- GREEN: ui `theme` 27/27.

### R11: Ghostty named colours
- What changed: `theme_import::parse_color` accepts hex or one of 16 X11 names, matched case-insensitively with spaces removed: black, red, green, yellow, blue, magenta, cyan, white, gray, grey, light blue / cyan / green / yellow / gray / grey. Values are X11 (green #00ff00, gray #bebebe). X11 has no `bright*` names, so the 16 are the eight ANSI names, gray/grey and the light- variants that X11 has. Rarer X11 names are still skipped (e.g. papayawhip).
- Test: `ghostty_reads_basic_colour_names` covers every name in background and palette, RED (uppercase) and papayawhip. In the existing ignore test I changed `foreground = red` (now valid) to `reddish`.
- RED: "black" gave None. GREEN: theme_import 14/14.

### T1: +5 MB RSS since phase 3
- Method: release builds of `1d618e5` (phase-3 merge, exported with `git archive` to the scratchpad, own target dir) and of this branch. Two runs each, alternating, of `scripts/measure-rss.sh --no-build` (9 temp repos, 3 terminals, fresh data root, Classic, idle 10 s).
- Results:
  - `1d618e5` app 118.0 / 117.8 MB, daemon 7.6 / 7.5.
  - Branch app 117.9 / 118.4 MB, daemon 7.6 / 7.5.
  - Sum about 125.5 MB for both. The difference is 0 ± 0.5 MB.
- Cause: no phase-4 regression. Phase 3's merge already measures about 125.5 MB on this machine today. The "120.1 MB" baseline was an earlier sum taken under different machine and OS state, and Task 10 compared against it. Nothing to reduce.
- Cleanup: `target/release`, the scratch build and `spikes/glass/target` are deleted.

## Calls made (summary)
- **A1:** the flag lives on `Settings` (`#[serde(skip)] unreadable`), not as a separate view field.
- **A8:** retry after 5 s (`SETTINGS_SAVE_RETRY`) rather than every debounce.
- **B3 (layout):** the sidebar head's meta line keeps token size (like its Doto title). Large text no longer shrinks the root.
- **B4:** the Left/Right minimum is width = `MIN_GROUP.x / 0.6`, which also gives a column of at least 120 px.
- **B6:** the platform parameter went too.
- **C2:** retries are bounded at 30 frames, so there is no endless repaint.
- **C4:** a rootless import works for this run only.
- **C7:** the ruling's equality is false for every derived built-in, so the moved colours are pinned instead (see above).
- **R11:** X11 values, X11-only names.

## Final checks (all on 64a94d5's tree)
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, exit 0.
- `cargo clippy --workspace -- -D warnings`: Finished, exit 0.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: Finished, exit 0. The first run failed on `NotYet` dead code; fixed in 64a94d5.
- I also ran `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings`: exit 0.
- `cargo fmt --all -- --check`: exit 0.
- `cargo test --workspace --no-fail-fast`: 1557 passed, 1 failed, 8 ignored.
  - The one failure was `term state::tests::header_names_the_alacritty_version_in_cargo_lock` with "Cargo.lock: NotFound", the known stale-path case.
  - After `touch crates/daemon/tests/*.rs crates/term/tests/*.rs`, `cargo test -p twenty2nd-term --no-fail-fast` passed: 100 + 1 + 5 + 16 + 23, all ok.
  - None of the listed load flakes failed in this run. The app suite was 791 passed, 3 ignored.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 791 passed, 0 failed, 3 ignored.
- `cargo build --manifest-path spikes/glass/Cargo.toml`: Finished, exit 0.

## Concerns
- **C7:** the ruling's premise is false. The built-ins depend on the correction, so their mockup faint and status colours are not what ships. The owner may want the seeds retuned; the pinned list makes that visible.
- **B3:** the lock serialises only Harness frames. Fx-based Settings tests that run during the Large test's own frames could see Large. That window is one frame at a time, Medium is restored right after each, and nothing else sets a non-default size.
- **B2:** there is no Windows-specific launcher test. The anchor logic is platform-independent.
