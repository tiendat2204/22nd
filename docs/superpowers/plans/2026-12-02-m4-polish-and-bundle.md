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

# Track G: record the owner's choice (first)

### Task G1: Record the chosen directions in the repo

**Files:**
- Create: `docs/design/m4/` containing copies of `.superpowers/design/{icon-a.png, icon-a-strip.png, ui-2-terminal-native.html, ui-2-terminal-native.png, ui-1-spec-sheet.html, ui-1-spec-sheet.png}` (`.superpowers/` is git-ignored)

**Interfaces:**
- Produces: the committed mockups every later task references by path (`docs/design/m4/...`).

- [ ] **Step 1:** Check the spec's "Quyết định cho M4" names icon A, layout 2 and the spec-sheet sidebar amendment; stop and ask the coordinator if it differs.
- [ ] **Step 2:** Copy the six files.
- [ ] **Step 3:** Open both HTML files from `docs/design/m4/` in a browser and confirm they render as the PNGs (fonts load from Google Fonts; this is a reference page, not app code).
- [ ] **Step 4: Commit** `design: record M4 mockups (icon A, terminal-native layout, spec-sheet sidebar)`.

---

# Track T0: `twenty2nd-ui` crate and tokens

### Task T0.1: Crate skeleton, token schema, codegen, tokens file

**Files:**
- Modify: root `Cargo.toml` (members += `crates/ui`), `crates/app/Cargo.toml` (integration edit 1)
- Create: `crates/ui/Cargo.toml` (package `twenty2nd-ui`, MIT, `egui = "0.38"`), `crates/ui/build.rs`, `crates/ui/src/lib.rs`, `crates/ui/src/tokens_schema.rs`, `crates/ui/assets/design.tokens`; stubs (one `//!` line naming the owner track) `crates/ui/src/{fonts,style,paint,widgets,audit}.rs`
- Test: inline in `tokens_schema.rs`

**Interfaces:**
- Produces (`tokens_schema.rs`, std only; `build.rs` includes it with `#[path = "src/tokens_schema.rs"] mod tokens_schema;`):
  ```rust
  pub enum Kind { Color, Number { min: f32, max: f32 } }
  pub const SCHEMA: &[(&str, Kind)];            // every key in the token table, in that order
  pub enum Value { Color([u8; 4]), Number(f32) } // unmultiplied RGBA
  pub enum TokenError { Syntax { line: usize }, UnknownKey { line: usize, key: String },
      Duplicate { line: usize, key: String }, Missing(String),
      BadValue { line: usize, key: String, value: String } }      // + Display naming line and key
  pub fn parse(src: &str) -> Result<Vec<(&'static str, Value)>, TokenError>;  // schema order
  pub fn const_name(key: &str) -> String;       // "color.rule_soft" -> "COLOR_RULE_SOFT"
  pub fn emit_rust(tokens: &[(&'static str, Value)]) -> String;   // Color32::from_rgba_premultiplied(..) / f32 literals
  ```
- `lib.rs`: `pub mod tokens { include!(concat!(env!("OUT_DIR"), "/tokens.rs")); }` (`pub const COLOR_BG: egui::Color32`, `pub const LAYOUT_SIDEBAR_WIDTH: f32`, …), plus `pub mod fonts; pub mod style; pub mod paint; pub mod widgets; pub mod audit;`.
- `build.rs`: parse `assets/design.tokens`, write `OUT_DIR/tokens.rs`, `panic!("design.tokens: {err}")` on error, `cargo:rerun-if-changed` for both files.

Grammar: `key = value` with optional trailing `# comment`; blank and `#` lines ignored; colour `#rrggbb` or `#rrggbbaa`; number decimal within the schema range (sizes `0..=2000`, trackings `0..=10`).

- [ ] **Step 1: Write failing tests:** `parses_shipped_file` (`include_str!("../assets/design.tokens")`; `color.selected` → `[0x14,0x14,0x16,0xff]`, `layout.sidebar_width` → `300`), `comments_and_blank_lines_ignored`, `unknown_key_reports_line` (line 3 `color.nope = #000000` → `UnknownKey{line:3,..}`), `duplicate_key_rejected`, `missing_key_rejected` (drop `mark.arm` → `Missing("mark.arm")`), `bad_color_rejected` (`#12345`, `#gg0000`), `number_out_of_range_rejected` (`layout.sidebar_width = -1`), `const_name_rules`, `emit_premultiplies_alpha` (shipped text with the `color.hatch` line replaced by `#fafafa12` → emitted `from_rgba_premultiplied(18, 18, 18, 18)`).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-ui`
- [ ] **Step 3: Implement**; write `design.tokens` with every row of the token table, each line commented with its source selector.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-ui && cargo build --workspace && cargo clippy --workspace -- -D warnings`. Expected: 9 passed.
- [ ] **Step 5: Commit** `feat(ui): design tokens crate from the M4 mockups`; merge to `m4`.

