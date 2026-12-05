# UI refresh, phase 3: the Settings window and `settings.json`

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rex/macOS-style Settings window (⌘, / Ctrl+,, ⚙ → "Open Settings", the launcher) with the Accounts, General, Interface, Terminal, Shortcuts and Notifications pages, backed by a versioned `settings.json` whose changes apply live to the main window.

**Architecture:** `crates/app/src/settings.rs` holds `Settings` (serde, tolerant load, atomic save) behind `SharedSettings = Arc<Mutex<Settings>>`; the main window copies a small `Copy` view of it (`Prefs`) once per frame and every drawing site reads `Prefs` instead of today's consts. `crates/app/src/settings_window/` draws the window: a host seam (`host.rs`, chosen by the Task 1 spike: native second viewport or in-window sheet), the chrome (`mod.rs`: search, daemon row, page list, back/forward, title), one row kit (`rows.rs`) and one file per page. The window is drawn from `WorkspaceView::ui` with `&mut` access to the accounts panel and the notify glue, so the existing accounts flows (spec call 2) and `notify.json` (spec call 4) are reused, not copied.

**Tech Stack:** Rust, egui/eframe 0.38 (`Context::show_viewport_immediate`), serde/serde_json; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-04-ui-refresh-design.md` — sections 5 (pane settings), 4 (tab bar settings), 6 (UI text size), 7 (Accounts page parts), 8 (Settings window), Phasing item 3, Constraints, Anti-goals, "Calls made after the builder check" 1, 2, 3, 4, 5, 7, 10, 12. Mockup: `docs/design/ui-refresh/mockup-v5.html` (Settings views; labels translated to English here). Shared names with phase 4: `.superpowers/sdd/p3p4-contract.md` (refinements listed under "Contract refinements" below). Rulings R1–R18 (`docs/handoff/sdd/ui-p1/progress.md`, `docs/handoff/sdd/ui-p2/progress.md`) bind; R3 (`TWENTY2ND_SCHEME` override), R6 (4.5:1 text), R7 (PaneStatus), R16 (solid program plates), R17 (Light dim 0.62) matter here.

## Global Constraints

- Never write to `~/.claude`, `~/.codex`, `~/.claude.json`; never log, print or store credentials or tokens (settings.json holds no account data).
- Tests never touch the real data root (`TWENTY2ND_HOME` temp dirs, `test_env`); app tests pin `Scheme::Dark` and `Platform::Mac` as the Harness does, and never set a non-default UI text size outside one lock-guarded test (ruling R1 pattern).
- Both platforms: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings`, `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo test --workspace` and `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` all clean.
- Idle RAM ≤ 150 MB app + daemon; Settings open adds ≤ 10 MB (spec call 1); idle CPU with Settings closed within 0.5 pp of phase 2 (0.40 % app / 0.10 % daemon); nothing repaints continuously while idle (cursor blink repaints only while on, the pane focused and the window focused).
- App UI language is English: every label is the English text given in this plan (translated from the mockup), sentence case.
- `settings.json` holds only the new UI settings (spec call 4). `notify.json` stays the source of notifications and keep-awake and is not migrated; `layout.json` keeps tabs and `sidebar_hidden`.
- Settings rows exist only where the code backs them (spec call 5): no disabled or placeholder rows. Phase-4 rows (update card, update channel, app icon, Glass, tint with theme, Themes page) are absent.
- Colours only from `twenty2nd_ui::theme::t()`; text ≥ 4.5:1 on its background in both themes (R6); solid fills carry `t().ink_on(fill)`.
- Rounded language: Settings card 10, segmented control 8 outer / 6 inner, buttons and nav rows 7, page plates 6, search field 8, toggle fully rounded (34×20 → 10), back/forward pill 16. If the host is the in-window sheet, whitelist exactly these radii inside the sheet in the shape audit (`sidebar::assert_frame_shapes`).
- `TWENTY2ND_SCHEME` stays an override of the saved scheme (R3) for tests and screenshots.

## Review Focus

1. A hand-edited `settings.json` with one wrong-typed or out-of-range value (`"font_size": "big"`, `"quota_warning_level": 300`) or an unknown future key: only that field falls back to its default or clamps; the other fields keep their values; unknown keys survive the next save; a file that is not a JSON object is moved to `settings.json.bad` and defaults load. Tests in Task 2.
2. The owner changes a setting and quits at once (inside the save debounce): the change is on disk next launch. Test in Task 2.
3. ⌘, pressed again while Settings is open (from either window), or Settings open when the main window closes or ⌘Q: one Settings window, focused; closing the app closes it; no orphan window. Tests in Tasks 1 and 3.
4. ⌘+ held down (or ⌘− at the floor): the terminal font size stops at 24 / 10, the grid resizes once per step, nothing panics, the value is saved. Tests in Tasks 3 and 6.
5. A search with no hits, or with non-ASCII text (`"Cỡ chữ"`, an emoji): "No results" in the list, the page does not change, nothing panics; clearing the field restores every row. Test in Task 3.

## Contract refinements (for the phase-4 plan)

- The Settings window is a native second window drawn with `Context::show_viewport_immediate` (not a deferred viewport): pages need `&mut AccountsPanel` and `&mut NotifyGlue`, which a `'static + Send + Sync` deferred callback cannot borrow. `SharedSettings` stays as the contract says. If the spike fails, the host is the in-window sheet; pages do not know which.
- `PageCx<'a>` fields: `settings: &'a mut Settings`, `rows: &'a mut Rows`, `accounts: &'a mut AccountsPanel`, `notify: &'a mut NotifyGlue`, `data_root: &'a Path`, `platform: Platform`. Phase 4 adds fields it needs (e.g. the update-check handle).
- Each page file also exports `pub const LABELS: &[&str]` (the search index). Percentages (dimming, warning level) use `dropdown_row`; there is no slider row in phase 3.
- `Settings` drops `show_in_dock` (spec call 12 drops that row). Phase-3 fields are listed in Task 2.
- `settings_window::rows` signatures are in Task 3; `interface::glass_supported() -> bool` returns `false`.

