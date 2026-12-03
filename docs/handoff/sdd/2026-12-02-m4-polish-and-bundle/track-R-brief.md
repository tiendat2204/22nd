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


# Track R: restyle (after S, P, M2 Track D + I, M3 Tracks U + I)

Every R task: M1-M3 tests keep passing unchanged; view tests render headless through `Context::run_ui` with `FakeBackend` (M2 D3) extended to serve `detail`, and `MemoryWorkspace::demo()`, and end with `twenty2nd_ui::audit::assert_portfolio_shapes`. Spacing and colour follow `docs/design/m4/ui-2-terminal-native.html` and, for the sidebar, `docs/design/m4/ui-1-spec-sheet.html`; the token table holds the numbers.

### Task R1: Window frame, theme aliases, fonts, status line

**Files:**
- Create: `crates/app/src/chrome.rs`, `crates/app/src/status_line.rs` (tests inline)
- Modify (integration edits 2, 3): `crates/app/src/theme.rs`, `crates/app/src/main.rs`

**Interfaces:**
- Produces: `theme.rs` aliases: `BG = COLOR_BG`, `FG = COLOR_FG`, `DIM = COLOR_DIM`, `FAINT = COLOR_FAINT`, `SURFACE = COLOR_SURFACE`, `HAIRLINE = COLOR_RULE`, `GREEN = COLOR_RUNNING`, `YELLOW = COLOR_WAITING`; `install_fonts` = Plex definitions as today passed through `with_ui_fonts`.
- `chrome.rs`: `pub struct FrameLayout { pub title_cell: Rect, pub tabbar: Rect, pub sidebar: Rect, pub main: Rect, pub status: Rect }`; `pub fn frame_layout(window: Rect) -> FrameLayout`; `pub const TRAFFIC_LIGHTS_WIDTH: f32 = 62.0;` `pub fn title_cell(ui: &mut Ui, rect: Rect)` (right-aligned Doto `22nd` at `FONT_TITLE_SIZE`, padding `LAYOUT_SIDE_PAD`; left part empty for the native traffic lights; rules right and bottom); `pub fn sidebar_marks(painter: &Painter, layout: &FrameLayout)` (`plus_mark(FAINT)` at (sidebar.max.x, title bottom) and (sidebar.max.x, status top)).
- `status_line.rs`: `pub struct StatusModel { pub location: String /*repo:branch*/, pub tabs: Vec<String>, pub running: usize, pub waiting: usize, pub idle: usize, pub ptys: usize, pub clock: String }`; `pub fn right_text(m: &StatusModel) -> Vec<Seg<'_>>` (`●` RUNNING `" {r} run  "`, `●` WAITING `" {w} wait  "`, `○` FAINT `" {i} idle  "`, `│` FAINT, `"  pty {n}  "`, `│` FAINT, `"  {clock}"`, all text DIM); `pub fn clock_text(hour: u32, minute: u32) -> String` (`09:44`); `pub fn status_line(ui: &mut Ui, rect: Rect, m: &StatusModel)` (`chip("[22nd]")`, location FG, tab list FAINT, right part, rule on top). Local time via `libc::localtime_r`.
- `main.rs`: `ViewportBuilder::with_min_inner_size([800.0, 500.0])`, `.with_fullsize_content_view(true).with_titlebar_transparent(true).with_title_shown(false)`, `.with_icon(22nd-256.png)`; fonts then `style::apply`; the frame's tab-bar hatch fill and empty title-cell area start a window drag (`ViewportCommand::StartDrag`) on primary press.

- [ ] **Step 1: Write failing tests:** `frame_layout_mockup` (1440×900 → title_cell (0,0)-(300,36), tabbar (300,0)-(1440,36), sidebar (0,36)-(300,876), main (300,36)-(1440,876), status (0,876)-(1440,900)), `frame_layout_minimum` (800×500 → main width 500, no negative rects), `theme_aliases_tokens`, `title_cell_text_clears_traffic_lights` (Doto text shape min.x > `TRAFFIC_LIGHTS_WIDTH + 14`), `status_right_text_mockup` (3/3/6, pty 14, `09:44` → concatenated text `● 3 run  ● 3 wait  ○ 6 idle  │  pty 14  │  09:44`), `clock_text_pads`, `frame_passes_audit`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd chrome status_line theme`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd`; `cargo run -p twenty2nd` and compare the frame with `ui-2-terminal-native.png`.
- [ ] **Step 5: Commit** `feat(app): terminal-native frame, Doto title, status line`

