### Task 3: Theme choice, imported-theme store, live apply (app)

**Files:**
- Create: `crates/app/src/theme_store.rs`
- Modify: `crates/app/src/settings.rs` (fields, `Prefs.themes`, `Prefs::dim_level`), `crates/app/src/theme.rs` (re-exports), `crates/app/src/main.rs` (store load before the first frame; `App`'s per-frame apply for the daemon-gate stage), `crates/app/src/workspace_view.rs` (the `theme::apply(&ctx, self.prefs.scheme)` call at the top of `ui`)
- Test: `crates/app/src/theme_store.rs` tests

**Interfaces:**
- Consumes:
  - Task 1: `ThemeSeed`, `derive`, `is_dark_bg`, `register_imported`, `find`, `pair`, `apply_with`.
  - Task 2: `parse`, `to_ghostty`, `stored_name`, `ImportedColors`, `ImportError`, `MAX_BYTES`.
  - Phase 3: `Settings`, `Settings::load`, `Settings::save`, `SharedSettings`, `Settings::prefs(&self, scheme_override: Option<Scheme>) -> Prefs`, `Prefs`, `Prefs::dim_level`, `theme::scheme_override()`, `WorkspaceView::set_settings`.
- Produces:
  - `Settings.dark_theme: String` (default `"22nd-dark"`), `Settings.light_theme: String` (default `"22nd-light"`), `Settings.tint_with_theme: bool` (default `true`). `tint_with_theme` is a phase-4 addition to the contract (spec §1/§8 "Tint with theme").
  - `Prefs.themes: ThemePair`, filled by `Settings::prefs` with `pair(&dark_theme, &light_theme, tint_with_theme)`. `ThemePair` is `Copy`, so `Prefs` stays `Copy`.
  - `Prefs::dim_level(&self, theme: &Theme)`: `None` → `theme.inactive_dim` (replacing phase 3's 0.55/0.62 by darkness); `Some(p)` → `p / 100` as before.
  - `pub fn seed_from(name: &'static str, c: &ImportedColors) -> ThemeSeed`. A missing foreground becomes white on a dark bg or black on a light one. Missing palette slots come from `dark()`/`light()` `ansi` by `is_dark_bg(background)`. `accent: None`, `dark: None`.
  - `pub fn slug(name: &str) -> String`: lowercase ASCII alphanumerics; runs of anything else become one `-`; `-` trimmed from both ends; at most 48 chars; empty → `"theme"`.
  - `pub struct ThemeStore { dir: PathBuf }`; `ThemeStore::new(data_root: &Path)` uses `dir = <root>/themes`. `pub fn load_all(&self) -> usize` registers every readable `*.theme` and silently skips bad files; on stderr it names the file only, never its content.
  - `pub fn import(&self, src: &Path) -> Result<Imported, ImportError>`:
    - check the size from metadata before reading (> `MAX_BYTES` → `TooLarge`);
    - parse;
    - name = file stem, trimmed, ≤ 40 chars (`"Imported"` if empty); id = `imported-<slug>`;
    - write `<dir>/<slug>.theme` (`to_ghostty`) atomically (temp file + rename), creating `dir`;
    - register.

    `pub struct Imported { pub id: String, pub name: String, pub dark: bool }`.
  - `pub fn choose(settings: &mut Settings, id: &str)` sets `dark_theme` or `light_theme` by `find(id).dark`. An unknown id leaves settings unchanged.
  - Per frame, both apply sites (`WorkspaceView::ui` and `App` for the gate stage) call `theme::apply_with(&ctx, prefs.scheme, prefs.themes)`. `prefs.scheme` already includes the `TWENTY2ND_SCHEME` override (R3).

- [ ] **Step 1: Write the failing tests.**
  - `import_ghostty_file_lands_in_dark_list_and_on_disk`: temp root, file `Dracula+` (Task 2 sample) → `id == "imported-dracula"`, `dark`, `<root>/themes/dracula.theme` exists, `find` is `Some`.
  - `import_itermcolors_light_theme_goes_to_light_list`: bg `#fdf6e3` → `!dark`.
  - `low_contrast_import_is_corrected_not_rejected` (Review Focus 1): Ghostty bg `#1e1e1e`, fg `#555555` → `Ok`. The theme's `fg` is ≥ 7:1 on bg/pane/card, `faint` ≥ 4.5 on all five R6 backgrounds, and `term_fg == #555555` (terminal colours untouched).
  - `missing_palette_slots_come_from_the_base_theme`.
  - `reimport_same_name_replaces` (Review Focus 4): the second import has another bg. `find(id).bg` is the new value, `dir` holds one file, and `pair` for that id resolves to the new theme.
  - `unknown_theme_id_falls_back` (Review Focus 2): `dark_theme = "imported-gone"` → `pair(..).dark` is 22nd Dark, and `settings.json` after save still says `"imported-gone"`.
  - `load_all_registers_stored_themes_and_skips_bad_files`: one good, one garbage and one 2 MB file → returns 1.
  - `oversized_file_rejected_before_read`.
  - `choose_sets_the_matching_list`.
  - `slug_rules`: `"Dracula+"` → `"dracula"`, `"Solarized Dark (patched)"` → `"solarized-dark-patched"`, `"+++"` → `"theme"`.
  - `theme_fields_round_trip_in_settings_json`; `"tint_with_theme": "yes"` → `true`, other fields kept.
  - `prefs_carry_the_chosen_pair`: `dark_theme = "moss"` → `prefs(None).themes.dark.name == "Moss"`.
  - `default_dimming_follows_the_theme`: with `inactive_dimming: None`, `dim_level(moss) == moss.inactive_dim` and `dim_level(dark()) == 0.55`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd theme_store::`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` and `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`. Expected: PASS.
- [ ] **Step 5: Commit** `themes: imported-theme store, dark/light choice in settings, live apply`.

