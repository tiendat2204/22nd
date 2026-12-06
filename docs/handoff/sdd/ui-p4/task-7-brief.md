### Task 7: App icon variants

**Files:**
- Modify: `scripts/icon/make-icon.swift` (a `--variant night|paper|blue-violet|terminal` argument; `>` and `_` glyphs), `scripts/icon/make-icon.sh` (writes `crates/app/assets/icon/variants/<v>-256.png` and `<v>-512.png`; `--check` covers them)
- Create: `crates/app/assets/icon/variants/*.png` (8 files), `crates/app/src/app_icon.rs`
- Modify: `crates/app/Cargo.toml`, under `[target.'cfg(target_os = "macos")'.dependencies]`:
  - `objc2 = "0.6"`
  - `objc2-foundation = { version = "0.3", features = ["NSData"] }`
  - `objc2-app-kit = { version = "0.3", features = ["NSApplication", "NSImage", "NSResponder"] }`
- Modify: `crates/app/src/settings.rs`, `crates/app/src/settings_window/general.rs` ("App icon" section after the update card), `crates/app/src/main.rs` (`with_icon` at start; per-frame `IconSync`)
- Test: `app_icon.rs` tests

**Interfaces:**
- Consumes: phase 3 `Settings`, `Prefs`, `Settings::prefs`, `PageCx`, `rows::{section, card}`, `general.rs` `LABELS`; the resolved theme's `dark` flag (`t().dark`).
- Also produces: `Prefs.app_icon: AppIcon` (`Copy`); `general.rs` `LABELS` gains `"App icon"`. `IconSync` runs in `WorkspaceView::ui` after the theme apply, reading `self.prefs.app_icon`.
- Produces:
  - Variants (spec call 12: drawn from the "22" mark, colourways from mockup `#p-general`). The bundle `.icns`/`.ico` stays as is.
    - Night: today's icon, byte-identical.
    - Paper: bg `#fafafa`, lit dots `#0b0b0e`, unlit grid `#e4e4e7`, hatch/frame `#d4d4d8`, "nd" `#52525b`.
    - Blue-violet: body gradient 135° `#3b82f6`→`#8b5cf6`, lit `#ffffff`, unlit grid white 18 %, hatch/frame white 25 %, "nd" white 70 %.
    - Terminal: Night colours, `>_` lit in `#4ade80` in place of "22", no "nd".
  - `#[derive(Serialize, Deserialize, …, Default)] pub enum AppIcon { #[default] Auto, Night, Paper, BlueViolet, Terminal }`, serialised `"auto"`, `"night"`, `"paper"`, `"blue-violet"`, `"terminal"`. `Settings.app_icon: AppIcon`.
  - `pub enum Variant { Night, Paper, BlueViolet, Terminal }`; `pub fn effective(icon: AppIcon, dark: bool) -> Variant` (Auto → Night when dark, Paper when light).
  - `pub fn png(v: Variant, px: u32) -> &'static [u8]` (256 or 512, `include_bytes!`); `pub fn icon_data(v: Variant) -> egui::IconData` (512 on Mac, 256 on Windows; decoded on demand, not kept).
  - `pub trait IconSink { fn set(&mut self, ctx: &egui::Context, v: Variant); }`. `PlatformSink`:
    - Mac: `NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png(v, 512)))))`, skipped when `MainThreadMarker::new()` is `None`.
    - Windows: `ctx.send_viewport_cmd(ViewportCommand::Icon(Some(Arc::new(icon_data(v)))))`.
  - `pub struct IconSync { applied: Option<Variant> }`; `fn sync(&mut self, ctx, want: Variant, sink: &mut dyn IconSink)` calls `sink.set` only when `want != applied`. `main.rs` starts it with the startup variant passed to `with_icon` (Auto assumes dark at start).
  - The General section "App icon" shows an "Auto" tile (sub "Follows the colour scheme"), a separator, then Night, Paper, Blue-violet and Terminal tiles: 56 px previews from the 256 PNGs. Their textures are loaded only while the General page is visible. The chosen tile has a 2 px `accent` outline.

- [ ] **Step 1: Write the failing tests.**
  - `effective_follows_scheme_for_auto`.
  - `every_variant_png_decodes_at_both_sizes`: 256×256 and 512×512.
  - `night_variant_matches_the_bundle_icon`: `png(Night, 256) == include_bytes!("../assets/icon/22nd-256.png")`.
  - `sync_applies_once_per_change` (Review Focus 5): a fake sink sees 100 frames at the same variant → 1 call; an Auto dark→light flip → 2.
  - `app_icon_serde_names_and_unknown_value`: `"sparkle"` → `Auto`, other fields kept.
  - `general_icon_tile_selects_variant`.
- [ ] **Step 2: Run** `scripts/icon/make-icon.sh` and commit the PNGs. Then `scripts/icon/make-icon.sh --check` must exit 0, and `cargo test -p twenty2nd app_icon::` must FAIL.
- [ ] **Step 3: Implement.** Check with `git diff Cargo.lock` that no new `[[package]]` was added.
- [ ] **Step 4: Run** `cargo test --workspace` and Windows clippy. Expected: PASS.
- [ ] **Step 5: Commit** `app icon: Night, Paper, Blue-violet, Terminal variants applied at runtime`.

