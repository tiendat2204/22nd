# UI refresh, phase 1: themes, readable text, status colour, ⚙ popover, usage bars

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make 22nd readable and colour-meaningful: a runtime theme (22nd Dark / 22nd Light, Auto), larger brighter text, real logos and icons, agent status colour everywhere, the ACCOUNTS block moved into a ⚙ popover, and per-provider usage bars in the status bar.

**Architecture:** A `Theme` value type in `twenty2nd-ui` replaces the colour consts; the app reads `theme::t()` each frame, chosen from the scheme (Auto follows the OS). Terminal cells keep their daemon-resolved RGB; the app remaps the default palette to the theme's at paint time, so no protocol change. Agent "done" is derived in the app from running → stopped while the pane is not focused.

**Tech Stack:** Rust, egui/eframe 0.38, existing crates; new build-dependency `resvg` (logos rasterised at build time, no runtime cost).

**Spec:** `docs/superpowers/specs/2026-12-04-ui-refresh-design.md` (read sections 1, 2, 3, 6, 7 and "Calls made after the builder check"). Mockups: `docs/design/ui-refresh/mockup-v5.html` (main window, closed Settings) and `mockup-v2-popover.html` (⚙ popover).

## Global Constraints

- Never write to `~/.claude`, `~/.codex`, `~/.claude.json`; never log, print or store credentials or tokens. Quota tokens stay in RAM.
- Tests never touch the real data root; use `TWENTY2ND_HOME` temp dirs (existing `test_env`).
- Both platforms: `cargo clippy --workspace --all-targets -- -D warnings` on macOS and `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings` stay clean; `cargo test --workspace` green.
- Idle RAM ≤ 150 MB app + daemon and idle CPU not measurably higher (`scripts/measure-rss.sh`).
- Colour only with meaning: state, provider, repo, accent.
- Contrast: body text ≥ 7:1, labels/faint text ≥ 4.5:1 on their background, for every built-in theme. Every text colour (fg, dim, faint, running, waiting, error, accent_text) ≥ 4.5:1 on bg, pane, card, surface and selection (ruling R6, Task 2); solid fills carry `t().ink_on(fill)` text.
- 22nd Dark: bg `#0b0b0e`, window `#0e0f13`, pane `#16181d`, inactive pane `#13151a`, card `#18181e`, surface `#24242b`, rule `#2a2a31`, rule2 `#1f1f25`, fg `#f4f4f5`, dim `#c4c4cc`, faint `#91919d`, selection `#1b2b47`, accent `#3b82f6`, accent text `#60a5fa`, running `#4ade80`, waiting `#facc15`, error `#f87171`, Claude `#D97757`.
- 22nd Light: bg `#fafafa`, window `#e9e9ee`, pane `#ffffff`, inactive pane `#f6f6f8`, card `#ffffff`, surface `#e6e6ea`, rule `#d9d9df`, rule2 `#ececf0`, fg `#18181b`, dim `#3f3f46`, faint `#5f5f69`, selection `#dbe8fd`, accent `#2563eb`, accent text `#1d4ed8`, running `#166534`, waiting `#92400e`, error `#b91c1c`, Claude `#c2410c`.
- Quota levels: < 60 % running colour, 60–85 % waiting colour, > 85 % error colour.
- UI text 13 px (Medium), caps labels 11 px in `dim`, terminal 14 px / 22 px line.
- Real logos only: Claude mark and OpenAI mark from `docs/design/ui-refresh/*.svg`.

## Review Focus

1. macOS set to Light with scheme Auto: the whole app goes light, the terminal too, and ANSI yellow/green/cyan stay readable on the light pane (≥ 3:1). Test in Task 3.
2. Quota off, no report yet, or `Unknown`: the status bar shows no bar for that provider (never a 0 % bar); the popover shows a grey empty bar with "—". Test in Task 8.
3. Sidebar at its minimum width: the footer (⚙, ?, two account names) truncates names with `…` and never overlaps. Test in Task 7.
4. An agent finishes while its own pane is focused: it goes Idle, not Done. Test in Task 6.
5. The ⚙ popover is open while an accounts dialog (login, picker) runs: the dialog still works, and Esc closes only the topmost thing. Test in Task 9.

