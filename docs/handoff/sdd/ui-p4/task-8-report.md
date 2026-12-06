# Task 8 report: Glass spike

Status: DONE (macOS PASS; Windows not run, so it counts as FAIL until the owner runs it)
Branch `ui-p4-t8` (worktree `/Users/admin/WebstormProjects/22nd-p4-t8`), base a5d8516, commit **deb06f3**
`spike: Glass (vibrancy / Mica) cost and behaviour, results`. Not pushed or merged.

## Setup

- New crate `spikes/glass` (`twenty2nd-glass-spike`, bin `glass`), workspace member. Deps: `eframe = "0.38"`,
  `window-vibrancy = "0.8.1"` (released 2026-09-22; uses `raw-window-handle ^0.6`, `objc2 0.6` /
  `objc2-app-kit 0.3.2`, `windows-sys 0.60–0.61`), plus `raw-window-handle = "0.6.2"` and (macOS) `objc2 = "0.6.5"`,
  both already in the lock. Optional feature `glow = ["eframe/glow"]` (off by default; its crates are already in
  the lock). `git diff Cargo.lock` adds only `twenty2nd-glass-spike`, `window-vibrancy` and `windows-version`
  (window-vibrancy's own Windows dependency).
- Layout, colours, clear colour, `--classic`, `G`, apply-from-`ui(.., frame)`, Mica → Acrylic → "glass
  unavailable" exactly as the brief. Extras: `F` (full screen), `M` (minimise) and `--zoom 2` as test aids; on
  Windows a drawn — □ × set, draggable title row and 6 px resize edges (needed with `decorations(false)`).
- `spikes/glass/flash_probe.swift`: P3 probe (ScreenCaptureKit window capture at 60 fps + synthetic mouse/key
  input). Checks each frame for black/white flash, see-through sidebar, and content/edge mismatch (stale frame).
- Machine: Mac (Apple M4), macOS 27.0 (26A428), two 1920×1080 displays at 1×, no Retina panel.
- Backdrop for visual checks: a colourful checkerboard PNG in Preview (Preview quit afterwards).

## Findings that change Task 9

1. **macOS: the blur covers everything egui draws.** `apply_vibrancy` adds an `NSVisualEffectView` subview to
   winit's content view; wgpu (raw-window-metal) draws into a `CAMetalLayer` sublayer of that same view's layer,
   so the effect view's layer lands on top: the window shows blur only (repro: `GLASS_NO_LAYER_FIX=1`). Handing
   window-vibrancy the superview (`NSThemeFrame`) instead puts it below the content view but it never draws
   (window is plainly see-through, no blur). Fix used: after `apply_vibrancy`, set `zPosition = 1` on the
   content view's `CAMetalLayer` sublayer(s) (objc2 `msg_send`, once per apply). Holds through resize,
   full screen, minimise and toggling. If the raise fails, the effect is cleared and Glass reports unavailable.
   **Task 9 needs the same step.**
2. **Toggle sequencing.** Switching effect and clear colour in the same frame gave one see-through (unblurred)
   frame per toggle (Metal presents outside the CA transaction). Fixed by two frames: on = effect, then
   transparent clear; off = opaque clear, then remove effect. Afterwards 0 such frames. **Task 9 should do the
   same.**
3. **Windows (predicted, unverified):** wgpu-hal 30 DX12 on a plain HWND offers only `CompositeAlphaMode::Opaque`,
   so Glass would render black there. The spike sets `WGPU_BACKEND=dx12` and
   `WGPU_DX12_PRESENTATION_SYSTEM=Visual` (DirectComposition swapchain, supports alpha; egui-wgpu reads both from
   the env) unless set; `--hwnd` compares with the default; `--features glow -- --glow` is a fallback renderer.
   The owner's run decides which works.

## Criteria (macOS)

| | Result | Evidence |
|---|---|---|
| P1 | PASS | Screenshots over the checkerboard: sidebar and title row show the blurred colours, panes and main area opaque. Pixel diff Glass vs Classic: sidebar region 96 229 / 96 800 pixels differ (blur), pane region 0 / 443 625. |
| P2 | PASS (2× emulated) | 1×: crisp; pane pixels byte-identical to Classic → no halo/fringe. 2×: `--zoom 2` (2 px/pt on a 1× panel) crisp, sidebar text over blur clean. No Retina panel, so true Retina 2× not observed. Panes opaque during resize (probe's edge strips require alpha 255 and #0b0b0e; no see-through frames). |
| P3 | PASS, judged against Classic baseline (see concern) | Probe, 3 runs × 2 modes, ~1 070 frames each: 0 black/white flash, 0 see-through sidebar in all runs (resize corner+edges, move, full screen in/out, minimise + Dock-style restore via AX, focus to Finder and back, G ×2). Live resize: Glass 10/8/9 mismatched frames, Classic 11/5/13; longest consecutive run Glass 2/2/3, Classic 2/2/3. The mismatches are eframe/wgpu live-resize lag (content clipped for 1–3 frames when shrinking), equally present in Classic, i.e. in the app as shipped. One 1-frame scaled snapshot at full-screen entry (OS animation). |
| P4 | PASS | G ×3: Glass → Classic → Glass, title row shows the mode and effect-change count increments by one per toggle (applied once per change). |
| P5 | PASS (CPU/GPU measured under load — re-measure in Task 10) | See below. |
| P6 | n/a on macOS | — |

### P5 numbers (macOS, 10 s idle then 10 s window; 3 runs per mode, medians)

| | Classic | Glass | Rule |
|---|---|---|---|
| RSS | 104.6 / 105.0 / 105.3 → **105.0 MB** | 105.8 / 105.4 / 106.0 → **105.8 MB** | Δ +0.8 MB ≤ 10 ✓ |
| CPU (`ps -o time=` delta) | 0.39 / 0.39 / 0.29 → **0.39 %** | 0.39 / 0.29 / 0.29 → **0.29 %** | Glass ≤ Classic + 0.5 ✓ |
| CPU (`ps -o %cpu=` 1 s samples avg) | 0.29 / 0.04 / 0.00 | 0.52 / 0.34 / 0.07 | noisy decaying average |
| GPU, own process (`accumulatedGPUTime`) | 0.105 / 0.100 / 0.084 → **0.10 %** | 0.115 / 0.097 / 0.075 → **0.10 %** | ≤ 1 % ✓ |
| WindowServer GPU (draws the blur) | 1.79 / 1.77 / 1.58 → 1.77 % | 2.03 / 1.91 / 1.54 → 1.91 % | info; desktop-wide, noisy |

Load conditions (top-3 `ps` snapshot right before each run; runs were gated on no cargo/rustc and top process
< 40 %, but other agents started builds mid-gate): classic#1 launchd 52 %, syspolicyd 19 %; glass#1 Chrome
helper 33 %; classic#2 Orca 26 %, claude 20 %; glass#2 rustc 98 % (another agent); classic#3 `deleted` 76 %,
3 build processes running at its end; glass#3 quiet (claude 9 %, Chrome 7 %). An earlier set (GPU parser bug,
CPU/RSS only) gave the same picture: RSS 98.7–105.5 MB both modes, CPU 0.29–0.48 % both. CPU resolution is
0.1 pp (10 ms over 10 s). The ticking line repaints once a second in both modes; nothing else repaints.
Disk had 4.3–4.6 GB free.

## Verdict

- **macOS: PASS** (P3 judged relative to Classic; CPU/GPU to be re-measured in Task 10). Task 9 runs for macOS.
- **Windows: not run = FAIL** until the owner runs it on Windows 11 (+ Windows 10 for P6) per
  `spikes/glass/README.md` ("Windows: build and run"), then the row is recorded.

## Global constraints

- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean
- Extra: spike with `--features glow`, macOS and Windows targets: clean
- `cargo fmt --all -- --check`: clean
- `cargo test --workspace --no-fail-fast`: 1274 passed, 63 failed — all in `twenty2nd-daemon` integration
  tests (client/daemon/detail/handoff/search: "spawn daemon"/socket waits) plus
  `term::state::tests::header_names_the_alacritty_version_in_cargo_lock` (reading Cargo.lock). They fail within
  0.00–0.7 s at spawn/read time while other agents were building and disk was at 98 %. Rerun once:
  `cargo test -p twenty2nd-daemon -p twenty2nd-term --no-fail-fast` → 226 passed, 0 failed (and the term test
  and `daemon --test detail` passed alone). Treated as load/environment flake; nothing in this task touches
  those crates. The Cargo.lock test still parses the lock fine.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 603 passed, 0 failed.

## Files changed

- `Cargo.toml` (members += `spikes/glass`), `Cargo.lock`
- `spikes/glass/Cargo.toml`, `spikes/glass/src/main.rs`, `spikes/glass/README.md` (P1–P6, macOS and Windows run
  steps, Result table), `spikes/glass/flash_probe.swift` (not in the brief's file list; added so P3 is
  reproducible).

Screenshots (scratch, not committed): `/private/tmp/claude-501/-Users-admin-WebstormProjects-22nd/0ae970be-1151-467b-94e0-643ca567d600/scratchpad/`
`glass4.png` / `classic4.png` (P1), `glass1.png` (blur-only bug), `glass2.png` (theme-frame attempt: see-through),
`z2.png` (2×), `p4-*.png` (toggles), `p3-*/` (probe frames).

## Concerns

1. P3 literal reading: live resize shows content lagging 2–3 frames in **both** modes; I judged P3 against the
   Classic baseline (Glass adds nothing). If the controller reads P3 literally, macOS fails for a reason Glass
   doesn't cause.
2. 2× verified only by emulation (`--zoom 2`); no Retina panel attached.
3. CPU/GPU measured under other agents' load; RSS decisive. Re-measure in Task 10.
4. The macOS fix relies on wgpu putting its `CAMetalLayer` as a sublayer of winit's view (raw-window-metal
   1.1); an eframe/wgpu upgrade could change that. The spike fails closed (Glass unavailable) if no Metal layer
   is found.
5. Windows likely needs the DX12 Visual swapchain (or glow) for any transparency; Task 9 on Windows would have to
   set that for the whole app (affects Classic rendering path too).
6. The probe moves the mouse/keyboard for ~25 s and needs Screen Recording + Accessibility.
