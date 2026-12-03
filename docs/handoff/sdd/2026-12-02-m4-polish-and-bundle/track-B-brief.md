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


# Track B: `.app` bundle (B1-B2 parallel; B3 after M2 B2.2 + I2)

### Task B1: Bundle layout and Info.plist

**Files:**
- Create: `scripts/bundle.sh`, `scripts/tests/bundle-test.sh`
- Modify: `.github/workflows/ci.yml` (step `scripts/tests/bundle-test.sh`; integration edit 7)

**Interfaces:**
- Produces: `scripts/bundle.sh [--bin-dir DIR] [--out DIR] [--icon FILE] [--no-sign] [--install] [--install-dir DIR]`; last stdout line is the bundle path. Defaults: `cargo build --release -p twenty2nd -p twenty2nd-daemon` and binaries from `target/release`; `--out target/bundle`; `--icon crates/app/assets/icon/22nd.icns`; `--install-dir /Applications`. `--bin-dir` skips the build.

```
22nd.app/Contents/Info.plist
22nd.app/Contents/PkgInfo                          "APPL????"
22nd.app/Contents/MacOS/22nd                       0755
22nd.app/Contents/MacOS/22nd-daemon                0755
22nd.app/Contents/Resources/22nd.icns
22nd.app/Contents/Resources/licenses/{LICENSE,OFL-Doto.txt,OFL-IBMPlexMono.txt}
```
Info.plist via `plutil -create xml1` + `plutil -insert`: `CFBundleExecutable` `22nd`, `CFBundleIdentifier` `io.github.tiendat2204.22nd`, `CFBundleName`/`CFBundleDisplayName` `22nd`, `CFBundleIconFile` `22nd`, `CFBundlePackageType` `APPL`, `CFBundleInfoDictionaryVersion` `6.0`, `CFBundleDevelopmentRegion` `en`, `CFBundleShortVersionString` = `CFBundleVersion` = text after the last `@` or `#` of `cargo pkgid -p twenty2nd`, `LSMinimumSystemVersion` `11.0`, `LSApplicationCategoryType` `public.app-category.developer-tools`, `NSHighResolutionCapable` true, `NSSupportsAutomaticGraphicsSwitching` true, `NSHumanReadableCopyright` `MIT License`. Assemble in `<out>/.22nd.app.tmp.<pid>`, remove the old `<out>/22nd.app`, `mv` into place; a trap removes the temp dir on failure; a missing binary or icon exits 1 naming the path.

- [ ] **Step 1: Write failing test** `scripts/tests/bundle-test.sh` (fake binaries `cp /bin/echo`; fixture icon `sips -s format icns` from a PNG made by `sips`); cases printing `PASS <name>`: `layout_and_exec_bits`, `plist_keys` (each key via `plutil -extract <key> raw`), `version_matches_cargo`, `licences_copied`, `rerun_replaces_and_leaves_no_temp`, `out_dir_with_spaces`, `missing_icon_fails`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement** (`set -euo pipefail`, quoted paths, no `eval`).
- [ ] **Step 4: Run** the test (7 PASS), then `scripts/bundle.sh` for real and `open target/bundle/22nd.app`.
- [ ] **Step 5: Commit** `build: scripts/bundle.sh assembles 22nd.app`

### Task B2: Ad-hoc signing and opt-in install

**Files:**
- Modify: `scripts/bundle.sh`, `scripts/tests/bundle-test.sh`

**Interfaces:**
- Signing (default): `xattr -cr <tmp app>`; `codesign --force --sign - --identifier io.github.tiendat2204.22nd.daemon Contents/MacOS/22nd-daemon`; `codesign --force --sign - --identifier io.github.tiendat2204.22nd <tmp app>`; `codesign --verify --strict --verbose=2` must pass before the swap. `--install`: when `<install-dir>/22nd.app` exists with another `CFBundleIdentifier`, exit 1 with `refusing to replace <path>: not a 22nd bundle`; else `ditto` into `<install-dir>/.22nd.app.tmp.<pid>`, remove the old bundle, `mv` into place, print `installed <path>`; if `pgrep -x 22nd` finds a running app also print `quit and reopen 22nd to switch to the new build (sessions are kept)`. Never kills a process.

