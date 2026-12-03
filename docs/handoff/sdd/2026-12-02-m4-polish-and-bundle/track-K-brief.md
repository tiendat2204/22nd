# 22nd: M4 Portfolio UI, Icon and `.app` Bundle Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 22nd matches the owner's chosen mockups (layout 2 "terminal native" with the spec-sheet sidebar from layout 1, icon A), and ships as an ad-hoc-signed `22nd.app` that carries both binaries and keeps running sessions when the bundle is replaced.

**Architecture:** A new crate `twenty2nd-ui` holds the design system: tokens generated at compile time from one `key = value` file whose values come from the mockup HTML, Doto/Plex SemiBold registration, a square `egui::Style`, painters (pixel-snapped hairlines, hatch, `+` marks), small frameless widgets and a shape auditor that fails tests on rounded, shadowed, outlined or dashed shapes. It is built while M2 Track D still owns `crates/app/src/**`; a restyle track then applies it to Track D's views and M3's account picker. A small additive protocol message gives the app the foreground process name, pid and start time for pane headers and the agent info panel. A bash bundler assembles, signs and optionally installs the `.app`; M1's build-id takeover handles bundle replacement.

**Tech Stack:** Rust stable, egui/eframe 0.38 (no new runtime crate), build.rs codegen (std only), Swift + CoreGraphics/AppKit (icon generator, dev-time only), `iconutil`, `sips`, `plutil`, `codesign`, `ditto`, `screencapture`, bash.

**Spec:** `docs/superpowers/specs/2026-12-02-22nd-design.md` (binding: "Ý định và lý do" item 2, "Phản mục tiêu", "Tiêu chí thành công", "Quyết định cho M4" incl. the sidebar amendment). Mockups (binding for look, spacing and colour): `.superpowers/design/ui-2-terminal-native.{html,png}` (everything except the sidebar), `.superpowers/design/ui-1-spec-sheet.{html,png}` (sidebar only), `.superpowers/design/icon-a.png` + `src/icons.swift` (icon). Builds on `docs/superpowers/plans/2026-12-02-m1-m2-daemon-and-workspace.md` and `docs/superpowers/plans/2026-12-02-m3-accounts.md`.

## Tracks and dependency graph

```
G1 record choice ─> T0 ui crate + tokens ─> S1─S4 style system ──────────────────────┐
G1 ──────────────> K1 icon master ─> K2 icon 16/32 px ──────────────────────────────┤
B1 bundle ─> B2 sign + install ─> B3 daemon path + bundle swap ─────────────────────┤
P1 session detail msg ─┬───────────────────────────────> R1─R5 restyle ─────────────┴─> V1─V2 verify
P2 git diffstat ───────┘                                    ▲
external gates: P, B3 need M2 merged (B2.2 + I2); R needs S, P, M2 Track D + I, M3 Track U + I
```

