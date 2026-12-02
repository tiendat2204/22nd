### Task 4: Terminal widget in egui (`twenty2nd`)

**Files:**
- Create: `crates/app/src/terminal_view.rs`, `crates/app/src/theme.rs`, `crates/app/assets/fonts/IBMPlexMono-Regular.ttf`, `crates/app/assets/fonts/IBMPlexMono-Bold.ttf`, `crates/app/assets/fonts/OFL.txt`
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `Session`, `Screen`, `Size`, `Cell` from Task 2; `encode_*`, `Key`, `Mods` from Task 3.
- Produces: `pub fn grid_size(available: egui::Vec2, cell: egui::Vec2) -> Size` (floor, min 2x1); `pub struct TerminalView { session: Session, last_size: Size }` with `fn ui(&mut self, ui: &mut egui::Ui)`; `theme.rs` constants `BG`, `FG`, `DIM`, `FAINT`, `SURFACE` with the Global Constraints values; `pub fn install_fonts(ctx: &egui::Context)` registering Plex Mono as the monospace family.

- [ ] **Step 1: Write failing tests** for `grid_size` in `terminal_view.rs`: `(800,480)` with cell `(8,16)` → `Size{cols:100, rows:30}`; `(803,479)` → `100x29`; `(5,5)` → `2x1`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd`
- [ ] **Step 3: Implement.** Download IBM Plex Mono Regular/Bold TTF and OFL.txt from the IBM/plex GitHub release. Measure cell size from the font. Each frame: compute `grid_size`, call `session.resize` only when it changed; paint background runs per row, then glyphs, then a block cursor (filled `FG` rect, glyph under it drawn in `BG`); honour `inverse`, `bold`, `wide`. Map egui `Event::Key` → `encode_key`, `Event::Text` and `Event::Ime(ImeEvent::Commit)` → `encode_text`, `Event::Paste` → `encode_paste`, Cmd+C/Cmd+V left to egui defaults. Mouse wheel → `session.scroll`. `session.set_wakeup` calls `ctx.request_repaint()`. Request IME with `ctx.output_mut(|o| o.ime = ...)` at the cursor rect so the macOS candidate window sits at the cursor.
- [ ] **Step 4: Run tests, expect PASS;** `cargo clippy -- -D warnings` clean.
- [ ] **Step 5: Commit** `feat(app): egui terminal view with Plex Mono and portfolio palette`

