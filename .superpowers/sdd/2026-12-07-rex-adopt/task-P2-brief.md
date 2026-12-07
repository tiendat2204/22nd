### Task P2: palette wiring in core (S)

**Files:** Modify `crates/core/src/workspace/commands.rs` (launcher rows at line 316 use `rows_with` when `full_palette`), `crates/core/src/workspace/models.rs` (`launcher_input`, line 209: tab `state` from `attention`, `detail` = blocked `msg` when present), `crates/core/src/prefs/actions.rs` (`apply_setting` body: apply, `settings_changed`).
- [ ] **Step 1: Tests:** `palette_lists_settings_and_gpui_commands_when_on`, `palette_off_equals_today`, `picking_a_setting_applies_and_saves`, `blocked_tab_row_shows_msg`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: launcher as full palette`.

