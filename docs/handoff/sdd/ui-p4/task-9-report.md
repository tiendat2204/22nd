# Task 9 report: Glass (macOS only)

Status: DONE_WITH_CONCERNS (concerns below are deviations/limits, not open failures)
Branch `ui-p4-t9` (worktree `/Users/admin/WebstormProjects/22nd-p4-t9`), base f473644 (the brief named cfd6e0c; the
worktree HEAD was f473644 "settings: Themes page…", which includes tasks 1–8 and `glass_supported()`), commit
**d88c5b4** `interface: Glass style where the spike passed`. Not pushed or merged.

## What shipped

- `crates/app/src/glass.rs` (new): `PASSED_MACOS = true`, `PASSED_WINDOWS = false` (cited from
  `spikes/glass/README.md` "Result"); `supported()` = platform const `&& !FAILED`; `GLASS_TINT_ALPHA = 140`
  (re-exported from `twenty2nd_ui::style`, which applies it); `clear_color(on, theme)`; `glass_dark(theme)`;
  `trait Vibrancy { apply, clear, surface_changed (default false) }`; `GlassSync { applied: Option<(bool,bool)>,
  see_through }` with `sync(..) -> bool` (another frame needed) and `settled(want, dark)`; `PlatformVibrancy`
  (macOS vibrancy, Windows Mica, else Err); `watch_surfaces(&mut NativeOptions)`.
- `Settings.interface_style: InterfaceStyle { #[default] Classic, Glass }` ("classic"/"glass", tolerant load, after
  phase-3 fields and before `extra`); `Prefs.interface_style` and `Prefs.tint_with_theme`.
- Interface page: "Interface style" `segmented_row` (sub "Glass: translucent sidebar and title bar", Classic/Glass),
  first in card 1, only when `glass_supported()` (= `crate::glass::supported()`). Label first in `LABELS`.
- `twenty2nd_ui::style::{GLASS_TINT_ALPHA, set_glass(ctx, theme, on), set_glass_tint(ctx, theme, on, tint)}`:
  `panel_fill` = `bg` at 140 (0 with "Tint with theme" off), back to `bg` when off; keyed, restyles only on change.
- `main.rs`: `with_transparent(glass::supported())`, `App::clear_color` → `glass::clear_color(see_through, t())`,
  per-frame `GlassSync` in `App::ui` (Running stage) before `view.ui`, plus a `settled` check after it.
- View: `set_glass`/`glass_wanted`; under Glass a window-wide tint behind the chrome, opaque `bg` status line,
  `groups_ui` fills only the pane region (`main`) with opaque `t().window` (Classic: the whole column, unchanged).
  New `chrome::chrome_bg(ctx, rect)` / `set_glass_opaque`: the chrome's own opaque `bg` fills (sidebar, title cell,
  tab bars, title strips) draw nothing under Glass unless they sit inside the opaque regions (pane region, status),
  so a tab bar inside the pane region stays `bg`. Classic returns `t().bg` → identical shapes.
- Root `Cargo.toml`: `spikes/glass` member removed (README and sources stay). `crates/app/Cargo.toml`:
  `window-vibrancy = "0.8.1"` under `cfg(any(target_os = "macos", windows))`; macOS `raw-window-handle = "0.6"`
  (already in the lock, as the spike/R8); `objc2-foundation` gains feature `NSString` (no new package).
  `git diff Cargo.lock` (vs base): no new `[[package]]`; `twenty2nd` gains `raw-window-handle`, `window-vibrancy`
  deps; `twenty2nd-glass-spike` package removed; eframe's `glow` dep line dropped (only the spike enabled it).

## TDD evidence

