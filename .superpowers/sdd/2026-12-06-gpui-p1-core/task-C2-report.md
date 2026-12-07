# Task C2 report: `design` crate

**Status:** DONE. Worktree `/Users/admin/WebstormProjects/22nd-gp-c2`, branch `gp-c2`, base `48a09e1`. Not pushed or merged.

## Commits
- `4af7b5d` ui: snapshot every theme's Color32 values before the design move. This is `crates/ui/tests/fixtures/themes-color32.txt`: 11 themes x 60 lines (DARK, LIGHT, then every `themes::builtins()` entry, each field as premultiplied hex, `inactive_dim` as f32 bits). I generated it on the unmodified base code with a throwaway test (since deleted) that used the same `dump` code as the committed test.
- `c25dde4` design: tokens, themes, theme import, icons, font and logo bytes without egui.

## What moved and where
- **New crate `crates/design`** (`twenty2nd-design` / `twenty2nd_design`, `[lints] workspace = true`, feature `test-util`, no dependencies, build-dep `resvg = { version = "0.50", default-features = false }` with no `=` pin). Modules: `tokens` (generated), `color` (`Rgba`), `fonts`, `glass`, `icons`, `logos`, `status`, `theme`, `theme_import`, `themes`, `tokens_schema`.
- Moved with `git mv`: `ui/build.rs`, all of `ui/assets/*`, `app/assets/fonts/{IBMPlexMono-Regular.ttf, IBMPlexMono-Bold.ttf, OFL.txt}`, and `ui/src/{theme, themes, theme_import, tokens_schema, icons}.rs`. Font bytes are unchanged; they are only moved.
- `tokens_schema::emit_rust` now emits `pub const X: crate::Rgba = crate::Rgba::from_rgba_premultiplied(..)` with the same premultiplication. `emit_premultiplies_alpha` is unchanged.
- `design::theme`:
  - `Theme`, DARK/LIGHT, the maths and the four in-file tests, all on `Rgba`.
  - The private `set` is now `pub fn set_current`. `set_for_test` is behind `test-util`.
  - New `resolve_with(scheme, pair, system_dark)`.
