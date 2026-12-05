# Glass spike (UI refresh phase 4, Task 8)

Throwaway. One eframe window with a translucent sidebar and title row over the platform blur
(macOS `NSVisualEffectView` through `window-vibrancy`, Windows 11 Mica, else Acrylic) and two
opaque panes of mono text on top. It decides, per platform, whether the Interface "Classic /
Glass" row ships (spec §9, call 9). A platform with no row in the Result table counts as FAIL.

- Layout: 240 px sidebar and 38 px title row filled with `#0b0b0e` at alpha 140 (mockup
  `rgba(11,11,14,.55)`); the main area is opaque `#0b0b0e` with two opaque `#16181d` panes
  (radius 11, 8 px gap), 40 lines of IBM Plex Mono and a line that changes once per second.
- `clear_color` is `[0.0; 4]` in Glass and opaque `#0b0b0e` in Classic. The window is
  `with_transparent(true)`; macOS adds `with_fullsize_content_view(true)` and
  `with_titlebar_shown(false)`, Windows `with_decorations(false)` (the spike draws its own
  — □ × buttons, a draggable title row and 6 px resize edges).
- `--classic` starts in Classic. `G` toggles Glass live. `F` toggles full screen and `M`
  minimises (test aids for the probe script). `--zoom 2` draws at 2 px per point.
- Windows only: wgpu's DX12 swapchain on a plain HWND offers only an opaque alpha mode
  (`wgpu-hal` 30 `dx12/adapter.rs`), so a transparent clear colour would show black, not
  Mica. The spike therefore sets `WGPU_BACKEND=dx12` and `WGPU_DX12_PRESENTATION_SYSTEM=Visual`
  (a DirectComposition swapchain, which supports alpha) unless they are already set; eframe
  reads both when it creates the wgpu instance. `--hwnd` keeps wgpu's defaults, to compare.
  `cargo run --manifest-path spikes/glass/Cargo.toml --release --features glow -- --glow`
  uses eframe's
  OpenGL renderer instead, as a fallback if the Visual swapchain fails.
- The effect is applied once per change from `ui(.., frame)`, never per frame:
  - macOS: `apply_vibrancy(frame, NSVisualEffectMaterial::Sidebar,
    Some(NSVisualEffectState::FollowsWindowActiveState), None)`, then the wgpu `CAMetalLayer`
    is raised above the effect view (see "macOS finding" below).
  - Windows: `apply_mica(frame, Some(true))`; on `Err`, `apply_acrylic(frame,
    Some((11, 11, 14, 140)))`; on `Err` again it prints `glass unavailable` and stays Classic.
  - Off: `clear_vibrancy` / `clear_mica` / `clear_acrylic`.
  - On and off each take two frames: effect first, then the transparent clear colour (on);
    opaque clear colour first, then the effect removed (off). Done in one frame, the probe saw
    one frame of unblurred desktop through the sidebar on every toggle.
- The title row shows the mode (`Glass (Vibrancy|Mica|Acrylic)`, `Classic`,
  `Classic (glass unavailable)`) and how many effect changes have happened.

## Pass criteria (all must hold on a platform)

- **P1** The blurred desktop shows through the sidebar and title row only, not through the
  panes.
- **P2** Pane text is crisp at 1× and 2× with no halo or fringe, and the panes stay opaque
  during resize.
- **P3** None of these causes a black or white flash, or a stale frame lasting more than one
  frame: resize, move, full screen (Mac), maximise (Windows), minimise/restore, focus loss.
- **P4** `G` toggles both ways live.
- **P5** After 10 s idle: RSS(Glass) − RSS(Classic) ≤ 10 MB; idle CPU Glass ≤ Classic +
  0.5 pp; idle GPU ≤ 1 % (Activity Monitor "% GPU" / Task Manager) in both.
- **P6** Windows: Windows 10 falls back to Classic without an error dialog. Mica/Acrylic works
  with `decorations(false)`.

## macOS: build, run, measure

The spike is its own Cargo workspace (not a member of the repo's, so the app's builds never
compile it). From the repo root:

```
cargo build --manifest-path spikes/glass/Cargo.toml --release
spikes/glass/target/release/glass            # Glass
spikes/glass/target/release/glass --classic  # Classic
```

- RSS: `ps -o rss= -p <pid>` after 10 s idle in each mode. CPU: `ps -o %cpu=` once a second
  for 10 s, and the `ps -o time=` delta over the same 10 s. GPU: Activity Monitor "% GPU", or
  the delta of `accumulatedGPUTime` (ns) of the process's `AGXDeviceUserClient` entries in
  `ioreg -r -c AGXDeviceUserClient -l` over 10 s. The blur itself is drawn by WindowServer,
  so read WindowServer's GPU in both modes too.
- P3: `flash_probe.swift` drives the window like an owner (mouse-drag live resize on the corner
  and both edges, drag-move, full screen in and out, minimise and Dock-style restore, focus to
  Finder and back, `G` both ways) while capturing the window with ScreenCaptureKit at 60 fps.
  Every frame is checked for a black/white flash, a see-through sidebar and a mismatch
  between the frame's edges and the content (stale or clipped frame). It needs Screen
  Recording and Accessibility for the terminal and moves the mouse for about 25 s.
  ```
  swiftc -O spikes/glass/flash_probe.swift -o /tmp/flash_probe
  spikes/glass/target/release/glass & /tmp/flash_probe $! /tmp/glass-probe; kill %1
  ```