---

# Track S: style system in `twenty2nd-ui` (parallel, after T0)

S tests render headless with `egui::Context::default()` and `Context::run_ui` (as the existing `crates/app/src/theme.rs` tests do) and read `FullOutput.shapes`.

### Task S1: Fonts

**Files:**
- Create: `crates/ui/assets/fonts/{Doto-Black.ttf, IBMPlexMono-SemiBold.ttf, OFL-Doto.txt, OFL-IBMPlexMono.txt}`
- Modify: `crates/ui/src/fonts.rs`
- Test: `crates/ui/tests/fonts.rs`

**Interfaces:**
- Produces: `pub const DOTO: &str = "doto";` `pub const SEMIBOLD: &str = "plex-semibold";` `pub fn with_ui_fonts(defs: FontDefinitions) -> FontDefinitions` (adds both fonts and families `Name("doto")` = `["doto", ..Monospace chain]`, `Name("plex-semibold")` = `["plex-semibold", ..Monospace chain]`); `FontId` helpers: `pub fn title() -> FontId` (Doto `FONT_TITLE_SIZE`), `pub fn side_title() -> FontId` (Doto `FONT_SIDE_TITLE_SIZE`), `pub fn body()`, `pub fn term()`, `pub fn side()`, `pub fn cap()`, `pub fn state()`, `pub fn status()` (Monospace at their token sizes), `pub fn strong(size: f32) -> FontId` (SemiBold); `pub fn tracked(text: &str, font: FontId, color: Color32, tracking: f32) -> egui::text::LayoutJob` (uppercase not applied; sets `extra_letter_spacing`); `pub fn cap_text(s: &str) -> String` (uppercase).

