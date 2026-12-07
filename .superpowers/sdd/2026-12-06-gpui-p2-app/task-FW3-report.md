# FW3 report
Branch gp-fw3, one commit. All six items done.

1. app_icon.rs / glass_mac.rs: MainThreadMarker check + debug_assert, early return. `release(id)` checks the EFFECTS map first so closed-window hooks in tests (non-main threads) do not trip the assert.
2. glass::window_closed(id) -> glass_mac::release, called from app.rs `on_window_closed`. Not testable via the fake Desktop (real NSView only); documented in glass.rs.
3. app.rs sets Desktop::current(cx).icon to startup_variant before the daemon gate. tests/glass.rs `effective_icon_follows_scheme_for_auto` updated: launch now records Night twice (startup, then the shell's first sync).
4. band::ring(d, theme) skips Cancel unless cancellable and the action unless foot enabled and not busy; walk returns Option (empty ring). Tests: the_ring_skips_disabled_stops (+ walk empty). Shell band_walk updated.
5. core fit_width_by: whole if fits; "" if "…" does not fit; else binary search over longest proper prefix + "…" (so 1-char non-fit -> "…" when it fits). Tests fit_width_tiny_rooms and fit_width_matches_the_linear_search (ASCII, Vietnamese, CJK) written first, seen red, then green. egui sidebar::fit deleted; callers (sidebar, rows, accounts_screen, accounts_view, quota_popover) use draw::fit_width. All existing tests pass unchanged; no expected output changed (egui tabs/status line also go through fit_width_by and behave as before except at the two tiny-room edge cases).
6. now_unix from core in app-gpui app.rs and app main.rs.

Gate: main fmt, clippy x3, test --workspace --no-fail-fast (all ok), TWENTY2ND_SCHEME=light twenty2nd (423 passed), check-standalone ok. app-gpui fmt, clippy, tests all ok. No flakes.