---

### Task 1: `Theme` type with 22nd Dark and 22nd Light

**Files:**
- Create: `crates/ui/src/theme.rs`
- Modify: `crates/ui/src/lib.rs` (add `pub mod theme;`)
- Test: `crates/ui/tests/theme.rs`

**Interfaces:**
- Produces:
  - `pub struct Theme { pub name: &'static str, pub dark: bool, pub bg, window, pane, pane_inactive, card, surface, rule, rule2, fg, dim, faint, selection, accent, accent_text, running, waiting, error, claude, codex_ink: Color32, pub term_fg: Color32, pub term_bg: Color32, pub ansi: [Color32; 16], pub repo_hues: [Color32; 8] }`
  - `pub fn dark() -> &'static Theme`, `pub fn light() -> &'static Theme`
  - `pub fn contrast(a: Color32, b: Color32) -> f32` (WCAG 2.x relative-luminance ratio)

- [ ] **Step 1: Write the failing tests** `every_builtin_meets_contrast`, `dark_matches_spec_values`, `contrast_of_black_on_white_is_21`.

```rust
#[test]
fn every_builtin_meets_contrast() {
    for t in [theme::dark(), theme::light()] {
        for bg in [t.bg, t.pane, t.card] {
            assert!(theme::contrast(t.fg, bg) >= 7.0, "{} fg", t.name);
            assert!(theme::contrast(t.dim, bg) >= 7.0, "{} dim", t.name);
            assert!(theme::contrast(t.faint, bg) >= 4.5, "{} faint", t.name);
        }
    }
}
#[test]
fn dark_matches_spec_values() {
    let t = theme::dark();
    assert_eq!(t.bg, Color32::from_rgb(0x0b, 0x0b, 0x0e));
    assert_eq!(t.accent, Color32::from_rgb(0x3b, 0x82, 0xf6));
    assert_eq!(t.waiting, Color32::from_rgb(0xfa, 0xcc, 0x15));
}
#[test]
fn contrast_of_black_on_white_is_21() {
    assert!((theme::contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
}
```

- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL (module missing).
- [ ] **Step 3: Implement** `theme.rs` with the Global Constraints values. Dark `ansi` = today's `twenty2nd_term::screen::palette::ANSI` (copy the values; `ui` must not depend on `term`); dark `term_fg`/`term_bg` = `#fafafa`/`#09090b`. Light `ansi`: `#18181b #dc2626 #16a34a #a16207 #2563eb #7c3aed #0e7490 #52525b #3f3f46 #b91c1c #15803d #854d0e #1d4ed8 #6d28d9 #155e75 #18181b`, `term_fg #18181b`, `term_bg #ffffff`. `repo_hues` (both): `#3b82f6 #db2777 #059669 #d97706 #7c3aed #0891b2 #dc2626 #65a30d`. `codex_ink`: white on dark, `#111111` on light. If a light value misses the contrast test, darken it until it passes and note it in the commit.
- [ ] **Step 4: Run** the same command — PASS.
- [ ] **Step 5: Commit** `ui: Theme type with 22nd Dark and 22nd Light`.

### Task 2: Runtime theme and scheme; app reads colours from the theme

**Files:**
- Modify: `crates/ui/src/theme.rs`, `crates/ui/src/style.rs`, `crates/app/src/theme.rs`, every app file using the colour consts (≈ 20 files: `rg -l '\b(BG|FG|DIM|FAINT|HAIRLINE|GREEN|YELLOW|SEL|SURFACE|RULE2|PANEL|ROW_HOVER)\b|tokens::COLOR_' crates/app/src crates/ui/src`)
- Test: `crates/ui/tests/theme.rs`, `crates/app/src/theme.rs` (unit tests)

