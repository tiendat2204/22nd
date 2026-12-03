# M4 Track T0 + S report (`twenty2nd-ui`)

Status: DONE. Worktree `/Users/admin/WebstormProjects/22nd-m4-ui`, branch `m4-ui`, not pushed, not merged to `m4` (the plan's "merge to m4" step for T0.1 is left to the coordinator).

## Commits (on m4-ui, in order)

| Commit | Task |
|---|---|
| `9f3f58a` feat(ui): design tokens crate from the M4 mockups | T0.1 |
| `49d88b4` feat(ui): Doto Black and Plex Mono SemiBold with OFL licences | S1 |
| `f997951` feat(ui): square egui style from tokens | S2 |
| `9ded962` feat(ui): pixel-snapped rules, hatch and plus marks | S3 |
| `ae86bfe` feat(ui): prompt segments, chips, frameless controls, band dialog, shape audit | S4 |

Each task: tests written first and run RED (compile failure or `todo!()` stubs), then GREEN; `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` (clean) and `cargo test --workspace` before every commit.

## Tests

`cargo test --workspace`: 139 passed, 0 failed. `twenty2nd-ui`: 51 tests.
- lib (28): tokens_schema 9 (the plan's 9), paint 10 (the plan's 10), audit 9 (plan's 8 + `hatch_passes`).
- `tests/fonts.rs` 6, `tests/style.rs` 6, `tests/widgets.rs` 11 (plan's list + `focused_button_shows_plus_marks`, `focused_field_blinks_and_repaints_for_blink_only`, `block_cursor_is_one_cell`, `band_dialog_passes_audit`).

## Files

- Root `Cargo.toml` (members += `crates/ui`), `crates/app/Cargo.toml` (+`twenty2nd-ui = { path = "../ui" }`), `Cargo.lock` (new workspace member only; no new external crate).
- `crates/ui/{Cargo.toml,build.rs}`, `crates/ui/src/{lib,tokens_schema,fonts,style,paint,widgets,audit}.rs`, `crates/ui/assets/design.tokens`, `crates/ui/assets/fonts/{Doto-Black.ttf,IBMPlexMono-SemiBold.ttf,OFL-Doto.txt,OFL-IBMPlexMono.txt}`, `crates/ui/tests/{fonts,style,widgets}.rs`.

## Deviations and notes

1. `Seg::text` is `Cow<'a, str>`, not `&'a str`: `prompt_segs` must return `" api-server"` / `" claude"` (leading space joined to the borrowed input), which needs an owned string. Callers building segs from borrowed text use `Seg { text: "x".into(), color }`. `Seg` is `Clone`, not `Copy`.
2. Doto is cut with `wght=900 ROND=drop` (the plan's command only pinned `wght`, which leaves a partial variable font with a ROND axis). ROND is pinned at its default 0, so the result is a true static Black (no `fvar`/`gvar`), 137.6 KB.
3. `hatch.pitch` has schema range `1..=2000` (not `0..`), so a zero pitch cannot loop forever; all other sizes `0..=2000`, trackings `0..=10`.
4. `IBMPlexMono-SemiBold.ttf` from `IBM/plex` master `packages/plex-mono/fonts/complete/ttf/`; `OFL-IBMPlexMono.txt` is `LICENSE.txt` from the same repo (byte-identical to the existing `crates/app/assets/fonts/OFL.txt`). Upstream sha256s are in the header of `fonts.rs`.
5. `idle_field_does_not_repaint` skips the first two passes: egui always requests a repaint on a new context's first two passes (a plain `Context` with an empty UI does the same). From pass 3 on the delay is `Duration::MAX`.
6. Field block cursor: egui's own line cursor is suppressed (stroke NONE in the field's scope) and the block cursor is painted from `TextEditOutput` (cursor cell = glyph width of the char under it, or a space at the end; the char is redrawn in `BG`). It shows and repaints only while the field has focus **and** the viewport is focused (like egui's own cursor). Typing restarts the blink phase.
7. `band_dialog`: the scrim is `COLOR_BG` at ~88 % alpha (`SCRIM`, a filled rect, no stroke) under the hatch, so the app stays faintly visible; drawn in an `Order::Foreground` `Area` that swallows clicks behind the band. The band sizes to the content height measured on the previous pass (stored in egui temp data; first pass assumes 96 px and calls `request_discard` when the measured height differs, so no visible jump). The title chip uses `fonts::strong(FONT_STATUS_SIZE)`. Returns the band's `Response` (`Sense::click`); closing (Esc, buttons) is the caller's job.
8. `chip` height is `max(text height, LAYOUT_STATUS_HEIGHT)` (24) so it fills the status line row; horizontal pad `LAYOUT_STATUS_PAD`.
9. `style::apply` installs the style for both the dark and light themes (`all_styles_mut`), so a system theme switch keeps it.
10. Widget `bg_stroke` is zero in every state, which also makes egui's built-in `ui.separator()` invisible: draw rules with `paint::hline`/`vline`.
11. Non-deprecated egui 0.38 APIs used (`Id::unique`, `egui::Role`); headless tests must `textures_delta.clear()` on every `FullOutput` (egui debug-asserts otherwise).

## Contract summary (for the restyle track R)

Crate `twenty2nd-ui` (`twenty2nd_ui`), depends on `egui = "0.38"` only. The app already has it as a dependency.

### `twenty2nd_ui::tokens` (generated from `crates/ui/assets/design.tokens`)
Key `a.b_c` → `pub const A_B_C`. Colours are `egui::Color32` (premultiplied), numbers `f32`:
`COLOR_BG, COLOR_FG, COLOR_DIM, COLOR_FAINT, COLOR_SURFACE, COLOR_RULE, COLOR_RULE_SOFT, COLOR_SELECTED, COLOR_HATCH, COLOR_RUNNING, COLOR_WAITING, COLOR_DESTRUCTIVE`;
`FONT_BODY_SIZE, FONT_BODY_LINE, FONT_TERM_SIZE, FONT_TERM_LINE, FONT_SIDE_SIZE, FONT_SIDE_LINE, FONT_CAP_SIZE, FONT_CAP_TRACKING, FONT_STATE_SIZE, FONT_STATE_TRACKING, FONT_STATUS_SIZE, FONT_TITLE_SIZE, FONT_SIDE_TITLE_SIZE, FONT_SIDE_TITLE_TRACKING`;
`HATCH_PITCH, MARK_ARM, MARK_STROKE`;
`LAYOUT_SIDEBAR_WIDTH, LAYOUT_TITLE_HEIGHT, LAYOUT_STATUS_HEIGHT, LAYOUT_TAB_PAD, LAYOUT_PANE_HEADER_HEIGHT, LAYOUT_PANE_PAD_X, LAYOUT_PANE_PAD_Y, LAYOUT_INFO_WIDTH, LAYOUT_INFO_MIN_PANE_WIDTH, LAYOUT_SIDE_PAD, LAYOUT_SIDE_HEAD_HEIGHT, LAYOUT_SIDE_COLS_HEIGHT, LAYOUT_SIDE_REPO_HEIGHT, LAYOUT_SIDE_ROW_HEIGHT, LAYOUT_SIDE_ROW_INDENT, LAYOUT_SIDE_DELTA_WIDTH, LAYOUT_SIDE_AGENT_WIDTH, LAYOUT_SIDE_SQUARE, LAYOUT_SIDE_SELECT_BAR, LAYOUT_SIDE_FOOT_ROW_HEIGHT, LAYOUT_STATUS_PAD`; `CURSOR_BLINK_MS`.
(`theme.rs` aliases for R1: `BG=COLOR_BG, FG=COLOR_FG, DIM=COLOR_DIM, FAINT=COLOR_FAINT, SURFACE=COLOR_SURFACE, HAIRLINE=COLOR_RULE, GREEN=COLOR_RUNNING, YELLOW=COLOR_WAITING`.)

`twenty2nd_ui::tokens_schema` (std only): `Kind`, `SCHEMA`, `Value`, `TokenError` (+`Display`, `Error`), `parse`, `const_name`, `emit_rust`.

### `twenty2nd_ui::fonts`
- `DOTO = "doto"`, `SEMIBOLD = "plex-semibold"` (font-data names and `FontFamily::Name` families).
- `with_ui_fonts(defs: FontDefinitions) -> FontDefinitions`: adds both, each family = `[own font, ..defs' current Monospace chain]`. **Call it after the app has built its Monospace chain** (Plex Regular + Menlo + Apple Symbols + defaults), i.e. R1's `install_fonts` builds `fonts` as today, then `ctx.set_fonts(with_ui_fonts(fonts))`.
- `FontId` helpers: `title()` (Doto 18), `side_title()` (Doto 26), `body()` 12.5, `term()` 12.5, `side()` 12, `cap()` 10, `state()` 10, `status()` 12 (Monospace), `strong(size)` (SemiBold).
- `tracked(text, font, color, tracking) -> LayoutJob` (sets `extra_letter_spacing`; no case change), `cap_text(&str) -> String` (uppercase). E.g. `tracked(&cap_text("worktrees"), side_title(), COLOR_FG, FONT_SIDE_TITLE_TRACKING)`.

### `twenty2nd_ui::style`
`visuals() -> Visuals`, `style(base: Style) -> Style`, `apply(&Context)` (both themes). Square, no shadows, no widget strokes, BG fills, hover/active SURFACE, text styles Body/Button/Monospace = `body()`, Heading = `strong(12.5)`, Small = `cap()`, `item_spacing (8,6)`, `button_padding (8,4)`, `animation_time 0`.

### `twenty2nd_ui::paint`
`hair_px(ppp)`, `hair_width(ppp)`, `snap(v, ppp)`, `hline(&Painter, y, Rangef, Color32)`, `vline(&Painter, x, Rangef, Color32)`, `hatch_segments(Rect, pitch) -> Vec<[Pos2;2]>`, `hatch(&Painter, Rect)` (window-anchored, `COLOR_HATCH`, `HATCH_PITCH`), `mark_segments(center, arm)`, `plus_mark(&Painter, center, color)` (MARK_ARM, snapped), `corner_marks(&Painter, Rect, color)`. All use `painter.pixels_per_point()`.

### `twenty2nd_ui::widgets`
- `Seg<'a> { text: Cow<'a, str>, color: Color32 }`; `segs(ui, &[Seg], FontId) -> Response` (one line, `…` at available width).
- `prompt_segs(dir, branch: Option<&str>, dirty, cmd) -> Vec<Seg>`.
- `chip(ui, text, FontId) -> Response` (inverted; pass `fonts::strong(FONT_STATUS_SIZE)` for the `[22nd]` session chip).
- `text_button(ui, label)`, `danger_button(ui, label)` -> `Response` (Sense::click, focusable, `+` focus marks).
- `field(ui, &mut String, hint) -> Response` (frameless `TextEdit::singleline`, default width `spacing.text_edit_width`; wrap in `ui.add_sized`/a sized scope for other widths; hairline underline `COLOR_RULE`).
- `block_cursor_rect(origin, cell)`, `blink_visible(focused_for, period_ms)`, `focus_marks(&Ui, &Response)`.
- `band_layout(screen, content_height) -> (band, content)`, `band_dialog(ui, title, add) -> Response` (call each frame while open, e.g. from the central panel; M2 D6 dialogs and M3's account popup).

### `twenty2nd_ui::audit`
`Violation { RoundedRect(Rect), Shadow(Rect), Circle(Pos2), OutlineBox(Rect), Dashed }`, `audit(&[ClippedShape]) -> Vec<Violation>`, `assert_portfolio_shapes(&[ClippedShape])`. Use on `FullOutput.shapes` from `Context::run_ui` for R5's `whole_app_audit_at_scales` (note: the sidebar status squares are filled rects and pass; any `Shape::Circle` fails, so status dots must stay `●`/`○` glyphs).