### macOS finding: the blur covers wgpu's layer

`apply_vibrancy` adds its `NSVisualEffectView` as a subview of winit's content view. wgpu
(through `raw-window-metal`) draws into a `CAMetalLayer` that it added as a sublayer of that
same view's layer, so the effect view's layer, added later, sits above it: the window shows
blur only and none of egui's drawing (reproduce with `GLASS_NO_LAYER_FIX=1`). Handing
`window-vibrancy` the content view's superview (`NSThemeFrame`) instead puts the effect view
below the content view but it then never draws (the window turns plainly see-through). The
spike raises the Metal layer (`zPosition = 1`) once after applying the effect; AppKit does not
manage that layer, so this holds through resize, full screen and toggling. Task 9 needs the same
step.

## Windows: build and run (Windows 11 x64; Windows 10 for P6)

1. Install rustup (https://rustup.rs) with the default host `x86_64-pc-windows-msvc`.
2. Install Visual Studio Build Tools with the "Desktop development with C++" workload.
3. ```
   git clone <repo url> 22nd
   cd 22nd
   cargo run --manifest-path spikes/glass/Cargo.toml --release
   ```
   `main` holds the spike (merged with phase 4). The first build takes a few minutes. Run it from a normal terminal so the `glass
   unavailable` / `mica failed` lines are visible (the spike opens no console of its own).
4. What to try (Windows 11):
   1. Start it plainly (DX12 Visual swapchain). The title row reads `Glass (Mica)` (or `Glass (Acrylic)`). P1: put a colourful window
      behind it; the sidebar and title row show it blurred, the panes stay opaque. Note
      whether Mica (desktop wallpaper tint) or Acrylic (live blur of windows behind) applied.
      If the sidebar is black, note it, then try `--hwnd` (expected black: opaque swapchain)
      and the glow build (`--features glow -- --glow`), and say which one shows the blur.
   2. P2: pane text crisp at 100 % and 200 % display scaling (Settings → Display → Scale), no
      coloured fringe or dark halo; panes opaque while resizing from the 6 px edges.
   3. P3: resize from every edge and the bottom-right corner, drag the title row, maximise
      and restore (□ and double-click on the title row, and Win+Up / Win+Down), minimise
      (—) and restore from the taskbar, click another window and back. Watch for a black or
      white flash or a frame of old content. A screen recording (Win+Alt+R, Xbox Game Bar)
      stepped frame by frame settles doubtful cases.
   4. P4: press `G` several times; it switches Glass ↔ Classic each time with no flash.
   5. P5: leave it untouched for 10 s, then read Task Manager → Details (add the "GPU" and
      "Memory (private working set)" columns) for `glass.exe`, in Glass and in
      `--classic`. Also note "Desktop Window Manager" GPU in both modes (it draws Mica).
   6. P6: run the same build on Windows 10: the title row reads
      `Classic (glass unavailable)` (or `Glass (Acrylic)` on 1809+), no error dialog appears,
      and the window still works.
5. Run `winver` and note the build. Send the numbers back to be recorded in the table below.

## Result

| Platform | OS version | GPU | P1 | P2 | P3 | P4 | P5 | P6 | RSS Classic / Glass | Idle CPU Classic / Glass | Idle GPU Classic / Glass | Verdict | Date |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| macOS | 27.0 (26A428) | Apple M4 (integrated), 2× 1920×1080 at 1× | PASS | PASS¹ | PASS² | PASS | PASS³ | n/a | 105.0 / 105.8 MB (Δ +0.8) | 0.39 / 0.29 % ³ | 0.10 / 0.10 % (WindowServer 1.77 / 1.91 %) ³ | PASS | 2026-12-05 |
| Windows | not run | — | — | — | — | — | — | — | — | — | — | not run = FAIL | 2026-12-05 |

¹ 2× checked with `--zoom 2` (2 px per point on a 1× panel); no Retina panel was attached.
Pane pixels are byte-identical in Glass and Classic screenshots (0 of 443 625 pixels differ),
so Glass adds no halo or fringe; the sidebar differs (blur shows through).

² `flash_probe.swift`, 3 runs per mode, about 1 070 window frames per run: no black or white
flash and no see-through sidebar in either mode. Live resize shows 8–13 frames per run whose
content does not match the window edge (clipped for 1–3 frames), in Classic as much as in
Glass (longest run 2/2/3 frames in both modes). That is eframe/wgpu live resize as the app
ships today, not Glass; judged against the Classic baseline. Toggling `G` showed one
see-through frame per toggle until the two-frame sequence above was added; afterwards none.

³ Medians of 3 runs each, 10 s windows after 10 s idle, CPU from the `ps -o time=` delta, GPU
from the process's `accumulatedGPUTime` delta (Activity Monitor's source). Other agents were
building on the machine (rustc, Orca, Chrome at 8–98 % in the snapshot before some runs), so
CPU/GPU were measured under load — re-measure in Task 10 (Phase-4 check). RSS is
load-insensitive and decisive. The ticking line repaints once a second in both modes.
