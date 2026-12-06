### Task 8: Glass spike

**Files:**
- Create: `spikes/glass/Cargo.toml` (`twenty2nd-glass-spike`; `eframe = "0.38"`, `window-vibrancy`: newest release that uses `raw-window-handle` 0.6), `spikes/glass/src/main.rs`, `spikes/glass/README.md`
- Modify: root `Cargo.toml` (`members += "spikes/glass"`)

**Interfaces:**
- Produces: the README "Result" table (platform, OS version, GPU, P1–P6, RSS Classic/Glass, idle CPU, idle GPU, verdict, date). Task 9 reads it. A platform with no recorded row counts as FAIL.
- Spike app:
  - Window: `with_transparent(true)`. Mac: `with_fullsize_content_view(true).with_titlebar_shown(false)`. Windows: `with_decorations(false)`, the same as 22nd's custom frame.
  - Layout: a 240 px sidebar and a 38 px title row, filled with `#0b0b0e` at alpha 140 (mockup `rgba(11,11,14,.55)`). The main area holds two opaque `#16181d` panes (radius 11, 8 px gap) with 40 lines of Plex-like mono text and a line that changes once per second.
  - `clear_color` is `[0.0; 4]` in Glass and opaque `#0b0b0e` in Classic. `--classic` starts in Classic; the key `G` toggles live.
  - Vibrancy is applied once from `ui(.., frame)` (`eframe::Frame: HasWindowHandle`):
    - Mac: `apply_vibrancy(frame, NSVisualEffectMaterial::Sidebar, Some(NSVisualEffectState::FollowsWindowActiveState), None)`.
    - Windows: `apply_mica(frame, Some(true))`; on `Err`, `apply_acrylic(frame, Some((11, 11, 14, 140)))`; on `Err` again, print "glass unavailable" and stay Classic.
    - Toggling off uses `clear_vibrancy`/`clear_mica`/`clear_acrylic`.
- Pass criteria (all must hold on the platform):
  - **P1** The blurred desktop shows through the sidebar and title row only, not through the panes.
  - **P2** Pane text is crisp at 1× and 2× with no halo or fringe, and the panes stay opaque during resize.
  - **P3** None of these causes a black or white flash, or a stale frame lasting more than one frame: resize, move, full screen (Mac), maximise (Windows), minimise/restore, focus loss.
  - **P4** `G` toggles both ways live.
  - **P5** After 10 s idle: RSS(Glass) − RSS(Classic) ≤ 10 MB; idle CPU Glass ≤ Classic + 0.5 pp; idle GPU ≤ 1 % (Activity Monitor "% GPU" / Task Manager) in both.
  - **P6** Windows: Windows 10 falls back to Classic without an error dialog. Mica/Acrylic works with `decorations(false)`.

- [ ] **Step 1:** Write the spike and the README. The README gives Windows run steps in the style of `spikes/win-conpty/README.md` and lists P1–P6.
- [ ] **Step 2:** `cargo build -p twenty2nd-glass-spike --release`; Windows clippy is clean.
- [ ] **Step 3:** Run it on macOS. Measure RSS with `ps -o rss=` after 10 s idle in each mode, CPU with `ps -o %cpu=` over 10 s, and GPU in Activity Monitor. Record the macOS row.
- [ ] **Step 4:** Hand the Windows run to the owner (Windows 11 machine). Record the Windows row when it comes back; until then it reads "not run = FAIL".
- [ ] **Step 5: Decide.**
  - At least one PASS → Task 9 runs for the passing platforms.
  - Both FAIL → remove `spikes/glass` from the workspace members (keep the README with the results so `window-vibrancy` leaves `Cargo.lock`), skip Task 9. `glass_supported()` stays `false` and the Interface row stays hidden; nothing else changes.
- [ ] **Step 6: Commit** `spike: Glass (vibrancy / Mica) cost and behaviour, results`.