## File structure

- `crates/app/src/settings.rs` (new, Task 2): `Settings`, its enums, `Prefs`, load/save, `SharedSettings`, `scheme_override`.
- `crates/app/src/settings_window/host.rs` (new, Task 1): which host, opening, focusing, closing.
- `crates/app/src/settings_window/mod.rs` (new, Tasks 1 → 3): `SettingsWindow`, `Page`, `PageCx`, left column, history, title, search, page dispatch.
- `crates/app/src/settings_window/rows.rs` (new, Task 3): `Rows`, cards and rows.
- `crates/app/src/settings_window/{accounts,general,interface,terminal,shortcuts,notifications}.rs` (stubs in Task 3; filled by Tasks 3, 7, 8, 9).
- Apply sites: `crates/ui/src/fonts.rs`, `crates/app/src/draw.rs` (Task 2); `workspace_view.rs` panes/header, `terminal_view.rs` padding (Task 4); `tabs.rs`, `group_view.rs`, `chrome.rs`, `workspace_view.rs` groups (Task 5); `terminal_view.rs` font/contrast/cursor, `crates/ui/src/theme.rs` (Task 6); `accounts_screen.rs`, `accounts_panel.rs`, `quota.rs`, `status_line.rs` (Task 7); `layout.rs` (Task 8).

---

### Task 1: Spike — the Settings window host

**Files:**
- Create: `crates/app/src/settings_window/host.rs`, `crates/app/src/settings_window/mod.rs` (minimal), `docs/handoff/sdd/ui-p3/spike-settings-window.md` (result)
- Modify: `crates/app/src/main.rs` (`mod settings_window;`), `crates/app/src/workspace_view.rs` (field + one call at the end of `ui`, env hook)
- Test: `crates/app/src/settings_window/host.rs` tests

**Interfaces:**
- Produces (`host.rs`):
  - `pub enum Host { Viewport, Sheet }`; `pub const HOST: Host` = the spike's result (per platform with `cfg` if they differ).
  - `pub const VIEWPORT: &str = "22nd-settings"` (the `egui::ViewportId::from_hash_of` source).
  - `pub struct HostState`; `HostState::new(host: Host) -> Self`; `HostState::request_focus(&mut self)`.
  - `pub fn show(ctx: &egui::Context, state: &mut HostState, body: impl FnMut(&mut egui::Ui)) -> HostOut`, `pub struct HostOut { pub close: bool }`. Viewport: `show_viewport_immediate` with `ViewportBuilder` title `"Settings"`, inner size 860×620, min 640×420, Mac `with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)` (traffic lights over the left column, as in the mockup), Windows native frame; sends `ViewportCommand::Focus` once after `request_focus`; `close` = the viewport's `close_requested()` or ⌘W / Ctrl+W inside it; ⌘Q inside it sends `ViewportCommand::Close` to `ViewportId::ROOT`. Sheet: a full-height `egui::Area` over the main window (scrim `t().bg` at 60 %, panel 860×620 centred, clamped to the window minus 24 px) with the same `body`; `close` on ⌘W.
- Produces (`mod.rs`, extended by Task 3): `pub struct SettingsWindow`; `SettingsWindow::new() -> Self` (uses `HOST`); `open(&mut self)` (opens, or focuses when open); `close(&mut self)`; `is_open(&self) -> bool`; `show_with(&mut self, ctx: &egui::Context, body: impl FnMut(&mut egui::Ui))` (draws only while open; closes on `HostOut.close`).
- Produces (`workspace_view.rs`): `WorkspaceView.settings_window: SettingsWindow`, drawn last in `ui` (after the launcher) with a placeholder body (title "Settings" in `fonts::strong(15.0)`); `TWENTY2ND_OPEN_SETTINGS=1` opens it on the first frame (kept for screenshots and `measure-rss.sh`).

