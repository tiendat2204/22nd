# Task 6 report: sidebar toggle

Status: DONE. Worktree 22nd-p2-t6, branch ui-p2-t6.

## Implemented (kept from WIP)
- chrome.rs: TOGGLE_SIZE 28, TOGGLE_RADIUS 6, TOGGLE_LEADING, toggle_rect, toggle_slot (cfg test), toggle_tooltip ("Hide/Show sidebar" + shortcut hint), sidebar_toggle (faint PanelLeft, hover surface plate, pointing hand); title_cell(ui, rect, sidebar_hidden) -> bool, toggle drawn after the drag area.
- tabs.rs: only `TabBarOptions.leading` (default 0.0) and `show` laying the bar right of it.
- workspace_view.rs: Mac click runs Command::ToggleSidebar; Windows toggle drawn from group_bar for the first group's top-row bar.
- sidebar.rs: toggle plate whitelist kept alongside bar/card/inner/pane.

## Changed / fixed (WIP was incomplete)
- Bug: on Mac with the sidebar hidden, the first group's tab bar started at x=0 under the traffic lights/toggle (column = bar_row.union(main)). Top-row bars are now clamped to start at `bar_row.min.x`; body keeps full width.
- Audit: assert_frame_shapes assumed the sidebar visible; pane radii (main) and the toggle plate area now accept the hidden-sidebar layout too (union of both layouts).
- Tests added (group_tests.rs): toggle_button_hides_and_shows_sidebar (Mac + Windows, also runs shape audit), hidden_sidebar_keeps_traffic_lights_room, drag_region_excludes_toggle (Mac + Windows: no StartDrag on press/drag of toggle). visual_check.rs: hidden_sidebar_audit_at_scales (both platforms, ppp 1/1.5/2).

## TDD evidence
RED (before the two fixes above): `cargo test -p twenty2nd toggle` -> toggle_button_hides_and_shows_sidebar FAILED ("non-portfolio shapes: RoundedRect [[8 44]-[1272 768]]"); `cargo test -p twenty2nd hidden_sidebar_keeps` FAILED ("\u{e20a}" under the traffic lights).
GREEN: same commands -> 7 passed / 1 passed; hidden_sidebar_audit_at_scales passed.

## Verification
clippy (all-targets, plain, x86_64-pc-windows-msvc all-targets) clean; fmt --check clean; cargo test --workspace all ok (app 559 passed, 3 ignored); TWENTY2ND_SCHEME=light cargo test -p twenty2nd 559 passed.

## Concerns
- Task 3 will rewrite tabs.rs; the `leading` field/semantics match, `show` hunk is 5 lines. The bar clamp in workspace_view groups_ui is independent of it.
- Windows toggle tooltip/hover only verified via harness, not a real window.
