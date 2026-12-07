# Task C11 report

Status: DONE. Branch gp-c11, one commit "core: settings navigation model and Glass sync state machine".

## What moved
- core/settings_nav.rs: Page (+title, labels, group_break, hit, ALL), all page LABELS (incl. Themes DARK/LIGHT/IMPORT consts), matches/normalize, DaemonState/DaemonRow (color() -> Rgba from design t(), icon() -> Icon), Nav (page/go/back/forward/can_back/can_forward/query/set_query/hits).
- core/glass.rs: PASSED_*, supported, clear_color(&design Theme), glass_dark, ApplyError, RETRY_FRAMES, Vibrancy (assoc `Surface: ?Sized`), GlassSync::sync<V: Vibrancy + ?Sized>, failure latch (failed/mark_failed; reset_failed under test/test-util). Latch is thread_local under `test`/`test-util` (so the app's tests keep per-thread isolation), AtomicBool otherwise.
- core/prefs/app_icon.rs: IconSink (assoc Ctx) and IconSync (the once-per-change state); app's IconSync wraps it and adds release_stale.
- app: Page::plate/show via private extension trait PageView; Nav::ui/left_ui/page_ui via private NavView; DaemonRow color converted with c32 at the draw site; rows::{matches,normalize} re-exported from core; page LABELS consts are now #[cfg(test)] aliases of core's; glass.rs keeps PlatformVibrancy (Surface = eframe::Frame), mac helpers, watch_surfaces, SURFACES_RECREATED, appearance_name, GLASS_TINT_ALPHA; main.rs passes `theme::t().src` to clear_color/glass_dark.

## Tests
- core: 374 -> 386 (+12: 5 settings_nav incl. nav_back_forward_follow_history, nav_query_jumps_to_first_hit, nav_no_hit_keeps_page; 6 glass; 1 app_icon sync).
- app (twenty2nd): 466 -> 466 (463 pass + 3 ignored). Moved 4 glass tests 1:1 to core (clear_color_opaque_in_classic, sync_applies_once_per_change, reapply_not_ready_retries_and_keeps_glass, surface_change_reapplies); added app clear_color_matches_egui_normalisation. glass_supported_matches_the_spike, runtime_failure_hides_the_row (now with a Failing vibrancy), effect_appearance_follows_app_scheme stay in app (egui/ui deps). app_icon sync test kept in app too (wrapper). settings_window tests unchanged except type adaptations (PageView import, Color32<->Rgba on DaemonRow::color asserts).
- Workspace: 1506 passed, 1 failed on first run (workspace_view accounts_screen_tests::popover_keeps_keys_from_the_terminal_and_idles, timing flake under load); rerun of -p twenty2nd passed, also with TWENTY2ND_SCHEME=light.
- 3 clippy runs clean, fmt clean, check-standalone ok.

## Concerns
- Brief's "6 pure glass tests": 4 moved cleanly; the other two glass tests need egui/ui and stayed.
- Unix `cargo test` of the egui bin also builds core with test-util, so the glass latch is thread-local there; production builds use the atomic.
