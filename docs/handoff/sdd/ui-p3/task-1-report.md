# Task 1 report: Spike, the Settings window host

**Status:** DONE_WITH_CONCERNS (the Windows run and the macOS keyboard checks still need the owner)
**Branch / commit:** `ui-p3-t1` @ `dc7d5af` (base 43b901e), worktree `/Users/admin/WebstormProjects/22nd-p3-t1`

## Built
- `crates/app/src/settings_window/host.rs`: `Host { Viewport, Sheet }`, `HOST = Host::Viewport`
  (both platforms), `VIEWPORT = "22nd-settings"`, `HostState::{new, request_focus}`,
  `show(ctx, state, body) -> HostOut { close }`.
  - Viewport: `show_viewport_immediate`, builder title "Settings", 860×620, min 640×420; Mac
    `fullsize_content_view(true)`, `titlebar_shown(false)`, `title_shown(false)` (cfg macos);
    Windows has no flags, so it gets the native frame. Sends `Focus` once after `request_focus`.
    `close` = the viewport's `close_requested()` or ⌘W/Ctrl+W (`Modifiers::COMMAND`) inside it.
    ⌘Q (`MAC_CMD`) inside it sends `Close` to `ViewportId::ROOT`, so the existing quit guard
    runs. Close/keys are read only when the class is `Immediate`; when embedded (headless
    harness) the input is the main window's.
  - Sheet: two Foreground `Area`s, a click-eating scrim (`t().bg` at 60 %) and a panel 860×620
    centred, clamped to the window minus 24 px, radius 10, `t().rule` hairline; closes on ⌘W.
- `crates/app/src/settings_window/mod.rs`: `SettingsWindow::{new, with_host, open, close,
  is_open, show_with}` (+ `Default`). `open` on an open window requests focus.
- `workspace_view.rs`: field `settings_window`, `settings_window_ui` called at the very end
  of `ui` (after the launcher and `maybe_save`) with the placeholder title "Settings"
  (`fonts::strong(15.0)`, `t().fg`, beside the traffic lights on Mac); also called just
  before the Accounts screen's early `return` (an immediate viewport not shown in a pass is
  closed by egui). `TWENTY2ND_OPEN_SETTINGS=1` opens it in `WorkspaceView::new` (first frame).
- `main.rs`: `mod settings_window;`.
- `docs/handoff/sdd/ui-p3/spike-settings-window.md`: decision and numbers.

## Spike result
**Viewport (native second window, immediate) on macOS and Windows.**
Release build, `scripts/measure-rss.sh`, 9 repos, 3 terminals. Each run started only once no
cargo/rustc/test binary was running (other agents' builds had been running just before);
load average 4.0–5.2 on 10 cores during the runs.

| run | 22nd RSS | daemon | 22nd idle CPU | daemon CPU |
|---|---|---|---|---|
| closed, idle 10 s | 112.7 MB | 7.4 MB | 0.30 % | 0.00 % |
| open, idle 10 s | 114.4 MB | 7.6 MB | 0.60 % | 0.10 % |
| closed, idle 30 s | 110.9 MB | – | 0.33 % | 0.06 % |
| open, idle 30 s | 113.6 MB | 7.7 MB | 0.26 % | 0.10 % |

RSS delta +1.7 to +2.7 MB (limit +10); idle CPU with Settings open ≤ 0.6 % (limit 1 %), not
continuous. System Events confirmed two windows in the "open" run: `22nd` 1280×800 and
`Settings` 860×620.

## TDD
- RED: wrote the tests in `host.rs` plus a `mod.rs` with only `pub mod host;` →
  `cargo test -p twenty2nd settings_window::` failed to compile: `unresolved import
  crate::settings_window::SettingsWindow`, `unresolved imports super::Host, super::VIEWPORT`.
- First run after implementing failed on test plumbing (epaint "Dropped TexturesDelta"
  panic in the test helper; fixed by clearing `textures_delta`), then GREEN: 8 passed.
- Tests (stand-in immediate renderer via `Context::set_immediate_viewport_renderer`,
  `set_embed_viewports(false)`): `open_twice_keeps_one_viewport_and_focuses_it`,
  `the_viewport_is_860_by_620_at_least_640_by_420`, `close_request_closes_settings_only`,
  `cmd_w_in_settings_closes_settings_only`, `cmd_q_in_settings_asks_the_main_window_to_close`,
  `closed_window_draws_nothing` (no viewport, body never run, root `repaint_delay ==
  Duration::MAX`), `sheet_host_draws_inside_the_main_viewport`, `the_sheet_fits_a_small_window`.

## Verification
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D
  warnings`, `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D
  warnings`: clean. `cargo fmt --all -- --check`: clean.
- `cargo test --workspace`: all pass (app 596 passed, 3 ignored; no flaky reruns needed).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 596 passed, 3 ignored.

## Files changed
crates/app/src/main.rs, crates/app/src/workspace_view.rs (+39), crates/app/src/settings_window/{mod.rs,host.rs} (new), docs/handoff/sdd/ui-p3/spike-settings-window.md (new).

## Self-review
- Only the struct field, the `new` init/env hook, one call at the end of `ui` and one before
  the Accounts early return touch `workspace_view.rs`; no settings.rs; no new deps.
- `Host::Sheet` and `SettingsWindow::is_open` carry `cfg_attr(not(test), allow(dead_code,
  reason))`: nothing outside tests uses them yet (Task 3 will use `is_open`).
- Colours only from `t()`; the sheet's radius 10 matches the rounded language.

## Concerns
1. **Windows run: owner check** (no Windows machine; cross-compile clippy only).
2. macOS hand checks not done by the builder: typing in Settings not reaching the terminal,
   ⌘W, ⌘Q through the quit guard, reopen focus (⌘, arrives in Task 3). The desktop was shared
   with another agent's app window ("22nd glass spike") that took focus, so synthetic
   keystrokes could not be aimed; one System Events keystroke attempt ("zzz") likely landed
   in that other app instead. The headless tests cover the logic; per-window input routing
   is egui/eframe's (each viewport has its own InputState).
3. Extra edit beyond "one call at the end": the Accounts-screen early `return` also calls
   `settings_window_ui`, else Settings would close whenever the Accounts screen opens.
   Merge with Task 2 should be trivial (middle of `ui`, not the top).
4. Sheet fallback only: the main window's `take_commands` consumes ⌘W before the sheet
   draws; if the sheet is ever chosen, `ui` must skip shortcuts while it is open, and its
   radii go into the shape audit whitelist. Not needed with the viewport host.
5. Immediate viewport repaints with the main window (both passes run together); measured
   cost is small but pages must not request continuous repaints.
