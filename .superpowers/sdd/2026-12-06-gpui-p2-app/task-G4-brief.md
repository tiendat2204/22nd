### Task G4: sidebar view (M)

**Files:**
- Create: `crates/app-gpui/src/sidebar.rs`
- Test: in-file; `crates/app-gpui/tests/sidebar.rs`

**Interfaces:**
- Consumes:
  - C9a: `models::sidebar::{SidebarModel, RepoRow, WorktreeRow, SidebarAction, side_regions, SideRegions, list_layout, ListRow, worktree_cells, footer_buttons, fit_widths, counts_line, two_digits, PAD, MIN_W, COUNTS_H, FOOT_H, REPO_H, ROW_H}`, `models::measure::fit_width`.
  - C2: `MarkKind`, `Icon`.
  - G1b: `kit::{icon, icon_button, status_mark, GpuiMeasure}`.
- Produces:
  - `sidebar::SidebarState { pub scroll: ScrollHandle }`.
  - `sidebar::sidebar(model: &SidebarModel, state: &SidebarState, theme: &Theme, on_action: Rc<dyn Fn(SidebarAction, &mut Window, &mut App)>) -> impl IntoElement`.
  - The layout follows `side_regions` / `list_layout` exactly: WORKTREES title in Doto, counts block, rows, footer gear with badge and `?`.
  - Neutral repo plate (decision 11). Δ uses `Palette::delta` / `delta_zero` and has its own hit area apart from the trash. Selected rows have a rounded `selection` fill.

- [ ] **Step 1: Write the failing tests** (constructed `SidebarModel`; actions collected in a `Vec`):
  - `row_click_emits_select`, `delta_and_trash_have_separate_hit_areas`, `gear_click_emits_open_settings_popover`, `gear_badge_dot_shows_only_when_asked`, `collapse_toggles_repo`, `plus_emits_new_worktree`;
  - `long_names_truncate_before_columns` (through `fit_width`), `scroll_reaches_last_worktree` (40 worktrees);
  - `large_text_keeps_the_sidebar_head` (`UiTextSize` largest → title and counts are both within `COUNTS_H`);
  - `repo_plate_is_neutral` (fill == `Palette::plate`).
  - Add the sidebar text pairs to `contrast_pairs`.
- [ ] **Step 2: Run** `scripts/cargo.sh test sidebar`. Expected: FAIL.
- [ ] **Step 3: Implement**, starting from `spikes/gpui-chrome/src/main.rs`'s sidebar.
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: sidebar over the core sidebar model`.

