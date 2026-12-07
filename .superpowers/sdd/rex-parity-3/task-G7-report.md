# G7 report: Change Theme… rows in the palette (Rex parity)

Branch `rx-g7`, worktree `D:/bai tap/22nd-rx-g7`, base gpui-port 0dbfa26. Written on Windows, cross-checked; the gpui
test is NOT run (Mac).

## Design

- **Action.** `SettingAction::Theme { dark: bool, id: String }`, appended at the end of the enum
  (`crates/core/src/prefs/actions.rs`). Because of the `String`, `SettingAction` drops `Copy` (keeps `Clone, PartialEq,
  Eq`). `Target` was already `Clone` only, so nothing else needed changing: no call site copied it out of a borrow.
  The only change in a call site is the test helper `action()`.
- **Rows.** `setting_entries(s)` = `setting_entries_for(s, glass)` (unchanged: the fixed toggles and values), then
  `theme_entries(s, builtins ++ imported())`. `theme_entries` is pure: tests pass their own list, so it is not racy
  against other tests that register imported themes process-wide.
  - Each theme is listed in its own list: "Dark theme: <name>" or "Light theme: <name>". Dark rows come first, in
    the Themes page order: built-ins, then imported themes by name.
  - Icon `Settings`, no hint.
  - Detail "current" marks the theme each list uses: the stored id if the list holds it, else 22nd Dark or 22nd
    Light. This is the same fallback as `themes::pair` and `theme_store::chosen`, so the mark matches the Themes
    page's ring.
- **Apply.** `apply()` sets `dark_theme` or `light_theme` only when `find(id)` is a registered theme of that list,
  which is the Themes page's `choose` rule. Anything else is a no-op. The pick goes through the palette's existing
  `WorkspaceCore::apply_setting`:
  1. it locks the shared settings and writes the field;
  2. `refresh_prefs` rebuilds `prefs.themes` (the pair with tint);
  3. `settings_changed` schedules the debounced `settings.json` save;
  4. it returns `Effects { settings_touched, repaint }`.

  The gpui shell (`shell/effects.rs`) then notifies `SettingsStore`. The root re-themes and the Settings window
  follows. This is the same state change and the same observer path as a card click on the Themes page
  (`store.update(choose)`), so the live repaint, the save and the tint behave identically.
- **Gating.** The rows sit inside `setting_entries`, which only `rows_options()` uses, behind
  `Features::full_palette`. egui (`Features::NONE`) gets no SETTINGS section, so it gets no theme rows. The egui
  crate has no reference to `SettingAction`.
- **Guards.**
  - `settings_fields_are_covered` keeps `dark_theme` and `light_theme` in `LEFT_OUT`. The comment now says why: the
    theme rows list the registry, not `setting_entries_for`.
  - No new `BoolKey`, `Command`, setting, `Features` flag or proto change. Protocol stays 7.
  - E6 M1: `diagnostics.rs` is untouched. The palette only ever writes registry ids (`imported-<slug>`), never a
    path. A new test picks an imported theme through the palette and checks that Copy Debug Info shows
    `dark_theme: imported-<slug>` and not the source folder.
- **Search cap (observed, not changed).** A query shows at most `PER_SECTION` (6) rows per section. Typing "theme"
  therefore shows the first 6 matches. "dark theme" or "light theme" narrows to one list, and adding a name picks
  it ("dark theme moss" selects Moss first). Rex's "Change Theme…" fuzzy-matches the same way (research row 8).

## Commits

- `0ae58b5` palette: Change Theme… rows (Dark/Light theme: <name>, rx G7)

## Tests red→green

The core tests were written first. Red: `cargo test -p twenty2nd-core --lib --no-run` failed with 15 errors (`no
variant named Theme`, `cannot find function theme_entries`). All tests below are green after the implementation.

`crates/core/src/prefs/actions.rs`:

| Test | What it checks |
|---|---|
| `theme_rows_list_every_theme_and_mark_current` | Every theme gets a row: the built-ins plus a fake imported dark and a fake imported light theme. Labels and actions are right. Exactly one current per list. Dark rows come first. An imported theme in use is marked. A wrong-list or unknown stored id marks the default. |
| `setting_entries_end_with_the_registry_themes` | The fixed rows come first. Every built-in has a `Theme` row. |
| `apply_theme_sets_its_list_only` | `dark` sets `dark_theme` and `light` sets `light_theme`. No other field changes. A wrong list or an unknown id is a no-op. The rows follow. |
| `imported_theme_has_rows_and_applies` | A real `ThemeStore::import` in a temp dir gets its row, and applying it sets `imported-actions-g7-imported` and marks it current. The test unregisters the theme afterwards. |

The existing tests `interface_style_needs_glass` and `settings_fields_are_covered` were adjusted. Theme rows are
appended after the fixed rows, and `key_of` maps `Theme` to its field.

`crates/core/src/workspace/tests/commands.rs` (`palette` mod):

| Test | What it checks |
|---|---|
| `picking_a_theme_row_applies_and_persists` | 22nd Dark and 22nd Light are marked current. Picking "dark theme moss" and "light theme paper" through the launcher sets both fields and returns `settings_touched` and `repaint`. `prefs.themes` equals `pair("moss", "paper", tint)`. `settings.json` reloads with both. The rows then mark Moss and Paper. |
| `an_imported_theme_row_applies` | An imported theme is picked through the launcher and persisted. Copy Debug Info shows only `imported-palette-g7-dusk` and not the temp source path (E6 M1). |
| `theme_rows_leave_other_settings_first` | The queries the gpui tests type still select the same rows: "colour scheme light", "cursor style underline" and "toggle tint with theme". "dark theme moss" and "light theme paper" select their theme. |
| `egui_gets_no_theme_rows` | With `Features::NONE`, no query returns a `Target::Setting`. |