- [ ] **Step 1: Write the failing tests** `open_twice_keeps_one_viewport_and_focuses_it` (`ctx.set_embed_viewports(false)`; open, frame, open, frame → the settings `ViewportId` appears once in `FullOutput.viewport_output`, the second frame carries `ViewportCommand::Focus` for it; Review Focus 3), `close_request_closes_settings_only` (close event to the settings viewport → `is_open()` false, root gets no `Close`), `closed_window_draws_nothing` (no settings viewport in the output, no repaint requested), `sheet_host_draws_inside_the_main_viewport`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd settings_window::` — FAIL (module missing).
- [ ] **Step 3: Implement** `host.rs`, the minimal `mod.rs` and the `WorkspaceView` hook.
- [ ] **Step 4: Run** the tests — PASS; then the three clippy commands and `cargo fmt --all -- --check`.
- [ ] **Step 5: Measure and record.** `cargo build --release`; `scripts/measure-rss.sh --idle 10` and `TWENTY2ND_OPEN_SETTINGS=1 scripts/measure-rss.sh --no-build --idle 10` → app RSS delta ≤ 10 MB, idle CPU with Settings open not continuous (≤ 1 %). By hand on macOS: ⌘, / reopen focuses the Settings window; typing in it never reaches the focused terminal; ⌘W closes only Settings; ⌘Q from Settings quits through the existing quit guard; closing the main window closes Settings. Windows: `cargo clippy --target x86_64-pc-windows-msvc` clean; the second window uses the native frame (today's main window also keeps the native title bar, `chrome.rs`); if no Windows machine is at hand, write "Windows run: owner check" in the report. Any blocker on either platform → set `HOST = Host::Sheet` (for that platform) and re-run Step 4. Write the numbers and the decision to `docs/handoff/sdd/ui-p3/spike-settings-window.md`.
- [ ] **Step 6: Commit** `settings: spike the Settings window host (viewport or sheet)`.

### Task 2: `settings.json` and live preferences

**Files:**
- Create: `crates/app/src/settings.rs`
- Modify: `crates/app/src/main.rs` (load, hand to `App` and the view), `crates/app/src/theme.rs` (`scheme_override`), `crates/app/src/workspace_view.rs` (`set_settings`, per-frame `Prefs`, scheme, debounced save; Harness pins Dark through settings), `crates/ui/src/fonts.rs`, `crates/app/src/draw.rs` (UI text size)
- Test: `crates/app/src/settings.rs` tests, `crates/ui/src/fonts.rs` tests, `workspace_view.rs` tests

**Interfaces:**
- Produces (`settings.rs`):
  - `pub const SETTINGS_VERSION: u32 = 1;` `pub type SharedSettings = Arc<Mutex<Settings>>;`
  - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub struct Settings` with, in this order (JSON key = field name; enums lowercase snake case): `version: u32`; `scheme: Scheme` (`auto`) ; `ui_text_size: UiTextSize { Small, Medium, Large }` (`medium`); `tab_bar_position: TabBarPosition { Above, Left, Right, Below }` (`above`); `tab_bar_behaviour: Visibility { Always, OnHover, Hidden }` (`always`); `status_on_tabs: bool` (true); `coloured_tab_icons: TabIcons { Always, ActiveOnly, Never }` (`always`); `pane_style: PaneStyle { Comfortable, Compact }` (`comfortable`); `pane_header: Visibility` (`always`); `active_outline: Outline { Accent, White, Off }` (`accent`); `inactive_dimming: Option<u8>` (`null` = theme default: Dark 55, Light 62 per R17; else clamped 30..=100, 100 = off); `reopen_on_launch: bool` (true); `font_size: f32` (14.0, clamped `FONT_MIN = 10.0 ..= FONT_MAX = 24.0`, rounded to 0.5); `improve_contrast: bool` (true); `cursor_style: CursorStyle { Block, Bar, Underline }` (`block`); `cursor_blink: bool` (false, mockup); `show_quota_in_status_bar: bool` (true); `quota_warning_level: u8` (80, clamped 50..=95); `#[serde(flatten)] extra: serde_json::Map<String, Value>`.
  - `Scheme` (`twenty2nd_ui::theme`) and `UiTextSize` (`twenty2nd_ui::fonts`, below) live in the ui crate, which gains no serde: `settings.rs` serializes them through `#[serde(with = ...)]` modules (`scheme_serde`, `text_size_serde`).
  - `Settings::path(root: &Path) -> PathBuf` (`root/settings.json`); `Settings::load(root: &Path) -> Settings`: missing → defaults; not a JSON object → renamed to `settings.json.bad`, defaults; otherwise each known key parsed on its own (wrong type → that field's default; numbers clamped), unknown keys into `extra`, `version` > 1 → file copied once to `settings.json.v<N>.bak` and read as far as known. `Settings::save(&self, root: &Path) -> io::Result<()>`: `version = 1`, pretty JSON, temp file `settings.json.tmp-<pid>-<n>` + fsync + rename, temp removed on failure.
  - `Settings::step_font_size(&mut self, by: f32) -> bool` (clamped; false when unchanged).
  - `#[derive(Clone, Copy, PartialEq)] pub struct Prefs` = every phase-3 field above except `version`/`extra`, plus `scheme` already resolved through the override; `Settings::prefs(&self, scheme_override: Option<Scheme>) -> Prefs`; `Prefs::dim_level(&self, theme: &Theme) -> f32` (`None` → 0.55 dark / 0.62 light; `Some(p)` → `p / 100`).
- Produces (`theme.rs`): `pub fn scheme_override() -> Option<Scheme>` — `Some` only when `TWENTY2ND_SCHEME` is set to `light|dark|auto` (any case); `scheme_from_env` is removed with its callers.
- Produces (`twenty2nd_ui::fonts`): `pub enum UiTextSize { Small, Medium, Large }` lives in the ui crate (the app re-exports it); `pub fn chrome_size(base: f32, size: UiTextSize) -> f32` = base −1.0 / +0 / +1.5; `pub fn set_ui_text_size(size: UiTextSize)` (one atomic); `body()`, `side()`, `status()`, `cap()`, `state()`, `strong(size)` use it; `term()`, `title()`, `side_title()`, `icon()` do not. `draw::UI` becomes `pub fn ui_size() -> f32` (same rule) and its five callers follow.
- Produces (`workspace_view.rs`): `pub fn set_settings(&mut self, settings: SharedSettings, root: PathBuf)`; `self.prefs: Prefs` refreshed at the top of `ui` (one lock, a `Copy`); `theme::apply(&ctx, self.prefs.scheme)` and `fonts::set_ui_text_size(self.prefs.ui_text_size)` each frame; `pub(crate) fn settings_changed(&mut self)` starts a 500 ms save debounce (`SETTINGS_SAVE_DEBOUNCE`); saved in `maybe_save` and in `Drop`. `App` applies the same scheme for the daemon gate stage. The Harness builds `Settings { scheme: Scheme::Dark, ..Default::default() }` and drops `view.scheme`.

- [ ] **Step 1: Write the failing tests** `missing_file_gives_defaults` (every default above), `round_trip_keeps_values_and_unknown_keys` (`"future_key": {"a":1}` survives load → save → load), `one_bad_field_keeps_the_others` (`"font_size":"big","pane_style":"compact"` → 14.0 and Compact; Review Focus 1), `out_of_range_values_clamp` (`font_size` 99 → 24.0, 3 → 10.0, 13.3 → 13.5; `quota_warning_level` 300 → 95; `inactive_dimming` 5 → 30), `non_object_file_is_moved_to_bad` (`[1,2]` and `not json` → `settings.json.bad` exists, defaults), `newer_version_is_backed_up_once`, `save_is_atomic_and_leaves_no_temp_file`, `step_font_size_stops_at_the_limits`, `env_override_beats_saved_scheme` (pure: `prefs(Some(Scheme::Light))`), `dim_level_default_follows_theme` (0.55 dark, 0.62 light, `Some(100)` → 1.0), `chrome_size_steps` (13 → 12 / 13 / 14.5), `term_and_title_fonts_ignore_text_size` (lock-guarded), `pending_change_is_saved_on_drop` (Harness: change `font_size`, call `settings_changed`, drop the view before the debounce → file has the value; Review Focus 2), `harness_runs_dark_through_settings`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd settings::` and `cargo test -p twenty2nd-ui fonts` — FAIL.
- [ ] **Step 3: Implement.** `main.rs` loads `Settings::load(&paths.root)` before the window opens, wraps it in `SharedSettings`, passes it to `App` and `start_view` (`view.set_settings(shared, paths.root.clone())`).
- [ ] **Step 4: Run** `cargo test --workspace` and `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` — PASS.
- [ ] **Step 5: Commit** `settings: settings.json with tolerant load, atomic save and live prefs`.

### Task 3: Settings window chrome, rows, search, commands, Shortcuts page

**Files:**
- Modify: `crates/app/src/settings_window/mod.rs`, `crates/app/src/shortcuts.rs`, `crates/app/src/launcher.rs` (if it names `OpenAccounts`), `crates/app/src/quota_popover.rs` (`SHOW_OPEN_SETTINGS` removed, button always shown), `crates/app/src/workspace_view.rs` (`run`, `popover_ui`, the Accounts-screen early return removed, `PageCx` built), `crates/app/src/main.rs` (`view.set_in_process(..)`)
- Create: `crates/app/src/settings_window/rows.rs`, `shortcuts.rs`, and stubs `accounts.rs`, `general.rs`, `interface.rs`, `terminal.rs`, `notifications.rs` (each `pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {}` and `pub const LABELS: &[&str] = &[];`)
- Test: `settings_window/mod.rs` and `rows.rs` tests, `shortcuts.rs` tests, `quota_popover.rs` tests

**Interfaces:**
- Consumes: Task 1 `SettingsWindow`/`host::show`; Task 2 `Settings`, `step_font_size`, `settings_changed`.
- Produces (`mod.rs`):
  - `pub enum Page { Accounts, General, Interface, Themes, Terminal, Shortcuts, Notifications }`; `Page::visible(self) -> bool` (`Themes` → false); `Page::title(self) -> &'static str` ("Accounts", "General", "Interface", "Themes", "Terminal", "Shortcuts", "Notifications"); `Page::ALL` in list order with group breaks after General and after Themes; `Page::labels(self) -> &'static [&'static str]` (the page file's `LABELS`).
  - `pub struct PageCx<'a>` (fields in "Contract refinements").
  - `pub enum DaemonState { Running, InProcess, Reconnecting }`; `pub struct DaemonRow { pub state: DaemonState, pub terminals: usize }`; `WorkspaceView::daemon_row(&self) -> DaemonRow` (`epoch_pending` → Reconnecting; `in_process` → InProcess; else Running); `WorkspaceView::set_in_process(&mut self, bool)`.
  - `SettingsWindow::open(&mut self, page: Option<Page>)` (replaces Task 1's `open()`; `Some` switches page and pushes history), `page(&self) -> Page`, `back(&mut self)`, `forward(&mut self)`, `set_query(&mut self, q: &str)`, and `show(&mut self, ctx: &egui::Context, daemon: DaemonRow, cx: &mut PageCx) -> bool` (true when a setting changed this frame).
  - Layout (mockup `.sw`): left column 220 px on `t().window` with Mac traffic-light room 28 px on top; search field (placeholder "Search settings", `Icon::Search`); daemon row ("Daemon" + "Running · 3 terminals" in `t().running` / "In-app · 3 terminals" in `t().dim` / "Reconnecting…" in `t().waiting`); page rows 30 px, 22×22 plate radius 6 with the page icon in `ink_on(fill)`: Accounts `t().claude` `Icon::User`, General `t().faint` `Icon::Settings`, Interface `t().accent` `Icon::PanelLeft`, Terminal `t().term_bg` + 1 px `t().rule` `Icon::Terminal`, Shortcuts `t().dim` `Icon::Keyboard` (or the closest Lucide glyph in the subset), Notifications `t().error` `Icon::Bell`; selected row `t().surface`, SemiBold. Right: back/forward pill (`Icon::ChevronLeft`/`ChevronRight`, disabled = `t().disabled_text`), page title `fonts::strong(15.0)`, scrolling content with 18 px side padding. Settings text uses the bundled Plex faces (no new font).
  - Esc in the window: closes an open accounts band (the page handles it) → clears a non-empty search → closes the window.
- Produces (`rows.rs`): `pub struct Rows` (query lowercased, `recorded: Vec<&'static str>`, `hits: usize`); `Rows::new(query: &str) -> Self`; `Rows::shows(&mut self, label: &'static str) -> bool` (records the label; true when the query is empty or the label contains it, case-insensitive, Unicode-aware `to_lowercase`). Every row is `label: &'static str` + `sub: Option<&str>`, 42 px min height, 14 px padding, `t().rule2` separators: `section(ui, rows, title: &str)`, `card(ui, rows, body: impl FnOnce(&mut Ui, &mut Rows))` (draws nothing when none of its rows shows), `toggle_row(ui, rows, label, sub, value: &mut bool) -> bool`, `segmented_row<T: Copy + PartialEq>(ui, rows, label, sub, value: &mut T, options: &[(T, &str)]) -> bool`, `dropdown_row<T: Copy + PartialEq>(ui, rows, label, sub, value: &mut T, options: &[(T, &str)]) -> bool` (an `egui::ComboBox` styled as the mockup `.pick`), `button_row(ui, rows, label, sub, buttons: &[(&str, ButtonKind)]) -> Option<usize>` (`ButtonKind::{Primary, Plain}`), `info_row(ui, rows, label, sub, value: &str) -> egui::Response` (click-sensing, for the data folder).
- Search: typing filters rows on every page; when the current page has no hit, the first page (list order) with a hit opens; page rows without hits are dimmed to `t().faint`; no hit anywhere → "No results" under the field and the page stays (Review Focus 5). Hits come from `Page::labels`, so non-drawn pages are searchable.
- Produces (`shortcuts.rs`): `Command::OpenAccounts` renamed `Command::OpenSettings` (same chords ⌘, / Ctrl+,; launcher label "Open settings"); new `Command::TermFontBigger` (Mac ⌘= and ⌘+, Windows Ctrl+=) and `Command::TermFontSmaller` (Mac ⌘−, Windows Ctrl+−), labels "Bigger terminal text" / "Smaller terminal text", both in `LISTED`. `WorkspaceView::run`: `OpenSettings` → `settings_window.open(None)`; font commands → `step_font_size(±1.0)` + `settings_changed()`. Popover "Manage accounts" → `open(Some(Page::Accounts))`, "Open Settings" → `open(None)`. The full-window Accounts screen path in `ui` goes (Task 7 moves its content into the page).
- Produces (`settings_window/shortcuts.rs`): read-only, one card per group ("Tabs and panes", "Worktrees", "Agents and tools", "Terminal" with Find / Copy from the view keys), each row `info_row(label, hint(platform, cmd))`; `LABELS` = every row label.

- [ ] **Step 1: Write the failing tests** `page_list_hides_themes`, `back_and_forward_follow_history`, `open_with_page_switches_and_focuses` (and `open(None)` twice keeps one window; Review Focus 3), `search_filters_rows_and_jumps_to_first_hit` (query "outline" on Accounts → Interface opens), `search_without_hits_keeps_page` (queries `"zzz"`, `"Cỡ chữ"`, `"🙂"` → "No results", page unchanged, no panic; clearing restores; Review Focus 5), `every_drawn_label_is_searchable` (draw each visible page with a fresh `Rows`; `recorded` ⊆ `Page::labels` and every label is recorded on at least one platform), `esc_closes_search_then_window`, `daemon_row_text` (three states), `cmd_comma_opens_settings` (rename of `cmd_comma_opens_accounts`, Mac and Windows), `font_chords_step_and_clamp` (⌘= ×20 from 14 → 24, ⌘− ×20 → 10; Review Focus 4), `new_chords_do_not_collide` extended, `popover_buttons_open_settings`, `shortcuts_page_lists_every_listed_command`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd settings_window:: shortcuts:: quota_popover::` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `settings: window chrome, rows, search, Open settings and font commands`.

### Task 4: Pane preferences applied

**Files:**
- Modify: `crates/app/src/workspace_view.rs` (`panes`, `pane_header`, `outline_pane`, `inactive_text` → `Prefs::dim_level`), `crates/app/src/terminal_view.rs` (`set_pane` gains the padding)
- Test: `workspace_view.rs` tests, `group_tests.rs`, `terminal_view.rs` tests

**Interfaces:**
- Consumes: Task 2 `Prefs { pane_style, pane_header, active_outline, inactive_dimming }`, `Prefs::dim_level`.
- Produces: `pub struct PaneMetrics { pub header_h: f32, pub pad: f32 }`; `pub fn pane_metrics(style: PaneStyle) -> PaneMetrics` — Comfortable 36 / 16, Compact 26 / 8 (spec §5); `TerminalView::set_pane(&mut self, surface: Color32, level: f32, pad: f32)`.
- Pane header: `Always` as today; `OnHover` keeps the header row reserved (the grid never resizes on hover) and draws it only while the pointer is over the pane; `Hidden` gives the terminal the whole pane (no header row; buttons reachable through commands only).
- Outline: `Accent` → `t().accent`; `White` → `t().fg` (white in dark themes; my call, keeps colours in `t()`); `Off` → none.
- Dimming: `view.set_pane(fill, if focused { 1.0 } else { prefs.dim_level(t()) }, metrics.pad)`.
- `MIN_PANE` stays computed from the Comfortable metrics.

- [ ] **Step 1: Write the failing tests** `compact_style_shrinks_header_and_padding` (header 26, grid origin 8 px in), `hover_header_reserves_its_row` (grid size equal with and without hover; header shapes only while hovered), `hidden_header_gives_the_body_the_whole_pane`, `outline_follows_setting` (Accent / White / Off stroke colours), `dimming_setting_overrides_theme_default` (`Some(30)` → 0.30; `None` → 0.55 in Dark), `header_buttons_still_work_in_compact`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `panes: pane style, header, outline and dimming from settings`.

### Task 5: Tab bar preferences applied

**Files:**
- Modify: `crates/app/src/tabs.rs` (`TabBarOptions`, capsule drawing, a vertical strip), `crates/app/src/group_view.rs` (`bar_and_body`, `drop_target`), `crates/app/src/chrome.rs` (title strip), `crates/app/src/workspace_view.rs` (`groups_ui`, `group_bar`, `tab_drop`), `crates/app/src/sidebar.rs` (audit only if a new radius appears)
- Test: `tabs.rs`, `group_view.rs`, `chrome.rs` tests, `group_tests.rs`

**Interfaces:**
- Consumes: Task 2 `Prefs { tab_bar_position, tab_bar_behaviour, status_on_tabs, coloured_tab_icons }`.
- Produces:
  - `TabBarOptions` gains `show_status: bool`, `icons: TabIcons`, `vertical: bool`. `status_on_tabs = false` → no status mark on capsules (close on hover stays). `TabIcons::ActiveOnly` → inactive capsules draw the plate in `t().surface` with a `t().faint` glyph; `Never` → every capsule does; `Always` = today (R16).
  - `pub const SIDE_TABS_W: f32 = 200.0;` `group_view::bar_and_body(rect: Rect, position: TabBarPosition) -> (Rect, Rect)` — Above: bar on top (today); Below: bar at the bottom; Left/Right: a `SIDE_TABS_W` column (clamped to 40 % of the group) beside the body, capsules stacked 30 px tall with 6 px gaps, full column width; drag-to-reorder and drop targets use y in vertical bars.
  - `chrome::title_strip_height(position: TabBarPosition, behaviour: Visibility, p: Platform, sidebar_hidden: bool) -> f32` — Above + Always/OnHover: the bar is the title row (today); Left/Right/Below: 36 px strip holding the sidebar toggle (Windows: at its left), the eye/⌘ buttons at its right and a drag area elsewhere (spec call 3: only the tabs move); Hidden: 12 px drag strip, except Mac with the sidebar hidden, where the strip stays 36 px for the traffic lights and toggle.
  - `Visibility::OnHover`: bar space reserved, capsules drawn only while the pointer is in the bar rect or a tab drag is active; otherwise the rect is a drag area. `Hidden`: no bars at all; shortcuts still switch tabs.
- Existing behaviour stays in every position: groups, drag to reorder and between groups, merge on group close, the `+` launcher, the corner eye/⌘ buttons.

- [ ] **Step 1: Write the failing tests** `status_mark_hidden_when_setting_off`, `icons_active_only_and_never`, `below_puts_bar_under_body`, `left_and_right_stack_capsules_vertically` (no overlap, 20 tabs scroll), `drag_reorder_works_in_vertical_bar`, `hover_bar_reserves_space_and_draws_on_hover`, `hidden_bars_keep_a_12px_drag_strip` (Mac sidebar shown → 12; Mac sidebar hidden → 36), `side_positions_keep_toggle_and_corner_buttons` (Mac and Windows), `drag_region_excludes_buttons_in_every_position`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `tabs: bar position and behaviour, status and icon colour from settings`.

### Task 6: Terminal preferences applied

**Files:**
- Modify: `crates/app/src/terminal_view.rs` (font size, contrast, cursor), `crates/ui/src/theme.rs` (`lift_contrast`), `crates/app/src/workspace_view.rs` (`panes`: one `set_look` call)
- Test: `terminal_view.rs` tests, `crates/ui/src/theme.rs` tests

**Interfaces:**
- Consumes: Task 2 `Prefs { font_size, improve_contrast, cursor_style, cursor_blink }`; existing `twenty2nd_ui::widgets::blink_visible`, `tokens::CURSOR_BLINK_MS` (500).
- Produces:
  - `twenty2nd_ui::theme::lift_contrast(fg: Color32, bg: Color32, min: f32) -> Color32` — `fg` unchanged when `contrast(fg, bg) >= min`; else `fg` mixed toward white (bg luminance < 0.5) or black until the contrast first reaches `min` (binary search, 8 steps); hue kept as far as the mix allows.
  - `pub struct TermLook { pub font_size: f32, pub improve_contrast: bool, pub cursor: CursorStyle, pub blink: bool }`; `TerminalView::set_look(&mut self, look: TermLook)`. Row height `(font_size * FONT_TERM_LINE / FONT_TERM_SIZE).round()` (14 → 22); a size change resizes the grid through the existing `last_size` path.
  - Improve contrast (spec §1, call 7): in `screen_colors`, before inactive dimming, for cells not `hidden`: `fg = lift_contrast(fg, bg_under, 3.0)`, cached per `(fg, bg)` in a `ContrastCache` field (cleared when `t().name` changes, cleared at 4096 entries); off → today's path, Dark keeps its fast path.
  - Cursor: Block = today; Bar = 2 px wide at the cell's left; Underline = 2 px tall at the cell's bottom; focused + window focused → `t().term_fg`, otherwise `t().faint` (Block keeps the unfocused `surface` plate). Blink only when on, the pane focused and the window focused: hidden phase per `blink_visible(since_last_input, 500)`, `request_repaint_after` the next flip; any key or paste restarts the visible phase.

- [ ] **Step 1: Write the failing tests** `lift_contrast_reaches_three_to_one` (grey `#555555` on `#16181d` → ≥ 3.0 and lighter; on white → darker; already-readable pair unchanged), `contrast_is_cached_per_pair` (cache length 1 after a screen of one style), `improve_contrast_off_keeps_program_colours`, `hidden_cells_stay_hidden_with_contrast_on`, `font_size_changes_cell_and_resizes_once` (14 → 16: one resize call; 24 stays; Review Focus 4), `bar_and_underline_cursor_shapes`, `blink_off_requests_no_repaint`, `blink_on_repaints_only_while_focused` (window unfocused → no repaint), `typing_restarts_blink_phase`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd terminal_view::` and `cargo test -p twenty2nd-ui theme` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `terminal: font size, improved contrast, cursor style and blink from settings`.

### Task 7: Accounts page

**Files:**
- Modify: `crates/app/src/settings_window/accounts.rs`, `crates/app/src/accounts_screen.rs` (drawing moves onto `rows`), `crates/app/src/accounts_screen_tests.rs`, `crates/app/src/accounts_panel.rs` (`screen_ui` → `page_ui`, screen open/close state removed), `crates/app/src/quota.rs` (`needs_attention` threshold), `crates/app/src/status_line.rs` (quota groups optional), `crates/app/src/workspace_view.rs` (gear badge, status model, login tab focus)
- Test: `accounts_screen_tests.rs`, `accounts_panel.rs`, `quota.rs`, `status_line.rs` tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`, `SettingsWindow::open(Some(Page::Accounts))`; Task 2 `Prefs { show_quota_in_status_bar, quota_warning_level }`.
- Produces:
  - `AccountsPanel::page_ui(&mut self, ui: &mut egui::Ui, rows: &mut Rows)` — builds today's `ScreenModel`, calls `accounts_screen::page(ui, rows, &model) -> Vec<ScreenEvent>`, runs the events as `screen_event` does today, then `self.dialog_ui(ui.ctx(), ui.max_rect())` with the page's content rect (bands docked at the bottom of the Settings content). `ScreenEvent::Back` and `screen_open`/`open_screen`/`close_screen` are removed; `login_started` makes `WorkspaceView` send `ViewportCommand::Focus` to `ViewportId::ROOT` (Settings stays open).
  - Page (mockup `#p-accounts`): per installed tool a section ("Claude", "Codex"; Claude's sub "quota refreshes every 5 minutes" only if that is today's interval, else the real one), one card, one block per account: logo 16 px, name SemiBold, detail line (`status_text`, diverged note), right: "In use" (dim) or a "Use" button, then bars for 5 h, week and each per-model week (Claude) with percent coloured by level and time to reset (spec call 6: Unknown → grey empty bar and "—", no `resets_at` → no reset text); row actions kept from today (Log in, Log out, Re-share, Remove…) as plain buttons; "Add account" `button_row` per section → `ScreenEvent::Add(tool)`. Notices (`banner`, `problem`, `MCP_NOTE`) as `info_row`s.
  - Options card: `toggle_row("Show quota in status bar")` → `settings.show_quota_in_status_bar`; `dropdown_row("Quota warning level", sub "Yellow dot on ⚙")` options 60 / 70 / 80 / 90 % → `settings.quota_warning_level`; today's "Usage quota" and (macOS) Claude Keychain switches with `KEYCHAIN_NOTE` as sub; `button_row("Quota", ["Refresh"])` → `RefreshQuota`.
  - `quota::needs_attention(usage: &[ProviderUsage], warn_pct: u8) -> bool` (`BADGE_PCT` removed; callers pass `prefs.quota_warning_level`); `StatusModel` gains `show_quota: bool`, false → no provider groups.
  - `LABELS` = every row label above.

- [ ] **Step 1: Write the failing tests** — port every `accounts_screen_tests.rs` test to drive `page_ui` (same names, same asserted events and actions; `Back` tests deleted), plus `bands_dock_inside_settings_content`, `use_button_selects_account`, `unknown_report_shows_dash_bar`, `warning_level_moves_the_gear_badge` (79 % at 80 → no dot; 70 % at 70 → dot), `quota_hidden_from_status_bar_when_off`, `login_tab_focuses_main_window`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd accounts quota status_line` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `settings: Accounts page from the accounts screen, quota options`.

### Task 8: General and Notifications pages, reopen on launch

**Files:**
- Modify: `crates/app/src/settings_window/general.rs`, `crates/app/src/settings_window/notifications.rs`, `crates/app/src/layout.rs`, `crates/app/src/workspace_view.rs` (`new` reads the setting)
- Test: those files' tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`; Task 2 `Settings.reopen_on_launch`; `NotifyGlue::chip()`, `NotifyGlue::update_config`.
- Produces:
  - `layout::load_for_launch(path: &Path, reopen: bool) -> LayoutFile` — `reopen` → `load(path)`; else `load(path)` with `worktrees` cleared and `selected` kept (`sidebar_hidden`, `collapsed` kept); live daemon sessions are still adopted as tabs by `reconcile` (my call: the toggle never kills or hides running terminals). `WorkspaceView::new` takes `reopen: bool` (main passes `settings.reopen_on_launch`; Harness passes true).
  - `pub fn reveal_command(path: &Path, p: Platform) -> (String, Vec<OsString>)` — Mac `open <path>`, Windows `explorer.exe <path>` (System32 path via `twenty2nd_os::winpath::system32_exe`); `pub fn reveal(path: &Path)` spawns it detached, errors to `eprintln!` only.
  - General page, card "Startup": `toggle_row("Reopen tabs and panes on launch", sub "Takes effect next launch")`, `toggle_row("Keep the computer awake while agents run")` → `notify.update_config(|c| c.keep_awake = v)` (spec call 12), `info_row("Data folder", value = tilde path)` → click `reveal(data_root)`.
  - Notifications page, card "Agents" (spec call 5): `toggle_row("Notifications", sub "When an agent waits for you or finishes")` → `notifications_enabled`, `toggle_row("Claude")` → `notify_claude`, `toggle_row("Codex")` → `notify_codex`. No per-event, Dock badge or sound rows.
  - `LABELS` for both pages.

- [ ] **Step 1: Write the failing tests** `reopen_off_starts_without_saved_tabs` (layout with two worktrees' tabs + `sidebar_hidden` → no tabs, `sidebar_hidden` kept), `reopen_off_still_adopts_live_sessions`, `reveal_command_per_platform`, `keep_awake_row_writes_notify_json` (temp root; toggle → `notify.json` has `keep_awake: false`, `settings.json` untouched), `notification_rows_follow_notify_config`, `no_unbacked_notification_rows` (recorded labels are exactly the three).
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `settings: General and Notifications pages, reopen on launch`.

### Task 9: Interface and Terminal pages

**Files:**
- Modify: `crates/app/src/settings_window/interface.rs`, `crates/app/src/settings_window/terminal.rs`
- Test: those files' tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`; Task 2 `Settings` fields.
- Produces:
  - `pub fn glass_supported() -> bool { false }` in `interface.rs`; the "Interface style" row is drawn only when it returns true (phase 4).
  - Interface page (mockup `#p-interface`, English): card 1 — `segmented_row("Colour scheme", [Auto, Light, Dark])`, `segmented_row("UI text size", sub "Sidebar, tabs and status bar", [Small, Medium, Large])`; section "Tab bar" — `segmented_row("Tab bar position", [Above, Left, Right, Below])`, `dropdown_row("Tab bar behaviour", [Always show, Show on hover, Hidden])`, `toggle_row("Status on tabs", sub "Spinner while working, dot when waiting or done")`, `dropdown_row("Coloured tab icons", [Always, Active tab only, Never])`; section "Panes" — `segmented_row("Pane style", [Comfortable, Compact])`, `dropdown_row("Pane header", [Always show, Show on hover, Hidden])`, `segmented_row("Active pane outline", [Accent, White, Off])`, `dropdown_row("Inactive pane dimming", sub "How strongly other panes' text shows", [Default, 30 %, 40 %, 50 %, 60 %, 70 %, 80 %, 90 %, Off])` (`Default` = `None`, `Off` = `Some(100)`).
  - Terminal page (mockup `#p-terminal`): section "Text" — `dropdown_row("Font size", sub "⌘+ / ⌘− change it" or "Ctrl+= / Ctrl+− change it" on Windows, [11, 12, 13, 13.5, 14, 15, 16, 18, 20, 22, 24])` (a value from ⌘+/⌘− not in the list shows as its own entry), `toggle_row("Improve text contrast", sub "Lifts text that is hard to read on its background")`, `info_row("Font", "IBM Plex Mono")`; section "Cursor" — a preview row (`~/22nd $ ` in Plex Mono with the chosen cursor shape, static), `dropdown_row("Cursor style", [Block, Bar, Underline])`, `toggle_row("Blink")`.
  - Changing any row writes `cx.settings` and returns changed (the window then calls `settings_changed`).
  - `LABELS` for both pages.

- [ ] **Step 1: Write the failing tests** `interface_rows_write_settings` (click each control once → the field changes), `dimming_default_and_off_map_to_none_and_100`, `glass_row_absent`, `terminal_rows_write_settings`, `font_size_outside_list_is_shown`, `windows_font_hint_says_ctrl`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `settings: Interface and Terminal pages`.

### Task 10: Phase-3 check

- [ ] **Step 1:** all Global-Constraints commands clean.
- [ ] **Step 2:** `scripts/measure-rss.sh --idle 10` — ≤ 150 MB and idle CPU within 0.5 pp of phase 2 (RSS 120.0 MB, idle CPU 0.40 % app / 0.10 % daemon); `TWENTY2ND_OPEN_SETTINGS=1 scripts/measure-rss.sh --no-build --idle 10` — app RSS ≤ phase-3 closed + 10 MB, idle CPU not continuous; one run with cursor blink on and one with improve contrast on a busy terminal (a loop printing every 50 ms), compared with phase 2's busy numbers.
- [ ] **Step 3:** screenshots, Dark and Light (`TWENTY2ND_SCHEME`), Settings open (`TWENTY2ND_OPEN_SETTINGS=1`) on each page (Accounts, General, Interface, Terminal, Shortcuts, Notifications) next to mockup v5's Settings views; plus the main window with tab bar Left and Below, Compact panes, Hidden header, Large UI text. List differences for the owner.
- [ ] **Step 4:** a `settings.json` written by this build is read back unchanged after a relaunch; a hand-broken one shows defaults and leaves `settings.json.bad`.
- [ ] **Step 5:** commit fixes only; push only on the owner's go-ahead.

## Parallel batches (for the controller)

- **Batch A** (independent, separate worktrees): Task 1 (spike) and Task 2 (settings model). Shared files: `main.rs` (one `mod` line each; Task 2 also changes `start_view`), `workspace_view.rs` (Task 1: a field + one call at the end of `ui`; Task 2: settings field, prefs at the top of `ui`, Harness). Merge 2 → 1.
- **Batch B** (after A): Task 3 (window chrome; needs 1 + 2) in parallel with Tasks 4, 5, 6 (need only Task 2's `Prefs`). Conflict risk: `workspace_view.rs` is edited by all four in different regions (3: `run`/`popover_ui`/accounts-screen return; 4: `panes`/`pane_header`; 5: `groups_ui`/`group_bar`/`tab_drop`; 6: one `set_look` line inside `panes` next to Task 4's `set_pane` line — expect a hunk conflict, keep both calls); `terminal_view.rs` by 4 (`set_pane` padding) and 6 (font, contrast, cursor) — take 4 first. Task 3 alone owns `shortcuts.rs` (both new font commands live there). Merge 3 → 4 → 6 → 5.
- **Batch C** (after Task 3 is merged): Tasks 7, 8, 9 in parallel; each owns its page file(s). Conflict risk: `workspace_view.rs` for 7 (gear badge, status model, login focus) and 8 (`new` signature, Harness) — different regions. Merge 9 → 8 → 7.
- Then Task 10.
