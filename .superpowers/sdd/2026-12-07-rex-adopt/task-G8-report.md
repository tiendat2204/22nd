# Task G8 report: eye / ⌘ / + at the right edge of the sidebar's title cell

Branch `rx-g8` (worktree `/Users/admin/WebstormProjects/22nd-rx-g8`), base `3784412`, which contains `a86a29d`.

Commit: `8de2e16` app-gpui: title-cell tools as Rex. Only `crates/app-gpui` changed (6 files, +323 / −29). egui and core are untouched.

## What was done

- **`title_tools.rs`** (A2's stub, now filled in):
  - `TitleTools { tools: [Tool; 3], rects: [Rect; 3], group: GroupId }` and `span()`.
  - `plan(frame, platform, sidebar_hidden, changes_dot, group) -> Option<TitleTools>`. It returns `Some` only on macOS with the sidebar shown, using U1's `title_tools_rects(title_cell, PLACED_LIGHTS_ROOM)` and `title_cell_tools(changes_dot, platform)`. It returns `None` when the sidebar is hidden or the cell is too narrow to clear the toggle.
  - `render` draws each plate with the bar's own `tab_bar::tool_button`. The buttons are named `title-tool-{changes,launcher,new}`. Their intents:
    - eye → `Intent::Run(ToggleChanges)`
    - ⌘ → `Intent::Launcher`
    - `+` → `Intent::Group(focused group, TabAction::New)`, the same path as a bar's `+`: it opens the launcher in the focused group.
  - `contrast_pairs` adds two pairs: glyph `faint` on `bg`, and `faint` on `surface` for hover.
- **`shell/groups.rs`**:
  - `Layout` gains `title_tools: Option<TitleTools>`, planned before the strip.
  - `title_buttons` (the eye and ⌘) goes to the corner bar and to the strip only while `title_tools` is `None`.
  - Each bar keeps its own `+` and close-group.
- **`shell/tab_bar.rs`**: a minimal change. `plan_strip` now takes `Option<TitleButtons>`: a signature change, one line in the body and the doc comment. Line 204 is not touched, because the bar's `Option` is decided in `groups.rs`.
- **`shell/mod.rs`**: the title cell's drag areas are now:
  - left of the toggle;
  - from the toggle to the eye;
  - right of the `+`.

  They never cover the plates. The `render` slot from A2 is unchanged.
- **`KNOWN-GAPS.md`**: "Title cell (UX1)" now describes the new placement in place of the old "left for a follow-up" bullet.

## Tests

- **New:**
  - `tests/groups.rs`: `title_tools_at_sidebar_right_edge`, `bar_loses_eye_and_launcher_when_title_has_them` (Above, Below and Left positions), `hidden_sidebar_restores_bar_buttons` (corner bar and strip, then shown again), `drag_region_excludes_title_tools`, `plus_opens_new_tab_in_focused_group` (also checks that ⌘ opens the launcher).
  - `title_tools::tests::title_tools_pairs_meet_4_5`.
- **Updated:** `title_cell_has_only_the_lights_and_the_toggle`. With the sidebar shown, the cell now holds the toggle and the three plates; with it hidden, only the toggle.
- **Red step:** all six group tests failed before the implementation.
- **Still passing:** `drag_region_excludes_buttons_in_every_position` and `contrast_pairs_meet_4_5`.
- **GPUI Gate:** `cargo fmt --check` ok; `cargo clippy --all-targets -- -D warnings` clean; `cargo test --no-fail-fast` 371 passed, 0 failed.
- **Main Gate:** not run, because no main-workspace crate changed.

## Deviations

1. **`tab_bar.rs` line 204 is not edited.** The bar gets `title_buttons: None` from `groups.rs`. Only `plan_strip`'s parameter type changes in `tab_bar.rs`, to stay out of G1's way.
2. **Focused group at plan time.** The `+` takes the group that is focused when the layout is planned, stored in `TitleTools::group`. This avoids adding an `Intent` variant. Any focus change redraws, so the group is current.

## Concerns

- **Merge with G1.** G1 touches `tab_bar.rs`; the overlap is only `plan_strip`'s signature and its call in `groups.rs`. If G1 changes `plan_strip`, keep both changes.
- **Narrow sidebar.** When the sidebar is too narrow for the plates to clear the toggle, `title_tools_rects` returns `None` and the eye and ⌘ go back to the bar. This is intended, but the buttons visibly jump while the sidebar is being resized across that width.

## Owner hand checks

With the sidebar shown:
- The eye, ⌘ and `+` sit at the right edge of the title cell, level with the toggle.
- The top-right bar (or the strip when the bars are at the side or below) has no eye or ⌘. Each bar still has its `+`, and its close-group when there are two or more groups.
- Clicks:
  - The eye toggles CHANGES; its accent dot shows when there are uncommitted changes.
  - ⌘ opens the launcher.
  - `+` opens the launcher under the focused group.
- Dragging the gap between the toggle and the eye moves the window; the plates themselves do not drag it.

Hide the sidebar (⌘B): the bar's eye and ⌘ come back as before.

## Follow-up (after review)

Commit `5390c23` (after 8de2e16):
1. `plus_opens_new_tab_in_focused_group` now targets the second group (focused after the split, not the `GroupId(1)` fallback) and asserts `launcher_group == Some(second)`.
2. `groups::plan` reads the selected worktree (`epoch_pending` filter) once; the `+` group and the bars' focus both come from it.

GPUI Gate: fmt ok; clippy `--all-targets -D warnings` clean; `cargo test --no-fail-fast` 371 passed, 0 failed.
