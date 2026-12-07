# Task C6 report: `core::terminal` state, selection, colours, glyph runs

Status: **DONE**. Worktree `/Users/admin/WebstormProjects/22nd-gp-c6`, branch `gp-c6`, base `a89a07b`.
Commit: `06e9540 core: terminal state, selection, colours and glyph runs` (not pushed, not merged).

## What moved / was created

- `crates/core/src/terminal/selection.rs`: `git mv` of `app/src/selection.rs`. The only change is `use crate::terminal_view::cluster` → `use super::glyphs::cluster`. All 15 tests moved unchanged. `app/src/selection.rs` is now `pub use twenty2nd_core::terminal::selection::*;`.
- `crates/core/src/terminal/colors.rs`: `TermLook` (`line_height` is now `pub`), `ContrastCache` (`pub fn lift(&mut self, &Theme, Rgba, Rgba) -> Rgba`, still keyed by theme address), `IMPROVED_CONTRAST = 3.0`, `CONTRAST_CACHE_MAX = 4096`, `Dim { pub level, pub surface: Rgba }`, and `color`, `screen_colors`, `screen_colors_with`, `cell_colors_in`, `blended`, `match_tint` (`theme.waiting.gamma_multiply(0.3)`), `composite`, `readable_on`. All are `pub`, all work on `Rgba`, and all take `&design::theme::Theme`.
- `crates/core/src/terminal/glyphs.rs`: `Glyph`, `RunStyle` (made `pub` because `Glyph` exposes it), `Marks` (pub fields), `is_simple`, `cluster` (NFC), `row_glyphs`, `row_glyphs_with`.
- `crates/core/src/terminal/state.rs`, re-exported from `terminal`:
  - `grid_size(geom::Vec2, geom::Vec2) -> Size`, `cell_at(Pos2, Pos2, Vec2, Size) -> Point`, `exit_message`, `PADDING_X` (= `tokens::LAYOUT_PANE_PAD`).
  - `TerminalState` with the brief's fields: `id`, `last_size`, `preedit`, `scroll_acc`, `selection`, `bar_pressed`, `platform`, `held: core::input::Modifiers`, `surface: Option<Rgba>`, `text_level`, `pad`, `look`, `contrast`, `blink_since`. The fields are `pub`, because the frontend mutates them every frame.
  - Accessors: `new(id)`, `set_look` (clamps to `FONT_MIN..=FONT_MAX`), `set_pane(Rgba, level, pad)`, `last_size`, `text_level`, `set_platform`, `bar_pressed`, `session`.
