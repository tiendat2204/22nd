### Task 4: Pane chrome

**Files:**
- Modify: `crates/app/src/workspace_view.rs` (pane layout ~2491, divider hit-testing ~3649), `crates/app/src/panes.rs` (`split_rect` gap), `crates/app/src/terminal_view.rs` (padding, dimming), `crates/ui/assets/design.tokens` (new layout tokens), `crates/app/src/sidebar.rs` (audit)
- Test: those files' tests

**Interfaces:**
- Produces: tokens `layout.pane_gap = 8`, `layout.pane_radius = 11`, `layout.pane_pad = 16`, `layout.pane_header_height = 36`; `panes::DIVIDER` becomes the gap (8) for layout while `DIVIDER_HIT` stays ≥ the gap; window background `t().window` behind panes and groups; each pane drawn as a rounded rect `t().pane` (inactive: `t().pane_inactive`); active pane outline 1.5 px `t().accent` (inside stroke, radius 11); inactive pane terminal *body* drawn dimmed: `pub fn dim_toward(c: Color32, bg: Color32, level: f32) -> Color32` in `twenty2nd_ui::theme`, level 0.55, applied to cell fg (not to selection fill, cursor, find marks, header); per-frame cache keyed by `(Color32, level)` or reuse the phase-1 per-frame cell colour pass.
- Single-pane tab: still rounded with the gap around it; no outline when the tab has one pane? → keep the outline on the focused pane always (ruling: outline = keyboard focus indicator).

- [ ] **Step 1: Write the failing tests** `panes_are_separated_by_the_gap`, `divider_drag_in_gap_resizes` and `click_in_gap_selects_nothing` (Review Focus 4), `inactive_body_is_dimmed_not_cursor_or_selection`, `dim_toward_endpoints` (`level 1.0` = identity, `0.0` = bg), `active_outline_uses_accent`; audit whitelist radius 11 inside the main area.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.** Terminal grids shrink with the new padding (resize is already sent on size change).
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `panes: rounded gapped panes, accent outline, dimmed inactive bodies`.