RED 1 (compile, tests written first): 15 errors — no `InterfaceStyle`/`interface_style`, no `surface_changed`,
`settled`, `reset_failed`, `appearance_name`, `glass_dark`, `twenty2nd_ui::style::GLASS_TINT_ALPHA`.
RED 2 (stubs compiled, bodies empty): `cargo test -p twenty2nd -- glass interface_style classic_frame_unchanged
every_label…` → 8 failed / 6 passed: `glass_supported_matches_the_spike`, `clear_color_opaque_in_classic`
(`[0.043,0.043,0.055,1.0] != [0;4]`), `sync_applies_once_per_change`, `surface_change_reapplies`,
`effect_appearance_follows_app_scheme`, `glass_row_where_supported` (`LABELS.contains("Interface style")`),
`interface_style_unknown_value_defaults_classic` (`Classic != Glass`), `glass_fills_keep_panes_opaque` ("the tinted
fill behind the sidebar"). `classic_frame_unchanged` passed throughout (it guards today's frame).
GREEN: all 14 targeted tests pass; full suites below.

Tests (brief names plus extras): `glass_supported_matches_the_spike`, `clear_color_opaque_in_classic`,
`sync_applies_once_per_change` (100 frames → 1 apply; dark flip → 1 re-apply; Classic → opaque frame first, then 1
clear; Classic from start → nothing), `surface_change_reapplies` (extra), `runtime_failure_hides_the_row`,
`effect_appearance_follows_app_scheme` (extra), `glass_fills_keep_panes_opaque` (sidebar fill alpha 140, title row
tinted, no opaque fill over sidebar/title cell/tab row, every Rect/Path fill in the pane region alpha 255, opaque
`window` fill under it, frame audit passes), `classic_frame_unchanged` (no 140-alpha fill, window fill over the
whole column, audit at 1×/1.5×/2×), `interface_style_unknown_value_defaults_classic`, `glass_row_where_supported`
(replaces phase 3's `glass_row_absent`), ui `style::glass_fills`. `every_label_is_drawn_and_searchable` and
`every_drawn_label_is_searchable` now skip "Interface style" only where `glass_supported()` is false (the phase-3
test did not in fact allow undrawn labels; on Windows it would have failed).

## Carry-overs

1. **Metal layer under the blur.** `apply` finds window-vibrancy's effect view by its tag (91376254, the crate's
   private `NS_VIEW_TAG_BLUR_VIEW`), creates it only if absent, then raises every `CAMetalLayer` sublayer of winit's
   content view (`zPosition = 1`). Re-raise on surface recreation: `watch_surfaces` wraps eframe's
   `wgpu_options.on_surface_status` and counts `RecreateSurface` actions; `PlatformVibrancy::surface_changed`
   reports a change when that count or the content-view pointer (viewport/window recreated) differs, and once more
   on the following frame (egui-wgpu recreates the surface in the paint *after* the frame that noticed the loss), so
   `GlassSync` re-applies (idempotent: appearance + raise; a new window gets a new effect view). Reconfigure keeps the
   same layer, so it needs nothing. Per frame this reads two numbers only; no ObjC message unless changed.
   Limit: after a surface loss one frame can still show blur-only before the re-raise lands (no hook after paint).
2. **Two-frame toggle.** `GlassSync`: on = apply effect (frame 1), transparent clear (frame 2); off = opaque clear
   (frame 1), clear effect (frame 2). The view draws Glass fills from `see_through`, which is the clear colour that
   frame gets. Tested in `sync_applies_once_per_change`.
3. **Appearance follows the app's scheme.** The effect view gets `NSAppearance appearanceNamed:` DarkAqua/Aqua from
   `glass_dark(t())` (the resolved theme: saved scheme, `TWENTY2ND_SCHEME`, Auto's system theme). A dark flip
   re-applies (appearance only) once. Mapping tested (`effect_appearance_follows_app_scheme`). Verified live: system
   appearance Dark, app scheme Light → light sidebar (screenshot `t9-gl.png`); scheme Dark → dark material
   (`t9-gd.png`). Windows Mica gets `apply_mica(frame, Some(dark))` likewise.
4. **Windows.** `PASSED_WINDOWS = false` → `supported()` false → no row, `with_transparent(false)`, nothing changes.
   The Windows impl (gated off) is Mica only; an `Err` (Windows 10) → Classic, per spec P6 / ruling R9 (no Acrylic).
   Comment notes the DX12 swapchain alpha-mode need from the README if it is ever turned on. Windows clippy clean.
5. **Fail closed.** No AppKit handle, `apply_vibrancy` Err, no effect view, no `NSAppearance`, or zero Metal layers
   raised → effect cleared, `Err` → `mark_failed()`: opaque at once, `supported()` false for the run (row hidden,
   sync treats want as false so it never retries per frame). `FAILED` is a static `AtomicBool`; in `cfg(test)` a
   thread-local so parallel tests don't hide each other's row.

## Live smoke check (macOS, debug build, temp `TWENTY2ND_HOME=/tmp/t9h`)

Found and fixed a real gap the brief's file list missed: the sidebar, title cell, tab bars and title strips paint
their own opaque `t().bg`, so the first run showed no blur at all (Glass pixels == Classic). Fixed with
`chrome::chrome_bg`; the Glass test now asserts nothing opaque covers the sidebar/title row. After the fix: sidebar
and title row tinted over the material, pane pixels identical to Classic (sampled), status line opaque. Screenshots
(scratch, not committed): `/private/tmp/claude-501/-Users-admin-WebstormProjects-22nd/0ae970be-1151-467b-94e0-643ca567d600/scratchpad/t9-gd.png`,
`…/t9-gl.png`. Live toggling via the Settings row was not driven by hand (covered by the sync tests and the spike).
No RAM/CPU measured: the brief has no measurement step; another agent was measuring (Task 10 re-measures).
No release build made.

## Global constraints

- `cargo fmt --all -- --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean
- `cargo test --workspace --no-fail-fast`: first run hit the known worktree "spawn …: NotFound" / "Cargo.lock:
  NotFound" pattern (daemon/term integration suites); touched `crates/daemon/tests/*.rs crates/term/tests/*.rs`,
  rerun: 1536 passed, 1 failed — `term::state::tests::header_names_the_alacritty_version_in_cargo_lock`
  ("Cargo.lock: NotFound", known flake; failed in both workspace runs). `cargo test -p twenty2nd-term` alone: 145
  passed, 0 failed. Load avg ~2.6–3.5 during runs.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 773 passed, 3 ignored.

## Deviations / concerns

1. **`window_fill` stays opaque** (brief: `set_glass` sets `panel_fill` *and* `window_fill` to the tint). egui draws
   menus, popups (context menus, status chip menu, tab "more" menu) and windows with `window_fill`; at alpha 140 they
   would show pane text through them. Only `panel_fill` carries the tint; asserted in the ui test.
2. Beyond the brief's file list: `chrome.rs` (`chrome_bg`, `set_glass_opaque`), `sidebar.rs`, `tabs.rs` (4 fill
   sites), `crates/ui/tests/style.rs`, `settings_window/tests.rs` — needed for the tint to show at all (see smoke).
3. `set_glass` has a sibling `set_glass_tint(.., tint)` because the brief's signature has no way to know "Tint with
   theme"; the app calls `set_glass_tint`. `Prefs` gained `tint_with_theme` for it.
4. The status line stays opaque under Glass (spec: "translucent sidebar and title bar" only).
5. Surface-loss re-raise can leave one blur-only frame (see carry-over 1); untestable headlessly, not observed.
6. The fix still depends on wgpu's `CAMetalLayer` being a sublayer of winit's content view (raw-window-metal 1.1)
   and on window-vibrancy's tag value; an upgrade that changes either fails closed (Classic, row hidden).

---

## Fix round 1 (ruling R10: R6 contrast under Glass) — commit **6bf9a59**

`interface: Glass keeps text readable over any desktop`

### Measurement (live, macOS 27.0, Apple M4, two 1920×1080 1× displays, system appearance Dark)

Method: a full-screen borderless white or black window (`backdrop.swift`, scratch) behind 22nd (debug build, temp
`TWENTY2ND_HOME`), 22nd launched last (active), screen region capture `screencapture -R` of the window, pixels read
in the empty sidebar (150,400 / 200,550) and title row (450,20 / 900,18); all four always identical. Window inactive
measured by activating Finder. Material = the old build with "Tint with theme" off (alpha 0).

| Backdrop | Dark appearance material | Light appearance material |
|---|---|---|
| white, active | #5c5c5c | #e4e4e4 |
| black, active | #282828 | #cfcfd0 |
| inactive (white or black) | #323232 | #ebebeb |

Tint over material, before the fix (alpha 140) and contrasts (fg / dim / faint):

| Theme, backdrop | pixel | fg | dim | faint |
|---|---|---|---|---|
| 22nd Dark, white | #333334 | 11.48 | 7.28 | **4.05** |
| 22nd Dark, black | #19191a | 15.98 | 10.14 | 5.64 |
| 22nd Light, white | #f0f0f0 | 15.55 | 9.16 | 5.54 |
| 22nd Light, black | #e7e7e7 | 14.33 | 8.45 | 5.10 |
| Moss, white / black | #343835 / #1a1e1d | (model) | | 5.76 / 8.26 |
| Paper, white / black | #efece7 / #e6e2dd | (model) | | 6.89 / 6.16 |
| 22nd Dark, white, tint off (alpha 0, old) | #5c5c5c | 6.08 | 3.86 | **2.15** |
| 22nd Light, black, tint off (alpha 0, old) | #cfcfd0 | 11.38 | 6.71 | **4.05** |

The reviewer's concern was right: 22nd Dark faint failed over a white desktop, and tint-off failed badly.

### Model and choice

- Compositing is gamma-space "over" (bg·a + material·(1−a) per sRGB channel): it reproduced every measured pixel
  within 0–4 levels (linear-light did not: it predicted #3f for 22nd Dark/white vs #33 measured). Effective
  materials calibrated to reproduce the measured pixels: dark {#2a2a2a, #323232 inactive, #646464}, light
  {#d0d0d0, #e4e4e4, #ebebeb inactive} (`twenty2nd_ui::style::glass_materials`, comment cites this measurement).
- **Per-theme formula** (`style::glass_alpha(theme)`): the least alpha ≥ 140 (`GLASS_TINT_ALPHA`, the floor for every
  theme, imported ones too) at which fg, dim, faint, running, waiting, error and accent_text are ≥ 4.65:1 over all
  three materials of the theme's appearance. 4.65 rather than 4.5: a first cut at 4.5 chose 162 for 22nd Dark, which
  modelled 4.54 but measured live #2c2c2d → faint **4.48**; the 0.15 margin absorbs that one-level model error.
  Per-theme rather than one global alpha so the themes that already pass keep the mockup's 140.
- Result: 22nd Dark **168**; High Contrast, Saigon Night, Moss, Amber, 22nd Light, Paper, Mint, Mist **140**.
  "Tint with theme" off: the theme is 22nd Dark/Light chrome (`untinted`), so 168 for dark themes, 140 for light —
  **never 0** any more. `set_glass_tint(.., tint)` removed; `set_glass(ctx, theme, on)` (the brief's signature)
  computes the alpha once per theme/on change; `Prefs.tint_with_theme` removed again.

### Live re-check at the chosen alphas (all text tokens ≥ 4.5)

| Theme (alpha), backdrop | pixel | worst token |
|---|---|---|
| 22nd Dark (168), white | #2a2a2b | faint 4.60 (fg 13.05, dim 8.27, error 5.18) |
| 22nd Dark (168), black | #151518 | faint 5.85 |
| Saigon Night (140), white | #36363a | accent_text 4.96 (faint 5.11) |
| Saigon Night (140), black | #1d1c21 | accent_text 6.99 |
| Mint (140), white | #eaf0ed | error 5.96 (faint 5.99) |
| Mint (140), black | #e1e7e4 | error 5.49 (faint 5.52) |
| 22nd Light (140), white / black | #f0f0f0 / #e7e7e7 | faint 5.54 / 5.10 |

### Tests

- RED first: new `glass_text_readable_over_any_desktop` (every built-in and its untinted variant, every material,
  7 text tokens ≥ 4.5) with the alpha still fixed at 140 → failed: "22nd Dark faint 4.05 on #333335 (alpha 140,
  material #646464)". GREEN after `glass_alpha`.
- `glass_model_matches_measurements`: the model reproduces the four measured 22nd Dark/Light pixels within 2 levels.
- `glass_fills` (ui) now asserts alpha = `glass_alpha(theme)` ≥ 140 and no tint-off zero; `glass_fills_keep_panes_opaque`
  checks the sidebar tint at `glass_alpha(t())`; `classic_frame_unchanged` asserts no fill with alpha in 140..255.
- Minor: `PlatformVibrancy::apply` now records `SURFACES_RECREATED` (and the view) so the first apply doesn't trigger
  a re-apply; `again` is deliberately not reset there, because the surface-recreated path calls `apply` and still
  needs its follow-up re-raise on the next frame.

### Commands

`cargo test -p twenty2nd-ui` 159 passed; `cargo test -p twenty2nd` 773 passed (3 ignored); `TWENTY2ND_SCHEME=light
cargo test -p twenty2nd` 773 passed; fmt clean; the three clippy runs clean. No release build.

### Limits

- Measured on one Mac (macOS 27, 1× displays, system appearance Dark). The material for Light appearance was measured
  with the app forcing Aqua on the effect view over a Dark system; a Light system may differ slightly (the 0.15
  margin covers ~1–2 levels). Coloured desktops lie between the white and black lightness extremes measured.
