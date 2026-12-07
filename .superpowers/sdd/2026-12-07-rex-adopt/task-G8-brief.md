### Task G8: eye / ⌘ / + at the right edge of the sidebar's title cell (S)

**Files:** Modify `crates/app-gpui/src/{title_tools.rs, shell/mod.rs}` (title cell, line 910), `crates/app-gpui/src/shell/tab_bar.rs` (lines 204 and 403: `title_buttons` only when `title_tools_rects` is `None`).
- Consumes: U1.
- Produces: with the sidebar shown, the three plates sit at the right edge of the title cell over the sidebar (as Rex); the top-right tab bar loses the eye and ⌘ (its own `+` and close-group stay); with the sidebar hidden, today's placement returns; drag regions exclude the plates.
- [ ] **Step 1: Tests:** `title_tools_at_sidebar_right_edge`, `bar_loses_eye_and_launcher_when_title_has_them`, `hidden_sidebar_restores_bar_buttons`, `drag_region_excludes_title_tools`, `plus_opens_new_tab_in_focused_group`, `title_tools_pairs_meet_4_5`. Update `crates/app-gpui/KNOWN-GAPS.md` "Title cell (UX1)".
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: title-cell tools as Rex`.

