### Task C3: pure modules: settings, update check, theme store, app-icon choice, panes, groups, layout, dialogs, pane status (M)

Spikes 4 and 5 already reused `groups.rs`, `panes.rs` and `settings.rs` unchanged through small shim crates, which confirms they move cheaply.

**Files:**
- Create: `crates/core/src/prefs/{mod.rs, settings.rs, update_check.rs, theme_store.rs, app_icon.rs}`, `crates/core/src/workspace/{mod.rs, panes.rs, groups.rs, layout.rs, dialogs.rs, pane_status.rs}`, `crates/core/src/fake_backend.rs` (`cfg(any(test, feature = "test-util"))`), `crates/core/tests/fixtures/{layout-v2.json, settings-v1.json}`
- Modify: `crates/core/Cargo.toml` (`twenty2nd-design`, `-usage`, `serde`, `serde_json`; dev `tempfile`); `crates/app/src/{settings.rs, update_check.rs, theme_store.rs, panes.rs, groups.rs, layout.rs, dialogs.rs, pane_status.rs, fake_backend.rs}` (re-exports); `crates/app/src/app_icon.rs` (keeps `png`, `icon_data`, `IconSink`, `PlatformSink`, `IconSync`, `Tiles`, `tiles`, `release_stale`, `STALE_AFTER`; imports `AppIcon`, `Variant`, `effective`, `startup_variant` from core); `crates/app/src/workspace_view.rs`, `group_view.rs`, `group_tests.rs` (edge conversions: `tab.rects(area.to_core())`, results `.to_egui()`)
- Test: the moved tests (settings 16, update_check 16, theme_store 18, panes 15, groups 16, layout 15, dialogs 12, pane_status 13, and the `app_icon.rs` tests for the moved functions)

**Interfaces:**
- Consumes: C1 `geom`, `test_env`; C2 `design::{theme, themes, theme_import, fonts::UiTextSize, status::MarkKind, tokens::LAYOUT_PANE_GAP}`; C4 `daemon::wiring::shell_spec` (dialogs).
- Produces `twenty2nd_core::prefs`: `settings::*` (`Settings`, `Prefs` with `dim_level(&design::theme::Theme)`, `SharedSettings`, `SETTINGS_VERSION`, `FONT_MIN`, `FONT_MAX`, all its enums, `pub use design::{Scheme, UiTextSize}`); `update_check::*`; `theme_store::*` (on `design::Theme`); `app_icon::{AppIcon, Variant, effective, startup_variant}`. App call sites that passed `t()` (the egui mirror) to `Prefs::dim_level` pass `t().src` instead.
- Produces `twenty2nd_core::workspace`:
  - `panes::*`: `split_rect` becomes `pub`; `DIVIDER`, `DIVIDER_HIT`, `PaneId`, `Dir`, `Node`, `Tab`, `Closed`, all on `geom::Rect`.
  - `groups::*`, `layout::*` (`LayoutFile`, `LAYOUT_VERSION = 2`, `load`, `load_for_launch`, `save`, `reconcile`, `reconcile_keeping`).
  - `dialogs::*`, `pane_status::*`.
  - Every serde attribute (`#[serde(from = "RawWorktreeTabs")]` and the rest) is kept unchanged.
- Produces `twenty2nd_core::fake_backend`: everything in `app/src/fake_backend.rs`. App tests import it through `app::fake_backend` (a re-export under `cfg(test)`).

- [ ] **Step 1: Capture fixtures on `main` before moving.** In a scratch test on the unchanged code, build a `LayoutFile` (two worktrees, two groups split right 0.4, one tab with a down split and a zoomed pane) and a `Settings` with every field non-default plus `"future_key": {"a": 1}` in `extra`. Save both, copy the bytes to `crates/core/tests/fixtures/`, then delete the scratch test.
- [ ] **Step 2: Write the failing tests:** `layout_fixture_round_trips_bytes` (`load(fixture)` → `save` → bytes equal the fixture) and `settings_fixture_round_trips_bytes` (the same through `Settings::load`/`save`) (both Review Focus 1). Then move all the module tests listed above.
- [ ] **Step 3: Run** `cargo test -p twenty2nd-core prefs:: workspace::`. Expected: FAIL.
- [ ] **Step 4: Implement** the moves and the adapters. `workspace_view.rs` changes are limited to imports and `.to_core()`/`.to_egui()` at the calls into `Tab`, `WorktreeTabs` and `split_rect`. `MIN_PANE`/`MIN_GROUP` stay `egui::Vec2` until C12b.
- [ ] **Step 5: Run** the tests (PASS), then the Gate.
- [ ] **Step 6: Commit** `core: settings, theme store, update check, panes, groups, layout, dialogs`.

