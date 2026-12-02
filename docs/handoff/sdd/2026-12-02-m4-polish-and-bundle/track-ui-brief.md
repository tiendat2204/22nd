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

