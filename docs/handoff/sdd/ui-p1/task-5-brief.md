### Task 5: Icons and logos

**Files:**
- Modify: `crates/ui/src/icons.rs`, `crates/ui/assets/fonts/lucide-22nd.ttf`, `crates/ui/tests/icons.rs`, `crates/ui/build.rs`, `crates/ui/Cargo.toml` (`[build-dependencies] resvg = "<latest 0.x>"`)
- Create: `crates/ui/assets/logos/claude.svg`, `crates/ui/assets/logos/openai.svg`, `crates/ui/assets/logos/openai-dark.svg` (copied from `docs/design/ui-refresh/`), `crates/ui/src/logos.rs`
- Test: `crates/ui/tests/icons.rs`, `crates/ui/tests/logos.rs`

**Interfaces:**
- Produces:
  - New `Icon` variants: `Settings = "settings"`, `PanelLeft = "panel-left"`, `Maximize2 = "maximize-2"`, `Minimize2 = "minimize-2"`, `ChevronsUpDown = "chevrons-up-down"`, `Terminal = "terminal"`, `Eye = "eye"`, `Command = "command"` (code points from `lucide-static@1.73.0` `font/codepoints.json`; re-subset per the header comment in `icons.rs` with fonttools, which is installed).
  - `pub enum Logo { Claude, OpenAi }`; `pub fn texture(ctx: &egui::Context, logo: Logo, px: u32) -> egui::TextureHandle` (px ∈ {16, 32, 48}; cached in `ctx` memory; `OpenAi` picks the white or black file from `theme::t().dark`).
  - `build.rs` rasterises each SVG at 16/32/48 px with `resvg` into `$OUT_DIR/logos.rs` as `static` RGBA byte arrays.

- [ ] **Step 1: Write the failing tests** `icons_font_holds_the_table` (existing; it fails once the new variants are added before the font) and `logos_are_square_and_have_transparent_corners` (each raster is `px*px*4` bytes and pixel (0,0) has alpha 0).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui` — FAIL.
- [ ] **Step 3: Implement** the subset, `build.rs` raster and `logos.rs`.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-ui` and the Windows clippy — PASS.
- [ ] **Step 5: Commit** `ui: settings/panel/maximize icons; Claude and OpenAI logos rasterised at build`.

