### Task 1: Spike — the Settings window host

**Files:**
- Create: `crates/app/src/settings_window/host.rs`, `crates/app/src/settings_window/mod.rs` (minimal), `docs/handoff/sdd/ui-p3/spike-settings-window.md` (result)
- Modify: `crates/app/src/main.rs` (`mod settings_window;`), `crates/app/src/workspace_view.rs` (field + one call at the end of `ui`, env hook)
- Test: `crates/app/src/settings_window/host.rs` tests

**Interfaces:**
- Produces (`host.rs`):
  - `pub enum Host { Viewport, Sheet }`; `pub const HOST: Host` = the spike's result (per platform with `cfg` if they differ).
  - `pub const VIEWPORT: &str = "22nd-settings"` (the `egui::ViewportId::from_hash_of` source).
  - `pub struct HostState`; `HostState::new(host: Host) -> Self`; `HostState::request_focus(&mut self)`.
  - `pub fn show(ctx: &egui::Context, state: &mut HostState, body: impl FnMut(&mut egui::Ui)) -> HostOut`, `pub struct HostOut { pub close: bool }`. Viewport: `show_viewport_immediate` with `ViewportBuilder` title `"Settings"`, inner size 860×620, min 640×420, Mac `with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)` (traffic lights over the left column, as in the mockup), Windows native frame; sends `ViewportCommand::Focus` once after `request_focus`; `close` = the viewport's `close_requested()` or ⌘W / Ctrl+W inside it; ⌘Q inside it sends `ViewportCommand::Close` to `ViewportId::ROOT`. Sheet: a full-height `egui::Area` over the main window (scrim `t().bg` at 60 %, panel 860×620 centred, clamped to the window minus 24 px) with the same `body`; `close` on ⌘W.
- Produces (`mod.rs`, extended by Task 3): `pub struct SettingsWindow`; `SettingsWindow::new() -> Self` (uses `HOST`); `open(&mut self)` (opens, or focuses when open); `close(&mut self)`; `is_open(&self) -> bool`; `show_with(&mut self, ctx: &egui::Context, body: impl FnMut(&mut egui::Ui))` (draws only while open; closes on `HostOut.close`).
- Produces (`workspace_view.rs`): `WorkspaceView.settings_window: SettingsWindow`, drawn last in `ui` (after the launcher) with a placeholder body (title "Settings" in `fonts::strong(15.0)`); `TWENTY2ND_OPEN_SETTINGS=1` opens it on the first frame (kept for screenshots and `measure-rss.sh`).

- [ ] **Step 1: Write the failing tests** `open_twice_keeps_one_viewport_and_focuses_it` (`ctx.set_embed_viewports(false)`; open, frame, open, frame → the settings `ViewportId` appears once in `FullOutput.viewport_output`, the second frame carries `ViewportCommand::Focus` for it; Review Focus 3), `close_request_closes_settings_only` (close event to the settings viewport → `is_open()` false, root gets no `Close`), `closed_window_draws_nothing` (no settings viewport in the output, no repaint requested), `sheet_host_draws_inside_the_main_viewport`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd settings_window::` — FAIL (module missing).
- [ ] **Step 3: Implement** `host.rs`, the minimal `mod.rs` and the `WorkspaceView` hook.
- [ ] **Step 4: Run** the tests — PASS; then the three clippy commands and `cargo fmt --all -- --check`.
- [ ] **Step 5: Measure and record.** `cargo build --release`; `scripts/measure-rss.sh --idle 10` and `TWENTY2ND_OPEN_SETTINGS=1 scripts/measure-rss.sh --no-build --idle 10` → app RSS delta ≤ 10 MB, idle CPU with Settings open not continuous (≤ 1 %). By hand on macOS: ⌘, / reopen focuses the Settings window; typing in it never reaches the focused terminal; ⌘W closes only Settings; ⌘Q from Settings quits through the existing quit guard; closing the main window closes Settings. Windows: `cargo clippy --target x86_64-pc-windows-msvc` clean; the second window uses the native frame (today's main window also keeps the native title bar, `chrome.rs`); if no Windows machine is at hand, write "Windows run: owner check" in the report. Any blocker on either platform → set `HOST = Host::Sheet` (for that platform) and re-run Step 4. Write the numbers and the decision to `docs/handoff/sdd/ui-p3/spike-settings-window.md`.
- [ ] **Step 6: Commit** `settings: spike the Settings window host (viewport or sheet)`.

