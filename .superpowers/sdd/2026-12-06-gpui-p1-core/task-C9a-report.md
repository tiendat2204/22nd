# Task C9a report: view-models (sidebar, status line, `Measure`)

**Status:** DONE. Commit `be0ac54` on `gp-c9a` (base `5732a78`), in `/Users/admin/WebstormProjects/22nd-gp-c9a`. Not pushed or merged.

## What moved where

| Core module | Contents | What app keeps |
|---|---|---|
| `core::models::measure` (new) | `TextStyle`, `Measure`, `ellipsize`, `fit_width`, plus `fit_width_by` (see deviation 2) | `draw::fit_width` (same signature, now calls `fit_width_by`) and `pub use measure::ellipsize` |
| `core::models::sidebar` (new) | `WorktreeRow`, `RepoRow`, `StatusCounts`, `SidebarModel` (`totals`), `Totals`, `SidebarAction`, `two_digits`, `counts_line`, `repo_hue -> Rgba`, `delta_color(_, &design::Theme) -> Rgba`, `repo_language`, `SideRegions`, `side_regions(geom::Rect)`, `ListRow`, `list_layout -> Vec<(ListRow, (f32, f32))>`, `row_fill`, `worktree_cells`, `branch_max_x`, `footer_buttons`, `fit_widths`, and every layout const (all `pub`) | every painter fn (`show` … `worktree_row`), `fit`, the captions, the shape audits, plus thin egui-typed wrappers (`side_regions`, `list_layout`, `row_fill`, `worktree_cells`, `branch_max_x`, `footer_buttons`) so the painters and the external callers (`workspace_view`, `accounts_screen_tests`) don't change |
| `core::models::status` (new) | `Notice`, `Focus`, `StatusModel`, `Part`, `Segment`, `prio`, `segments`, `keep_by_priority`, `clock_text`, `uptime`, `diff_text`, `changed_text`, `Detail`, `UItem`, `usage_items`, `choose_usage_detail`, `usage_tooltip`, `LOCATION_SHARE`, `NOTICE_SHARE`, `sync_badges`, the usage sizes (`LOGO_PT`, `BAR_W`, `BAR_H`, `USAGE_GAP`, `USAGE_GROUP_GAP`, `ICON_W`), and a re-export of `NotifyChip`/`StatusAction` (from `core::notify`, not redefined) | `fit_text`, the width fns, `text`/`part`/`usage_part`/`sep`, `status_line`, `chip_menu`, `logo_texture`, and re-exports for its outside users |
| `core::models::clock` (new) | `local_time`, `clock_of(unix)`, `now_unix`, `hms` (unix `localtime_r`, Windows through `windows-sys`) | re-exported via `status_line::{local_time, now_unix}` |
| `core::accounts::quota` (C10 carry-over) | `clock_of(SystemTime)` and `cell` | `quota.rs` keeps `level_color` (the `Color32` wrapper), `BAR_MAX_H` and `draw_bar`. Callers (`quota::cell`, `quota::clock_of`) get the core items through the existing glob re-export. |
| `design::status` | `BadgeKind` (moved from `ui::badge`), `BadgeKind::caps()`, `badge_text` (moved from `ui::badge`) | `ui::badge` re-exports `{badge_text, AgentState, BadgeKind}`. `badge_look` is unchanged. |

- `PainterMeasure<'a>(pub &'a egui::Painter)` is in `app/src/egui_adapt.rs`. It maps Body/Side/Status/Cap/Strong(s) to `fonts::{body, side, status, cap, strong}`, Mono(s) to `draw::mono`, and SideHead to `fonts::side_title`.
- `status_line::fit_text` now runs core `fit_width(&PainterMeasure(painter), s, Status, max_w)`. That is the same font and the same search as before, and it gives `PainterMeasure` a non-test caller.
- `geom::Rect::shrink2` was added, matching egui (used by `row_fill`).
- Cargo:
  - core gains `[target.'cfg(windows)'.dependencies] windows-sys = { version = "0.61", features = ["Win32_Foundation", "Win32_System_Time"] }`.
  - The lock file changes by one line (core → windows-sys).
  - app drops `Win32_System_Time`, which nothing in app uses any more.

