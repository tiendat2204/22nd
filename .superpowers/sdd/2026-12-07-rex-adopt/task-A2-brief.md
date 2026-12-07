### Task A2: gpui scaffold: actions, mount points, module stubs, contrast hooks (S)

**Files:**
- Create (stubs): `crates/app-gpui/src/{notify_mac.rs, sound.rs, activity_view.rs, title_tools.rs, tab_status.rs}`
- Modify: `crates/app-gpui/src/{keymap.rs, lib.rs, palette.rs, app_icon.rs}`, `crates/app-gpui/src/shell/mod.rs`, `crates/app-gpui/src/settings_window/pages/{notifications.rs, interface.rs, accounts.rs}` (empty `rex_rows(...)` calls)

**Interfaces:**
- Consumes: A0 commands and `Features`.
- Produces:
  - actions `UndoClose, ToggleActivity, PrevPrompt, NextPrompt, NavigateBack, NavigateForward` in `actions!` and `command_table!` (`crates/app-gpui/src/keymap.rs:21`, `:99`); bindings from `chord_for` as today; `Activity` key context constant.
  - `palette::contrast_pairs` extends with `tab_status::contrast_pairs(theme)`, `activity_view::contrast_pairs(theme)`, `title_tools::contrast_pairs(theme)` (each empty).
  - `shell/mod.rs`: `core.set_features(Features::GPUI)` at shell creation; `if core.activity_mode() { activity_view::render(...) } else { sidebar(...) }`; `title_tools::render(...)` slot in `title_cell` (line 910); pump hooks `notify_mac::deliver_clicks(...)`, `sound::play_pending(...)`, `app_icon::set_badge(...)` (all no-ops).
- [ ] **Step 1: Write the failing tests:** `every_palette_command_has_an_action` (each `PALETTE` command → `action_for` → `command_of` round-trip; each with a Mac chord has a binding); `shell_sets_gpui_features` (Harness: `core.features == Features::GPUI`); `contrast_pairs_meet_4_5` still passes.
- [ ] **Step 2: Run** `scripts/cargo.sh test keymap shell`. Expected: FAIL.
- [ ] **Step 3: Implement** stubs and mount points.
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: Rex-adopt scaffold (actions, mount points)`.

---