### Task R2: Spec-sheet sidebar

**Files:**
- Modify (integration edit 4): `crates/app/src/sidebar.rs`, `crates/app/src/accounts_view.rs` (sidebar rows only)

**Interfaces:**
- Consumes: Track D's sidebar (already structured after `ui-1-spec-sheet`, with Plex standing in for Doto) and its helpers (`status_text`, `worktree_agent_state`, `badge_color` unchanged); M3 `AccountsView`, `picker_rows`.
- Produces (pure, added unless Track D already has an equivalent, in which case R2 adopts Track D's name and adds only the missing tests):
  ```rust
  pub enum SideRow { Head, Cols, Repo(usize), Worktree(usize, usize), Spacer, Account(Tool), Total(usize) }
  pub fn sidebar_layout(area: Rect, groups: &[usize], accounts: usize) -> Vec<(SideRow, Rect)>;
      // head LAYOUT_SIDE_HEAD_HEIGHT, cols 24, per group repo 28 + n×24, spacer (hatch) fills, accounts n×24, 4 totals ×24 at the bottom
  pub fn agent_word(state: AgentState, attention: bool) -> (&'static str, Color32, Color32);
      // (word, text, square): Waiting or attention → ("WAIT", WAITING, WAITING); Running → ("RUN", RUNNING, RUNNING); NoAgent → ("IDLE", FAINT, SURFACE)
  pub fn delta_text(dirty: u32) -> (String, Color32);      // 0 → ("0", FAINT); n → ("+n", FG)
  pub fn totals(running: usize, waiting: usize, idle: usize, dirty: u32) -> [(&'static str, String, Color32); 4];
      // ("AGENTS RUNNING","03",RUNNING), ("WAITING ON YOU","03",WAITING), ("IDLE","06",DIM), ("DIRTY FILES","28",DIM); {:02}
  pub fn counts_line(repos: usize, trees: usize) -> String;  // "05 REPOS · 12 TREES"
  pub fn repo_language(root: &Path) -> Option<&'static str>; // marker files: Cargo.toml rust, package.json/tsconfig.json ts, Package.swift or *.xcodeproj swift, *.tf hcl, go.mod go, pyproject.toml/requirements.txt py, pubspec.yaml dart; first match in that order
  ```

Drawing (per `ui-1-spec-sheet.html`): head = Doto `WORKTREES` at `FONT_SIDE_TITLE_SIZE` with `FONT_SIDE_TITLE_TRACKING`, below it `counts_line` left and the common repo root (`~`-abbreviated) right, both `cap` FAINT; cols row `BRANCH` / `Δ` / `AGENT` in `cap`, columns `1fr / LAYOUT_SIDE_DELTA_WIDTH / LAYOUT_SIDE_AGENT_WIDTH` right-aligned; repo row SemiBold FG name + FAINT language on the right; worktree rows indented `LAYOUT_SIDE_ROW_INDENT`, branch DIM (FG when selected) truncated with `…`, `delta_text`, `agent_word` in `state` font with tracking + 6×6 square; selected row `COLOR_SELECTED` fill + 2 px FG bar on the left edge; separators `COLOR_RULE_SOFT` inside a group, `COLOR_RULE` under each group, the cols row and the head; hatch spacer; account rows (`CLAUDE` / `CODEX` in `cap` FAINT, selected label right in DIM; click opens the R4 band dialog instead of M3's popup); totals rows (`cap` label, value right-aligned) with `COLOR_RULE_SOFT` separators, the last without one; rule on top of the accounts+totals block. Branch, repo and account names are user data: Plex, never Doto.

- [ ] **Step 1: Write failing tests:** `sidebar_layout_mockup` (area (0,36)-(300,876), groups [3,3,2,2,1], 2 accounts → head 36..114, cols 114..138, first repo 138..166, its worktrees 166..190/190..214/214..238; totals 780..876; accounts 732..780; spacer between the last worktree and 732), `sidebar_layout_overflow` (more rows than fit → spacer height 0, totals still at the bottom, rows clipped not overlapped), `agent_word_cases`, `delta_text_cases`, `totals_zero_pad` (3,3,6,28 → `03`,`03`,`06`,`28`; 120 → `120`), `counts_line_mockup` (5, 12 → `05 REPOS · 12 TREES`), `repo_language_markers` (temp dirs per marker; none → `None`), `long_names_truncate_before_columns` (Review Focus 3: branch of 60 chars and repo `Dự án 1` → text shapes of the branch end before `300 - 14 - 58 - 44` and end with `…`; no glyph is the replacement char), `selected_row_has_bar_and_fill` (a `COLOR_SELECTED` rect spans the row; a 2 px FG rect at its left edge), `sidebar_passes_audit` (demo workspace, one row selected, one hovered).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement**; swap the `WORKTREES` heading from Plex to `fonts::side_title()`.
- [ ] **Step 4: Run** `cargo test -p twenty2nd`; compare with `ui-1-spec-sheet.png` (sidebar only) by eye.
- [ ] **Step 5: Commit** `style(app): spec-sheet sidebar with Doto head and totals`

### Task R3: tmux tabs, prompt pane headers, info panel, terminal metrics

**Files:**
- Create: `crates/app/src/info_panel.rs` (tests inline)
- Modify (integration edit 4): `crates/app/src/tabs.rs`, `crates/app/src/workspace_view.rs`, `crates/app/src/terminal_view.rs` (font size/line height from `FONT_TERM_SIZE`/`FONT_TERM_LINE`, padding `LAYOUT_PANE_PAD_X/Y`)

**Interfaces:**
- Consumes: `Backend::detail` (P1), `Workspace::diffstat` (P2), `WorktreeStatus` (M2), `AgentStatus`, `Tab::rects`/`dividers` (M2 D1; 1 px divider and 5 px hit area unchanged), `prompt_segs`, `chip`, `hatch`.
- Produces:
  ```rust
  pub fn tabs::tab_label(index: usize, name: &str, active: bool) -> String;   // "1:claude*" / " 2:cargo"
  pub fn tabs::tab_name(detail: Option<&SessionDetail>) -> String;           // fg_name, else "zsh"
  pub const tabs::HINT: &str = "⌘T new  ⌘D split  ⌘N worktree";
  pub fn workspace_view::pane_header_right(pane_no: usize, status: &AgentStatus, exit: Option<Exit>, started: Option<u64>, now_unix: u64) -> String;
      // "[1] running 00:12:41" / "[2] waiting 00:00:05" / "[3] idle" (no agent) / "[3] exited 3"
  pub fn workspace_view::show_info_column(pane_width: f32) -> bool;       // >= LAYOUT_INFO_MIN_PANE_WIDTH
  pub fn info_panel::uptime(started_unix: u64, now_unix: u64) -> String;  // "HH:MM:SS", hours may exceed 99
  pub fn info_panel::rows(status: &AgentStatus, detail: Option<&SessionDetail>, wt: Option<&WorktreeStatus>, diff: Option<DiffStat>, now_unix: u64) -> Vec<(&'static str, String, Color32)>;
      // agent, state (RUNNING/WAITING/DIM colour), pid, uptime, diff "+48 −0", files "3 changed", ahead "2", behind (only if > 0); rows with no data are omitted
  ```

Drawing (per `ui-2-terminal-native.html`): tab bar in `tabbar` rect: tabs padded `LAYOUT_TAB_PAD`, vertical rule after each, active tab inverted (FG fill, BG SemiBold text), inactive DIM, hover SURFACE; remaining width hatched (also the window drag area); `HINT` FAINT at the right after a vertical rule; rule under the bar. Each pane: header row `LAYOUT_PANE_HEADER_HEIGHT` = `prompt_segs(repo name, branch, dirty_files > 0, tab_name(detail))` left and `pane_header_right` FAINT right, rule under it; body = terminal + (if `show_info_column`) a `LAYOUT_INFO_WIDTH` column with a vertical rule: agent present → info rows (key FAINT padded to 7 chars, value DIM or state colour), padding 10/14, hatch below; no agent → hatch gutter. Stacked panes separated by a rule (M2 dividers). Detail and diffstat are fetched on `Jobs`, at most once per second per visible pane, and only while the window is focused. Empty main area (no tabs) → hatch with `prompt_segs("~", None, false, "")` and a block cursor. Exited session → M2's `exit_message` under the last screen line in FAINT. M2's `connecting…`/`reconnecting…` copy unchanged.

- [ ] **Step 1: Write failing tests:** `tab_label_mockup` (`(1,"claude",true)` → `1:claude*`, `(2,"cargo",false)` → `2:cargo`), `tab_name_falls_back_to_zsh`, `pane_header_right_cases` (running started 761 s ago → `[1] running 00:12:41`; no agent → `[3] idle`; exit 3 → `[3] exited 3`), `uptime_formats` (0 → `00:00:00`, 3600*100+1 → `100:00:01`, started in the future → `00:00:00`), `info_rows_mockup` (Claude running, pid 48213, started 761 s ago, dirty 3, ahead 2, diff +48/−0 → keys `agent,state,pid,uptime,diff,files,ahead` with values `claude,running,48213,00:12:41,+48 −0,3 changed,2`), `info_rows_omit_missing` (no detail → no `pid`/`uptime`; behind 0 → no `behind`), `info_panel_hidden_without_agent` (Review Focus 5: status `NoAgent` → column shows hatch, no text), `show_info_column_threshold` (759 → false, 760 → true), `tabbar_passes_audit`, `stacked_panes_pass_audit` (two panes, one agent, one not).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd`; compare with `ui-2-terminal-native.png` by eye.
- [ ] **Step 5: Commit** `style(app): tmux tabs, prompt pane headers, agent info panel`

### Task R4: Band dialogs (M2 D6, M3 accounts)

**Files:**
- Modify (integration edit 4): `crates/app/src/dialogs.rs`, `crates/app/src/workspace_view.rs` (dialog hosting), `crates/app/src/accounts_view.rs` (popup → band)

**Interfaces:**
- Consumes: `band_dialog`, `field`, `text_button`, `danger_button`, `focus_marks` (S4); M2 copy functions and M3 `picker_rows`/`status_text`/`remove_message` unchanged.

Rules: Add repo, New worktree, Delete worktree, close confirm, M3 Add account / Remove account and the account list all render through `band_dialog` with their existing titles; fields are `field`; `Cancel` `text_button`, `Delete`/`Remove` `danger_button`; validation errors YELLOW under the field (M2/M3 copy). The account list is spec-sheet rows inside the band: label left (selected row `COLOR_SELECTED` + 2 px FG bar, M3's `▸` prefix kept), `status_text` detail right, `log in` / `remove` / `re-share` as `text_button`s, `+ add account` last; no popup, no border. Tab moves focus through fields and buttons; Esc cancels; Enter submits.

- [ ] **Step 1: Write failing tests:** `each_dialog_passes_audit` (all dialogs above, Delete with D6's `delete_copy_plural` preview), `dialog_focus_shows_marks_not_outline` (Tab twice via `RawInput.events` → the focused button has 4 `+` marks in FG at its corners; audit empty), `escape_and_enter_unchanged` (Esc closes; Enter on Add repo submits once), `account_list_is_band_not_popup` (no shape outside the band except the hatch scrim; selected row has the bar).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd`; D6 and U1 tests still pass.
- [ ] **Step 5: Commit** `style(app): band dialogs and account list`

### Task R5: Whole-app audit at scales and sizes

**Files:**
- Create: `crates/app/src/visual_check.rs` (`#[cfg(test)]`, `mod visual_check;` in `main.rs`)

- [ ] **Step 1: Write failing tests:** `whole_app_audit_at_scales` (Review Focus 4: 1440×900 at `pixels_per_point` 1.0, 1.5, 2.0; states: main with two stacked panes and an agent, delete dialog, account list, empty workspace → `audit` empty; every `LineSegment` in `COLOR_RULE`/`COLOR_RULE_SOFT`/`COLOR_HATCH` has stroke width `hair_width(ppp)`), `narrow_window_layout` (800×500: no text shape in the title row starts left of `TRAFFIC_LIGHTS_WIDTH`; sidebar, tab bar, main and status rects do not overlap; info column absent), `no_default_egui_look` (no shape uses egui's default fills `#1b1b1b`, `#3c3c3c`, `#5a5a5a` or selection blue `#90d1ff`).
- [ ] **Step 2: Run, expect FAIL** where R1-R4 left gaps.
- [ ] **Step 3: Fix** each violation in the file that drew it.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace -- -D warnings`.
- [ ] **Step 5: Commit** `test(app): whole-app shape audit at 1x/1.5x/2x`

---

