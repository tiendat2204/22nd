# Task G10 report: Glass, Dock icon, update check surfaces, notification facts

**Status:** DONE, gates green. Branch `gp-g10` in `/Users/admin/WebstormProjects/22nd-gp-g10` (base `ce4958f`). Not pushed, not merged.

Commits:
- `13f0999` app-gpui: Glass, Dock icon, update surfaces, notification facts (the brief's message, with the Co-Authored-By trailer)
- `b337bc5` Merge branch 'gpui-port' into gp-g10 (9475523: the G5a fix round and FW2)
  - One conflict, in `shell/pump.rs`: kept gpui-port's `with_mut` turn and appended `shell.sync_icon()` after it.
  - Adapted to the `SharedCore` newtype: the shell's three new core accesses use `with` / `with_mut`. No view update or entity read happens inside them.

## Main workspace (a move; egui unchanged)
- The 8 icon PNGs moved with `git mv` from `crates/app/assets/icon/variants/` to `crates/core/assets/icon/variants/`.
- `core::prefs::app_icon::png(v, px) -> &'static [u8]` is moved verbatim from egui's `app_icon.rs`. egui now re-exports it (`pub use …::{effective, png, …}`), and its body is otherwise unchanged.
- New core test: `every_variant_png_is_its_size`. It reads the PNG's IHDR (core has no image crate) and checks the 256 fallback.
- `scripts/icon/make-icon.sh`:
  - writes the variants into core (with `--out DIR`, into `DIR/variants`);
  - `--check` compares them against core's copies.
  - `make-icon.sh --check` exits 0.
- The bundle icons (`22nd.icns`, `22nd-256.png`, `.ico`) stay in `crates/app/assets/icon`. egui's `night_variant_matches_the_bundle_icon` still passes.

## app-gpui
- **`src/glass_mac.rs`** (new; spike 3's `mac` module, macOS only):
  - `add_effect_view(window, dark) -> bool`, `set_effect_appearance`, `remove_effect_view`.
  - The view is an NSVisualEffectView with material 7, blending 0, state 0 and autoresizing 18, placed `NSWindowBelow` relative to nil.
  - Views are kept in a thread-local `HashMap<window id, view>`, extending the spike's single slot.
  - `add_effect_view` returns false when there is no AppKit content view (this becomes `ApplyError::Unavailable`, which latches Glass off).
- **`src/glass.rs`** (new):
  - `MacVibrancy` (`Vibrancy<Surface = Window>`):
    - `apply` adds or updates the effect view, then sets `WindowBackgroundAppearance::Transparent`;
    - `clear` sets `Opaque`, then removes the view.
  - `Glass<V>` wraps core's `GlassSync`. `frame(surface, wanted, theme)` gates on `supported()` and returns whether another frame is needed: true while the sync is unsettled, false once idle.
  - `chrome_fill(theme, see_through)` gives `bg` at `glass_alpha`.
  - `contrast_pairs`: 7 text colours (fg, dim, faint, running, waiting, error, accent_text) over `glass_backdrop(theme, glass_alpha, m)` for every measured material, in both themes.
  - `Desktop` global: `vibrancy` factory and `icon` sink.
    - `production()` is AppKit; `inert()` sets nothing.
    - `Desktop::current` defaults to inert under the `test-support` feature, so no test window ever reaches AppKit. The release binary uses production.
- **`src/app_icon.rs`** (new):
  - `set_dock_icon(v)`: `NSData dataWithBytes:length:` → `NSImage initWithData:` → `NSApplication setApplicationIconImage:`, through raw `msg_send!`.
  - `DockIcon` / `NoIcon` sinks.
  - `tile_image(v)`: the 256 px PNG as a cached gpui `Image`.
- **Shell (`shell/mod.rs`, a separate block):**
  - Each render runs `sync_glass` (`glass_wanted() && supported()`), then `core.set_glass(see_through)`.
  - While unsettled it asks for the next frame with `cx.on_next_frame`.
  - On the first latched failure it defers `settings_window::refresh`, so an open Settings window hides the Glass row.
  - Under Glass:
    - the root div paints no bg;
    - the title row (`frame.tabbar`) gets a tinted band, the title cell and the sidebar get `chrome_fill`;
    - only `frame.main` is filled opaque (`window`), and the status line keeps its own `bg`;
    - tab bars and the title strip use `Recorder::chrome_bg(rect)`, the same rule as egui's `chrome_bg`: no fill outside main/status, so the band shows through.
  - In Classic, every fill is as before.
  - `ShellFrame.fills` records `sidebar`, `title-cell`, `title-row`, `main` and `status` for the tests.
  - The icon: `sync_icon` runs core's `IconSync` with `effective(app_icon, t().dark)`, in render and in each pump turn, so it changes even while nothing is drawn.
- **Other files:**
  - `sidebar.rs`: a `Sidebar::fill(Rgba)` builder; the default stays `SideColors.bg`.
  - `tab_bar.rs`: two fills now use `rec.chrome_bg`.
  - `stage.rs`: Root paints its `bg` only on the daemon gate, because the running shell covers the window itself. Classic looks the same.
  - `settings_window/pages/general.rs`: the app-icon tiles now draw the real PNGs. Auto shows Night's left half beside Paper's right half, as in egui. The neutral stand-ins are gone.
  - `palette.rs`: `pairs.extend(crate::glass::contrast_pairs(theme))`.
  - `lib.rs`: the mod lines are appended.
- **Unchanged, already correct from G5a:**
  - the launch update check (`start_update_check` per settings, the finished check saved by `tick`);
  - the gear badge from `sidebar_model`;
  - the popover's update row → `OpenGeneral`;
  - the pump passing `window.is_window_active()`.

  G10 adds the tests for these.
- **Cargo.toml:** a macOS-only `objc2 0.6`, `objc2-foundation 0.3.2` (NSString, NSGeometry) and `raw-window-handle 0.6`. All three were already in the lock; `Cargo.lock` gains only 3 dependency lines.

## Tests
- **In-file:**
  - `glass::tests`: `sync_applies_once_per_change` (fake `Vibrancy`, `Surface = ()`), `a_failure_latches_classic_and_settles`, `chrome_fill_is_bg_at_glass_alpha` (asserts 168 Dark / 140 Light), `glass_text_meets_4_5_over_alpha`.
  - `app_icon::tests`: `effective_icon_follows_scheme_for_auto`, `tile_images_are_the_256_pngs_made_once`.
- **`tests/glass.rs`** (Harness, with a fake Desktop and `FakeSource` or `NoSource`; never the network):
  - `sync_applies_once_per_change`, `glass_fills_only_sidebar_and_title`, `runtime_failure_hides_the_row`, `effective_icon_follows_scheme_for_auto`;
  - `auto_off_skips_launch_check` (plus a positive control: auto on gives one URL), `gear_badge_lights_for_update` (plus the saved `last_update_check`), `popover_update_row_opens_general`;
  - `focused_window_is_never_notified` (plus a control: inactive window, other worktree selected → one delivery).
- **Red step:** the gpui tests and the core test were written first and failed to compile (missing `glass` module, `fills`, `png`). The first green run caught one test bug: `Rgba` is stored premultiplied, so the comparison now uses `from_rgba_unmultiplied`.
- **GPUI Gate (after the merge):**
  - fmt is clean, `clippy --all-targets -D warnings` is clean, and both `tree` greps print nothing. `build --release` OK.
  - `cargo test`: **237 passed**, 0 failed.
- **Main Gate (after the merge):**
  - fmt is clean, and the three clippy runs (including Windows) are clean.
  - `cargo test --workspace --no-fail-fast`: 1811 passed, 1 failed, 8 ignored on the first run.
    - The failure was `term state::tests::header_names_the_alacritty_version_in_cargo_lock`, a known shared-target path artefact.
    - After the touch, a rerun of `-p twenty2nd-term` passed, which gives **1812 passed, 0 failed**.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed, 3 ignored.
  - `check-standalone`: ok. The core/design tree has no egui or gpui.

## Owner hand checks (not done by me)
1. **Glass over a white and a black desktop.** Run `scripts/run.sh` from `crates/app-gpui`, then switch Settings → Interface → Interface style between Classic and Glass several times.
   - Expected: no flash, panes unchanged, and the sidebar and title row blurred and tinted. Text should read on both desktops.
   - Also flip Dark / Light while Glass is on: the effect's appearance should follow.
2. **Dock icon.** Settings → General → App icon. Each tile shows its PNG and changes the Dock icon. With Auto, switching the scheme flips Night ↔ Paper.
3. **Update check.** With automatic checks on, a launch issues one request. I did not run it against the real network.

## Concerns
1. **The effect view may outlive its window.** It is removed by `clear` (Classic) but not when a Glass window closes. This only matters for the main window, whose close quits the app, so it does not leak in practice.
2. **The Dock icon follows the pick only once the shell runs.** During the daemon gate the Dock shows the bundle icon. egui sets `startup_variant` at window creation; gpui could do the same in `app.rs` if the owner wants it.
3. **The Desktop default depends on a feature.** `Desktop::current` falls back to inert under `test-support`, so tests never call AppKit. Any binary built with that feature would also have no Glass and no Dock icon; the shipping build does not enable it.
4. **Tests show the platform calls are made, not that they look right.** `glass_mac` / `set_dock_icon` are exercised only through fakes, so the AppKit side relies on the spike and the hand check.
5. **The title row's chrome is one band** (`frame.tabbar`) under bars without fills, which matches egui's window-wide tint. A bar inside the main column (strip mode, Below / Left / Right) keeps its opaque `bg`.
