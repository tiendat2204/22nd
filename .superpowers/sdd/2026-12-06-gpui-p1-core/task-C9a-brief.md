### Task C9a: view-models: sidebar, status line, `Measure` (M)

**Files:**
- Create: `crates/core/src/models/{mod.rs, measure.rs, sidebar.rs, status.rs, clock.rs}`
- Modify: `crates/core/Cargo.toml` (`[target.'cfg(windows)'.dependencies] windows-sys` with `Win32_System_Time` and `Win32_Foundation`, caret `0.61`, for `clock`); `crates/app/src/sidebar.rs` (keeps every painter fn `show`…`worktree_row`, `fit`, captions); `crates/app/src/status_line.rs` (keeps `fit_text`, the widths, `status_line`, `chip_menu`, `logo_texture`); `crates/app/src/draw.rs` (`fit_width` delegates to core with `PainterMeasure`); `crates/app/src/egui_adapt.rs` (`PainterMeasure`)
- Test: sidebar's pure tests (the ~10 that touch no `Ui`) and status_line's 17 pure tests (move), plus the `draw::fit_width`/`ellipsize` tests if any

**Interfaces:**
- Consumes: C1 `geom`; C2 `Rgba`, `Theme`, tokens; C10 `accounts::quota::{Bar, ProviderUsage}`, `notify::{NotifyChip, StatusAction}`.
- Produces `twenty2nd_core::models::measure`:
  - `pub enum TextStyle { Body, Side, SideHead, Status, Cap, Strong(f32), Mono(f32) }`.
  - `pub trait Measure { fn width(&self, text: &str, style: TextStyle) -> f32; }`.
  - `pub fn ellipsize(s: &str, max: usize) -> String` and `pub fn fit_width(m: &dyn Measure, s: &str, style: TextStyle, max_w: f32) -> String` (the binary search from `draw.rs`).
- Produces `twenty2nd_core::models::sidebar`: `WorktreeRow`, `RepoRow`, `StatusCounts`, `SidebarModel` (`totals`), `Totals`, `SidebarAction`, `two_digits`, `counts_line`, `repo_hue(&Path) -> Rgba`, `delta_color(Option<u32>, &Theme) -> Rgba`, `repo_language`, `SideRegions`, `side_regions(geom::Rect)`, `ListRow`, `list_layout(top, &SidebarModel) -> Vec<(ListRow, (f32, f32))>`, `worktree_cells`, `branch_max_x`, `footer_buttons`, `fit_widths`, and the layout consts (`PAD`, `MIN_W`, `COUNTS_H`, `FOOT_H`, `REPO_H`, `ROW_H`, …).
- Produces `twenty2nd_core::models::status`: `Notice`, `Focus`, `StatusModel`, `Part`, `Segment`, `segments`, `keep_by_priority`, `clock_text`, `uptime`, `diff_text`, `changed_text`, `Detail`, `UItem`, `usage_items`, `choose_usage_detail`, `usage_tooltip`, `LOCATION_SHARE`, `NOTICE_SHARE`.
- Produces `twenty2nd_core::models::clock`: `local_time`, `clock_of`, `now_unix`, `hms` (unix `localtime_r`, windows `windows-sys`).
- Produces `app::egui_adapt::PainterMeasure<'a>(pub &'a egui::Painter)`, implementing `Measure`: `TextStyle` → `fonts::{body, side, status, cap, strong}` and `draw::mono`.

- [ ] **Step 1: Write the failing tests:** move the pure tests. New: `fit_width_with_fixed_advance` (a fake `Measure` at 7.0 per char: `"abcdefghij"` in 49.0 → `"abcdef…"`; a string that fits is returned whole); `fit_width_matches_painter` (in app: `draw::fit_width` and core `fit_width(&PainterMeasure)` agree on five strings).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core models::`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd sidebar status_line` and the Gate (the Windows clippy line covers `clock`).
- [ ] **Step 5: Commit** `core: sidebar and status line models with a Measure trait`.

