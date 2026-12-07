### Task C6: `core::terminal`: per-session state, selection, colour resolution, run batching (M-L)

**Files:**
- Create: `crates/core/src/terminal/{colors.rs, glyphs.rs, selection.rs, state.rs}`
- Modify: `crates/core/Cargo.toml` (`unicode-normalization`); `crates/app/src/selection.rs` (re-export); `crates/app/src/terminal_view.rs` (keeps `TerminalView::ui`, `track_selection`, `handle_input`, `close_find`, `follow_selection`, `Renderer`; owns a `TerminalState`; converts `Rgba` → `Color32` once per colour at paint)
- Test: `selection.rs` 15 tests; the `terminal_view.rs` tests for `grid_size`, `cell_at`, `exit_message`, the colour helpers, `row_glyphs`, `cluster` and `ContrastCache`

**Interfaces:**
- Consumes: C2 `design::theme::{Theme, Rgb8, contrast, dim_toward, lift_contrast}`, `tokens::{LAYOUT_PANE_PAD, FONT_TERM_LINE, FONT_TERM_SIZE}`; C3 `prefs::settings::{CursorStyle, FONT_MIN, FONT_MAX}`; C5 `commands::Platform`, `input::Modifiers`.
- Produces `twenty2nd_core::terminal::selection`: everything in `app/src/selection.rs` (`Point`, `Anchored`, `row_span`, …).
- Produces `twenty2nd_core::terminal::colors`: `TermLook`, `ContrastCache` (`pub fn lift(&mut self, &Theme, Rgba, Rgba) -> Rgba`), `IMPROVED_CONTRAST = 3.0`, `CONTRAST_CACHE_MAX = 4096`, `Dim { pub level: f32, pub surface: Rgba }`, and `color`, `screen_colors`, `screen_colors_with`, `cell_colors_in`, `blended`, `match_tint` (`theme.waiting.gamma_multiply(0.3)`), `composite`, `readable_on`, all `pub` on `Rgba`.
- Produces `twenty2nd_core::terminal::glyphs`: `Glyph`, `Marks`, `is_simple`, `cluster(&Cell) -> String` (NFC as today), `row_glyphs`, `row_glyphs_with`.
- Produces `twenty2nd_core::terminal`:
  - `grid_size(available: geom::Vec2, cell: geom::Vec2) -> term::Size`, `cell_at(pos, origin: Pos2, cell: Vec2, size) -> Point`, `exit_message`, `PADDING_X`.
  - `pub struct TerminalState` holding today's `TerminalView` fields minus egui ones: `id`, `last_size`, `preedit`, `scroll_acc`, `selection`, `bar_pressed`, `platform`, `held: Modifiers`, `surface: Option<Rgba>`, `text_level`, `pad`, `look`, `contrast`, `blink_since`.
  - Today's accessors move with it: `new(id)`, `set_look`, `set_pane(surface: Rgba, level, pad)`, `last_size`, `text_level`, `set_platform`, `bar_pressed`, `session`.
  - `find: Option<FindBar>` stays in the app's `TerminalView` during C6. C7 moves it into `TerminalState` as `find: Option<core::terminal::find::FindBar>`, with `find()`/`find_mut()` accessors.

- [ ] **Step 1:** Move the tests (failing). New: `terminal_state_defaults_match_view` (a new state has `last_size None`, `text_level 1.0`, `selection None`, the default `TermLook`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core terminal::`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd terminal_view` (the frame tests are unchanged and pass), then the Gate.
- [ ] **Step 5: Commit** `core: terminal state, selection, colours and glyph runs`.

