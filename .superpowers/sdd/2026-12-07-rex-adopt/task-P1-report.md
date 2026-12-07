# Task P1 report: palette model: setting actions and status-first rows

Worktree `/Users/admin/WebstormProjects/22nd-rx-p1`, branch `rx-p1`, base `6063dcc` (A0 tip).
Commit: `bd43732 core: palette rows and setting actions`.

## What I did

Files touched: `crates/core/src/prefs/actions.rs`, `crates/core/src/launcher.rs`. Nothing else.

**`prefs/actions.rs`**
- `BoolKey` (7 variants: `StatusOnTabs`, `ReopenOnLaunch`, `ImproveContrast`, `CursorBlink`,
  `ShowQuotaInStatusBar`, `TintWithTheme`, `AutoUpdateCheck`) with `ALL`, `label()` and `get()`.
- `EnumValue` with one variant per choice setting, wrapping the settings type: `Scheme`, `UiTextSize`,
  `TabBarPosition`, `TabBarBehaviour(Visibility)`, `ColouredTabIcons`, `PaneStyle`,
  `PaneHeader(Visibility)`, `ActiveOutline`, `CursorStyle`, `InterfaceStyle`, `AppIcon`,
  `UpdateChannel`, `UndoCloseSecs(u32)`. It also has `all()` (44 values), `setting()`, `value()` and
  `is_current()`. `pub const UNDO_CLOSE_CHOICES = [0, 10, 30, 60, 300]`.
- `SettingAction { Toggle(BoolKey), Set(EnumValue) }`. These are its first variants. I wrote them only
  in this file, as the dispatch rules require.
- `setting_entries(&Settings) -> Vec<Entry>` returns 51 rows. Toggle rows read "Toggle status on
  tabs" with detail "currently on" or "currently off". Value rows read "Pane header: On hover"; the
  value now in use has detail "current" and the others have an empty detail. Every row uses
  `Icon::Settings`, an empty hint and `state: None`. Value names match the gpui Settings window, so
  `Outline::White` shows as "Text colour" and `AppIcon::BlueViolet` as "Blue-violet". Undo Close
  values show as "Off", "10 s", "30 s", "1 min" and "5 min".
- `apply(&mut Settings, SettingAction)` flips a boolean or sets a value. It clamps Undo Close to
  `UNDO_CLOSE_MAX`.

**`launcher.rs`**
- `Section::Settings` is appended after Commands, with the title "SETTINGS".
- `RowsOptions { commands, settings, status_first }`. Its `Default` gives `LISTED`, no settings and
  `false`, which is today's launcher.
- `rows_with(query, input, &RowsOptions)`. `rows` keeps its signature and calls it with
  `RowsOptions::default()`.
  - With `status_first` and an empty query, the rows are QUICK OPEN, then up to `PER_SECTION` tabs in
    state Wait, Error or Done, in that order. Tabs that are running, idle, unknown or have no state are
    not listed. The order within one state follows the input. Every row scores 0, so `best` still
    selects Terminal.
  - With a query, the sort key is `(Reverse(score), status rank)`. The status rank is 0 for every
    entry when `status_first` is off, so the default behaves as before (the sort is stable).
  - The SETTINGS section follows COMMANDS and is empty when `settings` is empty.
- `command_entries_of(list)` is new. `command_entries()` now calls it with `LISTED`.
- The C8 contract is unchanged: `Launcher::rank`, `key` and `accept` and
  `WorkspaceCore::launcher_*` were not touched.

## Tests

New tests:
- In `launcher::tests`: `rows_default_equals_today`, `empty_query_lists_needs_you_tabs_first`,
  `ties_break_by_status`, `palette_lists_gpui_only_commands`, and one extra,
  `settings_section_comes_last`.
- In `prefs::actions::tests`: `every_bool_and_enum_setting_has_entries`, `settings_fields_are_covered`
  and `apply_toggles_and_sets`.

`rows_default_equals_today` compares `rows_with(.., &RowsOptions::default())` and `rows` against a
frozen copy of the previous `rows` body. It covers 16 queries on three inputs, including tabs that
have states, and checks that no setting row and no GPUI-only command appears by default. All the
existing launcher tests call `rows`, so they also run through `rows_with`.

`settings_fields_are_covered` serialises a `Settings` value and checks every JSON key. Each key must
either have a palette entry or be on `LEFT_OUT`, which lists `version`, `dark_theme`, `light_theme`,
`last_update_check`, `font_size`, `inactive_dimming` and `quota_warning_level`. The value it
serialises has `undo_close_secs = 10` because that key is not written when it holds the default.
`extra` is flattened into the top level, so it never appears as a key of its own, and `unreadable`
is never serialised. The test also fails if a `LEFT_OUT` name stops being a field.

Results:
- `cargo test -p twenty2nd-core --lib -- launcher actions`: 28 passed.
- Main Gate:
  - fmt passed.
  - clippy passed in all three runs (`--workspace --all-targets`, `--workspace`, and the Windows
    target with `--all-targets`).
  - `cargo test --workspace --no-fail-fast` ran three times. Run 1: 0 failing binaries. Runs 2 and 3:
    1 failure each (run 3: 1899 passed, 1 failed). The failure in run 3 was the egui test
    `workspace_view::tests::group_tests::exited_zoomed_session_clears_zoom`, with "condition not
    reached within 15 s". Run 2's failure was not captured; it is probably the same test. That test
    passed 5 times in a row when run alone. It concerns a session exiting and has nothing to do with
    this change; I treat it as a timing flake from the parallel batch load.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
