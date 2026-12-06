### Task 4: Themes page

**Files:**
- Create: `crates/app/src/settings_window/themes.rs`, `crates/app/src/file_pick.rs`
- Modify: `crates/app/src/settings_window/mod.rs` (`Page::Themes.visible()` → `true`, dispatch), `crates/app/src/settings_window/interface.rs` ("Tint with theme" toggle row after "Colour scheme")
- Test: `themes.rs` and `file_pick.rs` tests

**Interfaces:**
- Consumes:
  - Task 3: `ThemeStore::import`, `Imported`, `choose`, the three settings fields.
  - Task 1: `builtins`, `imported`, `resolve_with`.
  - Phase 3: `Page::Themes`, `Page::visible`, `Page::labels`, `PageCx<'a>` (`settings`, `rows`, `accounts`, `notify`, `data_root`, `platform`), `rows::{Rows, section, card, toggle_row, button_row, info_row}` with phase 3's signatures (`toggle_row(ui, rows, label, sub, &mut bool) -> bool`, `button_row(ui, rows, label, sub, &[(&str, ButtonKind)]) -> Option<usize>`), each page's `pub const LABELS`.
- Produces:
  - `pub fn show(ui: &mut egui::Ui, cx: &mut PageCx)` and `pub const LABELS: &[&str] = &["Dark mode", "Light mode", "Import a Ghostty or iTerm theme"]`. `interface.rs` `LABELS` gains `"Tint with theme"` (sub "Sidebar and tab bar take the theme's colour").
  - `PageCx<'a>` gains `themes: &'a ThemeStore`.
  - Clicking a card or toggling tint sets the field on `cx.settings`; `SettingsWindow::show` then reports a change and the view saves through `settings_changed()`.
  - The Settings window is phase 3's immediate viewport (or sheet), so drop events are read from the context the page body is drawn in.
  - `file_pick::picker_command(platform: Platform) -> std::process::Command`:
    - Mac: `/usr/bin/osascript -e 'POSIX path of (choose file with prompt "Import a Ghostty or iTerm theme")'`.
    - Windows: `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -STA -Command <OpenFileDialog script printing FileName>`, with `CREATE_NO_WINDOW`.
    - No shell either way. Non-zero exit or empty stdout → cancelled.
  - `file_pick::pick_theme_file(ctx: &egui::Context) -> std::sync::mpsc::Receiver<Option<PathBuf>>` runs on a thread and repaints once when done.
- Look (mockup `#p-themes`):
  - A "Dark mode" section, then a "Light mode" section. The section whose list holds the currently resolved theme gets " · in use" in `accent_text`.
  - Each section is a card holding a wrapping row of theme cards: built-ins first, then imported themes.
  - A theme card has a 112×72 preview, radius 8, in the theme's own `bg`. On it: "Aa" in the theme's `fg` at 15 px; a `~/` pill (`fg` fill, `bg` text); a 12×6 accent pill; eight 7 px dots (`ansi[0..8]`). The name sits below at 12 px in `dim`. The chosen card's name is in `fg` with a 2 px `accent` outline, radius 10. Clicking a card → `choose` → applies live.
  - Section "Import" has the row "Import a Ghostty or iTerm theme" (sub: "Goes to Light or Dark by its background colour"), with button "Import…" running the picker. Below the row:
    - success: `Imported “<name>” into Dark mode.` (or Light mode), in `dim`;
    - failure: the `ImportError` text, in `error`.
  - A file dropped on the page while it is visible is imported the same way.

- [ ] **Step 1: Write the failing tests.**
  - `themes_page_is_visible`.
  - `themes_page_lists_all_builtins`: rendered texts hold all nine names, Dark section first.
  - `clicking_a_card_selects_it_in_its_list`: Moss → `dark_theme == "moss"`, light unchanged.
  - `in_use_marker_follows_the_resolved_scheme`.
  - `imported_themes_appear_after_builtins`.
  - `import_error_is_shown_in_error_colour`.
  - `dropped_file_is_imported`.
  - `picker_command_is_absolute_and_shell_free`: Mac program is `/usr/bin/osascript`; Windows program ends with `powershell.exe` and its args contain `-NoProfile`.
  - `tint_row_toggles_setting`.
  - `search_finds_import_row`: `set_query("Import")` opens Themes. Phase 3's `every_drawn_label_is_searchable` and `page_list_hides_themes` change: the latter becomes `page_list_shows_themes`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` and the light run. Expected: PASS.
- [ ] **Step 5: Commit** `settings: Themes page with built-in and imported themes, tint row`.

