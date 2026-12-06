# Task 10 report: phase-4 check

Worktree /Users/admin/WebstormProjects/22nd-p4-t10, branch ui-p4-t10 (base 0a938bb, includes Tasks 1-9). One fix commit: 6a97858. Nothing pushed.

## Step 1: commands (all clean)
cargo fmt --check; clippy --workspace --all-targets; clippy --workspace; clippy --workspace --target x86_64-pc-windows-msvc --all-targets; cargo test --workspace (all ok); TWENTY2ND_SCHEME=light cargo test -p twenty2nd (773 passed, 3 ignored); `scripts/icon/make-icon.sh --check` rc 0. After the fix: clippy (3 variants), app tests Dark and Light (773 passed each) re-run clean.

## Step 2: Cargo.lock
`git diff 35eb24f -- Cargo.lock`: new packages are `window-vibrancy 0.8.1` and `windows-version 0.1.7` only. No objc2* line changed.

## Step 3: RAM / CPU / GPU (release, measure-rss.sh copy with SETTINGS_JSON and GPU sampling, --idle 10)
Repo set: only the 22nd repo (phase-2/3 method), 3 terminals. Load: other agents were between cargo runs; `ps` total CPU 20-60 % at the end of runs (includes the app and WindowServer), no cargo/rustc running. A real GitHub request is made at each fresh-home launch (auto check), one curl per run. CPU is indicative, RSS is decisive.

| run | app RSS | daemon | sum | idle CPU app / daemon | app GPU | WindowServer GPU |
|---|---|---|---|---|---|---|
| phase 2 baseline | 112.5 | 7.5 | 120.0 | 0.40 / 0.10 | | |
| phase 3 Settings closed | 112.5 | 7.6 | 120.1 | 0.20 / 0.10 | | |
| Classic, 22nd Dark (run 1) | 117.5 | 7.6 | 125.1 | 0.30 / 0.20 | 0.05 % | 1.55 % |
| Classic, 22nd Dark (run 2) | 117.8 | 7.8 | 125.6 | 0.20 / 0.10 | 0.04 % | 1.47 % |
| Glass, 22nd Dark (run 1) | 117.8 | 7.5 | 125.3 | 0.30 / 0.10 | 0.07 % | 1.79 % |
| Glass, 22nd Dark (run 2) | 118.7 | 7.4 | 126.1 | 0.40 / 0.10 | 0.06 % | 1.69 % |
| Glass, 22nd Dark (after fix build) | | | 125.5 | 0.30 / 0.10 | 0.06 % | 1.80 % |
| Moss, Classic | 117.6 | 7.6 | 125.2 | 0.30 / 0.10 | 0.05 % | 1.61 % |
| Mist (Light), Classic | 117.3 | 7.6 | 124.9 | 0.20 / 0.10 | 0.06 % | 7.5 % first run (outlier), 1.57 % on re-run |
| Glass, 22nd Light | 118.0 | 7.5 | 125.5 | 0.10 / 0.10 | 0.03 % | 1.71 % |

Also with 9 temp repos (script default): Classic 124.8 / 125.7 MB, Glass 125.5 / 125.3 MB, idle CPU 0.50 % / 0.10 % for all four runs.