## Tests

- **Moved to core, 1:1:**
  - sidebar, 8 tests: `totals_count_rows`, `regions_have_no_accounts_block`, `list_rows_fit_13_px_text`, `repo_hue_is_stable_and_in_palette`, `fit_widths_shares_the_room`, `delta_text_reads_on_selected_and_hovered_rows`, `counts_line_mockup`, `repo_language_markers`.
  - status_line, all 15 pure tests.
  - `controls::sync_badges_follow_the_upstream`, because `sync_badges` moved.
  - quota, the 4 tests C10 left in app: `unknown_after_success_is_dash`, `cells_for_every_state`, `quota_cell_shows_dash_for_unavailable`, `unknown_keeps_the_last_good_value_in_the_reason`.
  - `draw::ellipsize_keeps_short_and_cuts_long`.
- **Edits to moved tests were type swaps only:**
  - `Rangef::new(a, b)` became `(a, b)`.
  - `egui::Rect` became `geom::Rect`.
  - The sidebar test helpers `wt_row`/`demo_model`/`r` were copied into core, because the app render tests still use them.
  - `flat` uses `design::status::badge_text`.
  - App test `repo_square_takes_the_repo_hue` wraps the hue in `c32(..)`.
- **New tests:**
  - `measure::fit_width_with_fixed_advance`: 7.0 per char, `"abcdefghij"` in 49.0 gives `"abcdef…"`, and a string that fits comes back whole.
  - `draw::fit_width_matches_painter` (app): `draw::fit_width` with `fonts::status()` and core `fit_width(&PainterMeasure, …, Status, …)` agree on five strings.
  - `ui/tests/badges.rs::caps_follow_the_badge_font`: for every kind, design's `BadgeKind::caps()` equals `badge_look(k).font.caps`. This guards the moved `badge_text`.
- **TDD note:** the two brief tests were written together with the moved code, not run red first. Both pass.
- **Workspace test count:** 1630 before, 1633 after.
- **Gate, all clean on the first run, with no flakes:**
  - clippy ×3 with `-D warnings`
  - `fmt --check`
  - `cargo test --workspace --no-fail-fast`: 1625 passed, 0 failed
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 516 passed, 3 ignored
  - `cargo tree` UI-crate grep on core and design: prints nothing
  - `check-standalone.sh`: ok

## Deviations and concerns

1. **`BadgeKind` and `badge_text` moved to `design::status`.** The brief didn't list this.
   - `Part::Badge(BadgeKind)` and the segment tests (`flat` uses `badge_text`) need them framework-free.
   - The gpui status line will need the same text.
   - `badge_text` now decides case with `BadgeKind::caps()` instead of `badge_look(k).font.caps`. The new ui test proves the two agree for every kind.
   - design is touched by other tasks too; the change is additive (plus removals in `ui::badge`).
2. **`draw::fit_width` delegates to core `fit_width_by`, not to `fit_width(&PainterMeasure)`.**
   - Its callers (`tabs.rs`, `launcher.rs`, `workspace_view.rs`) pass arbitrary `FontId`s that don't map to a `TextStyle`.
   - So core exposes `fit_width_by(s, max_w, width_fn)`, which holds the binary search; `fit_width(m, s, style, max_w)` is a one-line wrapper over it.
   - `PainterMeasure` is used by `status_line::fit_text` and by the agreement test.
3. **`SideRegions` is generic:** `SideRegions<R = geom::Rect>` with a `map` method. app's `sidebar::SideRegions` is `model::SideRegions<egui::Rect>`. This avoided duplicating the struct, and gpui can map it to its own rect type.
4. **`TextStyle::SideHead` maps to `fonts::side_title()`** (the `WORKTREES` Doto face). The head's meta line is measured in `Mono(FONT_CAP_SIZE)`, which `Mono` already covers.
5. **Theme source:** `repo_hue` and the segment colours read `design::theme::t()`; the egui painters convert with `c32`. The ui mirror is derived from the same design theme (Review Focus 2/3), so the bytes are the same.
6. **Visual check:** egui colours and layout are unchanged by construction (same arithmetic, same fonts, same search). All egui frame and audit tests pass in both schemes. I didn't do a manual visual check.
