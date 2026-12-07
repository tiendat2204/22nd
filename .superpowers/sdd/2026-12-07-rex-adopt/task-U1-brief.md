### Task U1: title-cell tools geometry (S)

**Files:** Modify `crates/core/src/models/frame.rs`, `crates/core/src/models/controls.rs` (new functions only; `bar_tools` unchanged).

**Interfaces:**
- Produces: `frame::title_tools_rects(cell: Rect, lights_room: f32) -> Option<[Rect; 3]>`: three `TOGGLE_SIZE` plates, 4 pt apart, right-aligned 8 pt inside the cell's right rule, vertically centred; `None` when they would overlap the toggle (sidebar hidden or too narrow); `controls::title_cell_tools(changes_dot: bool, p: Platform) -> [Tool; 3]`: Eye (`TabAction::Changes`, tooltip "Changes ⌘⇧C"), Command (`Launcher`, "Open launcher ⌘T"), Plus (`New`, "New tab ⌘T").
- [ ] **Step 1: Tests:** `tools_sit_at_the_right_edge` (default sidebar width: last plate's max x = cell max x − 1 − 8), `tools_never_cover_the_toggle`, `hidden_sidebar_gives_none`, `tool_tips_name_shortcuts`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: title-cell tools geometry`.

---