**Interfaces:**
- Consumes: Task 1 `Theme`, `dark()`, `light()`.
- Produces:
  - `pub enum Scheme { Auto, Light, Dark }` (`Default` = `Auto`)
  - `pub fn t() -> &'static Theme` (the current theme; `dark()` before any `apply`)
  - `pub fn apply(ctx: &egui::Context, scheme: Scheme)` — resolves Auto from `ctx.system_theme()` (dark when unknown), sets the current theme, and sets `ctx` visuals via `style::apply(ctx, t())`; call once per frame from the app's `update` (cheap when unchanged).
  - `pub fn set_for_test(theme: &'static Theme)` behind `#[cfg(any(test, feature = "test-util"))]`.
  - Storage: a `static CURRENT: AtomicPtr<Theme>` (or `AtomicU8` index into the built-ins); no locks on the paint path.

- [ ] **Step 1: Write the failing tests** `apply_dark_and_light_switch_t`, `auto_follows_system_theme`.

```rust
#[test]
fn apply_dark_and_light_switch_t() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, Scheme::Light);
    assert_eq!(theme::t().name, "22nd Light");
    theme::apply(&ctx, Scheme::Dark);
    assert_eq!(theme::t().name, "22nd Dark");
}
#[test]
fn auto_follows_system_theme() {
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    theme::apply(&ctx, Scheme::Auto);
    assert!(!theme::t().dark);
}
```
(If `system_theme()` is `None` in a headless context, the test sets `fallback_theme` as above and `apply` uses `ctx.theme()`, which falls back to it.)

- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL.
- [ ] **Step 3: Implement** `Scheme`, `t`, `apply`; make `style::apply` take `&Theme`.
- [ ] **Step 4: Migrate the app.** In `crates/app/src/theme.rs` delete the `pub use … COLOR_* as BG …` aliases and `PANEL`/`ROW_HOVER` consts; replace every use with `t().<field>` (mapping: `BG→bg`, `FG→fg`, `DIM→dim`, `FAINT→faint`, `HAIRLINE→rule`, `RULE2→rule2`, `SEL→selection`, `SURFACE→surface`, `GREEN→running`, `YELLOW→waiting`, `PANEL→card`, `ROW_HOVER→surface`, `tokens::COLOR_DANGER→error`). `const` items that held colours become `fn`s or read `t()` at use. Call `theme::apply(ctx, Scheme::Auto)` at the top of `WorkspaceView::ui`; the scheme is a field on `WorkspaceView` defaulting to `Auto` (Settings will set it in phase 3).
- [ ] **Step 5: Run** `cargo test --workspace` — PASS. Pixel/visual tests that assert old colours pin `theme::set_for_test(theme::dark())` and are updated only where a value changed on purpose (list each in the commit body).
- [ ] **Step 6: Commit** `app: colours come from the runtime theme (Auto/Light/Dark)`.

### Task 3: Terminal colours follow the theme

**Files:**
- Modify: `crates/ui/src/theme.rs`, `crates/app/src/terminal_view.rs` (`cell_colors`, background fill)
- Test: `crates/ui/tests/theme.rs`, `crates/app/src/terminal_view.rs` tests

**Interfaces:**
- Produces: `impl Theme { pub fn term_color(&self, c: Rgb8) -> Color32 }` where `pub struct Rgb8(pub u8, pub u8, pub u8)` lives in `twenty2nd-ui::theme`; the app converts `twenty2nd_term::Rgb` to it. Remap rule: if `c` equals one of the 22nd Dark default colours (`term_fg`, `term_bg`, `ansi[0..16]`, and `palette::dim` of each, which the app computes with the same formula), return the current theme's colour at that slot; otherwise return `c` unchanged.

