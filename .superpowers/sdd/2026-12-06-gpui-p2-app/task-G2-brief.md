### Task G2: terminal element: grid, colours, cursor, selection and find highlights, resize, scroll (L)

**Files:**
- Create: `crates/app-gpui/src/terminal/{mod.rs, view.rs, element.rs, paint.rs, metrics.rs}`
- Modify:
  - `crates/core/src/terminal/mod.rs` (add `blink_visible`)
  - `crates/ui/src/widgets.rs` (`blink_visible` re-exports core)
- Test: `paint.rs`, `metrics.rs` in-file; `crates/app-gpui/tests/terminal.rs`

**Interfaces:**
- Consumes:
  - C6: `terminal::{TerminalState, grid_size, cell_at, exit_message, PADDING_X}`, `terminal::colors::{TermLook, ContrastCache, Dim, screen_colors_with, cell_colors_in, match_tint, IMPROVED_CONTRAST}`, `terminal::glyphs::{Glyph, row_glyphs_with, cluster}`, `terminal::selection::{Anchored, row_span}`.
  - C7: `terminal::find::{FindBar, spans, Span}`.
  - C3: `prefs::settings::{CursorStyle, FONT_MIN, FONT_MAX}`.
  - `twenty2nd_client::Backend`, `twenty2nd_proto::SessionId`, `twenty2nd_term::{Screen, Size}`.
  - G1: `color`, `fonts::MONO`.
- Produces:
  - `twenty2nd_core::terminal::blink_visible(focused_for: Duration, period_ms: u64) -> bool`, moved verbatim.
  - `terminal::view::TerminalView` (entity):
    - `new(backend: Arc<dyn Backend>, id: SessionId, platform: Platform, cx) -> Self`;
    - `state(&self) -> &TerminalState`, `state_mut(&mut self) -> &mut TerminalState`;
    - `set_focused(&mut self, focused: bool, cx)`;
    - `set_pane(&mut self, surface: Rgba, level: f32, pad: f32)`, `set_look(&mut self, look: TermLook)`, `set_font_size(&mut self, pt: f32)`.
    - It owns no session logic. Until G5a, the view owns its `TerminalState`; G5a moves that state into `WorkspaceCore` (the C12a `terminals` map) and the view then reads and writes it through `core.terminal(id)` / `core.terminal_mut(id)`.
  - `terminal::element::TerminalElement::new(view: Entity<TerminalView>) -> Self`.
  - `terminal::metrics::CellMetrics { w: f32, h: f32, baseline: f32 }` and `measure_cell(window: &Window, font_size: f32) -> CellMetrics` (advance of `m`; line height from `FONT_TERM_LINE`).
  - `terminal::paint::RowPaint { bgs: Vec<(u16, u16, Rgba)>, runs: Vec<(u16, String, Rgba, bool /*bold*/, bool /*underline*/)>, wide: Vec<(u16, String, Rgba)> }`.
  - `terminal::paint::plan_rows(screen: &Screen, theme: &Theme, look: &TermLook, dim: Option<Dim>, selection: Option<&Anchored>, find: Option<&[Span]>, contrast: &mut ContrastCache) -> Vec<RowPaint>`: pure. It builds only on core's `row_glyphs_with` and `screen_colors_with`, with no colour maths of its own.
  - Painting order: backgrounds, selection, find matches (`match_tint`; the current match outlined over the selection), text, cursor (block / bar / underline; hollow when unfocused; blink by `blink_visible` with a timer only while focused and `cursor_blink` is on), and the IME preedit slot (filled in G3).
  - Resize: `session.resize` only when `grid_size(...)` changes (spike 1's rule).
  - Wheel: scrollback.
  - The parser wakeup goes to the view's `waker_for`.

- [ ] **Step 1: Write the failing tests:**
  - `plan_rows_merges_backgrounds_and_isolates_wide_cells`;
  - `plan_rows_hidden_cells_paint_nothing`;
  - `plan_rows_inverse_and_dim_follow_core` (dim applies to the foreground, not to the cursor or the selection);
  - `plan_rows_current_match_over_selection`;
  - `measure_cell_uses_m_advance`;
  - Harness: `resize_sent_once_per_change` (a 40-step × 3 px sweep → one resize per distinct column count), `font_size_changes_cell_and_resizes_once`, `missing_screen_draws_placeholder` (Review Focus 4), `exit_message_shown_on_exit`, `blink_off_requests_no_frames` and `blink_on_frames_only_while_focused` (`render_count` flat over 2 s when unfocused).
  - The moved `blink_visible` test, if any, moves with it.
- [ ] **Step 2: Run** `scripts/cargo.sh test terminal`. Expected: FAIL.
- [ ] **Step 3: Implement** from `spikes/gpui-terminal/src/{element.rs, view.rs}`. Replace the spike's `grid.rs` colour and run code with core calls. Bold uses Plex Mono Bold.
- [ ] **Step 4: Run** the tests (PASS), the GPUI Gate and the Main Gate (because of the `blink_visible` move). Check by hand with `scripts/run.sh --in-process`: `ls --color`, `top`, a 256-colour script, and `yes | head -n 200000` with no stall.
- [ ] **Step 5: Commit** `app-gpui: terminal element over core terminal state`.

