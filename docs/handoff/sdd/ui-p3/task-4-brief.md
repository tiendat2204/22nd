### Task 4: Pane preferences applied

**Files:**
- Modify: `crates/app/src/workspace_view.rs` (`panes`, `pane_header`, `outline_pane`, `inactive_text` → `Prefs::dim_level`), `crates/app/src/terminal_view.rs` (`set_pane` gains the padding)
- Test: `workspace_view.rs` tests, `group_tests.rs`, `terminal_view.rs` tests

**Interfaces:**
- Consumes: Task 2 `Prefs { pane_style, pane_header, active_outline, inactive_dimming }`, `Prefs::dim_level`.
- Produces: `pub struct PaneMetrics { pub header_h: f32, pub pad: f32 }`; `pub fn pane_metrics(style: PaneStyle) -> PaneMetrics` — Comfortable 36 / 16, Compact 26 / 8 (spec §5); `TerminalView::set_pane(&mut self, surface: Color32, level: f32, pad: f32)`.
- Pane header: `Always` as today; `OnHover` keeps the header row reserved (the grid never resizes on hover) and draws it only while the pointer is over the pane; `Hidden` gives the terminal the whole pane (no header row; buttons reachable through commands only).
- Outline: `Accent` → `t().accent`; `White` → `t().fg` (white in dark themes; my call, keeps colours in `t()`); `Off` → none.
- Dimming: `view.set_pane(fill, if focused { 1.0 } else { prefs.dim_level(t()) }, metrics.pad)`.
- `MIN_PANE` stays computed from the Comfortable metrics.

- [ ] **Step 1: Write the failing tests** `compact_style_shrinks_header_and_padding` (header 26, grid origin 8 px in), `hover_header_reserves_its_row` (grid size equal with and without hover; header shapes only while hovered), `hidden_header_gives_the_body_the_whole_pane`, `outline_follows_setting` (Accent / White / Off stroke colours), `dimming_setting_overrides_theme_default` (`Some(30)` → 0.30; `None` → 0.55 in Dark), `header_buttons_still_work_in_compact`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `panes: pane style, header, outline and dimming from settings`.

