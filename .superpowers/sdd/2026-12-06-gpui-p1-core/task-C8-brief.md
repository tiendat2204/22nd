### Task C8: `core::launcher`: scoring, rows, launcher state and keys (M)

**Files:**
- Create: `crates/core/src/launcher.rs`
- Modify: `crates/app/src/launcher.rs` (keeps `field_id`, `caret_at_end`, `ui`, `sub_ui`, `caption`, `header`, `paint_row_bg`, `row_ui`, `footer`; `keys(ctx)` becomes a thin reader that calls core); `crates/app/src/launcher_tests.rs` stays
- Test: launcher.rs 11 in-file tests (move); new core twins of the key-handling `launcher_tests.rs` tests

**Interfaces:**
- Consumes: C1 `geom::Rect`; C2 `icons::Icon`, `status::AgentState`; C5 `commands::{hint, Command, Platform, LISTED}`; C10 `accounts::view::{picker_rows, selected_label, ToolState}`; C3 `workspace::panes::PaneId`.
- Produces `twenty2nd_core::launcher`:
  - `Quick`, `Target`, `Pick`, `Outcome`, `Section` (with `title`), `Entry`, `Input`, `Row`, `score`, `score_entry`, `command_entries`, `quick_entries` (now `pub`), `rows`, `best`, `pick_of`, `WIDTH = 400.0`, `PER_SECTION = 6`, `QUICK_PENALTY = 4`.
  - `Launcher` with `new(anchor: geom::Rect)`; `query`, `selected`, `submenu_open` (now always `pub`); `set_query(&mut self, q: &str)`; fields the drawing needs exposed through `anchor()`, `reveal_take()`, `set_rects(popup: Rect, sub: Rect)`, `popup()`, `sub_rect()`, `sub_selected() -> Option<(Tool, usize)>`.
  - `pub enum LauncherKey { Escape, Tab, Up, Down, Left, Right }`.
  - `pub fn key(&mut self, k: LauncherKey, caret_at_end: bool, rows: &[Row], input: &Input) -> Option<Outcome>`: one key at a time, in today's consume order (Escape; Tab swallowed; Down/Up; in the submenu, Left closes it and Right is swallowed; otherwise Right opens the submenu when the row has a tool and `caret_at_end`). The app's `keys(ctx)` consumes the same egui keys in the same order and forwards each one.

- [ ] **Step 1: Write the failing tests:** move the 11 tests. Add core twins with the same names for every `launcher_tests.rs` test whose assertions are about `query`/`selected`/`submenu_open`/`Outcome` (at least: arrows wrap, Escape closes, Right opens the submenu only at the caret end, Left closes it). The egui originals stay.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core launcher`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd launcher` and the Gate.
- [ ] **Step 5: Commit** `core: launcher scoring, rows and key handling`.

