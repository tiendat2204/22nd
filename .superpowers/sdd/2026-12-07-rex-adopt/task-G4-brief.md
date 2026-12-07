### Task G4: Settings rows: Notifications matrix, terminal notifications, Undo Close (S)

**Files:** Modify `crates/app-gpui/src/settings_window/pages/{notifications.rs, interface.rs}`, `crates/core/src/settings_nav.rs` (`extra_labels` body), the gpui nav search (uses `labels` + `extra_labels`).
- Produces: Notifications page: today's card, then "Program activity", a 4-row (Working, Blocked, Error, Done) × 4-column (Tab, Notify, Dock, Sound) toggle grid, and "Terminal notifications" dropdown (Off / Agent tabs / All tabs); Interface page: "Undo close" dropdown (Off / 10 s / 30 s / 1 min / 5 min). All written through core (`NotifyGlue::update_config` for `notify.json`; the settings change followed by `WorkspaceCore::settings_changed` for `settings.json`).
- [ ] **Step 1: Tests:** `matrix_grid_writes_notify_json`, `osc_dropdown_writes_notify_json`, `undo_close_dropdown_writes_settings`, `search_finds_program_activity_rows`, `egui_labels_unchanged` (core: `Page::labels` equal to today's arrays).
- [ ] **Step 2–5:** run, GPUI Gate + Main Gate, commit `app-gpui: activity matrix and undo-close settings`.