- `crates/core/src/terminal/mod.rs`: a `#[cfg(test)] fixtures` module (`plain`, `TERM_FG`, `TERM_BG`) shared by the colour and glyph tests.
- `crates/core/Cargo.toml`: added `unicode-normalization = "0.1"`. The app keeps its own copy because `find_bar` still uses it until C7.
- `crates/core/src/geom.rs`: added `Pos2::new(x, y)` (const, same as egui's), so `cell_at_clamps_to_grid` moves with its literal text unchanged.
- `crates/app/src/terminal_view.rs`:
  - `TerminalView { backend, state: TerminalState, find: Option<FindBar> }`, with `Deref`/`DerefMut` to `TerminalState`.
  - It keeps `ui`, `track_selection`, `handle_input`, `close_find`, `follow_selection`, `Renderer`, and `find()`/`find_mut()` (cfg(test)).
  - A thin `set_pane(Color32, ..)` wrapper (`rgba(surface)`), so `workspace_view` is unchanged.
  - `pub use core::terminal::colors::TermLook`, so `workspace_view`'s import is unchanged.

## Pixel parity reasoning

- Colours are computed in core on `t().src`, the design theme behind the egui mirror. Each `Rgba` becomes a `Color32` once, at the draw call (`c32`: lossless and premultiplied, per the C2 tests).
- The `ui::theme::{contrast, dim_toward, lift_contrast}` wrappers already converted and called the same design functions, so the maths is identical.
- `std::ptr::eq(theme, dark())` now compares design themes. `t().src == design::dark()` exactly when the mirror is `ui::dark()`.
- The `ContrastCache` key is now the design theme's address. Mirrors are 1:1 with design themes (`egui_of` is keyed by address), so the cache behaves the same, including the untinted-copy / re-import case.
- Surface fallback: `t().src.term_bg`, the same bytes as `t().term_bg`. The background-run comparison is also against `t().src.term_bg`.
- `held` now stores `i.modifiers.to_core()` at the end of the frame instead of converting it at use. `to_core` is pure, so the result is the same.

## Tests

- TDD: the moved tests plus the new `terminal_state_defaults_match_view` were written first. `cargo test -p twenty2nd-core terminal::` failed (unresolved `TerminalState`), then passed after the implementation (63 tests including C5's `terminal::input`).
- Moved 1:1 with the same assertions. The only edits are mechanical: `Color32` → `Rgba`, `egui::vec2` → `geom::vec2`, ui mirror themes → `design::theme::{dark, light}`, `egui_of(find(..))` / `moss.src` → `find(..)` / `moss`.
  - Into `colors.rs`: `dim_blends_*`, `dim_applies_*`, `contrast_is_cached_per_pair`, `contrast_cache_keys_by_theme_not_name`, `improve_contrast_off_*`, `hidden_cells_stay_hidden_*`, `hidden_draws_*`, `light_theme_repaints_*`, `default_text_on_ansi_black_*`, `remap_never_leaves_*`.
  - Into `glyphs.rs`: `nfd_cluster_composes`, `row_glyphs_groups_*`, `hidden_cells_paint_nothing_*`, `selected_inverse_*`, `unfocused_cursor_plate_*`, `unfocused_cursor_on_a_current_match_*`, `selected_cell_inside_*`, `light_ansi_green_*`.
  - Into `state.rs`: `exit_message_includes_code`, the three `grid_size_*` tests, `cell_at_clamps_to_grid`.
- Still in the app and unchanged: all `on_backend` frame tests, plus `current_match_outline_is_painted_over_a_selection` (egui `Renderer`).
  - The test module gained only imports: `PADDING_X`, and `ui::theme::{dark, light}`.
  - `view.selection = …` in the frame tests works through `DerefMut`.
- The Gate: all clean.
  - clippy ×3 with `-D warnings`: `--workspace --all-targets`, `--workspace`, windows-msvc `--all-targets`.
  - `cargo fmt --check`.
  - `cargo test --workspace --no-fail-fast`: 1622 passed, 0 failed (+ ignored). No flakes this run.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 566 passed, 3 ignored.
  - `cargo tree` egui grep: empty for core and design.
  - `scripts/check-standalone.sh`: ok.
- Test count: before **1629**, after **1630** (+1, the new state test).

## Concerns / decisions for review

1. **`Deref<Target = TerminalState>` on `TerminalView`.** I chose it so the frame tests stay literally unchanged (`view.selection = …`, `view.last_size()`, …) and callers keep `view.set_platform/set_look/bar_pressed`. App code itself uses `self.state.x` explicitly. If the controller would rather not have Deref, the alternative is editing about 8 test lines (`view.selection` → `view.state.selection`) and adding delegate methods.
2. **`TerminalState` fields are `pub`.** This is required, because the egui view in another crate mutates them every frame. The accessors from the brief are there too. `last_size`/`text_level` used to be `#[cfg(test)] pub(crate)`; they are now plain `pub`.
3. **`Pos2::new` added to `core::geom`.** It mirrors egui, in line with geom's "methods added only when moved code needs them" rule.
4. **`RunStyle` is now public API**, as `Glyph` needs. It is not named in the brief.

## gpui spike vs this API (gaps for G2; behaviour not changed)

The spike's `grid::plan_row` did segments/runs, background merge, inverse, wide cells, combining marks, and selection span + text. Covered by core now:
- Per-cell colours (`screen_colors_with`, including contrast lift and dim).
- Same-style ASCII runs and isolated wide/combining cells with NFC (`row_glyphs_with`).
- Selection anchoring, `row_span` and copy text (`selection`).
- Grid fit and hit testing (`grid_size`, `cell_at`).
- The resize-only-on-grid-change rule (`TerminalState::last_size`).

Still in the egui `Renderer`/`ui()` that G2 would otherwise duplicate:
- **Background run merging**: `Renderer::backgrounds`, which skips `term_bg` and merges equal neighbours. A pure `row_backgrounds(colors, term_bg) -> Vec<(Range<usize>, Rgba)>` in core would serve both.
- **Cursor decision**:
  - block (focused pane and window) vs unfocused `surface` plate vs bar/underline, with the `CURSOR_THICKNESS` geometry;
  - colour `term_fg`/`faint`/`surface`;
  - wide-cell widening;
  - the blink-phase/visibility rule and the `block`/`plate` split fed to `row_glyphs_with`.
- **Per-row `Marks` construction** from the selection and find spans (`Renderer::glyphs`). Find spans are C7's.
- **Blink clock**: `blink_since: Option<f64>` is egui's `input.time` seconds. gpui needs a comparable monotonic seconds base (or core could take an `Instant`).
- **Preedit** drawing and its rect. The spike had a richer IME model, which is not in core.
- **Styles**: `RunStyle` carries only `fg` and `bold`. `Cell::italic` is ignored, as in egui today (the spike also noted that bold/italic fall back). Underline is a separate `Glyph::Underline` rather than a run attribute. gpui `TextRun` could carry it, but core's shape is fine as is.
- **Colours** are premultiplied `Rgba`; the gpui side must demultiply, as already planned.
- **Wide glyph centring** over two cells is renderer-side (it needs the shaped width), which is correct to leave per-frontend.
