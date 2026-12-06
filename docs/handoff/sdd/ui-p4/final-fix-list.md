# Final fix wave list (phases 3+4), assembled by the controller from the three final reviews

## From reviewer A (settings, accounts, Settings window) — verdict: With fixes
Important
A1. settings.rs ~266: unreadable settings.json (non-UTF-8, permission error, Windows sharing lock) → defaults, file not moved aside, next save overwrites. Fix: fs::read; only NotFound = defaults; invalid UTF-8/bad JSON → existing .bad path via from_slice; other io errors → defaults AND don't save over the file this run (flag on the view). Tests for each case.
A2. settings_window/mod.rs ~303: Esc that closes an open dropdown popup (egui Popup doesn't consume Esc) also closes the whole Settings window via Nav::ui. Fix: record `egui::Popup::is_any_open(ctx)` at the top of Nav::ui and skip Esc handling when true. Test: open a ComboBox, press Esc, Settings stays open.
Minor (fix in this wave)
A3. mod.rs ~357 + Page::hit: search with no drawn hits leaves a blank page (also "phantom" hits — labels in LABELS not drawn in the current state, e.g. "keychain" on Windows). Fix: in page_ui, if query non-empty and rows.hits == 0 after drawing, draw "No results" in the page body. (Review Focus 5.)
A4. mod.rs ~335-352: search field text sits too high — vertical-centre the TextEdit (`.vertical_align(Align::Center)` in egui 0.38, or centre a one-line rect).
A5. host.rs ~53 / workspace_view.rs ~621: TWENTY2ND_OPEN_SETTINGS=1 opens Settings behind main — send Focus on the second pass after a launch-time open.
A6. accounts_screen.rs ~555-569: quota warning dropdown shows blank for stored levels not offered (55, 75, 95 = clamp of 300) — reuse Interface's dimming_options pattern; QUOTA_MAX 95 vs largest offered 90 — align.
A7. general.rs ~463: reveal test `contains("Windows")` case-sensitive → fails on C:\WINDOWS hosts; compare case-insensitively.
A8. workspace_view.rs ~878-887: failed settings save dropped (settings_changed_at cleared before write) — on error reset it so it retries.
A9. Remove stale `allow(dead_code, reason = "tasks 7 to 9…")` on rows.rs rows/ButtonKind and PageCx.notify/data_root; Page::visible() always true (remove or keep with reason).
A10. general.rs ~311 data folder path: on Windows no `~` form (mixed separators); elide long paths (sidebar::fit) so the label isn't squeezed.
Stay deferred (A): .bad overwritten by second bad file; unknown enum value dropped on save; dir fsync; env read per frame in gate; fields in 5 places; no idle-repaint test for open Settings; no repaint after font chord; Esc in sheet fallback; Ctrl+- (release notes); info_row senses click; to_lowercase folding; account blocks searchable by tool name only; add-band caption overlap at 640 pt; explorer.exe via system32_exe; vacuous dimming loop; 'white' search; per-frame settings clone.

## From reviewer B (main-window drawing) — verdict: With fixes
Important
B1. R7 not implemented (chrome.rs ~153, group_tests.rs ~1942): Windows + tab bar Hidden + sidebar hidden → 12 px strip with no toggle; no mouse path back to sidebar/⚙ Settings. Fix: title strip height = LAYOUT_TITLE_HEIGHT when behaviour == Hidden && sidebar_hidden (Mac and Windows); in title_strip_ui's Hidden branch (workspace_view.rs ~2627) draw chrome::sidebar_toggle in bar_toggle_slot(strip) on Windows, keep the drag area off that slot; flip the test to 36 and add a Windows click-the-toggle check.
B2. Launcher opens as a cramped 3-row list at the window bottom with tab bar Below/Left/Right (workspace_view.rs ~2089, launcher.rs ~479): anchor uses the group's `+` plate which sits at the bottom/in a column footer; Hidden can use a stale plate. Fix: when the plate centre is below mid-screen or the bar is vertical, anchor to the group body top (or groups_area.min); clear new_plate_id in show_idle and the hidden-bars path. Tests per position.
Minor (fix in this wave)
B3. Large UI text clips the sidebar header ("…JECTS", T10): fix the layout; add a lock-guarded Large-text frame-audit test using one static lock the Harness frame() also takes (R1 pattern done properly).
B4. MIN_GROUP ignores the side column (workspace_view.rs ~63): add SIDE_TABS_W to the x minimum, or keep the column ≥ 120 px with Left/Right.
B5. Eye/⌘ hide with OnHover only when Above; Left/Right/Below always show them → pick one rule: always draw the title-row tools.
B6. title_strip_height unused `_position` param: drop it.
Stay deferred (B): Glass with CHANGES open (title row opaque — cosmetic); TWENTY2ND_OPEN_SETTINGS (covered by A5 anyway); Ctrl+- release note; White outline label; compact literals; outline_colors test; show_idle drag dead doc; missing vertical gap/Below/OnHover tests; SGR faint vs improve contrast (document); classic_frame_unchanged golden.
Closed as moot (B): no repaint after font chord (egui repaints after any event); dim_level unclamped (load clamps; dim_toward clamps); contrast cache keyed by name (now address).
Flake hint (B): title_row_shows_tab_capsules — main_state hand-sets infos status while a poll is in flight → set on backend + h.until (same pattern as launcher fix). → backlog flake track.

## From reviewer C (phase 4: themes, update, icon, Glass) — verdict: With fixes
Important
C1. spikes/glass README/build broken: removed from workspace members but README says `cargo run -p twenty2nd-glass-spike`, and running inside spikes/glass fails (under the workspace root, not a member/excluded; inherits workspace lints). Owner can't run the Windows spike → PASSED_WINDOWS can never flip. Fix: give spikes/glass its own empty `[workspace]` table (or add it to the root `exclude`), drop `[lints] workspace = true`, README → `cargo run --manifest-path spikes/glass/Cargo.toml …`; fix the stale branch name in the README. Verify `cargo build --manifest-path spikes/glass/Cargo.toml` works and the root workspace build is unaffected.
Minor (fix in this wave)
C2. glass.rs ~338-345: transient failure during surface-recreate re-apply (no Metal layer found yet) calls mark_failed() → Glass off for the session, row disappears. Fix: when the effect view already exists and nothing could be raised, keep `again` set and retry next frame; fail only on the first apply.
C3. main.rs ~257 startup_icon: Auto assumes dark even when settings.scheme is explicitly Light → Night icon flashes. Fix: use settings.scheme when Dark/Light; dark only for Auto.
C4. workspace_view.rs ~1064: ThemeStore::new(settings_root.unwrap_or_default()) → relative `themes/` in CWD when root unknown. Fix: no-op store / no import when root is None.
C5. theme_store.rs ~229-236: unreadable file (permission denied/vanished) reported as "No background colour found…". Add "Couldn't read the file." reason.
C6. file_pick.rs ~97: request_repaint_of(Settings viewport) — also request ROOT repaint so the picked file imports promptly.
C7. R6 ruling: strengthen builtins_need_no_correction (crates/ui/tests/theme.rs ~309) to assert built-in fg/dim/faint/status equal their uncorrected derivation.
Ruling R11 (controller): Ghostty named colours (Review Focus 1 lists them) → support the 16 basic ANSI/CSS names (black, red, green, yellow, blue, magenta, cyan, white, and bright-/light- variants that Ghostty accepts) plus a test; full X11 table deferred — cost: rare X11 names still rejected.
Stay deferred (C): import sync_all on UI thread (one frame); T5/T6/T1/T2/T3/T4/T7/T9 minors per reviewer list (failed re-check hides known update — later); IconSync::started_with dead code — delete it in this wave (cheap) .

## From Task 10 (phase-4 check)
T1. Investigate the +5 MB RSS since phase 3 (125 vs 120 MB, Classic, quiet) — find which change added it (likely theme registry/derivations, icon textures, transparent window); reduce if cheap, else record the cause.
