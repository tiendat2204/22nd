### Task C9b: view-models: tab model, group drop zones, frame layout (M-L)

**Files:**
- Create: `crates/core/src/models/{tabs.rs, group_geom.rs, frame.rs}`
- Modify:
  - `crates/app/src/tabs.rs`: keeps `TabBarOptions` ids, painters, `show`, `show_vertical`, `show_idle`, `title_strip`, `bar_shown`, and the test-only shape helpers. `new_plate`/`forget_new_plate`/`visible_tabs` keep their signatures but read and write a `TabBarRects` stored in egui memory under the same ids.
  - `crates/app/src/group_view.rs` (keeps `drop_tint`, `paint_drop`, `ghost`).
  - `crates/app/src/chrome.rs` (keeps `set_glass_opaque`, `chrome_bg`, `icon_button`, `sidebar_toggle`, title drawing).
- Test: the pure tests of tabs (~8), group_view (~8 minus the painter ones), chrome (~6)

**Interfaces:**
- Consumes: C1 `geom`; C2 `Rgba`, `Theme`, `icons::Icon`; C3 `prefs::settings::{TabIcons, Visibility, TabBarPosition}`, `workspace::{groups::{GroupId, Side}, pane_status::PaneStatus}`; C5 `commands::{Command, Platform, hint}`.
- Produces `twenty2nd_core::models::tabs`:
  - `tab_label`, `session_name`, `display_title`, `strip_status_glyphs`, `Program` (`of`), `TabInfo`, `tab_icon`, `program_plate(&Theme, Program) -> (Rgba, Rgba)`, `CapsuleLayout` (`new(slot: Rect, mark: bool)`).
  - `TabAction`, `TitleButtons`, `TabDrag`, `BarFocus`, `drop_slot`, `drop_slot_at`, `slot_pos`, `slot_x`, `fit_widths`, `ToolsMode`, `tools_mode`, `Plan` (`new(rect, natural, tools_w, leading: f32, ...)`: the `&TabBarOptions` parameter becomes the plain values `Plan::new` reads from it), `VPlan`.
  - The layout consts `CAP_H = 30.0`, `CAP_RADIUS = 15`, `CAP_GAP = 6.0`, `ICON_BOX = 22.0`, `ICON_RADIUS = 7`, `ACCENT_H = 2.0`, `MIN_TAB_W = 150.0`, `TOOL`, `DOT_D = 6.0`.
  - `pub struct TabBarRects { pub visible: Vec<(usize, Rect)>, pub new_plate: Option<Rect> }`: the explicit visible-rects state that replaces egui `Memory` for logic. The egui frontend fills it each frame; C12b stores it per group in `WorkspaceCore`.
  - `close_action(&TabInfo) -> controls::Action` stays in app (`controls.rs` is drawing tables).
- Produces `twenty2nd_core::models::group_geom`: `BAR_H`, `EDGE = 0.25`, `SIDE_TABS_W = 200.0`, `SIDE_TABS_MAX = 0.4`, `bar_and_body(rect, TabBarPosition)`, `GroupGeom`, `Drop` (`is_noop_for`), `drop_target(pos, &[GroupGeom])`, `drop_zone(Drop, &[GroupGeom]) -> Option<Rect>`.
- Produces `twenty2nd_core::models::frame`: `TRAFFIC_LIGHTS_WIDTH = 62.0`, `traffic_lights_width(Platform)`, `HIDDEN_TITLE_WIDTH`, `TOGGLE_SIZE = 28.0`, `TOGGLE_RADIUS = 6`, `TOGGLE_LEADING`, `FrameLayout`, `frame_layout`, `frame_layout_with`, `title_strip_height`, `HIDDEN_STRIP_H = 12.0`, `title_x`, `toggle_rect`, `bar_toggle_slot`, `toggle_slot`, `toggle_tooltip`.

- [ ] **Step 1:** Move the pure tests (failing). New: `tab_bar_rects_feed_drop_slot` (`TabBarRects { visible: [(0, r0), (1, r1)] }` → `drop_slot(&visible, 2, x)` gives 0/1/2 at the left, middle and right of the bar, as the egui path does today).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core models::`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd tabs group chrome` (frame tests unchanged) and the Gate.
- [ ] **Step 5: Commit** `core: tab model, drop zones and frame layout`.