- `design::glass` holds `GLASS_TINT_ALPHA`, the materials, `glass_backdrop` and `glass_alpha` (target 4.65). `design::status` holds `MarkKind` and `AgentState`, re-exported at their old paths.
- **`crates/ui` keeps the egui glue:**
  - `color::{c32, rgba}`.
  - The `theme::Theme` mirror: `Color32` fields with the same names, plus `src: &'static design::Theme`. `term_color` and `ink_on` delegate to `src`.
  - `egui_of` builds each mirror once and caches it by design pointer. `dark()` and `light()` are `OnceLock`s over `egui_of`.
  - `t()` is two atomic loads (design's current theme, then the last mirror) and a pointer compare. It uses one `AtomicPtr` to the last mirror, whose `.src` is checked, so a race can never pair a mirror with the wrong source.
  - `resolve` and `resolve_with` return mirrors, and still read `ctx` only for `Auto`. `apply_with` calls `design::set_current` and then `style::apply` as before.
  - `contrast`, `dim_toward`, `lift_contrast` and `dim_shade` wrap the design versions.
  - `themes`, `theme_import`, `icons`, `tokens_schema` and `tokens` are re-exported from `lib.rs`.
  - `fonts` keeps `with_ui_fonts` and the `FontId` fns and re-exports the rest. `logos` keeps `texture` and `mask_texture`. `style` keeps `visuals`, `style`, `apply` and `set_glass` and re-exports the glass maths.
- **`app` changes:**
  - Added the `twenty2nd-design` dependency.
  - `theme.rs` now loads fonts from `twenty2nd_design::fonts::{PLEX_MONO_TTF, PLEX_MONO_BOLD_TTF}`.
  - `band.rs` and `status_line.rs` wrap colour tokens in `c32(...)`.
- Paths updated: `scripts/bundle.sh:60-61`, `scripts/tests/bundle-test.sh:55`, `spikes/win-conpty` (a workspace member that `include_bytes!` Plex Regular), `spikes/glass`, `ui/examples/gallery`, and the font paths in the ui tests.

## Tests
- **Moved 1:1** with the same names and assertions. The only edits are `Color32`→`Rgba`, `twenty2nd_ui`→`twenty2nd_design`, `c32(...)` around tokens and design colours, and `egui_of(...)`/`.src` where a design theme meets a mirror:
  - All of `ui/tests/theme_import.rs` moved to `design/tests/`.
  - `ui/tests/theme.rs`: the 23 tests without an egui context moved to `design/tests/theme.rs`. These stay in ui: `apply_dark_and_light_switch_t`, `auto_follows_system_theme`, `disabled_text_differs_from_dim` (uses `plate`) and `apply_with_switches_theme`.
  - Logic halves moved to design:
    - `icons.rs`: `icon_table_is_the_readme_set`, `lucide_licence_present`.
    - `fonts.rs`: `cap_text_uppercases`, `licences_present`.
    - `logos.rs`: 3 tests.
    - `style.rs`: `glass_text_readable_over_any_desktop`, `glass_model_matches_measurements`, in `design/tests/glass.rs`.
    - In-file: `chrome_size_steps`.
- **New tests:**
  - `translucent_token_keeps_premultiplied_bytes`, `gamma_multiply_matches_egui`, `unmultiplied_matches_egui` and `conversion_round_trips` (`ui/tests/color.rs`).
  - `themes_convert_to_identical_color32` (`ui/tests/themes_color32.rs`, against the fixture).
  - `egui_mirror_is_stable_and_follows_switch` (`ui/tests/theme.rs`).
  - Three `Rgba` unit tests in `design/src/color.rs`.
- **Test count:** 1604 before, 1613 after. The 9 new names are listed above. A diff of the test-name sets shows nothing lost.
- **Gate, all clean:**
  - All three clippy runs (all-targets, lib, windows-msvc all-targets) and `fmt --check`.
  - `cargo test --workspace --no-fail-fast`: 1605 passed, 0 failed, no flakes on the first run.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 801 passed.
  - `cargo tree` for core and design is empty of egui, eframe, winit, epaint, gpui and unicode-properties.
  - `scripts/check-standalone.sh`: ok.
  - `scripts/tests/bundle-test.sh`: all PASS. It uses `--bin-dir`, so no release build ran.
- TDD note: I captured the fixture first. I wrote the new tests together with the implementation rather than running a separate red step.

## Concerns and notes for the controller
1. **Spike finding (gpui skips fonts without an `m` glyph):** I did not change any font bytes. All five TTFs are reachable as `twenty2nd_design::fonts::{DOTO_TTF, SEMIBOLD_TTF, LUCIDE_TTF, PLEX_MONO_TTF, PLEX_MONO_BOLD_TTF}`. The `fonts` module doc now says Lucide has no `m` and must be loaded explicitly by such a frontend.
2. **The brief says `ui/tests/icons.rs` moves to design, but only part of it can.** Five of its tests need `egui::Context`, `with_ui_fonts` or `FontId` (`subset_font_holds_exactly_the_icons`, `icons_resolve_to_lucide_in_every_family`, `empty_families_stay_empty`, `lucide_never_replaces_text_glyphs`, `icon_glyphs_are_one_em_wide`), so they stay in ui. I split it like fonts/logos/style. Mixed tests also stay whole in ui, for example `mask_is_white_with_the_logo_alpha` and `glass_fills` (now `glass_alpha(theme.src)`).
3. **App call sites outside the brief's list changed, all mechanically:**
   - `theme_store.rs` builds `ThemeSeed` (now `Rgba`), so its seed logic imports `dark`/`light` from `twenty2nd_design` instead of the ui mirror, and its tests use `Rgba`. Its `themes`/`theme_import` imports still go through `twenty2nd_ui`. The `dim_level` tests use `egui_of(...)`.
   - `settings_window/themes.rs`: `paint_card(egui_of(def.theme))`, and `page_text_contrast` uses `egui_of`.
   - `terminal_view.rs`: only the test `contrast_cache_keys_by_theme_not_name` changed (`egui_of`). C5 also edits this file, so a merge touch is possible, but it is in the test module, far from the input code.
   - `visual_check.rs`: `glass_alpha(t().src)`.
4. `ThemePair`, `ThemeDef` and `themes::find` now hold or return design themes. Anything that paints with one must go through `egui_of`. The compiler enforces this, and every site is fixed.

## Files
- Design: `/Users/admin/WebstormProjects/22nd-gp-c2/crates/design/`
- egui mirror: `/Users/admin/WebstormProjects/22nd-gp-c2/crates/ui/src/theme.rs` and `/Users/admin/WebstormProjects/22nd-gp-c2/crates/ui/src/color.rs`
- Fixture: `/Users/admin/WebstormProjects/22nd-gp-c2/crates/ui/tests/fixtures/themes-color32.txt`