- Branch `m4` is cut from `m1-m2` once M2 Track 0 is merged. Each track: `git worktree add ../22nd-m4-<track> -b m4/<track> m4`, rebase on `m4` before merging.
- **G1** first (minutes, no waiting: the owner already chose). **T0** next. **S**, **K**, **B1-B2** run in parallel after T0 (K and B1 do not need T0's code).
- **P** and **B3** start when M2 (through Track I) is merged into `m4`. **R** starts when S, P, M2 and M3 (Tracks U and I) are merged. **V** last.

| Track | Tasks | Owns (only this track edits these while it runs) |
|---|---|---|
| G | 1 | `docs/design/m4/**` |
| T0 | 1 | root `Cargo.toml` (members), `crates/app/Cargo.toml` (+1 line), `crates/ui/{Cargo.toml,build.rs}`, `crates/ui/src/{lib,tokens_schema}.rs`, `crates/ui/assets/design.tokens` |
| S | 4 | `crates/ui/src/{fonts,style,paint,widgets,audit}.rs`, `crates/ui/assets/fonts/**`, `crates/ui/tests/**` |
| K | 2 | `scripts/icon/**`, `crates/app/assets/icon/**`, `scripts/tests/icon-test.sh` |
| B | 3 | `scripts/bundle.sh`, `scripts/tests/bundle-test.sh`, `scripts/tests/bundle-upgrade.sh`, `crates/app/src/bundle_paths.rs`, `crates/daemon/tests/bundle_upgrade.rs`, `.github/workflows/ci.yml` |
| P | 2 | integration edits 8-9 below, `crates/agent/src/proc_start.rs`, `crates/git/src/diffstat.rs`, `crates/daemon/tests/detail.rs`, `crates/git/tests/diffstat.rs` |
| R | 5 | integration edits 2-4 below, `crates/app/src/{chrome,status_line,info_panel,visual_check}.rs` |
| V | 2 | `scripts/measure-startup.sh`, `scripts/screenshot.sh`, `scripts/visual/window-id.swift`, `crates/app/src/startup_probe.rs`, `docs/m4-report.md`, `README.md` |

**Integration edits into files M1-M3 own (the only ones allowed; existing public names, signatures and tests stay as M1-M3 define them, additions are listed):**
1. `crates/app/Cargo.toml`: `twenty2nd-ui = { path = "../ui" }` (T0).
2. `crates/app/src/theme.rs`: `BG, FG, DIM, FAINT, SURFACE, HAIRLINE, GREEN, YELLOW` become aliases of token consts; `install_fonts` composes `twenty2nd_ui::fonts::with_ui_fonts`; Plex Regular/Bold TTFs stay where they are (R1).
3. `crates/app/src/main.rs`: viewport options, `style::apply`, window icon, frame layout (R1); `mod` lines for new files (B3, R, V1); startup probe hook (V1).
4. `crates/app/src/{sidebar,tabs,workspace_view,dialogs,terminal_view,accounts_view}.rs`: drawing code and metrics only (R2-R4). Pure helpers may be added.
5. `crates/app/src/wiring.rs`: daemon path via `bundle_paths::daemon_exe` (B3).
6. `scripts/measure-rss.sh`: `--app <path to 22nd.app>` option (V1).
7. `.github/workflows/ci.yml`: bundle test step (B1).
8. `crates/proto/src/msg.rs` (append `ClientMsg::Detail`, `DaemonMsg::Detail`, `SessionDetail`; `PROTOCOL_VERSION` 1 → 2; `HANDOFF_VERSION` and `HandoffMsg` unchanged), `crates/client/src/{backend,daemon,in_process}.rs` (`Backend::detail` with a default body), `crates/daemon/src/conn.rs` (answer `Detail`), `crates/agent/src/lib.rs` (`pub mod proc_start;`) (P1).
9. `crates/client/src/workspace.rs` (`DiffStat`, `Workspace::diffstat` with a default body), `crates/git/src/{lib,git_workspace}.rs` (`pub mod diffstat;` + override) (P2).

## Global Constraints

- macOS arm64 only. No webview/Chromium in any form. Never log credentials or tokens; never show process argv (only the executable's basename); committed screenshots use neutral fixture repos, never the owner's client repo names.
- Spec colours: background `#09090b`, text `#fafafa`, secondary `#a1a1aa`, `#71717a`, surface `#27272a`; no rounded corners; must not look like a default egui app or a copy of Orca.
- Owner rejects anything generic: no outline boxes, floating widgets/popups, dashed frames, cursor labels, rounded corners, drop shadows, painted circles. Status dots in the terminal-native parts are the text glyphs `●`/`○` from the mockup, not painted circles; the sidebar uses 6×6 squares.
- Success criteria: idle RSS of `22nd` + `22nd-daemon` with 9 repos and 3 open terminals ≤ **150 MB**; launch to usable < **1 s**.
- Code MIT. Doto and IBM Plex Mono are SIL OFL 1.1; their licence texts ship next to the TTFs and inside the bundle.
- Dependencies pinned to exact minor versions; M4 adds no runtime crate (`twenty2nd-ui` depends on `egui = "0.38"` only). Only T0 edits manifests; a track needing a dependency stops and asks the coordinator.
- Ad-hoc signature only (`codesign --sign -`), no notarization (spec). `/Applications` is written only with `--install`.
- Bundle id `io.github.tiendat2204.22nd`; daemon signing identifier `io.github.tiendat2204.22nd.daemon`.
- Test-first wherever there is logic: token parsing, geometry and layout math, shape audit, text formatting, protocol, git parsing, bundle and icon script output, startup probe.

## Decisions this plan takes

- Design system in a new crate `crates/ui` (`twenty2nd-ui`) so it is built in parallel with M2 Track D and M3 Track U.
- Tokens: one `crates/ui/assets/design.tokens` file; `build.rs` turns it into `const`s, so M2's `theme::FG`-style constants keep their names at zero runtime cost and a bad token is a compile error. Values come from the mockup HTML (table below), which supersedes the portfolio where they differ (e.g. hairline `#27272a`, hatch pitch 10 px, Doto weight 900).
- Doto ships as one static Black (wght 900, ROND default) instance cut from the variable font with fonttools at dev time; it is used only for `22nd` (title cell) and `WORKTREES` (sidebar head), the two places the mockups use it. Plex Mono SemiBold (weight 600 in both mockups) is bundled for repo rows, the active tab and status chips.
- The selected sidebar row uses the mockup HTML's `--sel` `#141416` behind the 2 px `FG` bar; the spec's wording says "nền surface", but the HTML the owner approved is the exact value.
- Layout: terminal-native frame (title row 36, status line 24), sidebar column 300 px (layout 2's width; the spec-sheet content fits with its 14 px padding). The spec-sheet sidebar keeps layout 1's two faint `+` marks where the sidebar's right rule meets the title row and the status line.
- Pane header shows the foreground program's **basename** (`claude`, `cargo`), not its argv; argv may hold secrets and ends up in screenshots. Agent info panel rows: `agent`, `state`, `pid`, `uptime`, `diff`, `files`, `ahead` (+ `behind` when > 0). `tokens` is dropped: only derivable by scraping Claude's screen text. pid/uptime/program name come from a new additive `Detail` request (P1); `PROTOCOL_VERSION` becomes 2 so a new app never sends `Detail` to an old daemon (M2 B2.2 already upgrades across a protocol mismatch through `Takeover`, whose messages are unchanged).
- The agent info column (230 px) and the hatched gutter appear only when the pane is at least 760 px wide; narrower panes give the terminal the full width.
- Tab bar hint shows only bound shortcuts: `⌘T new  ⌘D split  ⌘N worktree` (the mockup's `⌘K run` has no command).
- Keyboard focus on buttons and fields is shown with `+` corner marks in `FG`, never an outline ring. Text fields are frameless with a hairline underline and a cell-sized inverted block cursor; blink is a 500 ms step via `request_repaint_after`, only while focused.
- Dialogs (M2 D6, M3 U1) are one full-width band over a hatch scrim: hairline rules above and below, title as an inverted SemiBold chip like the status line's `[22nd]`. M3's floating account popup becomes the same band (spec-sheet rows); the sidebar shows the per-tool account as two spec rows above the totals.
- Hairlines and hatch are 1 point wide rounded to whole physical pixels and snapped (crisp at 1×, 1.5×, 2×).
- Uptime and clock repaint only while the window is focused (1 s / next minute); no repaint while unfocused or idle otherwise.
- Headless shape audit on `Context::run_ui` output is the CI "square everything" check (no GPU). Real-window `screencapture -l` shots are compared to the mockups by the owner, locally.
- Icon: the mockup's `icons.swift` is moved to `scripts/icon/` and reduced to direction A; geometry kept as approved (macOS grid body 824² with its corner radius and shadow: that is the system icon shape, not app UI). 16/32 px use the simplified variant: body + "22" only, cells snapped to whole pixels. `.icns` is committed; the bundler does not run Swift.
- Bundle via `scripts/bundle.sh` (no xtask): temp dir + `mv` swap, `plutil` for the plist, `xattr -cr` before signing, daemon signed before the bundle (no `--deep`), version from `cargo pkgid -p twenty2nd`, `LSMinimumSystemVersion` `11.0`, category `public.app-category.developer-tools`.
- Daemon path = sibling of the canonicalized `current_exe()`. Alternating a dev build and the installed bundle hands the daemon over each time; sessions survive, accepted.

## Design tokens (from the chosen mockups and the portfolio)

| Token key | Value | Source |
|---|---|---|
| `color.bg` / `color.fg` | `#09090b` / `#fafafa` | `--bg`/`--fg` (= portfolio `.dark`) |
| `color.dim` / `color.faint` | `#a1a1aa` / `#71717a` | `--dim`/`--faint` |
| `color.surface` | `#27272a` | `--surf` |
| `color.rule` | `#27272a` | `--rule` (1 px borders) |
| `color.rule_soft` | `#18181b` | ui-1 `--rule2` (rows inside a repo group) |
| `color.selected` | `#141416` | ui-1 `--sel` (selected worktree row, behind the 2 px `FG` bar) |
| `color.hatch` | `#1f1f22` | `--hatch` line colour |
| `color.running` / `color.waiting` | `#4ade80` / `#facc15` | `--run`/`--wait` (also `➜` and `✗` in prompts) |
| `color.destructive` | `#7f1d1d` | portfolio `--destructive` (Delete hover) |
| `font.body_size` / `font.body_line` | `12.5` / `20` | ui-2 body |
| `font.term_size` / `font.term_line` | `12.5` / `19` | ui-2 `.term` |
| `font.side_size` / `font.side_line` | `12` / `18` | ui-1 body |
| `font.cap_size` / `font.cap_tracking` | `10` / `1.2` | ui-1 `.cap` (uppercase, .12em) |
| `font.state_size` / `font.state_tracking` | `10` / `0.8` | ui-1 `.st` (RUN/WAIT/IDLE, .08em) |
| `font.status_size` | `12` | ui-2 `.status` |
| `font.title_size` | `18` | ui-2 title `22nd` (Doto 900) |
| `font.side_title_size` / `font.side_title_tracking` | `26` / `0.52` | ui-1 `WORKTREES` (Doto 900, .02em) |
| `hatch.pitch` | `10` | `repeating-linear-gradient(135deg, … 1px, transparent 0 50%) / 10px 10px`: rising `/` lines, 10 px horizontal pitch |
| `mark.arm` / `mark.stroke` | `11` / `1` | ui-1 `.x` (faint) |
| `layout.sidebar_width` | `300` | ui-2 grid |
| `layout.title_height` / `layout.status_height` | `36` / `24` | ui-2 grid rows |
| `layout.tab_pad` | `14` | ui-2 `.tab` |
| `layout.pane_header_height` | `30` | ui-2 `.phead` |
| `layout.pane_pad_x` / `layout.pane_pad_y` | `16` / `10` | ui-2 `.phead`, `.term` |
| `layout.info_width` / `layout.info_min_pane_width` | `230` / `760` | ui-2 `.body` column; threshold is a plan decision |
| `layout.side_pad` | `14` | ui-1 |
| `layout.side_head_height` | `78` | ui-1 `.shead` as rendered |
| `layout.side_cols_height` / `layout.side_repo_height` / `layout.side_row_height` | `24` / `28` / `24` | ui-1 `.cols`/`.repo`/`.wt` |
| `layout.side_row_indent` | `26` | ui-1 `.wt` padding-left |
| `layout.side_delta_width` / `layout.side_agent_width` | `44` / `58` | ui-1 grid columns |
| `layout.side_square` / `layout.side_select_bar` | `6` / `2` | ui-1 `.st i`, `inset 2px 0 0` |
| `layout.side_foot_row_height` | `24` | ui-1 `.spec` |
| `layout.status_pad` | `12` | ui-2 `.status > span` |
| `cursor.blink_ms` | `500` | plan decision |

## Review Focus

1. The installed bundle is replaced (rm + copy, `ditto` keeping mtimes, or alternating `/Applications/22nd.app` and `target/bundle/22nd.app`) while its daemon runs agents: the next launch takes over and every session survives each swap. Tests in B3 (`bundle_swap_takes_over`, `alternating_bundles_keep_sessions`).
2. Launched from Finder/Dock with launchd's environment (PATH `/usr/bin:/bin:/usr/sbin:/sbin`, no `LANG`, cwd `/`): shells are still UTF-8 login shells with the owner's PATH. Test in B3 (`launchd_env_shell_is_utf8_login`).
3. Long or non-ASCII names in the sidebar (`Dự án 1`, a 60-char branch): the branch is cut with `…` inside its column and never overlaps the Δ and AGENT columns; nothing renders as tofu. Test in R2 (`long_names_truncate_before_columns`).
4. Scale 1.0/1.5/2.0 and the 800×500 minimum window: hairlines and hatch stay whole physical pixels, the info column hides below 760 px panes, title/tab/status rows do not overlap the traffic lights. Tests in S3 (`snap_*`) and R5 (`whole_app_audit_at_scales`, `narrow_window_layout`).
5. The foreground program changes under a pane (agent exits back to `zsh`, a new `claude` starts): header and info panel follow within a second, never show a stale pid or uptime. Tests in P1 (`detail_follows_foreground_change`) and R3 (`info_panel_hidden_without_agent`).

---


# Track K: icon (parallel, after G1)

### Task K1: Icon generator and master sizes

**Files:**
- Create: `scripts/icon/make-icon.swift` (from `.superpowers/design/src/icons.swift`, direction A only), `scripts/icon/make-icon.sh`, `scripts/tests/icon-test.sh`, `crates/app/assets/icon/{22nd.icns,22nd-256.png}`

**Interfaces:**
- `make-icon.sh [--out DIR] [--check]` runs `swift scripts/icon/make-icon.swift <tmp>/22nd.iconset`, then `iconutil -c icns <iconset> -o <out>/22nd.icns` and copies `icon_128x128@2x.png` to `<out>/22nd-256.png`. Default out `crates/app/assets/icon`. `--check` regenerates into a temp dir and exits 1 if either file differs from the committed one.
- `make-icon.swift` writes exactly: `icon_16x16.png` 16, `icon_16x16@2x.png` 32, `icon_32x32.png` 32, `icon_32x32@2x.png` 64, `icon_128x128.png` 128, `icon_128x128@2x.png` 256, `icon_256x256.png` 256, `icon_256x256@2x.png` 512, `icon_512x512.png` 512, `icon_512x512@2x.png` 1024 (sRGB, 8-bit RGBA). Sizes ≥ 64 px: the mockup's `iconA` drawing (body 824² at (100,100) with its corner radius 185 and shadow, hatch margin band, `SURF` hairline frame with `+` marks, 13×13 unlit grid `#1c1c1f`, lit "22" and dim "nd") rendered at 1024 and drawn into the target size with high interpolation. 16/32 px call `drawSmall` (K2); until K2 lands, `drawSmall` uses the downscaled master. Colours stay as constants in the script, matching `design.tokens`; the strip and B/C directions are dropped.

- [ ] **Step 1: Write failing test** `scripts/tests/icon-test.sh` (bash, `set -euo pipefail`, temp dirs only): runs `make-icon.sh --out $TMP`; `iconutil -c iconset $TMP/22nd.icns -o $TMP/rt.iconset` yields the 10 names; each `sips -g pixelWidth -g pixelHeight` matches; `22nd-256.png` is 256×256; `icon_512x512@2x.png` matches `docs/design/m4/icon-a.png` (`cmp`; the master drawing is unchanged from the approved mockup); a second run gives a byte-identical `.icns`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement**, then `scripts/icon/make-icon.sh`.
- [ ] **Step 4: Run** `scripts/tests/icon-test.sh`. Expected: every check prints `PASS`.
- [ ] **Step 5: Commit** `build(icon): icon A generator and iconset pipeline`

### Task K2: Simplified 16 and 32 px variant

**Files:**
- Modify: `scripts/icon/make-icon.swift`, `scripts/tests/icon-test.sh`, `crates/app/assets/icon/22nd.icns`

**Interfaces:**
- Produces: `func drawSmall(ctx: CGContext, px: Int)` for 16 and 32: `BG` body scaled from the master geometry (no shadow at these sizes), then only "22" from the 5×7 glyph table as solid square cells, cell = 1 px at 16 and 2 px at 32 (two glyphs + 1-cell gap = 11×7 cells), centred and snapped to whole pixels; no "nd", no unlit grid, no hatch, no frame (spec "Quyết định cho M4").

- [ ] **Step 1: Write failing tests** (append to `icon-test.sh`): `small_16_has_only_22` (`icon_16x16.png`: exactly 2×(lit cells of "2") pixels equal `#fafafa`, every other opaque pixel equals `#09090b` within the body; check with a small `swift -e` pixel reader in the test), `small_32_cells_are_2px` (lit runs have even length).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement** and regenerate.
- [ ] **Step 4: Run** `scripts/tests/icon-test.sh`, then view the icon in Finder list view (16 px) and in the Dock after B1; record the owner's OK in the commit body.
- [ ] **Step 5: Commit** `feat(icon): pixel-snapped 16/32 px variant`

---

