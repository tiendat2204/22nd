### Task C11: Settings navigation model, `GlassSync`, app-icon sync state (M)

**Files:**
- Create: `crates/core/src/{settings_nav.rs, glass.rs}`
- Modify: `crates/app/src/settings_window/mod.rs` (keeps `Page::plate`/`Page::show`, `PageCx`, `Nav::ui`/`left_ui`/`page_ui`, `nav_row`, `chevron`, `SettingsWindow` host/show; `Nav` state comes from core); `crates/app/src/glass.rs` (keeps `PlatformVibrancy`, `mac::content_view`, `watch_surfaces`, `SURFACES_RECREATED`, `appearance_name`; implements core `Vibrancy` with `Surface = eframe::Frame`); `crates/app/src/settings_window/{interface.rs, themes.rs}` (imports only)
- Test: glass.rs's 7 tests (the 6 pure ones move; `glass_supported_matches_the_spike` stays if it reads `PASSED_*` per platform, otherwise it moves too); new pure tests for `Nav` and `Page`

**Interfaces:**
- Consumes: C2 `Rgba`, `Theme`, `glass`; C3 `prefs::settings::Settings`; C10 `accounts::panel::AccountsPanel`, `notify::NotifyGlue` (`DaemonRow` only needs counts).
- Produces `twenty2nd_core::settings_nav`:
  - `Page` (variants and order as today) with `title`, `labels`, `group_break`, `hit(query) -> bool`, `ALL`.
  - `DaemonState`, `DaemonRow` (`text()`, `color() -> Rgba`, `icon() -> Icon`).
  - `pub struct Nav` (`page`, `go`, `back`, `forward`, `set_query`, `query`, `can_back`, `can_forward`, `hits() -> Vec<(Page, bool)>`), with today's history and search jump rules.
- Produces `twenty2nd_core::glass`:
  - `PASSED_MACOS = true`, `PASSED_WINDOWS = false`, `supported`, `clear_color(glass_on, &Theme) -> [f32; 4]`, `glass_dark(&Theme)`, `ApplyError`, `RETRY_FRAMES = 30`, `GlassSync` (`sync`, `settled`, `see_through`), the failure latch (`failed`, `mark_failed`, `reset_failed` for tests).
  - `pub trait Vibrancy { type Surface: ?Sized; fn apply(&mut self, s: &Self::Surface, dark: bool) -> Result<(), ApplyError>; fn clear(&mut self, s: &Self::Surface); fn surface_changed(&mut self, _s: &Self::Surface) -> bool { false } }`.
  - `GlassSync::sync<V: Vibrancy + ?Sized>(&mut self, surface: &V::Surface, want: bool, dark: bool, v: &mut V) -> bool`.

- [ ] **Step 1: Write the failing tests:** move the glass tests (their fake vibrancy uses `Surface = ()`). New: `nav_back_forward_follow_history`, `nav_query_jumps_to_first_hit` (query `"outline"` from Accounts → Interface) and `nav_no_hit_keeps_page` (`"zzz"`, `"Cỡ chữ"`, `"🙂"`). These are core twins of the egui `settings_window/tests.rs` cases, which stay.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core settings_nav glass`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd settings_window glass` and the Gate.
- [ ] **Step 5: Commit** `core: settings navigation model and Glass sync state machine`.