- [ ] **Step 1: Write the failing tests**
  - `dark_theme_maps_colours_to_themselves`: for every slot, `dark().term_color(slot) == slot`.
  - `light_theme_remaps_default_bg_and_ansi`: `light().term_color(dark term_bg) == light().term_bg`, and the same for `ansi[3]`.
  - `truecolor_passes_through`: `light().term_color(Rgb8(1,2,3)) == Color32::from_rgb(1,2,3)`.
  - `light_ansi_readable_on_light_pane`: `contrast(light().ansi[i], light().pane) >= 3.0` for i in 1..=6 and 9..=14.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme` — FAIL.
- [ ] **Step 3: Implement** with a `HashMap<(u8,u8,u8), usize>` built once (`OnceLock`) from the dark slots, then look up the current theme's slot. Use it in `terminal_view.rs` for fg, bg and the pane fill.
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `terminal: default palette follows the theme`.

### Task 4: Readable type sizes and brighter labels

**Files:**
- Modify: `crates/ui/assets/design.tokens` (`font.body_size = 13`, `font.side_size = 13`, `font.side_line = 20`, `font.cap_size = 11`, `font.state_size = 11`, `font.term_size = 14`, `font.term_line = 22`), `crates/app/src/sidebar.rs`, `crates/app/src/status_line.rs`, `crates/app/src/terminal_view.rs` (caps labels and header text use `dim`, not `faint`)
- Test: existing layout/visual tests; `crates/ui/tests/` token tests

- [ ] **Step 1: Write the failing test** `caps_labels_use_dim` in `sidebar.rs` tests: the column header and counts labels in `sidebar::show`'s painted output use `t().dim` (assert through the existing shape audit or by checking the colour of the text shapes the test harness collects).
- [ ] **Step 2: Run** `cargo test -p twenty2nd sidebar` — FAIL.
- [ ] **Step 3: Implement** the token values and label colours. Row heights that derive from line heights grow with them; fixed pixel constants that no longer fit (e.g. `FOOT_ROW_H`, `AGENT_W`) are raised to fit 13 px text.
- [ ] **Step 4: Run** `cargo test --workspace` — PASS; update layout snapshots whose sizes changed on purpose (listed in the commit body).
- [ ] **Step 5: Commit** `ui: 13 px UI text, 14 px terminal, labels in dim`.

### Task 5: Icons and logos

**Files:**
- Modify: `crates/ui/src/icons.rs`, `crates/ui/assets/fonts/lucide-22nd.ttf`, `crates/ui/tests/icons.rs`, `crates/ui/build.rs`, `crates/ui/Cargo.toml` (`[build-dependencies] resvg = "<latest 0.x>"`)
- Create: `crates/ui/assets/logos/claude.svg`, `crates/ui/assets/logos/openai.svg`, `crates/ui/assets/logos/openai-dark.svg` (copied from `docs/design/ui-refresh/`), `crates/ui/src/logos.rs`
- Test: `crates/ui/tests/icons.rs`, `crates/ui/tests/logos.rs`

**Interfaces:**
- Produces:
  - New `Icon` variants: `Settings = "settings"`, `PanelLeft = "panel-left"`, `Maximize2 = "maximize-2"`, `Minimize2 = "minimize-2"`, `ChevronsUpDown = "chevrons-up-down"`, `Terminal = "terminal"`, `Eye = "eye"`, `Command = "command"` (code points from `lucide-static@1.73.0` `font/codepoints.json`; re-subset per the header comment in `icons.rs` with fonttools, which is installed).
  - `pub enum Logo { Claude, OpenAi }`; `pub fn texture(ctx: &egui::Context, logo: Logo, px: u32) -> egui::TextureHandle` (px ∈ {16, 32, 48}; cached in `ctx` memory; `OpenAi` picks the white or black file from `theme::t().dark`).
  - `build.rs` rasterises each SVG at 16/32/48 px with `resvg` into `$OUT_DIR/logos.rs` as `static` RGBA byte arrays.

- [ ] **Step 1: Write the failing tests** `icons_font_holds_the_table` (existing; it fails once the new variants are added before the font) and `logos_are_square_and_have_transparent_corners` (each raster is `px*px*4` bytes and pixel (0,0) has alpha 0).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui` — FAIL.
- [ ] **Step 3: Implement** the subset, `build.rs` raster and `logos.rs`.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-ui` and the Windows clippy — PASS.
- [ ] **Step 5: Commit** `ui: settings/panel/maximize icons; Claude and OpenAI logos rasterised at build`.

### Task 6: Pane status with Done

**Files:**
- Create: `crates/app/src/pane_status.rs`
- Modify: `crates/ui/src/paint.rs` (status mark painter), `crates/app/src/main.rs` (module)
- Test: `crates/app/src/pane_status.rs`

**Interfaces:**
- Consumes: `twenty2nd_proto::{AgentStatus, AgentState, SessionId}`.
- Produces:
  - `pub enum PaneStatus { None, Running, Waiting, Done, Idle }` (`None` = no agent).
  - `pub struct StatusTracker` with `pub fn update(&mut self, id: SessionId, status: &AgentStatus, focused: bool) -> PaneStatus` and `pub fn forget(&mut self, id: SessionId)`. Rules: Waiting if `state == Waiting || attention`; Running if `Running`; when a session goes from Running to not Running while not focused → Done, kept until the pane is focused → Idle; agent present and not running → Idle; no agent → None.
  - `twenty2nd_ui::paint::status_mark(painter: &egui::Painter, center: Pos2, status: MarkKind, time: f64)` with `pub enum MarkKind { Running, Waiting, Done, Idle }`: Running = 11 px arc spinner (stroke 2, `running`, one turn per 0.9 s, requests a repaint only while visible); Waiting = 8 px `waiting` dot with a 3 px 25 % halo; Done = 8 px `running` dot; Idle = 8 px `faint` dot at 55 % alpha.

- [ ] **Step 1: Write the failing tests**
  - `running_then_stopped_unfocused_is_done`
  - `done_clears_to_idle_on_focus`
  - `finishing_while_focused_is_idle` (Review Focus 4)
  - `attention_is_waiting_even_when_running`
  - `no_agent_is_none`
- [ ] **Step 2: Run** `cargo test -p twenty2nd pane_status` — FAIL.
- [ ] **Step 3: Implement** `pane_status.rs` and `paint::status_mark`.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `app: pane status with Done, and the status mark painter`.

### Task 7: Sidebar restyle, footer, ACCOUNTS block removed

**Files:**
- Modify: `crates/app/src/sidebar.rs`, `crates/app/src/workspace_view.rs` (`sidebar::show` call, `accounts_rect`), `crates/app/src/accounts_panel.rs` (no sidebar drawing)
- Test: `crates/app/src/sidebar.rs` tests, `crates/app/src/workspace_view.rs` tests

**Interfaces:**
- Consumes: Task 5 `Icon::{Folder, GitBranch, Settings, CircleHelp}`, `Logo`; Task 6 `PaneStatus`, `paint::status_mark`; Task 1 `repo_hues`.
- Produces:
  - `pub fn repo_hue(path: &Path) -> Color32` — `t().repo_hues[fnv1a(path bytes) % 8]`.
  - `pub fn side_regions(area: Rect) -> SideRegions` (no `accounts_h` parameter).
  - `pub fn show(ui, rect, model: &SidebarModel) -> Vec<SidebarAction>`; `SidebarAction::OpenSettingsPopover` and `SidebarAction::Help` added; `SidebarModel` gains `footer_accounts: Vec<(Tool, String)>` (active account label per provider, `system` for the system login) and `gear_badge: bool`.
  - Look (mockup v5): no right border; repo row = 22 px rounded (6 px) square in `repo_hue` with a white `Folder` glyph, name in fg semibold, language/kind on the right in `faint`; worktree row = `GitBranch` glyph in `faint`, label, Δ (waiting colour when dirty), status mark on the right; selected row = rounded (6 px) `selection` fill. Counts block: status mark + "Running" / "Waiting" / "Done" + count (Running count in `running`, Waiting in `waiting`). Footer: ⚙ button (badge dot in `waiting` when `gear_badge`), ? button, then right-aligned logo + account name per provider, names truncated with `…`.

- [ ] **Step 1: Write the failing tests**
  - `repo_hue_is_stable_and_in_palette`
  - `regions_have_no_accounts_block`
  - `footer_truncates_at_min_width` (Review Focus 3: at the minimum sidebar width with names `"a-very-long-account-name"`, the painted name ends in `…` and its rect stays left of the sidebar's right edge)
  - `gear_click_emits_open_settings_popover`
  - `counts_show_done`
- [ ] **Step 2: Run** `cargo test -p twenty2nd sidebar` — FAIL.
- [ ] **Step 3: Implement.** `workspace_view.rs` stops reserving `accounts_h` and stops calling `self.accounts.ui(…)` in the sidebar (Task 8 draws it in the popover).
- [ ] **Step 4: Run** `cargo test --workspace` — PASS (accounts tests that clicked the sidebar block are moved in Task 8; mark them `#[ignore = "moved to popover in Task 9"]` only within this task's commit and un-ignore in Task 9).
- [ ] **Step 5: Commit** `sidebar: colour squares, branch icons, status marks, ⚙ footer; ACCOUNTS block leaves the sidebar`.

