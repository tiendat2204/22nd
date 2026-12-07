### Task G10: Glass, Dock icon, update check surfaces, notification facts (M)

**Files:**
- Create: `crates/app-gpui/src/{glass.rs, glass_mac.rs, app_icon.rs}`
- Modify:
  - `crates/app-gpui/src/shell/{mod.rs, pump.rs}`
  - `crates/app-gpui/src/palette.rs` (Glass alpha)
  - `crates/core/src/prefs/app_icon.rs` (gains `png(v: Variant, px: u32) -> &'static [u8]`, moved with `crates/app/assets/icon/variants/*` → `crates/core/assets/icon/variants/`)
  - `crates/app/src/app_icon.rs` (re-export)
- Test: in-file; `crates/app-gpui/tests/glass.rs`

**Interfaces:**
- Consumes:
  - C11: `glass::{GlassSync, Vibrancy, ApplyError, supported, glass_dark, clear_color}`.
  - C2: `glass::{glass_alpha, GLASS_TINT_ALPHA}`.
  - C3: `prefs::app_icon::{AppIcon, Variant, effective}`, `prefs::settings::InterfaceStyle`, `prefs::update_check::*`.
  - C12b: `WorkspaceCore::{glass_wanted, set_glass, set_updates, start_update_check, save_finished_update_check}`.
  - C10: `notify::NotifyGlue` (window focus facts through the forwarder).
- Produces:
  - `glass_mac` (the `mac` module of `spikes/gpui-glass/src/main.rs`):
    - `add_effect_view(window: &Window, dark: bool)`, `set_effect_appearance(window: &Window, dark: bool)`, `remove_effect_view(window: &Window)`;
    - NSVisualEffectView material 7 (Sidebar), blending 0, state 0, autoresizing 18, placed below gpui's view;
    - views kept in a `thread_local` map keyed by window id (the spike's single slot is extended).
  - `glass::MacVibrancy`, implementing `Vibrancy` with `Surface = Window`. `apply` sets `WindowBackgroundAppearance::Transparent` and the effect view; `clear` sets `Opaque` and removes it.
  - The shell calls `GlassSync::sync` each render with `glass_wanted() && supported()`, and asks `on_next_frame` while it is not settled.
  - Under Glass, only the sidebar and title row are filled with the theme `bg` at `glass_alpha(theme)` (168 Dark / 140 Light). Panes and the main area stay opaque.
  - `app_icon::set_dock_icon(v: Variant)`: `NSImage initWithData:` from `prefs::app_icon::png(v, 512)`, then `NSApplication setApplicationIconImage:`, through raw `msg_send!`. It is called once per change of `effective(app_icon, scheme)`.
  - The update check starts at launch per settings. The gear badge and the popover's update row (→ `settings_window::open(Some(Page::General))`) come from core.
  - The pump passes `window.is_window_active()` as `window_focused`.

- [ ] **Step 1: Write the failing tests:**
  - `sync_applies_once_per_change` (a fake `Vibrancy`, `Surface = ()` as in C11, on `MacVibrancy`'s state);
  - `glass_fills_only_sidebar_and_title` (the shell's fills under Glass: sidebar and title alpha == `glass_alpha`, panes alpha 255);
  - `glass_text_meets_4_5_over_alpha` (add `contrast_pairs` over `glass_backdrop(theme, glass_alpha, material)`);
  - `runtime_failure_hides_the_row` (`mark_failed` → the Interface page's Glass row is hidden);
  - `effective_icon_follows_scheme_for_auto` (fake icon sink);
  - `auto_off_skips_launch_check`, `gear_badge_lights_for_update`, `popover_update_row_opens_general`;
  - `focused_window_is_never_notified` (window active plus the focused session → no delivery).
- [ ] **Step 2: Run** `scripts/cargo.sh test glass app_icon` and `cargo test -p twenty2nd-core app_icon`. Expected: FAIL.
- [ ] **Step 3: Implement.** Move the icon PNGs first, then run the Main Gate.
- [ ] **Step 4: Run** the tests (PASS), the GPUI Gate and the Main Gate. Hand check: toggle Glass from the Interface page over a white and a black desktop. There must be no flash, and the panes must not change.
- [ ] **Step 5: Commit** `app-gpui: Glass, Dock icon, update surfaces, notification facts`.