Sourcing (comment at the top of `fonts.rs` with the sha256 of each upstream file): `Doto[ROND,wght].ttf` + `OFL.txt` from `github.com/google/fonts/tree/main/ofl/doto`, instanced with `fonttools varLib.instancer 'Doto[ROND,wght].ttf' wght=900 -o Doto-Black.ttf` (fonttools in a throwaway venv in the scratch dir); `IBMPlexMono-SemiBold.ttf` and `OFL.txt` from `github.com/IBM/plex` (Plex's licence has been missing since M0).

- [ ] **Step 1: Write failing tests:** `families_registered` (after `ctx.set_fonts(with_ui_fonts(FontDefinitions::default()))`: `has_glyph(title(), 'W')`, `has_glyph(strong(12.0), 'a')`), `doto_and_semibold_first_in_chain`, `fallback_covers_vietnamese` (every char of `Dự án 1 ➜ ✗ ● ○` has a glyph in `side_title()` and `strong(12.0)` when the base Monospace chain holds Plex Regular), `tracked_sets_letter_spacing` (`tracked("RUN", state(), FG, 0.8).sections[0].format.extra_letter_spacing == 0.8`), `cap_text_uppercases`, `licences_present` (both OFL files contain `SIL OPEN FONT LICENSE`).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-ui --test fonts`
- [ ] **Step 3: Implement**; `include_bytes!` both TTFs.
- [ ] **Step 4: Run, expect 6 PASS.**
- [ ] **Step 5: Commit** `feat(ui): Doto Black and Plex Mono SemiBold with OFL licences`

### Task S2: Square style and visuals

**Files:**
- Modify: `crates/ui/src/style.rs`
- Test: `crates/ui/tests/style.rs`

**Interfaces:**
- Produces: `pub fn visuals() -> egui::Visuals`; `pub fn style(base: egui::Style) -> egui::Style`; `pub fn apply(ctx: &egui::Context)`.

Values: dark visuals; `panel_fill`, `window_fill`, `extreme_bg_color`, `faint_bg_color` = `COLOR_BG`; every `corner_radius` (all widget states, window, menu) = 0; `window_shadow` and `popup_shadow` = `Shadow::NONE`; `window_stroke` 1 px `COLOR_RULE`; widget `bg_stroke` none in every state; `bg_fill`/`weak_bg_fill`: noninteractive and inactive `COLOR_BG`, hovered/active/open `COLOR_SURFACE`; `fg_stroke`: noninteractive/inactive `COLOR_DIM`, hovered/active/open `COLOR_FG`; `selection.bg_fill` `COLOR_FG` at 20 % alpha, `selection.stroke` `COLOR_FG`; `hyperlink_color` `COLOR_FG`; `text_cursor.stroke` 2 px `COLOR_FG`, `text_cursor.blink` false. Text styles: Body/Button/Monospace = `fonts::body()`, Heading = `fonts::strong(FONT_BODY_SIZE)`, Small = `fonts::cap()`. `spacing.item_spacing` (8, 6), `button_padding` (8, 4); `animation_time` 0.0.

- [ ] **Step 1: Write failing tests:** `every_radius_is_zero`, `no_shadows`, `no_widget_outlines` (every `WidgetVisuals.bg_stroke.width == 0.0`), `fills_match_tokens`, `text_styles_use_tokens`, `apply_sets_context_style`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 6 PASS.**
- [ ] **Step 5: Commit** `feat(ui): square egui style from tokens`

### Task S3: Painters: pixel snapping, rules, hatch, `+` marks

**Files:**
- Modify: `crates/ui/src/paint.rs` (tests inline)

**Interfaces:**
- Produces:
  ```rust
  pub fn hair_px(ppp: f32) -> f32;                    // ppp.round().max(1.0) physical px
  pub fn hair_width(ppp: f32) -> f32;                 // hair_px / ppp points
  pub fn snap(v: f32, ppp: f32) -> f32;               // odd hair_px: pixel centre; even: nearest pixel boundary
  pub fn hline(painter: &Painter, y: f32, x: Rangef, color: Color32);
  pub fn vline(painter: &Painter, x: f32, y: Rangef, color: Color32);
  pub fn hatch_segments(rect: Rect, pitch: f32) -> Vec<[Pos2; 2]>;
  pub fn hatch(painter: &Painter, rect: Rect);        // HATCH_PITCH, COLOR_HATCH, hair_width
  pub fn mark_segments(center: Pos2, arm: f32) -> [[Pos2; 2]; 2];
  pub fn plus_mark(painter: &Painter, center: Pos2, color: Color32);   // MARK_ARM, snapped
  pub fn corner_marks(painter: &Painter, rect: Rect, color: Color32);  // plus_mark on 4 corners
  ```

Hatch lines are the rising diagonals `x + y = k * pitch` (k integer, window coordinates, so adjacent hatched areas line up), clipped to `rect`, zero-length results dropped. A `+` mark is a horizontal and a vertical segment of length `arm` centred on `center`.

- [ ] **Step 1: Write failing tests:** `hair_width_values` (ppp 1 → 1.0; 2 → 1.0; 1.5 → 2/1.5), `snap_at_1x` (`snap(10.0, 1.0) == 10.5`), `snap_at_2x` (`snap(10.0, 2.0) == 10.0`, `snap(10.3, 2.0) == 10.5`), `snap_at_1_5x` (`snap(10.0, 1.5) == 10.0`), `hatch_count_20_square` (rect (0,0)-(20,20), pitch 10 → 3 segments: k = 1, 2, 3), `hatch_segments_inside_rect`, `hatch_is_anchored_to_window` (rects (0,0)-(20,20) and (20,0)-(40,20): each left segment ending on x = 20 continues from the same point in the right rect), `hatch_empty_rect_is_empty`, `plus_mark_geometry` (center (304,36), arm 11 → `[[(298.5,36),(309.5,36)],[(304,30.5),(304,41.5)]]`), `hline_is_one_hair_at_2x` (headless ppp 2.0: `Shape::LineSegment` stroke width 1.0, y == `snap(y, 2.0)`).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-ui paint`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 10 PASS.**
- [ ] **Step 5: Commit** `feat(ui): pixel-snapped rules, hatch and plus marks`

### Task S4: Widgets and shape audit

**Files:**
- Modify: `crates/ui/src/widgets.rs`, `crates/ui/src/audit.rs` (inline tests)
- Test: `crates/ui/tests/widgets.rs`

**Interfaces:**
- `audit.rs`:
  ```rust
  pub enum Violation { RoundedRect(Rect), Shadow(Rect), Circle(Pos2), OutlineBox(Rect), Dashed }
  pub fn audit(shapes: &[epaint::ClippedShape]) -> Vec<Violation>;
  pub fn assert_portfolio_shapes(shapes: &[epaint::ClippedShape]);   // panics listing violations
  ```
  Rules: `Shape::Rect` with non-zero corner radius → `RoundedRect`; `blur_width > 0` → `Shadow`; stroke > 0 with transparent fill → `OutlineBox`; `Shape::Circle`/`Shape::Ellipse` → `Circle`; closed stroked `Shape::Path` with transparent fill → `OutlineBox`; ≥ 6 collinear equal-length `LineSegment`s with equal gaps → `Dashed`. Recurses into `Shape::Vec`. Text glyphs are not shapes and pass.
- `widgets.rs`:
  ```rust
  pub struct Seg<'a> { pub text: &'a str, pub color: Color32 }
  pub fn segs(ui: &mut Ui, segs: &[Seg], font: FontId) -> Response;        // one line, no wrap, truncates with "…"
  pub fn prompt_segs<'a>(dir: &'a str, branch: Option<&'a str>, dirty: bool, cmd: &'a str) -> Vec<Seg<'a>>;
      // "➜" RUNNING, " {dir}" DIM, " git:(" FAINT, branch FG, ")" FAINT, " ✗" WAITING if dirty, " {cmd}" FG
  pub fn chip(ui: &mut Ui, text: &str, font: FontId) -> Response;         // inverted FG fill, BG SemiBold text, pad STATUS_PAD
  pub fn text_button(ui: &mut Ui, label: &str) -> Response;               // no frame; hover SURFACE; focus marks
  pub fn danger_button(ui: &mut Ui, label: &str) -> Response;             // hover COLOR_DESTRUCTIVE
  pub fn field(ui: &mut Ui, text: &mut String, hint: &str) -> Response;   // frameless TextEdit, hairline underline, block cursor
  pub fn block_cursor_rect(origin: Pos2, cell: Vec2) -> Rect;             // one cell, inverted
  pub fn blink_visible(focused_for: Duration, period_ms: u64) -> bool;    // on in the first half of each 2*period
  pub fn focus_marks(ui: &Ui, response: &Response);                       // corner_marks(FG) when has_focus
  pub fn band_layout(screen: Rect, content_height: f32) -> (Rect /*band*/, Rect /*content*/);
  pub fn band_dialog(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) -> Response;
  ```
  `band_layout`: band spans the full width, height `content_height + 2 * 24`, vertically centred; content inset 24 px, at most 560 px wide, centred. `band_dialog` paints `hatch` over the whole screen, `COLOR_BG` over the band, `hline` rules on its top and bottom edges, the title as a `chip`, then `add`. Cursor blink calls `request_repaint_after` for the remaining half-period only while the field has focus.

- [ ] **Step 1: Write failing tests:** audit: `rounded_rect_flagged`, `shadow_flagged`, `outline_box_flagged`, `circle_flagged`, `filled_square_rect_passes`, `nested_vec_is_audited`, `dashed_line_flagged` (`Shape::dashed_line` output), `glyph_dot_passes` (a `●` text shape). widgets: `widgets_pass_audit` (each widget idle, hovered and focused), `prompt_segs_mockup_line` (`("api-server", Some("feat/rate-limit"), true, "claude")` → texts `["➜"," api-server"," git:(","feat/rate-limit",")"," ✗"," claude"]` with colours RUNNING, DIM, FAINT, FG, FAINT, WAITING, FG; `branch None` drops the three git segments; `dirty false` drops `✗`), `segs_truncate_with_ellipsis` (width 80 → last text ends with `…`), `blink_visible_steps` (0 on, 499 on, 500 off, 1000 on), `idle_field_does_not_repaint` (unfocused field → viewport repaint delay `Duration::MAX`), `band_layout_values` (screen 1440×900, content 200 → band y 326..574 full width; content x 440..1000), `band_layout_narrow` (screen 500 wide → content width 452).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd-ui && cargo clippy -p twenty2nd-ui -- -D warnings`. Expected: all S tests pass.
- [ ] **Step 5: Commit** `feat(ui): prompt segments, chips, frameless controls, band dialog, shape audit`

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

# Track P: data the mockup needs (after M2 merged)

### Task P1: `Detail`: foreground program, pid, start time

**Files:**
- Create: `crates/agent/src/proc_start.rs` (tests inline), `crates/daemon/tests/detail.rs`
- Modify (integration edit 8): `crates/proto/src/msg.rs`, `crates/client/src/{backend,daemon,in_process}.rs`, `crates/daemon/src/conn.rs`, `crates/agent/src/lib.rs`

**Interfaces:**
- Produces:
  ```rust
  // proto (appended; PROTOCOL_VERSION = 2)
  pub struct SessionDetail { pub fg_pid: i32, pub fg_name: String, pub fg_started_unix: u64 }  // fg_name = basename(exe)
  ClientMsg::Detail { req: u32, session: SessionId }                 // last variant
  DaemonMsg::Detail { req: u32, detail: Option<SessionDetail> }      // last variant
  // agent
  pub fn proc_start::started_unix(pid: i32) -> Option<u64>;         // proc_pidinfo(PROC_PIDTBSDINFO).pbi_start_tvsec
  // client
  fn Backend::detail(&self, id: SessionId) -> Option<SessionDetail> { None }   // default body
  ```
  Daemon: `foreground_pgid` → `process_info(pgid)` (E1) → basename of `exe` + `started_unix`; `None` for unknown or exited sessions; argv never read into the reply and nothing logged. `DaemonClient::detail` caches per session for 1 s (one request per pane per second at most); `InProcessBackend::detail` computes it directly.

- [ ] **Step 1: Write failing tests:** `started_unix_of_self_is_recent` (within 60 s of now for a just-spawned `sleep 5`), `started_unix_dead_pid_is_none`; `detail.rs`: `detail_reports_fg_name_and_start` (session runs `sh -c 'sleep 30'` → `fg_name == "sleep"`, `fg_pid` alive, start ≤ now), `detail_follows_foreground_change` (Review Focus 5: shell runs `sleep 1; exec sleep 30` — first `sleep` then after 2 s a different `fg_pid`), `detail_unknown_session_is_none`, `handoff_frames_unchanged` (golden `encode_frame` bytes of a sample `HandoffMsg::Begin` and `Session` equal the values recorded before this change, so takeover from a protocol-1 daemon still decodes), `client_detail_is_cached` (two calls within 1 s → one `Detail` frame, counted by a test hook).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-agent proc_start && cargo test -p twenty2nd-daemon --test detail`
- [ ] **Step 3: Implement.** Record the golden bytes for `handoff_frames_unchanged` from `m4` before editing `msg.rs`.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: all M1-M3 tests and 7 new pass.
- [ ] **Step 5: Commit** `feat(proto): Detail request for foreground program, pid and start time`

### Task P2: Diff stat per worktree

**Files:**
- Create: `crates/git/src/diffstat.rs` (parser tests inline), `crates/git/tests/diffstat.rs`
- Modify (integration edit 9): `crates/client/src/workspace.rs`, `crates/git/src/{lib,git_workspace}.rs`

**Interfaces:**
- Produces: `#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)] pub struct DiffStat { pub files: u32, pub insertions: u32, pub deletions: u32 }` (in `workspace.rs`); `fn Workspace::diffstat(&self, worktree: &Path) -> Result<DiffStat, WorkspaceError> { Ok(DiffStat::default()) }` (default body; `GitWorkspace` overrides; `Folder` repos keep the default); `pub fn diffstat::parse_shortstat(out: &str) -> DiffStat`; `pub fn diffstat::diffstat(wt: &Path) -> Result<DiffStat, WorkspaceError>` (`cmd::run(wt, &["diff", "--shortstat", "HEAD"])`; empty repo without `HEAD` → default).

- [ ] **Step 1: Write failing tests:** `parse_full` (` 3 files changed, 48 insertions(+), 2 deletions(-)` → 3/48/2), `parse_insertions_only` (` 1 file changed, 1 insertion(+)`), `parse_empty` (`""` → default), `diffstat_real_repo` (modify 2 lines in one tracked file → files 1, insertions 2, deletions 2), `diffstat_repo_without_head`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-git diffstat`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 5 PASS**; `cargo test --workspace` green.
- [ ] **Step 5: Commit** `feat(git): diff stat for the agent info panel`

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

# Track V: verification (last)

### Task V1: Startup probe and measurements

**Files:**
- Create: `crates/app/src/startup_probe.rs` (tests inline), `scripts/measure-startup.sh`
- Modify (integration edits 3, 6): `crates/app/src/main.rs`, `scripts/measure-rss.sh`

**Interfaces:**
- Produces: `pub struct StartupProbe`; `StartupProbe::from_env(start: Instant) -> Option<StartupProbe>` (`TWENTY2ND_STARTUP_PROBE` = output file); `fn frame(&mut self, now: Instant, usable: bool) -> Option<String>` → once, at the first usable frame: `first_frame_ms=<n>\nusable_ms=<m>\n`; `main` writes it and sends `ViewportCommand::Close`. `usable` = the focused pane's `backend.screen(id).is_some()`.
- `measure-startup.sh [--app PATH] [--runs N]` (default `target/bundle/22nd.app`, 5): `TWENTY2ND_HOME` under `/tmp` with 9 neutral repos (`alpha` … `india`) and a 3-tab `layout.json`; cold (daemon killed before each run) and warm; runs `<app>/Contents/MacOS/22nd` with the probe; wall time launch → report via `perl -MTime::HiRes`; prints per-run and median `usable_ms` and wall ms; exit 1 if a median wall ms ≥ 1000. One extra `open -n` run reports LaunchServices overhead (informational).
- `measure-rss.sh --app PATH`: measure that bundle's two binaries.

- [ ] **Step 1: Write failing tests:** `probe_disabled_without_env`, `probe_reports_once` (frames not usable, not usable, usable, usable → `Some` exactly once; `first_frame_ms <= usable_ms`), `probe_format`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd startup_probe`
- [ ] **Step 3: Implement**, then `scripts/bundle.sh`.
- [ ] **Step 4: Run** `scripts/measure-startup.sh` and `scripts/measure-rss.sh --app target/bundle/22nd.app`. Expected: medians < 1000 ms; RSS sum ≤ 150 MB. A miss is recorded with `vmmap --summary` of each process in the V2 report as a follow-up, not tuned here.
- [ ] **Step 5: Commit** `perf: startup probe and bundle measurement scripts`

### Task V2: Screenshots, owner review, report, README

**Files:**
- Create: `scripts/screenshot.sh`, `scripts/visual/window-id.swift`, `docs/m4-report.md`, `docs/design/m4/shots/*.png`
- Modify: `README.md`

**Interfaces:**
- `window-id.swift <owner-name>` prints the `kCGWindowNumber` of the largest layer-0 on-screen window owned by that name (`CGWindowListCopyWindowInfo`); exit 1 if none.
- `screenshot.sh [--app PATH] [--out DIR]`: neutral fixture `TWENTY2ND_HOME` (as V1) with two stacked panes in `alpha`, launches the app, `screencapture -x -o -l<id> <out>/main.png`; relaunches with an empty home for `<out>/empty.png`. Needs Screen Recording permission for the terminal running it; says so when the capture comes back blank.

- [ ] **Step 1: Run** `scripts/bundle.sh && scripts/screenshot.sh --out docs/design/m4/shots`; capture the delete dialog and account list by hand with `screencapture -x -o -l$(swift scripts/visual/window-id.swift 22nd) <file>`.
- [ ] **Step 2: Check** `codesign --verify --strict --verbose=2 target/bundle/22nd.app` (expected `valid on disk` and `satisfies its Designated Requirement`) and `scripts/tests/{bundle-test,icon-test,bundle-upgrade}.sh` all PASS.
- [ ] **Step 3: Owner review checklist** (pass/fail in `docs/m4-report.md`): (1) `main.png` next to `ui-2-terminal-native.png`, sidebar next to `ui-1-spec-sheet.png`; (2) nothing rounded, shadowed, outlined, dashed or floating; Doto only on `22nd` and `WORKTREES`; (3) hatch on the tab-bar remainder, sidebar spacer, info gutter and empty states; (4) icon legible at 16 px in Finder list view and right in the Dock; (5) `scripts/bundle.sh --install` while an agent runs in the old build, quit and reopen: the agent keeps running; (6) launch from the Dock: `locale` in a new tab shows UTF-8; (7) V1 numbers vs 150 MB / 1 s; (8) no client repo names in any committed screenshot.
- [ ] **Step 4: Write** `docs/m4-report.md` (results, numbers, codesign output, follow-ups) and update `README.md`: status `M4: portfolio UI and .app`, `scripts/bundle.sh [--install]`, screenshot, "Inspired by Orca (stablyai/orca, MIT)", font credits (Doto, IBM Plex Mono: SIL OFL 1.1).
- [ ] **Step 5: Commit and push** `docs: M4 report, screenshots, README`; CI green.
