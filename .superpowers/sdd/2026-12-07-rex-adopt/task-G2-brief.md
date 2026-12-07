### Task G2: Dock badge (S)

**Files:** Modify `crates/app-gpui/src/app_icon.rs` (`set_badge`), pump call from A2.
- Produces: `app_icon::set_badge(count: u32)` with `count = NotifyGlue::badge(core.phase_counts())` (read in one `with`) → `NSApp.dockTile.setBadgeLabel:` (`""` for 0), main thread only (FW3 guard), called only when the value changes; `BadgeSink` trait with a fake for tests.
- [ ] **Step 1: Tests:** `badge_set_only_on_change`, `badge_zero_clears`, `badge_follows_matrix` (blocked switch off → not counted).
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: Dock badge`.

