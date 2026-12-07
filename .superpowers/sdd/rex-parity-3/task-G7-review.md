# Task G7 review: Change Theme… rows in the palette (rx-g7, 0ae58b5)

Reviewed: `git diff 0dbfa26...rx-g7` (4 files, +518/-14), against `g-batch.md`, `research.md` §5 G7 (row 8),
`task-G7-report.md`, E6 M1 and `../rex-parity-2/common.md`. app-gpui was read, not run. I did not run cargo; the
author's gate is taken as reported. Launcher scores were checked with a line-for-line port of `launcher::score` /
`score_entry` (scratch script, not committed).

## Critical

None.

## Important

1. **Typing `dark` or `light` no longer picks the colour scheme.** The theme rows outrank "Colour scheme: …".
   - Where: `crates/core/src/prefs/actions.rs:302` (`theme_label` puts "Dark"/"Light" at index 0) and `:312`
     (`setting_entries` appends the rows). The ranking is in `crates/core/src/launcher.rs:189` (`score_entry`) and
     `:388` (the SETTINGS section, cut to `PER_SECTION`).
   - Scores:

     | Query | Theme rows | "Colour scheme: …" |
     |---|---|---|
     | `dark` | 56 each ("Dark theme: …": +6 for index 0, +20 for the prefix) | Dark: 22 |
     | `light` | 63 each | Light: 29 |

     Before G7, `light` + Enter picked "Colour scheme: Light". The split commands score only 17.
   - Scenario 1: the owner is about to share their screen and types ⌘K `light` Enter. This is the quick
     dark/light swap that research row 8 gives as G7's reason. Enter now picks "Light theme: 22nd Light", which is
     already current. The scheme does not change. `apply_setting` still schedules a `settings.json` save and a
     repaint (Minor 3).
   - Scenario 2: the five built-in dark themes take five of the six rows. With one imported dark theme, the `dark`
     query does not show "Colour scheme: Dark" at all.
   - No test pins single-word queries. `theme_rows_leave_other_settings_first` types only "colour scheme light".
   - Fix: give theme rows a score penalty in the SETTINGS section, larger than 34, so that `dark` and `light`
     still pick the scheme. "dark theme moss" (110) still wins. Then add `dark`, `light` and `moss` to
     `theme_rows_leave_other_settings_first`.
     - Alternative: relabel the rows "Theme: Moss (dark)". `dark` then ties with the scheme row at 22, and the
       fixed rows win ties.

## Minor

1. **Bidi and zero-width characters in imported names reach the palette rows.**
   - Where: `crates/core/src/prefs/theme_store.rs:120` (`clean_name`, from before G7). It is shown through
     `crates/core/src/prefs/actions.rs:340`.
   - `char::is_control` drops only Cc characters. Cf characters pass: U+200B–U+200F, U+202A–U+202E, U+2066–U+2069
     and U+FEFF.
   - Scenario: the owner imports `22nd\u{200B} Dark.theme`. The palette then shows two rows that both read
     "Dark theme: 22nd Dark", and the imported one may be picked by mistake.
   - Limits:
     - Imports are always started by the owner.
     - Names are capped at 40 chars.
     - The label is ellipsised (`crates/app-gpui/src/launcher.rs:687-691`).
     - Cc control characters are already removed.

     So nothing can be injected beyond lookalike labels. The Themes page has the same issue.
   - Fix: in `clean_name`, also drop `general_category == Format` characters, or at least the bidi and zero-width
     ranges.

2. **The 6-row cap hides most of the Light list for `theme`.**
   - Where: `crates/core/src/launcher.rs:26`.
   - `theme` shows the five dark built-ins, then "Light theme: 22nd Light" (score 32 against 31). Paper, Mint,
     Mist and every imported theme are cut. "dark theme" and "light theme" each list a whole list, and a name
     ("moss") picks its theme alone.
   - This is acceptable for tonight, and the report says so. A dedicated "Change Theme…" picker (a second step
     listing every theme) is the owner's call. If I1 is fixed with a penalty, `theme` still lists only theme rows.
   - Fix: none needed now. Log it as "Later: Change Theme… picker".

