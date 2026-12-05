### Task 2: ZoomPane and ToggleSidebar commands

**Files:**
- Modify: `crates/app/src/shortcuts.rs`, `crates/app/src/panes.rs`, `crates/app/src/workspace_view.rs`, `crates/app/src/chrome.rs`
- Test: those files' tests, `crates/app/src/fix_tests.rs` or `group_tests.rs`

**Interfaces:**
- Produces:
  - `Command::ZoomPane` — chord Mac `⌘⇧↩`, Windows `Ctrl+Shift+Enter`; `Command::ToggleSidebar` — Mac `⌘B`, Windows `Ctrl+Shift+B`. Add both to the platform shortcut tables and the launcher's command list like the other commands; check for chord collisions with the existing table (fail the table test if any).
  - `Tab.zoomed: Option<PaneId>` (`#[serde(skip)]`, not persisted); `Tab::toggle_zoom(&mut self)` zooms the focused pane or restores; `Tab::layout(rect)` (or the existing rect function) returns only the zoomed pane at the full rect while zoomed. Zoom clears on: split, close of any pane, focus change by command to another pane, the zoomed session exiting/disappearing.
  - `WorkspaceView.sidebar_hidden: bool` (persisted in `layout.json` with `#[serde(default)]`); `chrome::frame_layout(window, platform, sidebar_hidden: bool)` gives the sidebar width 0 when hidden (Mac title cell keeps room for the traffic lights + the toggle: `TRAFFIC_LIGHTS_WIDTH + 36`).

- [ ] **Step 1: Write the failing tests** `zoom_shows_only_the_focused_pane`, `toggle_zoom_restores`, `split_or_close_clears_zoom`, `exited_zoomed_session_clears_zoom` (Review Focus 3), `zoom_is_not_persisted`, `sidebar_hidden_frame_has_no_sidebar` (Mac and Windows), `sidebar_hidden_round_trips_in_layout_json`, `new_chords_do_not_collide`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `commands: zoom a pane, toggle the sidebar`.

