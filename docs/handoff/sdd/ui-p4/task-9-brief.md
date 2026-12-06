### Task 9: Glass (only if Task 8 passed on at least one platform)

**Files:**
- Create: `crates/app/src/glass.rs`
- Modify:
  - `crates/app/Cargo.toml` (`window-vibrancy`, the spike's version, under `cfg(any(target_os = "macos", windows))`)
  - root `Cargo.toml` (remove the spike member; README stays)
  - `crates/app/src/settings.rs`
  - `crates/app/src/settings_window/interface.rs` (`glass_supported()` body → `crate::glass::supported()`; the Classic/Glass row becomes visible when it is true)
  - `crates/app/src/main.rs` (`with_transparent(glass::supported())`; `App::clear_color`; per-frame `GlassSync`)
  - `crates/ui/src/style.rs` (`pub fn set_glass(ctx: &egui::Context, theme: &Theme, on: bool)`)
  - `crates/app/src/workspace_view.rs` (opaque `t().window` fill behind the pane/group region when Glass is on)
- Test: `glass.rs` tests, `crates/app/src/visual_check.rs`

**Interfaces:**
- Consumes: the Task 8 README result; phase 3 `interface::glass_supported()`, `Settings`, `Prefs`, `PageCx`, `rows::segmented_row`, `interface.rs` `LABELS`.
- Produces:
  - `#[derive(Serialize, Deserialize, …, Default)] pub enum InterfaceStyle { #[default] Classic, Glass }`, serialised `"classic"`/`"glass"`. `Settings.interface_style: InterfaceStyle` and `Prefs.interface_style`. The row is `segmented_row("Interface style", sub "Glass: translucent sidebar and title bar", [Classic, Glass])`, drawn first in Interface card 1 only when `glass_supported()`. Its label is always in `LABELS`; phase 3's `every_drawn_label_is_searchable` already allows labels a platform does not draw.
  - `pub const PASSED_MACOS: bool` and `pub const PASSED_WINDOWS: bool`, copied from the README with a comment citing it. `pub fn supported() -> bool` = the platform's const `&& !FAILED.load()`, where `static FAILED: AtomicBool` is set when an apply call returns `Err` (a Windows 10 machine, say).
  - `pub const GLASS_TINT_ALPHA: u8 = 140`.
  - `pub fn clear_color(glass_on: bool, theme: &Theme) -> [f32; 4]` returns `[0.0; 4]` when on, else `theme.bg`.
  - `pub trait Vibrancy { fn apply(&mut self, frame: &eframe::Frame, dark: bool) -> Result<(), ()>; fn clear(&mut self, frame: &eframe::Frame); }` with the platform impl from the spike.
  - `pub struct GlassSync { applied: Option<(bool, bool)> }`; `fn sync(&mut self, frame, want: bool, dark: bool, v: &mut dyn Vibrancy)` calls apply/clear only on change.
  - Glass fills: `set_glass(.., true)` makes `panel_fill`/`window_fill` equal to `theme.bg` at `GLASS_TINT_ALPHA` (alpha 0 when "Tint with theme" is off). Panes and groups stay fully opaque.
  - Classic keeps today's look and shapes exactly.

- [ ] **Step 1: Write the failing tests.**
  - `glass_supported_matches_the_spike`: per-`cfg` consts.
  - `clear_color_opaque_in_classic`.
  - `sync_applies_once_per_change` (Review Focus 5): fake `Vibrancy`; 100 frames → 1 apply; a dark flip → re-apply; Classic → 1 clear.
  - `runtime_failure_hides_the_row`: the fake returns `Err` → `supported() == false` → Interface has no "Interface style" row.
  - `glass_fills_keep_panes_opaque`: in the rendered frame, the pane-region shapes have alpha 255 and the sidebar fill has alpha 140.
  - `classic_frame_unchanged`: the existing frame audit passes unchanged.
  - `interface_style_unknown_value_defaults_classic`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** all Global-Constraints commands. Expected: PASS.
- [ ] **Step 5: Commit** `interface: Glass style where the spike passed`.

