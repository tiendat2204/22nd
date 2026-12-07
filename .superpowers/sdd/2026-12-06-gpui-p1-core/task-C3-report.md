# Task C3 report

Status: DONE. Worktree 22nd-gp-c3, branch gp-c3, one commit "core: settings, theme store, update check, panes, groups, layout, dialogs".

## What moved
- core::prefs::{settings, update_check (+ `fake`, test-util), theme_store, app_icon (AppIcon, Variant, effective, startup_variant)}
- core::workspace::{panes (split_rect now pub), groups, layout, dialogs, pane_status}
- core::fake_backend (cfg(any(test, feature = "test-util")))
- app: re-export shims for each; app_icon.rs keeps png/icon_data/sinks/tiles and re-exports the moved names.
- Edges: workspace_view.rs / group_tests.rs use `.to_core()`/`.to_egui()` at Tab/WorktreeTabs calls; `Prefs::dim_level(t().src)`.
- Added `Pos2::ZERO` to core::geom (egui parity, needed by moved tests). core Cargo: design, usage, serde, serde_json.

## Fixtures (captured on unmodified main code, scratch tests deleted)
core/tests/fixtures/layout-v2.json, settings-v1.json; tests `layout_fixture_round_trips_bytes`, `settings_fixture_round_trips_bytes` pass.

## Gate
clippy x3 clean, fmt clean, workspace tests pass, TWENTY2ND_SCHEME=light app tests pass (606), check-standalone ok, banned-crate tree empty.
Flake: term `header_names_the_alacritty_version_in_cargo_lock` ("Cargo.lock: NotFound") once during a run after a stash/pop; passed on rerun.
Test count: after 1622; before 1620 (= after minus the 2 new fixture tests; every moved test kept 1:1; app 733 -> 606 + core 214 consistent).
Note: rtk summarises cargo output; use `| cat` or `rtk proxy` for raw.