### Task 8: Usage bars

**Files:**
- Modify: `crates/app/src/quota.rs`, `crates/app/src/status_line.rs`, `crates/app/src/accounts_panel.rs`
- Test: `crates/app/src/quota.rs`, `crates/app/src/status_line.rs` tests

**Interfaces:**
- Consumes: `twenty2nd_usage::{UsageEntry, UsageReport, Window, LABEL_5H, LABEL_WEEK}`, Task 5 `Logo`.
- Produces:
  - `pub const WARN_PCT: u8 = 60; pub const DANGER_PCT: u8 = 85; pub const BADGE_PCT: u8 = 80;` (replacing 80/95; ≥ 86 red, 60–85 yellow; BADGE_PCT lights the ⚙ dot).
  - `pub fn level_color(pct: u8) -> Color32` (Global Constraints levels).
  - `pub struct Bar { pub label: String, pub pct: Option<u8>, pub resets_at: Option<SystemTime> }` (`pct: None` = unknown → grey empty bar, "—").
  - `pub struct ProviderUsage { pub tool: Tool, pub five_h: Option<Bar>, pub week: Option<Bar>, pub all: Vec<Bar> }`.
  - `pub fn provider_usage(entry: &UsageEntry) -> Option<ProviderUsage>` — `None` when `latest` is `None` or `Disabled`; `Unknown` with a `last_ok` uses `last_ok`'s windows; `Unknown` without one gives bars with `pct: None`.
  - `AccountsPanel::active_usage(&self) -> Vec<ProviderUsage>` (one per installed provider, its selected account).
  - `status_line::Part::Usage(ProviderUsage)` drawn as: logo 13 px, 5 h bar 46×6 rounded + % (+ reset text `3h35m`), weekly bar + % (+ `2d7h`); groups separated like segments; the old `Part::Text` quota segment is removed. Priority `prio::QUOTA`; narrow windows drop reset texts first, then the weekly bar.
  - `pub fn draw_bar(painter, rect: Rect, pct: Option<u8>)` in `quota.rs` (track `surface`, fill `level_color`, radius 3).

