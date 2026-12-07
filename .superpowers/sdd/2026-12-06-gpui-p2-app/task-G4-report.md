# Task G4 report: sidebar view

**Status:** DONE. Worktree `../22nd-gp-g4`, branch `gp-g4`, base `4b9922f` (gpui-port, includes G2). Commit `cb03a34` "app-gpui: sidebar over the core sidebar model". Not pushed, not merged.

## What was built
- `crates/app-gpui/src/sidebar.rs` (new)
  - `SidebarState { pub scroll: ScrollHandle, pub width: f32, menu (private) }`, with `Default` (width = `DEFAULT_WIDTH` = `LAYOUT_SIDEBAR_WIDTH` 300).
  - `sidebar(model, state, theme, on_action: Rc<dyn Fn(SidebarAction, &mut Window, &mut App)>) -> Sidebar`. `Sidebar` is a `RenderOnce`, so it gets the `Window` for `GpuiMeasure`.
  - Layout:
    - Regions are a flex column with core's fixed heights (`HEAD_H`, `COLS_H`, `COUNTS_H`, `FOOT_H`) and the list taking the rest, which matches `side_regions`. When the window is too short, the counts block shrinks first.
    - List rows follow `list_layout` in order and height: repo, repo error, worktree, other head, other, add repo.
    - Worktree Δ and mark cells are placed at `worktree_cells`. Branch text is cut with core `fit_width` (`branch_text`). Repo names, account names (`fit_widths` + `fit_width_by`) and the head root (cut from the left, egui's rule) are cut the same way.
  - Pieces:
    - Head: WORKTREES in Doto Black, the meta line (`counts_line` · root) and a refresh button.
    - BRANCH / Δ captions.
    - Repo row: neutral plate with a `dim` folder glyph, or a chevron when collapsed. A `+` (GitBranchPlus) replaces the language on hover. Clicking the row toggles collapse.
    - Worktree row:
      - rounded `selection` fill when selected, `surface` on hover
      - unread dot
      - a Δ hit area of its own (only when Δ > 0)
      - a trash plate in the mark cell, revealed on hover (faint glyph, `error` under the pointer), kept apart from Δ
    - Right-click menus (New worktree…, Remove repo from sidebar, Delete worktree…) through `kit::popover`. An outside click closes them.
    - Add-repo row with ⌘O.
    - Counts block. A zero count shows the faint idle dot and a `dim` value.
    - Footer: ⚙ with a badge dot, ?, and the accounts.
  - `reveal_selected` scrolls the selected row into view with `ScrollHandle::scroll_to_item`.
  - `SideColors::of(theme)` holds every colour drawn. `count_color` and `holds_running` are public. `contrast_pairs(theme)` is appended to `palette::contrast_pairs`.
- `crates/app-gpui/src/kit/logo.rs` (new): provider logos as **monochrome** marks (`design::logos::mask` tinted, cached `RenderImage`), used in the footer in `faint`. G5a and G6 can reuse it.
- `palette.rs`: the G4 pairs appended (union kept). `lib.rs` and `kit/mod.rs`: one mod line each.
- `Cargo.toml`: new dependencies:
  - `twenty2nd-accounts` (path), for `Tool` in `footer_accounts`. Core does not re-export it.
  - `image` 0.25 and `smallvec` 1. Both are already in gpui's tree, so the lock file gained only 3 lines.
- `tests/support/mod.rs`: kept the previous agent's WIP harness helpers `hover`, `right_click` and `scroll_wheel`. All three are used.

## Tests (TDD: all 17 failed against a stub first)
- `tests/sidebar.rs`, 17 tests:
  - the brief's tests: `row_click_emits_select`, `delta_and_trash_have_separate_hit_areas`, `gear_click_emits_open_settings_popover`, `gear_badge_dot_shows_only_when_asked`, `collapse_toggles_repo`, `plus_emits_new_worktree`, `long_names_truncate_before_columns`, `scroll_reaches_last_worktree`, `large_text_keeps_the_sidebar_head`, `repo_plate_is_neutral`
  - extras: `undeletable_rows_have_no_trash`, `right_click_offers_row_menus`, `head_refresh_and_add_repo_emit`, `layout_follows_side_regions_and_list_layout` (element bounds == `side_regions` / `list_layout`), `reveal_selected_scrolls_the_selected_row_into_view`, `footer_accounts_fit_at_min_width`, `reading_a_running_mark_is_reported`
- In-file tests: sidebar ×3 (fit_left, neutral colours, label x) and logo ×1.
- `contrast_pairs_meet_4_5` passes with the sidebar pairs in Dark and Light.

## Gate
- GPUI Gate:
  - `fmt --check`: clean.
  - `clippy --all-targets -D warnings`: clean.
  - `test`: **100 passed** (52 + 0 + 1 + 12 + 17 + 10 + 8 + 0). It was 79 at the base.
  - `build --release`: OK.
  - The egui/winit tree check and the duplicate-gpui tree check both print nothing.
- Main workspace:
  - `git diff --stat HEAD -- . ':!crates/app-gpui'` is empty.
  - `check-standalone.sh`: ok.
  - main `fmt --check` and `clippy --workspace --all-targets -D warnings`: clean.
  - Not run: the Windows clippy, `cargo test --workspace` and the light-scheme run. Under the global constraints the full Main Gate runs only when that diff is non-empty, and no main-workspace file changed.
- No flakes.

## Deviations, notes and concerns
1. **Spinner in cached views (carry).** The sidebar caches nothing. A Running mark keeps animating through `spinner::painted` → `window.refresh()`. The module docs say the host (G5a) must not draw the sidebar inside a `.cached()` view while `holds_running(model)` is true. That covers a worktree row's mark and the Running count.
2. **Two additions to the plan's interface:** `SidebarState.width` (text is cut to it, default 300) and a private menu slot. `SidebarState::default()` builds it.
3. **Large-text test wording.** "title and counts are both within `COUNTS_H`" is read as follows: the title and meta line stay inside the head, the counts block is exactly `COUNTS_H` tall, and each count label is inside it. All of this holds with Large text on the real CoreText text system. The meta line keeps the token caption size, as egui's `head_font` does.
4. **Calmer than egui (decision 11):**
   - The repo plate is neutral, not a hue.
   - Δ is `dim` / `faint`. egui uses `waiting` for a dirty Δ.
   - Account logos are monochrome `faint`. egui draws the brand colours.
   - Zero counts have a `dim` value. egui colours them always.
   - Kept as colour: status marks and non-zero counts, the selection, the unread and badge dots (`waiting`), a repo read error (`waiting`, as egui), and the trash under the pointer (`error`).
5. **gpui gaps:**
   - No letter-spacing, so captions and the title are drawn without egui's tracking.
   - Esc does not close the right-click menu, because the popover's Esc needs focus inside it. An outside click and choosing an item do close it.
6. **Possible overlap:** `kit::logo` may duplicate something G6 or G5a add. Merge to one if so.

## Owner hand checks (G12)
- Look against Rex: the sidebar reads calm (neutral plates, grey Δ, monochrome logos), and the selected row's rounded fill sits inset 8 pt.
- Hover a worktree row: the trash replaces the mark. Hover a repo: `+` replaces the language. Δ > 0 opens changes. Right-click menus work.
- The spinner animates in a sidebar row once G5a mounts it, which depends on concern 1.
- With Large text, the head stays intact.
- Screenshot: none. The test platform renders no pixels, and the sidebar is not mounted in the app until G5a.

## Fix round 1 (commit `92a8d62`)

### Important 1: Esc on the right-click menu (fixed)
- `SidebarState` now keeps a `FocusHandle` in a private `focus` field, created on the first render.
- When the menu opens:
  - It stores `window.focused(cx)` in `Menu.restore`. If one menu replaces another, the first menu's restore target is kept.
  - It then focuses the menu's handle.
- The menu content has `.track_focus(&handle)`. With the focus inside the `Popover` key context, Esc dispatches `Dismiss`.
- On close (Esc, outside click, or choosing an entry):
  - If the menu still holds the focus, it goes back to the stored handle. If nothing was focused before, the window is blurred instead.
  - An outside click that focused something else keeps that new focus.
- New test `esc_closes_row_menu_and_sends_nothing`. The host has a focusable pane beside the sidebar that logs its keys, standing in for a terminal. The test checks:
  - the menu takes the focus;
  - Esc closes the menu and logs no action;
  - the pane never receives the Esc;
  - the focus returns to the pane after Esc, and again after choosing an entry.

### Important 2: menu redraw inside a cached host (fixed)
- `render` captures `window.current_view()` into `Ctx.view`.
- Opening and closing the menu now call `cx.notify(view)`; no `window.refresh()` remains for the menu.
- No test covers a cached host; the change itself is mechanical.

### Minor 4: logo raster per display scale (fixed)
- `kit::logo::logo` takes the window's scale factor. The raster is `raster_for(size, scale)`, which snaps `size * scale` to 16, 32 or 48 px.
- The cache is keyed by (logo, tint, raster side).
- Test `raster_follows_the_scale`: 13 pt at 1x gives 16 px, at 2x gives 32 px.

### Carried, no action
- #3: the `+` width reservation.
- #5: the calmer colours, for the owner's sign-off at G12.
- #7: the P30 ahead / behind checklist row.

### Gate
- GPUI Gate:
  - `fmt --check`: clean.
  - `clippy --all-targets -D warnings`: clean.
  - `test`: **102 passed** (53 + 0 + 1 + 12 + 18 + 10 + 8 + 0).
  - `build --release`: OK.
  - The egui/winit tree check and the duplicate-gpui tree check both print nothing.
- Main workspace:
  - The diff outside app-gpui is still empty.
  - `fmt --check`: clean.
  - `clippy --workspace --all-targets -D warnings`: clean.
  - `check-standalone.sh`: ok.
