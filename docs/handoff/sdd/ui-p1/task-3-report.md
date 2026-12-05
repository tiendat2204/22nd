# Task 3 report: terminal colours follow the theme

Commit: ba7bb2b "terminal: default palette follows the theme"

## Implemented
- theme.rs: `Rgb8`, `Theme::term_color` (OnceLock HashMap built from Dark's 36 slots: term_fg, term_bg, ansi[16], and the dim 2/3 shade of each; first slot wins; no per-lookup allocation). Non-slot colours pass through.
- terminal_view.rs: `term()` removed. `cell_colors_in(theme, cell)` remaps fg/bg first, then inverse/dim/hidden blend in theme space. Pane fill, glyph/cursor/preedit/exit text, backgrounds-diff all use `t()`. Selection fill = `t().selection`. Find current-match glyphs use `t().ink_on(t().waiting)`.
- Controller's second-opinion point (verified real: Light inverse = term_bg white on selection dbe8fd = 1.24:1): selected glyphs (and underlines) keep their colour if contrast vs selection >= 4.5, else `term_fg` (`readable_on_selection`). Cursor-block glyph still wins.
- Tests: 4 brief tests + extra in crates/ui/tests/theme.rs; terminal_view tests use `cell_colors_in(dark(), ..)` (theme-independent), added Light cell test and `selected_inverse_text_reads_on_the_selection_fill` (both themes); find_bar test reads `t().waiting` (nothing in app tests switches theme).

## TDD
RED: with theme.rs reverted, `cargo test -p twenty2nd-ui --test theme` failed to compile (E0425 Rgb8 missing). (Implementation was written before I captured it; RED was captured by temporarily reverting.) Selection-fix test was written with the fix (no separate RED run; pre-fix behaviour is the 1.24:1 figure).

## Results
cargo test --workspace green (app 468 pass, rerun incl.); TWENTY2ND_SCHEME=light cargo test -p twenty2nd green; clippy -D warnings clean on macOS all-targets and x86_64-pc-windows-msvc; fmt clean. No stray test daemons (only the other worktree's shell matches pgrep).

## Contrast numbers
- Selection decision: t().selection passes in both themes. term_fg on selection: Dark 13.57, Light 14.32 (term_fg on term_bg 19.06 / 17.72). Dark changed slightly from the old `surface` fill (24242b) to selection (1b2b47): still 13.57:1.
- Cursor block (term_fg fill, glyph term_bg): Dark 19.06, Light 17.72. Unfocused cursor stays `surface`.
- Light ANSI 1-6/9-14 on pane >= 3.0 (tested). Note: Light ANSI yellow/cyan etc. min 2.66 on the selection fill (non-fg ANSI under selection, unchanged from bg-level ~3.3); text under selection falls back only below 4.5, so coloured ANSI text that fails 4.5 on selection becomes term_fg while selected.

## Concerns
- Dark selection colour changed subtly (blue-tint vs grey).
- Coloured ANSI text (e.g. Light yellow) becomes term_fg when selected; deliberate, per the 4.5 rule.

## Fix round 1
1. `cell_colors_in`: after remap/inverse/dim, a non-hidden cell with contrast(fg,bg) < 1.5 draws fg as `theme.ink_on(bg)` (Light default text on SGR 40). Hidden stays fg==bg. Test `default_text_on_ansi_black_background_is_readable` (both themes, >= 4.5; hidden stays hidden).
2. `light_ansi_readable_on_light_pane` now asserts against `term_bg`; comment notes slots 0/7/8/15 exempt.
3. `term_color` doc: value-keyed remap (equal truecolour is remapped too); 256-colour cube/greys pass through (known limit).
4. Unfocused cursor plate (`surface`): glyph under it goes through `readable_on(theme, fg, surface)` (generalised from the selection helper); test `unfocused_cursor_plate_keeps_inverse_text_readable`.
Results: workspace tests ok (app 476), light-scheme app tests ok, both clippy clean. Workspace `cargo fmt --check` flags crates/app/src/quota.rs (not mine; modified in the worktree by another session along with pane_status.rs and status_line.rs, which I left uncommitted); my three files are fmt-clean.

## Fix round 2
A. `cell_colors_in` now: if not hidden and contrast(remapped fg,bg) < min(3.0, contrast(Dark-pipeline fg,bg)) then fg = `theme.ink_on(bg)` (the original pair is `blended(dark(), cell)`, identity remap). Replaces the 1.5 rule. Tests: `remap_never_leaves_a_readable_pair_below_three_to_one` (30;47 and 0;40 >= 3.0 in both themes; Dark bright-black-on-black unchanged), plus round-1 test for hidden. Note: in Light that same low original pair (bright black on black, ~1.9) is remapped to something worse, so ink takes over per the rule (test asserts this); Dark untouched.
B. `current_match_glyphs` removed; `row_glyphs` takes `Marks {selected, plate_col, matched}` and picks fg once per cell with priority cursor block > unfocused plate > selection > current match. Tests: selected cell in current match and unfocused cursor on a match cell, both themes >= 4.5.
Verification: first run of the A test failed only on my wrong Light expectation (fixed). Workspace tests ok (app 483), light-scheme app tests ok, both clippy clean, fmt clean. pane_status.rs and pane_status.rs.b are modified/untracked by someone else; not staged.

## Fix round 3
C. `Renderer::current_match_outline(theme, spans)`: 1.5 px `waiting` inner outline around the current match, drawn right after the selection fill (above it, below glyphs). Glyph colours keep the topmost-fill rule. Test `current_match_outline_is_painted_over_a_selection` (both themes, via a real egui pass: one stroked rect, match width).
D. `Marks.tinted` (other matches' column ranges); for those cells, if contrast(fg, composite(tint, cell_bg)) < min(3.0, contrast(fg, cell_bg)) then fg = `ink_on(composite)`. Test `light_ansi_green_on_a_secondary_match_keeps_three_to_one` (asserts the precondition that Light green fails without the fix, then >= floor; Dark unchanged).
Verification: workspace ok (app 486 on the full run before a clippy-only test tweak; terminal_view focused rerun 57 ok), light-scheme ok, both clippy clean (needed `single_range_in_vec_init` workaround in a test), fmt clean.

## Fix round 4
Current-match outline moved after the cursor block / unfocused plate fills (and the selection), before glyphs; preedit stays last. Test: `highlights_are_painted_with_the_token_colour` now puts the cursor on the current match and asserts no opaque fill overlapping the outlined match comes after the outline (scoped to the match rect, so the find bar's own later background is ignored). RED confirmed by moving the call back (test panicked), then restored. Covers whichever cursor fill the rig paints (rig is Mac/unfocused-window-agnostic); not separate block-vs-plate cases or both themes, since the global theme is not switched in that rig.
Verification: workspace tests green; light-scheme run once hit the flaky `diff_view::tests::list_shows_statuses_paths_and_counts` (passes alone and in a rerun); both clippy and fmt clean; no daemons.

## Fix round 5
1. `cell_colors_in`: fast path `ptr::eq(theme, dark())` returns `blended` directly (identity remap, floor can't fire); results identical, existing tests unchanged. The secondary-tint floor already only runs for tinted cells.
2. find_bar `highlights_are_painted_with_the_token_colour` pins `set_for_test(dark())` and compares against `dark().waiting`.
Verification: workspace green, light-scheme app tests 486 ok, both clippy and fmt clean, no daemons.
