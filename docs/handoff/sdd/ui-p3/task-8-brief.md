### Task 8: General and Notifications pages, reopen on launch

**Files:**
- Modify: `crates/app/src/settings_window/general.rs`, `crates/app/src/settings_window/notifications.rs`, `crates/app/src/layout.rs`, `crates/app/src/workspace_view.rs` (`new` reads the setting)
- Test: those files' tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`; Task 2 `Settings.reopen_on_launch`; `NotifyGlue::chip()`, `NotifyGlue::update_config`.
- Produces:
  - `layout::load_for_launch(path: &Path, reopen: bool) -> LayoutFile` — `reopen` → `load(path)`; else `load(path)` with `worktrees` cleared and `selected` kept (`sidebar_hidden`, `collapsed` kept); live daemon sessions are still adopted as tabs by `reconcile` (my call: the toggle never kills or hides running terminals). `WorkspaceView::new` takes `reopen: bool` (main passes `settings.reopen_on_launch`; Harness passes true).
  - `pub fn reveal_command(path: &Path, p: Platform) -> (String, Vec<OsString>)` — Mac `open <path>`, Windows `explorer.exe <path>` (System32 path via `twenty2nd_os::winpath::system32_exe`); `pub fn reveal(path: &Path)` spawns it detached, errors to `eprintln!` only.
  - General page, card "Startup": `toggle_row("Reopen tabs and panes on launch", sub "Takes effect next launch")`, `toggle_row("Keep the computer awake while agents run")` → `notify.update_config(|c| c.keep_awake = v)` (spec call 12), `info_row("Data folder", value = tilde path)` → click `reveal(data_root)`.
  - Notifications page, card "Agents" (spec call 5): `toggle_row("Notifications", sub "When an agent waits for you or finishes")` → `notifications_enabled`, `toggle_row("Claude")` → `notify_claude`, `toggle_row("Codex")` → `notify_codex`. No per-event, Dock badge or sound rows.
  - `LABELS` for both pages.

- [ ] **Step 1: Write the failing tests** `reopen_off_starts_without_saved_tabs` (layout with two worktrees' tabs + `sidebar_hidden` → no tabs, `sidebar_hidden` kept), `reopen_off_still_adopts_live_sessions`, `reveal_command_per_platform`, `keep_awake_row_writes_notify_json` (temp root; toggle → `notify.json` has `keep_awake: false`, `settings.json` untouched), `notification_rows_follow_notify_config`, `no_unbacked_notification_rows` (recorded labels are exactly the three).
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `settings: General and Notifications pages, reopen on launch`.

