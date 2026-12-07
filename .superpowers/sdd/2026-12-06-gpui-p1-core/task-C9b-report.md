# Task C9b report: view-models (tab model, group drop zones, frame layout)

**Status:** DONE
**Worktree / branch:** `/Users/admin/WebstormProjects/22nd-gp-c9b`, `gp-c9b` (base d43c6d8)
**Commit:** `7ee4e46 core: tab model, drop zones and frame layout`

## What moved

### `twenty2nd_core::models::tabs` (new)
`tab_label`, `session_name` (now uses `models::measure::ellipsize`), `display_title`, `strip_status_glyphs`,
`Program` (`of`), `TabInfo`, `tab_icon`, `program_plate(&design::Theme, Program) -> (Rgba, Rgba)`,
`CapsuleLayout<R = Rect>` (`new(slot: Rect, mark: bool)`, plus `map`, the same pattern C9a used for
`SideRegions<R>`), `TabAction`, `TitleButtons`, `TabDrag`, `BarFocus`, `drop_slot`, `drop_slot_at`,
`slot_pos`, `slot_x`, `fit_widths`, `ToolsMode`, `tools_mode`, `tools_w`, `after_leading`,
`Plan::new(rect, natural, tools_w, leading: f32, new_tab_plate: bool)` (the two values it used to read
from `&TabBarOptions`), `VPlan`, and `TabBarRects { visible, new_plate }`.
The consts are verbatim: `CAP_H = 30.0`, `CAP_RADIUS = 15`, `CAP_GAP = 6.0`, `ICON_BOX = 22.0`, `ICON_RADIUS = 7`,
`ACCENT_H = 2.0`, `MIN_TAB_W = 150.0`, `TOOL` (= `frame::TOGGLE_SIZE`), `DOT_D = 6.0`. They are joined by
`CELL_PAD`, `TOOL_RADIUS`, `TOOL_GAP`, `TOOL_PAD`, `TOOLS_MAX_W`, `DOT_INSET` and `OVERFLOW_W`, made `pub`
because the egui painters and `tools_mode` need them.
One small addition: `natural_w(title_w, mark)` returns `fixed_w(mark) + title_w` capped at
`CAP_GAP + MAX_CAP_W`. It is the same arithmetic in the same order as `show` used, so `fixed_w` and
`MAX_CAP_W` stay private.

### `twenty2nd_core::models::group_geom` (new)
`BAR_H`, `EDGE = 0.25`, `SIDE_TABS_W = 200.0`, `SIDE_TABS_MAX = 0.4`, `bar_and_body`, `GroupGeom`, `Drop`
(`is_noop_for`), `drop_target(pos, &[GroupGeom])` (with the gap targeting) and `drop_zone(Drop, &[GroupGeom]) -> Option<Rect>`.
The API is geometry only (core `Pos2` / `Rect`), so the gpui frontend can hit-test with it directly
(spike 4).

### `twenty2nd_core::models::frame` (new)
`TRAFFIC_LIGHTS_WIDTH = 62.0`, `traffic_lights_width(Platform)` (no longer `cfg(test)`), `HIDDEN_TITLE_WIDTH`,
`TOGGLE_SIZE = 28.0`, `TOGGLE_RADIUS = 6`, `TOGGLE_LEADING`, `TITLE_GAP`, `FrameLayout<R = Rect>` (+ `map`),
`frame_layout`, `frame_layout_with`, `title_strip_height`, `HIDDEN_STRIP_H = 12.0`, `title_x`, `toggle_rect`,
`bar_toggle_slot`, `toggle_slot` (no longer `cfg(test)`) and `toggle_tooltip`.

