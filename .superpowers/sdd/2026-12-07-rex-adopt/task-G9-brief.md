### Task G9: agent hook status on the Accounts page (S)

**Files:** Modify `crates/app-gpui/src/settings_window/pages/accounts.rs`.
- Consumes: S9 `hook_status`, `install_hooks`.
- Produces: per tool a row "Status hooks: Installed / Outdated / Missing / Not 22nd's" with "Install" / "Repair" (writes only under the data root) and, for Codex, the opt-in toggle with the note "Replaces a notify program set in your Codex config while 22nd runs it"; the toggle persists `Settings::codex_hook` (A0b; set, then `settings_changed`), which `codex_hook_env` reads at the next spawn.
- [ ] **Step 1: Tests:** `hook_row_shows_status`, `repair_rewrites_outdated_file`, `codex_toggle_needs_confirmation`.
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: agent hook status rows`.

---

