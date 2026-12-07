### Task G6: launcher as full palette (S)

**Files:** Modify `crates/app-gpui/src/launcher.rs`, `crates/app-gpui/src/keymap.rs` (Launcher-context bindings `ctrl-j`, `ctrl-k`, `ctrl-n`, `ctrl-p`).
- Consumes: P1, P2.
- Produces: SETTINGS section rows with the current value as detail; Tabs rows with a status badge and the blocked `msg` as second line; ⌃J / ⌃N down, ⌃K / ⌃P up.
- [ ] **Step 1: Tests:** `typing_pane_header_lists_its_values`, `enter_on_setting_applies_it`, `needs_you_tabs_listed_first_on_open`, `ctrl_j_k_move_highlight`, `palette_pairs_meet_4_5`.
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: palette rows and list keys`.

