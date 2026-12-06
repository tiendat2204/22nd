### Task 6: Terminal preferences applied

**Files:**
- Modify: `crates/app/src/terminal_view.rs` (font size, contrast, cursor), `crates/ui/src/theme.rs` (`lift_contrast`), `crates/app/src/workspace_view.rs` (`panes`: one `set_look` call)
- Test: `terminal_view.rs` tests, `crates/ui/src/theme.rs` tests

**Interfaces:**
- Consumes: Task 2 `Prefs { font_size, improve_contrast, cursor_style, cursor_blink }`; existing `twenty2nd_ui::widgets::blink_visible`, `tokens::CURSOR_BLINK_MS` (500).
- Produces:
  - `twenty2nd_ui::theme::lift_contrast(fg: Color32, bg: Color32, min: f32) -> Color32` — `fg` unchanged when `contrast(fg, bg) >= min`; else `fg` mixed toward white (bg luminance < 0.5) or black until the contrast first reaches `min` (binary search, 8 steps); hue kept as far as the mix allows.
  - `pub struct TermLook { pub font_size: f32, pub improve_contrast: bool, pub cursor: CursorStyle, pub blink: bool }`; `TerminalView::set_look(&mut self, look: TermLook)`. Row height `(font_size * FONT_TERM_LINE / FONT_TERM_SIZE).round()` (14 → 22); a size change resizes the grid through the existing `last_size` path.
  - Improve contrast (spec §1, call 7): in `screen_colors`, before inactive dimming, for cells not `hidden`: `fg = lift_contrast(fg, bg_under, 3.0)`, cached per `(fg, bg)` in a `ContrastCache` field (cleared when `t().name` changes, cleared at 4096 entries); off → today's path, Dark keeps its fast path.
  - Cursor: Block = today; Bar = 2 px wide at the cell's left; Underline = 2 px tall at the cell's bottom; focused + window focused → `t().term_fg`, otherwise `t().faint` (Block keeps the unfocused `surface` plate). Blink only when on, the pane focused and the window focused: hidden phase per `blink_visible(since_last_input, 500)`, `request_repaint_after` the next flip; any key or paste restarts the visible phase.

- [ ] **Step 1: Write the failing tests** `lift_contrast_reaches_three_to_one` (grey `#555555` on `#16181d` → ≥ 3.0 and lighter; on white → darker; already-readable pair unchanged), `contrast_is_cached_per_pair` (cache length 1 after a screen of one style), `improve_contrast_off_keeps_program_colours`, `hidden_cells_stay_hidden_with_contrast_on`, `font_size_changes_cell_and_resizes_once` (14 → 16: one resize call; 24 stays; Review Focus 4), `bar_and_underline_cursor_shapes`, `blink_off_requests_no_repaint`, `blink_on_repaints_only_while_focused` (window unfocused → no repaint), `typing_restarts_blink_phase`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd terminal_view::` and `cargo test -p twenty2nd-ui theme` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `terminal: font size, improved contrast, cursor style and blink from settings`.