- app-gpui gate (run because the core API gained a variant): fmt ok, clippy ok, `cargo test` 362 passed, 0 failed.

## Deviations

- **`SettingAction` no longer derives `Hash`.** A0 declared it with `Hash`, but the settings enums
  (`TabBarPosition`, `Visibility` and the others in `prefs/settings.rs`) do not derive `Hash`, and
  that file is outside this task's scope. No code uses the `Hash` derive.
- **The `apply_setting` stub in `actions.rs` is `let _ = a; Effects::default()`.** A0's body was
  `match a {}`, which stops compiling once the enum has variants. P2 fills in the real body: call
  `apply`, save, and send `settings_changed`. Until then, picking a setting row does nothing, but
  only the full palette offers those rows and P2 has not wired that up yet.
- **The existing test `sections_are_ordered_and_ranked` gained an arm**, `Section::Settings => 4`,
  because it matches exhaustively on `Section`.
- **TDD order.** I wrote the tests and the implementation in the same pass and did not record a red
  run first.

## Concerns

- Toggle rows show "currently on" or "currently off" as their detail, and the detail is searched. So
  the query "on" also matches toggle rows, scored a little below label matches. G6 could show an
  on/off badge instead if that is unwanted.
- With an empty query and `status_first`, Terminal stays preselected because every row scores 0. If
  G6's `needs_you_tabs_listed_first_on_open` expects the first waiting tab to be selected, the
  selection rule needs a decision. The brief says only "QUICK OPEN then …".
- The egui test `exited_zoomed_session_clears_zoom` fails sometimes under load; see Tests above.

## Owner hand checks (after P2 and G6)

- Open the palette with an agent waiting: QUICK OPEN shows, then the waiting tab, then errored tabs,
  then done tabs.
- Type "pane header": three SETTINGS rows appear, and "Always" is marked "current".
- Type "toggle blink": the "Toggle cursor blink" row appears.
- Type "undo close": the command appears under COMMANDS and the five values under SETTINGS.

## Fix round 1

Commit: `84080db core: palette setting labels from the Settings window`.
Files changed: `crates/core/src/prefs/actions.rs` and `crates/core/src/settings_nav.rs`. In
`settings_nav.rs` the strings were moved into named consts and the label arrays now use them; the
labels and their order are unchanged, so egui's `LABELS` re-exports are byte-identical.

1. **Toggle labels.** `BoolKey::setting()` returns the Settings window's label, and
   `label() = "Toggle " + setting().to_lowercase()`. That gives "Toggle show quota in status bar" and
   "Toggle check for updates automatically". There is one exception: the Terminal page's "Blink" sits
   under its Cursor heading, so the toggle reads "Toggle cursor blink".
2. **Glass.** `setting_entries(s)` is now `setting_entries_for(s, crate::glass::supported())`.
   `setting_entries_for(s, glass)` leaves out the two Interface style values when `glass` is false.
   New test: `interface_style_needs_glass`.
3. **Shared names.** `settings_nav` now has a const for every setting name the palette uses
   (`UPDATE_CHANNEL` … `CURSOR_BLINK`). `actions.rs` uses those consts. Two names are not consts in
   `settings_nav`, and both are checked by the new test `setting_names_are_the_settings_windows`, which
   requires every `BoolKey::setting()` and `EnumValue::setting()` to appear in some page's `labels()`
   or `extra_labels()`:
   - "Show quota in status bar" belongs to the Accounts page's `accounts::screen::LABELS`, so I left
     that file alone and kept a private const in `actions.rs`.
   - "Undo close" is skipped by the test until G4 adds its Settings row to `extra_labels`; the test
     then checks it automatically. G4 must use the same string, or rename the const in `actions.rs`.
5. **Toggle detail.** Toggle rows now have an empty `detail`. Only value rows carry "current".
9. **Field coverage.** `settings_fields_are_covered` now builds `Settings` with every field named and
   set away from its default, including `unreadable`, `last_update_check` and `undo_close_secs`.
   A new field therefore fails to compile there, and a field skipped while at its default can no
   longer hide its key.

### Notes for later tasks
- **G4:** build the Undo Close choices from `UNDO_CLOSE_CHOICES` and `EnumValue::UndoCloseSecs(v).value()`
  ("Off", "10 s", "30 s", "1 min", "5 min"). Decide what to show when `undo_close_secs` holds a value
  not on that list (the clamp allows 0..=600). In the palette, no value row is marked "current" then.
- **G6:** on open, select the first status-first tab, but only in the gpui rank path. Core `best`
  still returns Terminal because every empty-query row scores 0. Toggle state can be shown as an
  unsearched hint, since `detail` is empty.
- **P2:** compute `RowsOptions` from `Features` in ONE helper used by all four `launcher_*` methods, so
  that ranking, keys and accept see the same rows. Add a test that accepts a SETTINGS row by its index.
- **P2:** a palette pick must have the same side effects as the Settings window: update channel
  triggers a check now, app icon applies the Dock icon, and interface style applies or reverts Glass,
  as well as `settings_changed` and the save. `apply` only changes the `Settings` value.

### Fix round 1 gate
- fmt passed, and clippy passed in all three runs (all targets, the workspace, and the Windows
  target).
- Workspace tests: 1904 passed, 1 failed. The failure was the daemon test
  `detail_follows_foreground_change`, which passed 5 of 5 on a rerun; I count it as a flake.
- An earlier run hit the known `header_names_the_alacritty_version_in_cargo_lock` path artefact. I
  touched the files the dispatch rules name and reran.
- Light scheme: 423 passed. `check-standalone`: ok.
- app-gpui: fmt and clippy ok, 362 passed, 0 failed.