- [ ] **Step 1: Write the failing tests**
  - `level_colors_at_59_60_85_86`
  - `picks_5h_and_week_by_label`
  - `disabled_or_no_report_gives_no_usage` (Review Focus 2)
  - `unknown_without_last_ok_is_dash`
  - `status_line_has_one_usage_part_per_provider`
- [ ] **Step 2: Run** `cargo test -p twenty2nd quota status_line` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `status line and popover: usage bars per provider`.

### Task 9: ⚙ popover (Accounts & quota)

**Files:**
- Modify: `crates/app/src/accounts_panel.rs` (draw into a given rect, unchanged flows), `crates/app/src/workspace_view.rs`
- Create: `crates/app/src/quota_popover.rs`
- Test: `crates/app/src/workspace_view.rs` tests, `crates/app/src/accounts_screen_tests.rs`, `crates/app/src/fix_tests.rs`

**Interfaces:**
- Consumes: Task 7 `SidebarAction::OpenSettingsPopover`; Task 8 `AccountsPanel::active_usage`, `ProviderUsage`, `quota::draw_bar`, `quota::reset_text`.
- Produces: `pub struct QuotaPopover { open: bool }` with `pub fn ui(&mut self, ctx: &egui::Context, anchor: Rect, accounts: &mut AccountsPanel) -> PopoverOut` where `PopoverOut { manage: bool, open_settings: bool }`. Look (mockup v2 popover): 330 px wide, `card` fill, rounded 10 px, shadow, anchored above the ⚙ button, header "Accounts & quota" + last refresh + refresh button, one section per installed provider with logo, name, account picker (the existing picker), every window of the active account as a full-width bar with "resets in …" (Task 8), then "Manage accounts" and "Open Settings" buttons ("Open Settings" is hidden until phase 3). Closes on Esc (only when no accounts dialog is open), outside click, or ⚙ again. `gear_badge` = any active account's window ≥ `quota::BADGE_PCT` (80, the spec's warning level; phase 3 makes it a setting) or the panel reports attention.