3. **A pick that changes nothing still saves and repaints.**
   - Where: `crates/core/src/prefs/actions.rs:418-438`. `apply_setting` always calls `settings_changed()` and
     returns `settings_touched | repaint`. It does so when `apply` refuses an id (`:380`), and when the row picked is
     the current one.
   - The refused case cannot be reached today: rows are rebuilt from the registry on every query, and nothing in
     the shipped app unregisters a theme.
   - The "already current" case is the I1 scenario. On a first run with no `settings.json`, it writes the file in
     full.
   - Set rows had the same behaviour before G7. The rule only covers default-valued fields, which are not
     serialized, so this does not break it.
   - Fix: return `Effects::default()` without `settings_changed()` when `*settings == before`.

4. **Test gaps and a nit.**
   - No test checks that a one-word query (`dark`, `light`) keeps its old winner. Such a test would have caught I1.
   - The gpui test (`crates/app-gpui/tests/launcher.rs` `enter_on_theme_row_applies_and_repaints`) does not check
     the Themes page ring after a palette pick (hand check step 4). Since both go through `SettingsStore`, this is
     acceptable.
   - Nit: `crates/core/src/workspace/tests/commands.rs:928` has a literal newline inside a string literal. Write
     `"background = #14101a\n"`.

## What was checked and holds

- **Dropping `Copy` from `SettingAction`.** Every use site was read:
  - `crates/core/src/launcher.rs:50` `Target::Setting`. `Target` was already Clone-only, and `pick_of` already
    cloned it.
  - `crates/core/src/workspace/commands.rs:490` moves the value.
  - `apply_setting` matches on `a` by value, but only copies `c: UpdateChannel` out. `a` is moved once, into
    `apply`.
  - `crates/app-gpui/src/launcher.rs:114` matches by reference.
  - `flows.rs` and `launcher.rs` tests compare with `==`.
  - The only new clone is the test helper `action()`.
  - The palette's hot path (`launcher_rows`, while the launcher is open) already cloned `o.settings`. It now has
    9 + N more entries, plus one `imported()` lock, clone and sort. This is negligible.
  - Lock order: `setting_entries` and `apply` call `imported()` / `find()` while holding the settings lock. No path
    holds the imported-registry lock and then takes the settings lock, so this cannot deadlock.
- **Same apply path as the Themes page.**
  - `apply` writes only when `find(id)` is registered and in the row's own list, which is the
    `theme_store::choose` rule. An unknown id is refused. Dark and light cannot be mixed up: the row's `dark` comes
    from `d.theme.dark` and is checked again on apply.
  - The rest of the path is P55's: `refresh_prefs` rebuilds `prefs.themes = pair(..., tint)`, `settings_changed`
    starts the debounced save, and `shell/effects.rs:40-44` notifies `SettingsStore`. The Themes page's
    `store.update(choose)` reaches the same observers, so repaint, tint and the Settings window behave the same.
  - The "current" fallback in `theme_entries` (stored id present in the list, else 22nd Dark/Light) is equivalent
    to `theme_store::chosen` and `themes::pair`. So a deleted imported theme shows the default as current, matching
    the Themes page's ring. The stored id is kept until the owner picks another theme, as the settings doc says.
- **egui.** No file under `crates/app` changed. The rows exist only through `rows_options()`, which is gated by
  `Features::full_palette`. `egui_gets_no_theme_rows` pins this.
- **Other binding rules.** Protocol is untouched (7). There is no new `Settings` field, `BoolKey`, `Command` or
  `Features` flag. `diagnostics.rs` is untouched. `LEFT_OUT` still lists `dark_theme` and `light_theme`, with the
  reason updated. No GPL code.
- **E6 M1.** The palette writes only registry ids (`imported-<slug>`). `an_imported_theme_row_applies` checks that
  Copy Debug Info shows the id and not the temp source path.
- **Temp homes.** Every new test uses the rig's temp root or `test_env::tempdir`. Process-wide imports are removed
  afterwards with `unregister_imported`, and no assertion counts registry rows. Theme stores registered by
  concurrent `theme_store` tests (Dracula+, CON, …) cannot change the new asserts: they check one "current" label
  per list, and imported themes sort after the built-ins.
- **Merge seams.** `git merge-tree --write-tree gpui-port rx-g7` is clean (`9ce43d2`). gpui-port has since added
  F3, F5b, F5c, G1 and G1b, and adds no new `SettingAction` or `Target::Setting` use. In the merged tree the use
  sites are the same ones listed above.
- **Docs.** The P55 row lists the new tests.

## Verdict

Needs fixes: I1 (the single-word `dark`/`light` regression, plus a test for it). The Minors can ride along or be
logged.
