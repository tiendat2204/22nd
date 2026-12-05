### Task 7: Sidebar restyle, footer, ACCOUNTS block removed

**Files:**
- Modify: `crates/app/src/sidebar.rs`, `crates/app/src/workspace_view.rs` (`sidebar::show` call, `accounts_rect`), `crates/app/src/accounts_panel.rs` (no sidebar drawing)
- Test: `crates/app/src/sidebar.rs` tests, `crates/app/src/workspace_view.rs` tests

**Interfaces:**
- Consumes: Task 5 `Icon::{Folder, GitBranch, Settings, CircleHelp}`, `Logo`; Task 6 `PaneStatus`, `paint::status_mark`; Task 1 `repo_hues`.
- Produces:
  - `pub fn repo_hue(path: &Path) -> Color32` — `t().repo_hues[fnv1a(path bytes) % 8]`.
  - `pub fn side_regions(area: Rect) -> SideRegions` (no `accounts_h` parameter).
  - `pub fn show(ui, rect, model: &SidebarModel) -> Vec<SidebarAction>`; `SidebarAction::OpenSettingsPopover` and `SidebarAction::Help` added; `SidebarModel` gains `footer_accounts: Vec<(Tool, String)>` (active account label per provider, `system` for the system login) and `gear_badge: bool`.
  - Look (mockup v5): no right border; repo row = 22 px rounded (6 px) square in `repo_hue` with a white `Folder` glyph, name in fg semibold, language/kind on the right in `faint`; worktree row = `GitBranch` glyph in `faint`, label, Δ (waiting colour when dirty), status mark on the right; selected row = rounded (6 px) `selection` fill. Counts block: status mark + "Running" / "Waiting" / "Done" + count (Running count in `running`, Waiting in `waiting`). Footer: ⚙ button (badge dot in `waiting` when `gear_badge`), ? button, then right-aligned logo + account name per provider, names truncated with `…`.

- [ ] **Step 1: Write the failing tests**
  - `repo_hue_is_stable_and_in_palette`
  - `regions_have_no_accounts_block`
  - `footer_truncates_at_min_width` (Review Focus 3: at the minimum sidebar width with names `"a-very-long-account-name"`, the painted name ends in `…` and its rect stays left of the sidebar's right edge)
  - `gear_click_emits_open_settings_popover`
  - `counts_show_done`
- [ ] **Step 2: Run** `cargo test -p twenty2nd sidebar` — FAIL.
- [ ] **Step 3: Implement.** `workspace_view.rs` stops reserving `accounts_h` and stops calling `self.accounts.ui(…)` in the sidebar (Task 8 draws it in the popover).
- [ ] **Step 4: Run** `cargo test --workspace` — PASS (accounts tests that clicked the sidebar block are moved in Task 8; mark them `#[ignore = "moved to popover in Task 9"]` only within this task's commit and un-ignore in Task 9).
- [ ] **Step 5: Commit** `sidebar: colour squares, branch icons, status marks, ⚙ footer; ACCOUNTS block leaves the sidebar`.

