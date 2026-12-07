### Task G5b: tab drag and drop within and across groups (M)

**Files:**
- Create: `crates/app-gpui/src/shell/dnd.rs`
- Modify: `crates/app-gpui/src/shell/{tab_bar.rs, groups.rs}`
- Test: `crates/app-gpui/tests/dnd.rs`

**Interfaces:**
- Consumes: C9b `models::tabs::{TabDrag, drop_slot, drop_slot_at, TabBarRects}`, `models::group_geom::{drop_target, drop_zone, Drop, GroupGeom}`; C12b `WorkspaceCore::drop_tab(drag: TabDrag, target: Drop)`; G5a `Shell`.
- Produces:
  - `shell::dnd::DraggedTab { pub drag: TabDrag, pub label: SharedString }`: the gpui drag payload, with a ghost view styled as a capsule.
  - `shell::dnd::DropState { pub target: Option<Drop> }`, updated from the root's `on_drag_move::<DraggedTab>` through `drop_target(pos, &geoms)`.
  - Overlays: a 2 px insertion mark for a bar slot; a tinted zone with `+` marks for edge splits (from `drop_zone`); painted above the terminal views.
  - Drop → `core.drop_tab`. Esc → `cx.stop_active_drag(window)` and state cleared. A drag released outside the window is detected in render (`!cx.has_active_drag()` while the state is set) and cleared.

- [ ] **Step 1: Write the failing tests** (Harness `drag`). Twins of `group_tests.rs`:
  - `dragging_a_tab_onto_another_bar_moves_it_there`, `dragging_the_last_tab_out_collapses_its_group`, `dragging_a_tab_onto_a_body_edge_splits_the_group` (all four edges), `drop_on_middle_joins_group`, `gap_targets_nearer_group`;
  - `escape_cancels_a_drag`, `dropping_a_tab_on_its_own_body_does_nothing`, `dropping_a_tab_on_its_own_slot_writes_nothing` (the layout file is not rewritten);
  - `dragging_a_tab_down_the_left_column_reorders_it`, `drag_reorder_still_works`, `release_outside_window_clears_drop_state`.
- [ ] **Step 2: Run** `scripts/cargo.sh test --test dnd`. Expected: FAIL.
- [ ] **Step 3: Implement** from `spikes/gpui-dnd/src/main.rs`. Targeting is core's, not the spike's `targeting.rs`.
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate. Hand check: a physical mouse drag across groups.
- [ ] **Step 5: Commit** `app-gpui: tab drag and drop over core drop targeting`.