- [ ] **Step 1: Write failing tests:** `codesign_verifies` (`--verify --strict` on bundle and daemon; `codesign -dv` shows `Signature=adhoc` and both identifiers), `no_sign_flag_skips_signing`, `install_into_dir` (`--install --install-dir $TMP/apps`), `install_refuses_foreign_bundle` (pre-made `$TMP/apps/22nd.app` with id `com.example.other` stays untouched, exit 1), `install_replaces_own_bundle`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `scripts/tests/bundle-test.sh`. Expected: 12 PASS.
- [ ] **Step 5: Commit** `build: ad-hoc codesign and opt-in install`

### Task B3: Daemon path from the bundle; bundle swap keeps sessions

**Files:**
- Create: `crates/app/src/bundle_paths.rs` (tests inline), `crates/daemon/tests/bundle_upgrade.rs`, `scripts/tests/bundle-upgrade.sh`
- Modify: `crates/app/src/wiring.rs` (one call; integration edit 5), `crates/app/src/main.rs` (`mod bundle_paths;`)

**Interfaces:**
- Consumes: `DaemonClient::{connect_or_launch, connect_upgrading}`, `build_id`, `Paths` (M2 0.2, A4, B2.2).
- Produces: `pub fn bundle_paths::daemon_exe(current_exe: &Path) -> io::Result<PathBuf>` = `canonicalize(current_exe)?.with_file_name("22nd-daemon")`; `wiring::make` passes `daemon_exe(&std::env::current_exe()?)?`.
- `bundle_upgrade.rs` tests are `#[ignore]` and read `BUNDLE_A`, `BUNDLE_B`; `bundle-upgrade.sh` makes A with `scripts/bundle.sh --out $TMP/a`, copies the release binaries with mtime +2 min (`touch -t`) into a bin dir, makes B with `--bin-dir … --out $TMP/b`, then runs `cargo test -p twenty2nd-daemon --test bundle_upgrade -- --ignored --test-threads=1` with `TWENTY2ND_HOME` under `/tmp`.

- [ ] **Step 1: Write failing tests:** inline `daemon_exe_is_sibling`, `daemon_exe_resolves_symlink` (symlink outside the bundle → path inside it). `bundle_upgrade.rs`: `bundle_swap_takes_over` (Review Focus 1: A's daemon runs `sh -c 'echo $$ > F; cat'`; `connect_upgrading(paths, B daemon)` → build == `build_id(B daemon)`, pid in F alive, Input `x\r` echoes), `alternating_bundles_keep_sessions` (A → B → A → B: same id listed and echoing after each), `ditto_copy_is_same_build` (`ditto A C`; upgrading to C keeps the daemon pid), `launchd_env_shell_is_utf8_login` (Review Focus 2: A's daemon started with `env -i HOME=$HOME PATH=/usr/bin:/bin:/usr/sbin:/sbin`, cwd `/`; spawn `CommandSpec::login_shell()`; Input `locale charmap; echo $PATH\r` → `UTF-8` and a PATH different from launchd's).
- [ ] **Step 2: Run** `cargo test -p twenty2nd daemon_exe` and `scripts/tests/bundle-upgrade.sh`. Expected: FAIL.
- [ ] **Step 3: Implement.** If `launchd_env_shell_is_utf8_login` fails, the fix is in `twenty2nd-term` (M1-owned): stop and ask the coordinator.
- [ ] **Step 4: Run** both. Expected: 2 + 4 PASS.
- [ ] **Step 5: Commit** `feat: resolve the daemon inside 22nd.app; bundle swap keeps sessions`

---

