# Task 6 report: Terminal preferences applied

Branch ui-p3-t6 (worktree 22nd-p3-t6). One commit: "terminal: font size, improved contrast, cursor style and blink from settings".

## Changes
- `ui/theme.rs`: `lift_contrast(fg, bg, min)` (8-step binary search toward white/black pole; falls back to the far pole when the near one cannot reach `min`, e.g. mid-grey bg).
- `app/terminal_view.rs`: `TermLook` + `set_look`; font and row height from `look` (`(size*22/14).round()`, still max'd with the font's own row height); `ContrastCache` (per (fg,bg), cleared on theme-name change and at 4096) used by new `screen_colors_with` before dimming, skipping hidden cells (`screen_colors` kept as a test-only wrapper); Bar/Underline cursor (2 px; `term_fg` focused+window focused, else `faint`; Block keeps `surface` plate; bar/underline never recolour the glyph); blink repaints only when on + pane focused + window focused, phase from `blink_visible`, restarted on any bytes sent (key or paste).
- `app/workspace_view.rs`: one `set_look` call beside `set_pane`.
- Font step: nothing extra needed; `Settings::step_font_size` (Task 2) clamps 10..24, and a size change goes through the existing `last_size` resize path. shortcuts.rs untouched.

## TDD
- RED (theme): with `lift_contrast` stubbed to return fg unchanged, `lift_contrast_reaches_three_to_one` FAILED (panicked at the contrast assert); restored, GREEN.
- App tests were written after the implementation (process slip, admitted). Mutation check as RED substitute: making blink ignore pane/window focus made `blink_on_repaints_only_while_focused` FAIL; restored, GREEN.
- New tests: theme `lift_contrast_reaches_three_to_one`; terminal_view `contrast_is_cached_per_pair`, `improve_contrast_off_keeps_program_colours`, `hidden_cells_stay_hidden_with_contrast_on`, `improve_contrast_lifts_dim_text_only_when_on`, `font_size_changes_cell_and_resizes_once` (14->16 one resize, 24 twice stays), `bar_and_underline_cursor_shapes`, `blink_off_requests_no_repaint`, `blink_on_repaints_only_while_focused`, `typing_restarts_blink_phase`.

## Verification
- clippy x3 (workspace all-targets, workspace, windows-msvc all-targets): clean. fmt: clean.
- `cargo test -p twenty2nd` 641 passed, 3 ignored (dark and `TWENTY2ND_SCHEME=light`). ui crate tests pass.
- `cargo test --workspace`: daemon integration suites (client.rs etc., "spawn daemon: NotFound") fail ONLY when run via `--workspace`; same 6 failed suites on the base without my changes (stash check). `cargo test -p twenty2nd-daemon` passes 81/81 and `--workspace --test client` passes. Environmental (CARGO_BIN_EXE path under the workspace build in this worktree), unrelated.
- No flaky-list tests failed.

## Concerns
- Idle CPU: no continuous repaint added; contrast work only when the setting is on, cached per pair. Not measured live.
- Contrast lift is keyed on the cell's own bg (term_bg for default cells), not the pane fill.

## Fix round 1
Review finding (Important): default-background cells were lifted against `term_bg`, but with a pane fill they sit on the fill.

Changed (`terminal_view.rs`):
- `screen_colors_with` now takes `Option<(&mut ContrastCache, surface)>`; `under = if bg == term_bg { surface } else { bg }` is used for the lift (same rule dimming already used). The cache key is (fg, under), so a changed surface or fill never reuses an old result (no extra invalidation needed beyond the theme-name check).
- `TermLook.font_size` is clamped to `FONT_MIN..=FONT_MAX` in `set_look`.
- `font_size_changes_cell_and_resizes_once` now asserts rows at 24 and that 40 clamps (no extra resize).
- Removed the leftover `let _ = out;` in `blink_on_repaints_only_while_focused`.

Covering test: `contrast_lifts_against_the_pane_fill` (light fill #777777 then dark fill #303030 without a theme change; the lifted text meets 3:1 on the fill each time).
- RED (before the fix): `cargo test -p twenty2nd contrast_lifts_against` -> FAILED (panicked at the 3:1 assert on the pane fill).
- GREEN: `cargo test -p twenty2nd terminal_view::` 69 passed; `cargo test -p twenty2nd-ui theme` ok.

Commands: `cargo fmt --all -- --check` clean; `cargo test -p twenty2nd` 642 passed, 3 ignored; clippy x3 (workspace all-targets, workspace, windows-msvc all-targets) "No issues found". `--workspace` and light run not repeated this round (per instruction).