- RSS: +5.0 MB over phase 3 (120.1 to 125.1-125.6), well under 150 MB. Not isolated per task (themes, icons embedded, update thread, window-vibrancy); the PNG icons (five variants) are the likely share. Imported/Moss/Mist: no difference from 22nd Dark.
- Idle CPU: 0.1-0.4 % app, 0.1-0.2 % daemon; within 0.5 pp of phase 2 (0.40 / 0.10) in every run. Nothing repaints continuously.
- Classic on macOS now uses a transparent window: idle CPU 0.2-0.3 % vs phase 3's 0.20 %, app GPU 0.04-0.05 %. No rise visible beyond noise.
- Glass cost vs Classic: RSS +0.3 to +1.1 MB (limit +10); idle CPU +0 to +0.2 pp (within noise; limit +0.5); app GPU +0.02 pp (0.05 to 0.07 %); WindowServer GPU +0.2 pp (about 1.5 to 1.7 % to 1.7 to 1.8 %); WindowServer CPU +0.1-0.3 pp (4.7 to 4.9 %). Glass passes P5 under quieter conditions than the spike.
- Retina: the only displays are two 1920x1080 panels at 1x. Glass P2 at real 2x is NOT verified (spike's emulation only).

## Step 4: update flow (release build)
- Fresh home: launch auto-checks; General shows "22nd is up to date, v0.1.0 · checked just now"; settings.json gets `last_update_check` {at_unix, channel stable, latest_tag v0.1.0}.
- "Check now": one `curl -q --silent --proto =https --max-time 15 --max-filesize 1048576 -H Accept: application/vnd.github+json --write-out %{http_code} https://api.github.com/repos/tiendat2204/22nd/releases/latest` seen in `ps`; `at_unix` advanced; card back to up to date.
- Relaunch of the same home within a day: no curl in `ps` over 8 s; settings.json `last_update_check` byte-identical.
- Offline (HTTPS_PROXY pointed at a closed port, fresh home): card reads "Couldn't check for updates / Offline or GitHub unreachable", no `last_update_check` written. Did not toggle the machine's network.

## Hand checks (macOS, real app, input through orca computer with --restore-window and small CGEvent/osascript helpers)
- Theme import via the native file dialog (Settings > Themes > Import...): opens as a sheet "Import a Ghostty or iTerm theme"; picked a 20-line Ghostty file (`Mikubit`) via Go to folder; it appeared in the Dark list ("Mikubit") and `<data root>/themes/mikubit.theme` was written; selecting it repainted the main window with its colours (screens) and wrote `dark_theme: "imported-mikubit"`. Note: the macOS Vietnamese Telex input source garbled typed file names ("Sunset Test" became "Sunet Tet") inside the dialog; that is the OS IME, not the app.
- Glass toggle in Settings > Interface: Classic to Glass and back, sampled the main window at about 6 fps for 5 s each way: one clean transition per toggle, no black/white sidebar frame in any sample (60 fps flash probe from the spike not re-run), settings.json `interface_style` follows.
- App icon: tile selection (Auto/Night/...) works and stores `app_icon`; the Dock icon itself was NOT verified (Dock not capturable here; `NSRunningApplication.icon` returns the same image for every choice). Owner should look at the Dock.
- Update card Check now: pass (above).
- Glass in Light: screenshots on white, black and saturated red desktops (below). Sidebar, tab row, status rows and footer text all read; sidebar tint is #e0-#f0 grey over black/white, with a pale pink over red. 22nd Light and Paper checked.

## Screenshots
/Users/admin/WebstormProjects/22nd-p3/.superpowers/sdd/2026-12-05-ui-refresh-p4/t10-screens/
- Main window: main-dark, main-dark-hc, main-dark-saigon, main-dark-moss, main-dark-amber, main-light, main-light-paper, main-light-mint, main-light-mist, main-imported (Mikubit), main-offline-no-badge.
- Themes page: settings-themes-{dark, dark-hc, dark-saigon, dark-moss, dark-amber, light, light-paper, light-mint, light-mist, imported}.
- General page (update card + icon tiles): settings-general-{dark, dark-moss, light, light-paper, light-mist, imported, offline}, settings-general-dark-captionfix (after the fix), settings-general-icon-terminal. Interface page: settings-interface-{dark, light}.
- Glass: glass-dark-onwhite, glass-dark-onblack, glass-light-onwhite, glass-light-onblack, glass-light-onred, glass-paper-onblack (capture shows a small unrelated floating "Timer" widget of the owner's desktop at bottom right).
- Dock icons: not captured (dock-icon-*.png are 32 px NSRunningApplication images and identical; ignore them).

## Fix (6a97858)
`settings: App icon tiles leave room for Auto's two-line caption inside the card`. "Follows the colour scheme" wrapped to two lines and ran past the bottom edge of the App icon card (tile height was preview + 40). Tile height is now preview + 58 (`TILE_TEXT_H`). Verified in the release app (settings-general-dark-captionfix.png); general tests, clippy x3 and app tests in both schemes pass.

## Differences vs mockup v5 / items for the owner (none changed)
1. Fonts: monospace everywhere vs the mockup's proportional UI font (known from phase 3).
2. Settings search field: placeholder/typed text sits near the field's top, not vertically centred with the magnifier (every screenshot; carried from phase 3, item 7).
3. Fresh-install behaviour: the first launch checks GitHub at once because `last_update_check` is empty. By spec (once a day); worth knowing for screenshots and tests.
4. Themes page: nothing in the page marks which dark/light card belongs to the other scheme; the inactive scheme's selected card keeps its outline (22nd Dark outlined while in Light/Mist). Probably intended ("in use" label marks the active list).
5. Main window header line "01 REPOS · 01 TREES · ..." is clipped on the left with a long data-root name (temp homes only; real data roots are shorter, but the text is the folder name, not a project).
6. Glass in Light barely tints the sidebar over a white desktop (nearly identical to Classic); over black it is clearly grey. Glass in Dark keeps a dark sidebar over white. Both read well; whether the mockup's stronger translucency is wanted is a design call.
7. Window traffic lights are drawn faded when the window is not key (macOS default), so screenshots of background windows look washed out.

## Not verified
Glass P2 at real 2x (no Retina display); Dock icon change; Windows (not run); 60 fps flash probe not re-run; network-off via the system switch (proxy used instead); 403/429/404 responses against real GitHub (covered by unit tests only).

## Cleanup
All apps, daemons and the backdrop window were stopped (verified none left); temp homes under /tmp removed; target/release deleted; nothing written to ~/.claude, ~/.codex or ~/.claude.json. Scratch helpers (wins, click, lum, backdrop, m.sh) stay in the session scratchpad only.