Tests use the rig's temp root and `test_env::tempdir`. There is no network, and nothing is written outside the
temp dirs.

## Gate (Windows, this worktree)

- `cargo fmt --all -- --check` (root): ok. `cargo fmt --all -- --check` in `crates/app-gpui`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: ok.
- `cargo test -p twenty2nd-core --no-fail-fast`: 945 passed, 8 failed. The 8 failures are exactly the known G30
  Windows set (`shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`,
  `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`, `settings_fixture_round_trips_bytes`,
  `layout_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`, `plan_covers_every_leaf_in_order`). Doc-tests
  ok.
- gpui cross-clippy, run in `crates/app-gpui`:
  `CARGO_TARGET_DIR=".../gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  ok.

## Run on the Mac

- New gpui test: `cargo test --test launcher palette::enter_on_theme_row_applies_and_repaints`, run in
  `crates/app-gpui`. It does the following:
  - opens the palette (⌘K) and types "dark theme": only "Dark theme: 22nd Dark" is current;
  - types "dark theme moss" and presses Enter: `dark_theme` becomes `moss` and `t()` is Moss at once;
  - types "light theme paper" and presses Enter: `light_theme` becomes `paper`, and `t()` stays Moss under Dark;
  - switches the scheme to Light: `t()` becomes Paper.
- Still owed: the full GPUI gate from the handoff, with the `launcher`, `flows` and `themes_page` test files
  included. `SettingAction` lost `Copy`, which the gpui code and tests type-check against (cross-clippy ok).
- **Hand check:**
  1. Open the palette (⌘K) and type `theme`. Rows "Dark theme: …" appear, and the theme in use reads "current".
  2. Type `dark theme moss` and press Enter. The window repaints at once in Moss (with the scheme on Dark or Auto
     on a dark system).
  3. Type `light theme paper` and press Enter. Switch the scheme to Light: Paper shows.
  4. Open Settings → Themes. The rings sit on Moss and Paper.
  5. Import a `.theme` file. "Dark theme: <its name>" or "Light theme: <its name>" appears in the palette, and
     picking it works.
  6. Quit and relaunch. Moss and Paper are still chosen (`settings.json` has `dark_theme` and `light_theme`).

## Later

- Settings rows are capped at 6 per section while searching, so "theme" alone does not list every theme. A
  dedicated "Change Theme…" picker (a submenu or a second step listing every theme) is possible if the owner wants
  Rex's picker form. Rex documents both forms: a name to fuzzy-match, or a picker.
- No theme swatch on the row: rows use the generic Settings icon.
- Two imported themes whose display names collide with each other or with a built-in give two rows with the same
  label. The ids differ, so picking works, but the rows look identical.

## Fix round 1 (review `task-G7-review.md`)

Commits: `63adb06` merges gpui-port (with G4) into rx-g7 with no conflicts. `dff11df` is the fix round.

- **I1: `dark` and `light` go to the colour scheme again.**
  - Theme rows now read "Theme: <name> (dark)" and "Theme: <name> (light)", with "current" marked as before.
  - The relabel alone makes a built-in theme tie with "Colour scheme: Dark/Light" at 22/29, and ties keep the fixed
    rows first. An imported dark theme named "Light G7 Owl" still won `light` (30 against 29): I checked this with
    the penalty set to 0, and the new test failed.
  - So theme rows also take `launcher::THEME_PENALTY = 2` in the SETTINGS section (`crates/core/src/launcher.rs`).
    Only `Target::Setting(SettingAction::Theme)` rows get it, so no other row's ranking changes.
  - New test `single_words_keep_their_winners`, run with that imported theme present:
    - `light` + Enter → Colour scheme: Light;
    - `dark` + Enter → Colour scheme: Dark;
    - `moss` → the Moss row;
    - `theme` → only theme rows, and a theme row is selected.
  - `theme_rows_leave_other_settings_first` still passes, including "dark theme moss" and "light theme paper": each
    query word is scored on its own, so word order does not matter.
  - The gpui test `enter_on_theme_row_applies_and_repaints` keeps its queries ("dark theme", "dark theme moss",
    "light theme paper"). Its expected current label is now "Theme: 22nd Dark (dark)".
- **M3: a no-op theme pick does nothing.**
  - In `apply_setting`, a `Theme` action compares (`dark_theme`, `light_theme`) before and after `apply`. If they
    are equal (the theme already in use, or a refused id), it returns `Effects::default()`: no
    `settings_changed`, no repaint and no `settings_touched`. A close through Esc returns the same `Effects`, so
    the launcher still closes.
  - New test: `picking_the_current_theme_is_a_no_op`.
- **M4.** The literal newline in the string literal is now `\n`.
- **Not done (logged for later).**
  - Minor 1: Cf characters (bidi and zero-width) in imported names. This is `clean_name`'s job and is shared with
    the Themes page.
  - Minor 2: a "Change Theme…" picker for the 6-row cap is the owner's call.
- **Gate:**
  - fmt (root and app-gpui): ok.
  - Workspace clippy `-D warnings`: ok.
  - `cargo test -p twenty2nd-core --no-fail-fast`: 977 passed, 8 failed. These are the same 8 known G30 Windows
    failures.
  - gpui cross-clippy (aarch64-apple-darwin): ok.
- **Mac hand check.** Same as above, with the new labels. Also check that ⌘K `light` Enter switches the scheme to
  Light.