- [ ] **Step 1: Write the failing tests**
  - `gear_opens_and_esc_closes_popover`
  - `esc_with_account_dialog_closes_dialog_first` (Review Focus 5)
  - `outside_click_closes_popover`
  - Un-ignore the accounts tests from Task 7 and make them open the popover first (a helper `open_accounts(&mut Harness)`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `app: accounts and quota move into the ⚙ popover`.

### Task 10: Phase-1 check

**Files:** none new (fixes only if a check fails).

- [ ] **Step 1:** `cargo fmt --all -- --check`, both clippy commands, `cargo test --workspace` — all clean.
- [ ] **Step 2:** `scripts/measure-rss.sh --idle 10` — sum ≤ 150 MB, idle CPU within 0.5 percentage points of the pre-phase run recorded in the ledger.
- [ ] **Step 3:** Run the app on the 22nd repo with a temp `TWENTY2ND_HOME` (as `measure-rss.sh --owner-repos … --keep`), screenshot dark and light (`defaults` must not be changed; use `Scheme::Light` through a temporary env var `TWENTY2ND_SCHEME=light` read only in debug builds, or skip light if not available), and compare with mockup v5. List differences for the owner.
- [ ] **Step 4: Commit** any fixes; push only with the owner's go-ahead.

---

## Phases 2–4 (outline; each gets its own plan)

**Phase 2 — Rex tab bar and panes.** Title-bar capsules (macOS full-size content view already used; Windows custom frame in `chrome.rs`), capsule = program icon square + trimmed OSC title + status mark + hover close; sidebar toggle; pane header with title, status, split right/down, maximize, close; rounded gapped panes on `window`; active outline; inactive dimming (pre-mixed colour cache keyed by (colour, level)); Comfortable/Compact; title trimming of spinner glyphs. Tests: title trimming table, capsule hit-testing, header buttons emit the existing commands, dimming leaves cursor/selection untouched.

**Phase 3 — Settings window.** Deferred viewport (fallback in-window sheet if the spike fails: focus, Windows frame, > +10 MB), `settings.json` (versioned, atomic, unknown keys kept), pages General (launch rows, keep-awake via `notify.json`, data folder), Accounts (moved `accounts_screen`), Interface (scheme, text size, tab bar position Above/Left/Right/Below and behaviour, status on tabs, coloured icons, pane style/header/outline/dimming), Terminal (font size, contrast boost, cursor), Shortcuts (read-only), Notifications (`NotifyConfig` rows only); ⌘, / Ctrl+,; search across rows.

**Phase 4 — Themes, updates, icons, Glass.** Extra built-in themes (contrast-tested), Themes page (dark row, light row, cards), Ghostty/iTerm import with auto-correction; update check via system curl against GitHub Releases (`CARGO_PKG_VERSION` vs tag, Stable/Preview, daily, off switch); app icon variants from the "22" mark (runtime Dock/taskbar icon); Glass spike with `window-vibrancy`, shipped only where it passes.
