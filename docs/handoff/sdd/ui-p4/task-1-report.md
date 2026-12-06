# Task 1 report: Theme registry and built-in themes

Status: DONE
Branch: ui-p4-t1 (worktree /Users/admin/WebstormProjects/22nd-p4-t1), base 43b901e
Commit: 584bd90 `theme: registry with nine built-in themes, derivation and contrast auto-correction`

## What was built
- `crates/ui/src/themes.rs` (new): `ThemeSeed`, `ansi16`, `is_dark_bg`, `readable`, `correct`,
  `derive`, `ThemeDef`, `builtins()` (OnceLock; ids/order as briefed, 22nd Dark/Light are the
  existing statics by pointer), `find`, `register_imported` (leaks once per call, replaces same
  id), `imported()` (sorted by name), `untinted` (cached per address; dark()/light() return
  themselves), `ThemePair` (+ `Default`), `pair(dark_id, light_id, tint)`.
- `crates/ui/src/theme.rs`: `Theme.inactive_dim` (Dark 0.55, Light 0.62);
  `resolve_with`/`apply_with`; `resolve`/`apply` delegate with `ThemePair::default()`; the
  applied-style key is now the theme's address (`usize`) instead of `name`. `ThemePair` is
  re-exported from `theme` as well.
- `crates/ui/src/lib.rs`: `pub mod themes;`.

## Derivation details / tuning (deviations from the starting table)
- `derive` = build from the table, `correct`, then compute the hover/pressed fills from the
  corrected text colours, then `inactive_dim` (search from 0.55 dark / 0.62 light in 0.01 steps).
- Light themes only: `running_hover`/`waiting_hover` = 15 % toward black (not 30 % toward
  white), pressed = 30 % toward black. Reason: Paper's `running_hover` (30 % toward white)
  gave ink 4.11:1. Darkening a fill whose label is the light `bg` can only gain contrast, so this
  also holds for imported light themes. Dark themes use the brief's values unchanged.
- Seed tuned: Mist ANSI yellow `#ca8a04` -> `#a16207` (`#ca8a04` was 2.68:1 on term_bg, below
  the light-ANSI 3:1 test). All other seeds are the mockup values verbatim.

## Tests (crates/ui/tests/theme.rs)
- Looped over `builtins()`: every_builtin_meets_contrast, derived_backgrounds_keep_text_readable,
  every_text_colour_reads_on_every_background, terminal_text_reads_on_term_bg_and_selection;
  light_ansi_readable_on_light_pane over the four light built-ins.
- New: builtin_ids_and_lists, builtins_need_no_correction, readable_moves_toward_white_on_dark,
  readable_moves_toward_black_on_light, readable_stops_at_the_extreme (exact values from the
  brief), dark_or_light_by_background, pair_falls_back_on_unknown_or_wrong_list_ids,
  untinted_keeps_terminal_colours_and_base_chrome, register_imported_replaces_same_id,
  inactive_dim_default_reads, apply_with_switches_theme (under TEST_LOCK, resets to default),
  plus derive_corrects_low_contrast_text (fg #555555 on #1e1e1e: corrected, terminal colours
  kept, exact window/pane values) and ansi16_brightens_on_dark_and_darkens_on_light (exact slots).
- Red first: compile failure (unresolved `themes`, missing `inactive_dim`, `apply_with`,
  `resolve_with`). Then 3 failures (one my own test arithmetic, Paper hover ink, Mist yellow),
  fixed as above.

## Gates
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean
- `cargo fmt --all -- --check`: clean
- `cargo test --workspace`: 1335 passed, 0 failed (second run). First run: one load flake,
  `workspace_view::tests::group_tests::exited_zoomed_session_clears_zoom` ("condition not
  reached within 15 s"); passes alone and on the full rerun. Not in the known-flaky list.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 588 passed, 0 failed.
- No Cargo.lock / dependency changes.

## Notes for later tasks
- The app still hard-codes 0.55/0.62 for the inactive level (`workspace_view.rs` ~3954);
  switching it to `t().inactive_dim` is left to Task 3.
- `register_imported` uses a process-wide list; tests in other binaries that register themes
  should use unique ids or not assert on `imported().len()`.
- `untinted` keeps the theme's `name` and `dark`; chrome (including `selection` and the fills)
  comes from 22nd Dark/Light.
