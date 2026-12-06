# Task 4 report: Themes page, file picker, "Tint with theme" row

Status: DONE. Worktree `/Users/admin/WebstormProjects/22nd-p4-t4`, branch `ui-p4-t4`, base f752cb9.
Commit: `f473644 settings: Themes page with built-in and imported themes, tint row` (not pushed or merged).

## What changed
- `crates/app/src/settings_window/themes.rs` (new): `show`, `LABELS = ["Dark mode", "Light mode", "Import a Ghostty or iTerm theme"]`.
  - There is a "Dark mode" section and then a "Light mode" section. Each is a card holding a wrapping row of theme cards: built-ins first, then `imported()` filtered by `dark`.
  - The section whose list holds the resolved theme gets " · in use" in `accent_text`. The resolved theme is `resolve_with(ctx, scheme_override().unwrap_or(settings.scheme), ..).dark`, so the `TWENTY2ND_SCHEME` override (R3) is honoured.
  - Each card has a 112×72 preview with radius 8, a `rule2` 1 px border and the theme's own `bg`. On it are "Aa" in the theme's `fg` at 15 px, a `~/` pill (`fg` fill, `bg` text, radius 4), a 12×6 accent pill and eight 7 px dots from `ansi[0..8]`. The name sits below at 12 px in `dim`, cut to the card width.
  - The chosen card's name is in `fg` (SemiBold) with a 2 px `accent` outline, radius 10. The chosen id follows `pair`'s fallback: an unknown id, or one from the other list, marks the default card.
  - Clicking a card calls `theme_store::choose`. The rest goes through the existing `SettingsWindow::show` change detection and then `settings_changed()`.
  - The "Import" section has a `button_row` with the button "Import…" (Plain). Below it, the result shows:
    - success: `Imported “<name>” into Dark mode.` in `dim`;
    - imported but not saved: `… for this session only: it couldn't be saved.` in `waiting`;
    - failure: the `ImportError` text in `error`.
  - Dropped files are read from `ui.ctx().input(..).raw.dropped_files` (the context the page is drawn in, so the viewport host's own input) and imported the same way.
  - Page state (the pending picker receiver and the last status) lives in egui temp data as `Arc<Mutex<_>>`. A second click while the dialog is open is ignored.
- `crates/app/src/file_pick.rs` (new):
  - `picker_command(platform)`:
    - Mac: `/usr/bin/osascript -e 'POSIX path of (choose file with prompt "Import a Ghostty or iTerm theme")'`.
    - Windows: `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -STA -Command <OpenFileDialog script>`, with a TopMost owner form, UTF-8 output without a BOM, and `CREATE_NO_WINDOW`.
    - No shell either way.
  - `chosen_path`: a non-zero exit or empty output means cancelled. It strips a trailing CR/LF and a BOM, and keeps raw bytes on unix.
  - `pick_theme_file(ctx)`: spawns a thread, sends `Option<PathBuf>`, then calls `request_repaint_of` once for the viewport that asked.
  - No new crates: only std `Command` plus the platform's own tools. `Cargo.lock` is unchanged.
- `settings_window/mod.rs`: `Page::Themes` is now visible and dispatched, with `labels` set to `themes::LABELS`. `PageCx` gains `themes: &'a ThemeStore`. `workspace_view.rs` builds the store from the settings root while the window is open.
- `rows.rs`: new `section_marked(ui, rows, title, mark)`, which draws the mark after the title in `accent_text`.
- `interface.rs`: a `toggle_row("Tint with theme", sub "Sidebar and tab bar take the theme's colour")` right after "Colour scheme" in card 1, and the label added to `LABELS` in that order.
  - This follows the brief's "after Colour scheme". The dispatch note said "its own card/section". Task 9's Glass row also goes "first in Interface card 1", so the two sit together there.
- `theme_store.rs` carry-overs:
  1. `Imported.stored: bool`, true only when the copy was written.
  2. Untrusted file names are logged with `{:?}`.
  3. Windows device names (`con prn aux nul com1-9 lpt1-9`, any case) become `theme-<name>`.
  4. A name with non-ASCII characters gets `-<6 hex FNV-1a of the name>`. It is stable across runs, so re-importing the same name still replaces the file (Review Focus 4). The slug stays ≤ 48 characters.
  - The old `slug_rules` assertion `"Café Ñoño" → "caf-o-o"` was removed, because it now carries the hash. The new test covers it.
  - The `dead_code` allows that Task 3 left are removed.

## Tests (TDD)
New tests:
- `themes.rs`: `themes_page_is_visible`, `themes_page_lists_all_builtins`, `clicking_a_card_selects_it_in_its_list`, `in_use_marker_follows_the_resolved_scheme`, `imported_themes_appear_after_builtins`, `import_error_is_shown_in_error_colour`, `dropped_file_is_imported`, `unsaved_import_is_flagged`, `chosen_falls_back_like_pair`, `page_text_contrast` (all nine built-ins: dim/fg/error/waiting on card, accent_text on bg).
- `file_pick.rs`: `picker_command_is_absolute_and_shell_free`, `cancel_and_empty_output_are_none`, `pick_runs_on_a_thread_and_answers` (unix, uses `/bin/echo` and `/usr/bin/false`).
- `interface.rs`: `tint_row_toggles_setting`.
- `settings_window/tests.rs`: `page_list_hides_themes` was renamed `page_list_shows_themes` (7 pages, Themes between Interface and the group gap). New: `search_finds_import_row`. `every_drawn_label_is_searchable` is unchanged and now covers Themes.
- `theme_store.rs`: `slug_avoids_windows_device_names`, `non_ascii_names_get_a_stable_hash`, `import_reports_whether_it_was_stored`.

RED: I temporarily stubbed the implementation and ran `cargo test -p twenty2nd -- themes:: theme_store:: file_pick:: settings_window::`. The stubs were: `show` returns at once, `visible` hides Themes, the tint row is not drawn, `slug` skips the new rules, `stored` is always true, and the program is a bare `osascript`. Result: **17 failed / 59 passed**. The failures were every new test above except the pure helpers, plus `every_drawn_label_is_searchable` and `every_label_is_drawn_and_searchable`.

GREEN: with the real code, the same filter gave **76 passed, 0 failed** on 3 consecutive runs. On the first green run, `imported_themes_appear_after_builtins` clicked a card by position, and a parallel test's import shifted that position. It now selects by id and checks the drawn chosen colour.

## Global-Constraints commands
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings` and `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: all clean.
- `cargo test --workspace`: **1481 passed, 21 ignored, 0 failed**. Before that, two known worktree path quirks hit, and both cleared on rerun:
  - daemon `tests/client.rs` "spawn daemon: NotFound": the binary path was baked in from `22nd-p3-t6`. I touched `crates/daemon/tests/*.rs`.
  - `term` `header_names_the_alacritty_version_in_cargo_lock`: Cargo.lock NotFound. I touched `crates/term/src/state.rs`.
  - One load flake, `daemon tests/detail.rs::detail_follows_foreground_change`, failed once in an intermediate run and passed afterwards.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 718 passed, 16 ignored, 0 failed.

## Self-review notes / concerns
- The picker can't be clicked in tests, because it would open a real dialog. Only the command shape and the threaded runner are tested. I checked neither real dialog by hand: not osascript's `choose file`, and not the PowerShell dialog on Windows.
- If the Settings window closes while the dialog is open, the result waits until the Themes page is drawn again, and is imported then.
- Importing a theme does not select it; the brief doesn't ask for that.
- Theme-page tests compare against the global `t()` colours, as the phase-3 settings tests already do.
