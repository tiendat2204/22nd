### Task 6: Sidebar toggle in the chrome

**Files:**
- Modify: `crates/app/src/chrome.rs` (`title_cell`), `crates/app/src/workspace_view.rs`, `crates/app/src/tabs.rs` (Windows: first group bar)
- Test: `crates/app/src/chrome.rs` tests, `visual_check.rs`

**Interfaces:**
- Consumes: Task 2 `Command::ToggleSidebar`, `sidebar_hidden`, `frame_layout(.., sidebar_hidden)`.
- Look: a 28×28 icon button (`Icon::PanelLeft`, `faint`, hover `surface`, radius 6) — Mac: in the title cell right after the traffic lights' room, before the Doto `22nd` (when the sidebar is hidden the title cell is only traffic lights + toggle, the Doto title and version are hidden); Windows: at the left end of the first group's tab bar. Tooltip "Hide sidebar ⌘B" / "Show sidebar ⌘B" (Ctrl+Shift+B on Windows).
- Drag regions stay where nothing is clickable.

- [ ] **Step 1: Write the failing tests** `toggle_button_hides_and_shows_sidebar` (Mac and Windows), `hidden_sidebar_keeps_traffic_lights_room`, `drag_region_excludes_toggle`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `chrome: sidebar show/hide toggle`.

