### Task 1: Theme registry and built-in themes (`twenty2nd_ui`)

**Files:**
- Create: `crates/ui/src/themes.rs`
- Modify: `crates/ui/src/theme.rs` (`resolve`/`apply` gain `_with` variants; the applied-theme key becomes the theme's address instead of `name`), `crates/ui/src/lib.rs`
- Test: `crates/ui/tests/theme.rs`

**Interfaces:**
- Produces (all in `twenty2nd_ui::themes` unless noted):
  - `pub struct ThemeSeed { pub name: &'static str, pub dark: Option<bool>, pub bg: Color32, pub fg: Color32, pub accent: Option<Color32>, pub selection: Option<Color32>, pub ansi: [Color32; 16] }`
  - `pub fn ansi16(normal: [Color32; 8], fg: Color32, dark: bool) -> [Color32; 16]`. Slots 0–7 = `normal`. Slots 9–14 = `normal[1..=6]` mixed 25 % toward white (dark) or 20 % toward black (light). Slot 8 = `normal[0]` mixed 35 % toward `fg`. Slot 15 = `fg`.
  - `pub fn is_dark_bg(bg: Color32) -> bool` = `contrast(bg, WHITE) >= contrast(bg, BLACK)`.
  - `pub fn derive(seed: &ThemeSeed) -> Theme`, then `correct`. `mix(a→b, k)` means `dim_toward(b, a, k)`. Starting fractions (the builder may tune them; the tests decide):

    | token | value |
    |---|---|
    | `window` / `pane_inactive` / `pane` / `card` | bg→fg 0.03 / 0.05 / 0.07 / 0.08 |
    | `surface` / `rule2` (= `hatch`) / `rule` | bg→fg 0.14 / 0.11 / 0.18 |
    | `hatch_base` | bg→fg 0.02 |
    | `dim` / `faint` / `disabled_text` | fg→bg 0.22 / 0.42 / 0.62 |
    | `accent` | `seed.accent` or `ansi[4]` |
    | `accent_text` | `accent` (then corrected) |
    | `selection` | `seed.selection` or bg→accent 0.30 |
    | `running` / `waiting` / `error` | `ansi[2]` / `ansi[3]` / `ansi[1]` |
    | `*_hover` / `*_pressed` (running, waiting) | 0.3 toward white / 0.3 toward black |
    | `primary_hover` / `primary_pressed` | fg→bg 0.15 / 0.32 |
    | `secondary_hover` / `secondary_pressed` | bg→fg 0.20 / 0.05 |
    | `claude`, `codex_ink`, `key_rule`, `repo_hues` | from `dark()`/`light()` by darkness |
    | `term_fg` / `term_bg` / `ansi` | `fg` / `bg` / `seed.ansi` (never corrected) |

  - `pub fn readable(text: Color32, backgrounds: &[Color32], min: f32) -> Color32`. If `text` already reaches `min` on every background, it is returned unchanged. Otherwise `target` = `WHITE` if `is_dark_bg(backgrounds[0])`, else `BLACK`. For `i in 1..=20`, return the first `dim_toward(target, text, i as f32 / 20.0)` that reaches `min`. If none does, return `target` (best effort, never an error).
  - `pub fn correct(theme: &mut Theme)` (spec call 10). It touches UI text only, in this order: `fg` and `dim` to ≥ 7.0 on `[bg, pane, card]`; then `fg`, `dim`, `faint`, `running`, `waiting`, `error` and `accent_text` to ≥ 4.5 on `[bg, pane, card, surface, selection]`.
  - `pub struct ThemeDef { pub id: &'static str, pub theme: &'static Theme }`; `pub fn builtins() -> &'static [ThemeDef]` (built once in a `OnceLock`). Order and ids: `22nd-dark`, `high-contrast`, `saigon-night`, `moss`, `amber`, `22nd-light`, `paper`, `mint`, `mist`. `22nd-dark`/`22nd-light` are the existing `dark()`/`light()` statics, unchanged. The rest are `derive` of seeds made from the mockup `card(...)` values (bg, fg, accent, eight dots → `ansi16`), tuned until the tests pass:
    - High Contrast `#000000`/`#ffffff`/`#7cb8ff`
    - Saigon Night `#12101c`/`#e6e1ff`/`#a78bfa`
    - Moss `#0f1512`/`#dfe9e2`/`#34d399`
    - Amber `#16110a`/`#f3e6d3`/`#f59e0b`
    - Paper `#f7f3ea`/`#2b2620`/`#b45309`
    - Mint `#eefaf4`/`#14302a`/`#059669`
    - Mist `#f1f5f9`/`#0f172a`/`#0284c7`
  - `pub fn find(id: &str) -> Option<&'static Theme>` (built-ins, then imported). `pub fn register_imported(id: &str, theme: Theme) -> &'static Theme` leaks once per call and replaces any earlier entry with the same id. `pub fn imported() -> Vec<ThemeDef>`, sorted by name.
  - `pub fn untinted(theme: &'static Theme) -> &'static Theme` (cached per theme). It takes UI chrome from `dark()`/`light()` by darkness, and `term_fg`, `term_bg`, `ansi`, `accent` and `accent_text` from `theme`, then runs `correct`. For `dark()`/`light()` it returns the theme itself (for "Tint with theme" off).
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct ThemePair { pub dark: &'static Theme, pub light: &'static Theme }`, where `Default` = (`dark()`, `light()`). `pub fn pair(dark_id: &str, light_id: &str, tint: bool) -> ThemePair` uses each list's default for an unknown id or an id from the other list, and wraps with `untinted` when `!tint`.
  - `Theme` gains `pub inactive_dim: f32`, the default inactive-pane level (phase-3 refinement 5). For `dark()` it is 0.55 and for `light()` 0.62 (R17). `derive` sets it to the smallest level, in steps of 0.01 starting at 0.55 (dark) / 0.62 (light), at which `contrast(dim_toward(term_fg, pane_inactive, level), pane_inactive) >= 4.5`; 1.0 if none.
  - `twenty2nd_ui::theme::{resolve_with(ctx, scheme, pair: ThemePair) -> &'static Theme, apply_with(ctx, scheme, pair)}`. The existing `resolve`/`apply` become `_with(.., ThemePair::default())`, so callers outside this task keep compiling.

- [ ] **Step 1: Write the failing tests.**
  - Turn `every_builtin_meets_contrast`, `derived_backgrounds_keep_text_readable`, `every_text_colour_reads_on_every_background` and `terminal_text_reads_on_term_bg_and_selection` into loops over `builtins()`. `light_ansi_readable_on_light_pane` loops over the light built-ins.
  - `builtin_ids_and_lists`: ids and names as above; `theme.dark` true for the first five and false for the last four; ids unique.
  - `builtins_need_no_correction`: for each built-in, `let mut c = t.clone(); correct(&mut c); assert_eq!(&c, t)`.
  - `readable_moves_toward_white_on_dark`: `readable(#555555, &[#1e1e1e], 4.5) == #888888`, and `readable(#ffffff, &[#1e1e1e], 7.0) == #ffffff`.
  - `readable_moves_toward_black_on_light`: `readable(#999999, &[#ffffff], 4.5) == #737373`.
  - `readable_stops_at_the_extreme`: `readable(#808080, &[#777777], 7.0) == #000000`.
  - `dark_or_light_by_background`: `is_dark_bg(#002b36)` and `!is_dark_bg(#fdf6e3)`.
  - `pair_falls_back_on_unknown_or_wrong_list_ids`: `pair("nope", "22nd-dark", true) == ThemePair::default()`.
  - `untinted_keeps_terminal_colours_and_base_chrome`: Moss untinted has `window == dark().window`, its own `ansi`/`term_bg`, and `ptr::eq(untinted(dark()), dark())`.
  - `register_imported_replaces_same_id`: two registrations with the same id and different `bg`; `find` returns the second; `imported().len() == 1`.
  - `inactive_dim_default_reads`: `dark().inactive_dim == 0.55` and `light().inactive_dim == 0.62`; for every built-in, `contrast(dim_toward(t.term_fg, t.pane_inactive, t.inactive_dim), t.pane_inactive) >= 4.5`.
  - `apply_with_switches_theme` (under `TEST_LOCK`, R1): Dark + Moss gives `t().name == "Moss"` and `panel_fill == moss.bg`; Light + Mint gives Mint.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui`. Expected: FAIL (unresolved `themes`).
- [ ] **Step 3: Implement** the signatures above. Tune the seven seeds, not the tests.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-ui` and `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** `theme: registry with nine built-in themes, derivation and contrast auto-correction`.

