# Spike: the Settings window host (phase 3, task 1)

**Decision: `HOST = Host::Viewport` on macOS and Windows** — a second native window drawn
with `egui::Context::show_viewport_immediate` (`crates/app/src/settings_window/host.rs`).
The in-window sheet (`Host::Sheet`) is built and tested as the fallback; switching is the
one `HOST` const. Windows is decided on the cross-compile only (see below).

## Why immediate, not deferred

Pages borrow `&mut AccountsPanel` and `&mut NotifyGlue`; a deferred viewport's callback is
`'static + Send + Sync` and cannot. Cost of immediate: the main window and Settings repaint
together (egui runs the Settings pass inside the main pass).

## Measurements (macOS, release build, `scripts/measure-rss.sh`, 9 repos, 3 terminals)

Machine shared with other agents' builds. Each run started only when no `cargo`/`rustc`/test
binary was running; 1-minute load average 4.0–5.2 during the runs (10 cores).

| run | idle | 22nd RSS | daemon RSS | 22nd idle CPU | daemon idle CPU |
|---|---|---|---|---|---|
| Settings closed | 10 s | 112.7 MB | 7.4 MB | 0.30 % | 0.00 % |
| Settings open (`TWENTY2ND_OPEN_SETTINGS=1`) | 10 s | 114.4 MB | 7.6 MB | 0.60 % | 0.10 % |
| Settings closed | 30 s | 110.9 MB | — | 0.33 % | 0.06 % |
| Settings open | 30 s | 113.6 MB | 7.7 MB | 0.26 % | 0.10 % |

- RSS delta with Settings open: **+1.7 to +2.7 MB** (limit +10 MB).
- Idle CPU with Settings open: 0.26–0.60 % (limit ≤ 1 %), not continuous; the 10 s figure
  is within `ps` time resolution (0.01 s ≈ 0.1 %) noise. Settings closed: 0.30–0.33 %
  (phase-2 reference 0.40 %).
- Sum app + daemon ≤ 122 MB (limit 150 MB).
- Confirmed with System Events during the "open" run: the process has two windows,
  `22nd` 1280×800 and `Settings` 860×620.

## Checks

- Headless (`settings_window::host::tests`, with a stand-in for eframe's immediate
  renderer): one Settings viewport after opening twice, `ViewportCommand::Focus` sent once
  on the re-open; the close button and ⌘W close only Settings (the root gets no `Close`);
  ⌘Q in Settings sends `Close` to the root (so the quit guard asks); a closed window draws
  nothing and requests no repaint; builder title/size/min size and the Mac title-bar flags;
  the sheet draws inside the main viewport, centred 860×620, clamped to the window minus
  24 px, closes on ⌘W.
- Closing the main window ends the eframe run, which drops every viewport: no orphan
  Settings window (eframe behaviour; immediate viewports have the root as parent).
- The Accounts screen's early return in `WorkspaceView::ui` also draws Settings (an
  immediate viewport not shown in a pass is closed by egui).
- By hand on macOS, still for the owner: ⌘, / reopen focuses Settings (⌘, lands in Task 3),
  typing in Settings never reaches the terminal, ⌘W closes only Settings, ⌘Q from Settings
  goes through the quit guard. Not driven by the builder: the desktop was shared with other
  agents' app windows, so synthetic keystrokes could not be aimed reliably.
- Windows: `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D
  warnings` clean; the builder sets no title-bar flags there, so Settings gets the native
  frame like the main window. **Windows run: owner check.** If it shows a blocker (focus,
  frame, > +10 MB), set `HOST` to `Host::Sheet` under `cfg(windows)`.

## Notes for later tasks

- If the sheet ever becomes the host: `WorkspaceView::ui` takes ⌘W (and the other
  shortcuts) through `take_commands` before the sheet draws, so it must skip them while the
  sheet is open (as it does for the launcher); and the sheet's radii go on the shape-audit
  whitelist.
- Settings repaints with the main window (immediate viewport): pages should not request
  continuous repaints.