### `core::geom`
Added the egui methods the moved code needs, copied from emath 0.38 so the floating-point results match:
`translate` (as `from_min_size(min + amnt, size)`, egui's exact formula), `intersect`, `intersects`,
`contains_rect`, `is_positive`, `is_negative`, `distance_to_pos`, `distance_sq_to_pos`.
`beside_bar` checks with `lo <= x && x <= hi`, which is the same as egui's `Rangef::contains`.

## What stays in app (egui)
- **`tabs.rs`:** `TabBarOptions` (ids unchanged), `Tool` / `tools()`, `close_action`, `title_font`, `capsule_style`,
  `program_plate` (a `Color32` wrapper over core through `theme.src`), `paint_capsule`, `paint_logo`, `draw_tab`,
  `draw_new_plate`, `draw_tools`, `paint_accent`, `show`, `show_vertical`, `show_idle`, `bar_shown`,
  `title_strip`, and the test-only shape helpers. `CapsuleLayout` is now
  `model::CapsuleLayout<egui::Rect>`; a private `CapsuleLayoutExt::new(egui::Rect, bool)` trait keeps
  `CapsuleLayout::new(..)` call sites unchanged.
  - **Memory:** `tab_bar_rects(ctx, opts) -> TabBarRects` reads egui memory under the *same ids* as before.
    `visible` is stored under `rects_id` as `Vec<(usize, geom::Rect)>`, and `new_plate` under `new_plate_id` as `geom::Rect`.
    `new_plate`, `forget_new_plate` and `visible_tabs` keep their signatures and go through it.
    The write points are the same as before: the visible list after the tabs are drawn, the plate in `draw_new_plate`,
    and the forget in `show_idle` and when a bar is hidden. A stale plate after a `show` without `+` is kept exactly as before.
- **`group_view.rs`:** `drop_tint`, `paint_drop` and `ghost`, plus thin egui wrappers for `bar_and_body`,
  `drop_target` and `drop_zone`.
- **`chrome.rs`:** `set_glass_opaque`, `chrome_bg`, `icon_button`, `sidebar_toggle`, `title_cell`, `drag_area`
  and `sidebar_marks`, plus egui wrappers for `frame_layout`, `frame_layout_with`, `toggle_rect`,
  `bar_toggle_slot` and `toggle_slot` (cfg(test)). `FrameLayout` is now `model::FrameLayout<egui::Rect>`.
- **`workspace_view.rs`** (a small adapter edit; nothing else changed): it builds `GroupGeom` in core rects. Its tabs come from
  `tabs::tab_bar_rects(..).visible`, and its bar and body come from `.to_core()`. `group_bodies`,
  `group_bars` and `pane_areas` convert back with `.to_egui()`. The round trip is lossless.
- **`draw.rs`:** removed `pub use measure::ellipsize`. Its only user was `session_name`, which moved,
  and leaving it would trip the unused-import lint.
- No new items were made test-only. Four things became `cfg(test)` re-exports or functions because nothing
  outside tests uses them in app any more: `visible_tabs`, `CAP_H`, `SIDE_TABS_W`, and chrome's
  `traffic_lights_width` / `HIDDEN_TITLE_WIDTH` / `TOGGLE_SIZE`.
  `visible_tabs` keeps its signature. The production path now reads `TabBarRects` directly.

## Tests
- **Moved 1:1 into core** (same names, same assertions; only imports and types changed):
  - tabs (10): `bar_buttons_degrade_to_a_menu_but_never_vanish`, `labels_are_tmux_style`, `session_names`,
    `strips_spinner_and_status_glyphs`, `agent_uses_trimmed_osc_title`, `shell_keeps_last_path_component`,
    `empty_agent_title_falls_back_to_session_name`, `widths_shrink_to_the_min_then_scroll`,
    `thirty_tabs_stay_inside_a_narrow_bar`, `plates_are_optional_and_a_tiny_bar_drops_the_tools`.
    The last two change one call each: `Plan::new(.., &opts)` becomes `Plan::new(.., 0.0, true)` or
    `(.., 0.0, false)`, the values those options held.
  - group_view (all 8).
  - chrome (5): `frame_layout_mockup`, `frame_layout_windows_has_no_title_cell`, `sidebar_hidden_frame_has_no_sidebar`,
    `frame_layout_minimum`, `traffic_lights_zero_on_windows`.
- **New:** `models::tabs::tests::tab_bar_rects_feed_drop_slot` checks that visible tabs `[(0, r0), (1, r1)]` give slots 0, 1 and 2
  at the left, middle and right of the bar, through both `drop_slot` and `drop_slot_at`, and give the end when
  no tab is shown. It covers code that already existed, so it passed as soon as the move compiled; there was
  no separate failing run for it.
- **Stay in app:** all the egui frame tests. Mixed tests that draw (`many_tabs_shrink_to_min_without_overlap`,
  `leading_keeps_room_free_at_the_left`, `program_plate_is_solid_with_contrasting_glyph`,
  `icons_and_close_follow_the_agent` (uses app's `close_action`), `capsule_text_meets_contrast_in_both_themes`)
  stay in app. Their only edits are type changes: `Plan::new(bar.to_core(), .., opts.leading, opts.new_tab_plate)` and
  `CapsuleLayout::new(s.to_egui(), true)`. The two drag tests call the egui-rect `drop_slot`, `drop_slot_at` and
  `slot_pos` wrappers in the test module, which convert to core and call it, so their bodies are unchanged.
- **Test count:** before 1634, after 1635. Both measured with
  `rtk proxy cargo test --workspace -- --list | grep -c ': test$'`; plain `cargo` is rewritten by the rtk hook and prints 0.

## Gate (all clean)
1. `cargo clippy --workspace --all-targets -- -D warnings`: ok
2. `cargo clippy --workspace -- -D warnings`: ok
3. `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: ok
4. `cargo fmt --all -- --check`: ok
5. `cargo test --workspace --no-fail-fast`: 1627 passed, 0 failed, with no flakes and no reruns. The "panicked" and
   "merge failed" lines in the output come from tests that pass (e.g. the daemon's `probe bug (test)` tick).
6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 455 passed, 3 ignored
7. `cargo tree -p twenty2nd-core` and `-p twenty2nd-design` (`-e normal --target all`) grepped for egui, eframe, winit,
   epaint, gpui and unicode-properties: no matches
8. `bash scripts/check-standalone.sh`: ok
9. Test count: 1634 → 1635

## Behaviour notes / concerns
- **Pixels unchanged:** every value is computed in core with the same arithmetic and copied to egui as raw floats.
  egui→core→egui is a field copy, `translate` uses egui's own formula, and `natural_w` keeps the order of
  operations. All the egui frame and shape-audit tests pass unchanged. That includes the squeezed or inverted bar
  mark, the Windows hidden-bars toggle strip, the launcher anchor (`fix_tests`, `launcher_tests`), and the rule
  that eye and ⌘ don't take focus.
- **One judgement call (`TabBarRects` storage):** the brief says it is "stored in egui memory under the same ids".
  I kept the two existing ids, one per field, and did not store a single struct under one id. This preserves
  each field's own write and forget timing exactly.
- **Off-list API:** `CapsuleLayout` and `FrameLayout` are generic over the rect type with `map`, following C9a's
  `SideRegions<R>`. `natural_w`, `tools_w`, `after_leading` and the tool and plate consts are `pub` in core
  because the egui painters need them, and the gpui bars will too.
- I did not touch `launcher.rs` or any egui colours.
