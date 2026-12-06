# SDD ledger — plan: docs/superpowers/plans/2026-12-05-ui-refresh-p3.md
Spec: docs/superpowers/specs/2026-12-04-ui-refresh-design.md (§7, §8, Phasing 3, calls 1–12). Contract: .superpowers/sdd/p3p4-contract.md in ../22nd (refined in plan "Contract refinements"). Phase-1/2 rulings bind (docs/handoff/sdd/ui-p1, ui-p2).
Integration branch ui-refresh-p3 at ../22nd-p3, base main 43b901e. Owner approved plans 2026-12-05 ("Đồng ý làm đi"), subagent execution, parallel.

## Pre-flight scan
| Pair / task | Shared | Finding |
|---|---|---|
| T1↔T2 | main.rs mod lines, workspace_view.rs (T1 field+call end of ui; T2 settings field, prefs top of ui, Harness) | disjoint regions; merge 2 → 1 |
| T2→T3..T9 | Settings, Prefs, SharedSettings, scheme_override | consumed by name per plan Interfaces; consistent |
| T1→T3 | SettingsWindow::open/show_with, host seam | consistent |
| T3↔T4↔T5↔T6 | workspace_view.rs (different fns), terminal_view.rs (4 padding, 6 font/contrast/cursor) | conflict risk; T6 set_look next to T4 set_pane — keep both; merge 3 → 4 → 6 → 5 |
| T7↔T8 | workspace_view.rs (7 gear badge/status/login; 8 new signature/Harness) | different regions; merge 9 → 8 → 7 |
| T3 | shortcuts.rs sole owner (OpenSettings, font commands) | ok |
| each task self | tests vs code | agree on read |
| plan vs spec call 1 | immediate viewport instead of deferred | see R1 |
Ruling R1: accept immediate viewport (`show_viewport_immediate`) — why: still a real second native window (spec call 1's intent); pages need &mut AccountsPanel/NotifyGlue which a deferred 'static callback can't borrow — cost: Settings repaints with the main window's frame loop; Task 1 spike measures RAM/CPU.
Ruling R2: one integration branch ui-refresh-p3 carries phase 3 then phase 4; merge to main only at the end with owner's go-ahead — why: phase 4 batch B needs phase 3 names; owner chose local merge last time — cost: none.
Ruling R3: at most 4 task worktrees at once, directories reused after merge (`git checkout -B <next> ui-refresh-p3` in place, target/ kept); integration builds with CARGO_TARGET_DIR=../22nd/target — why: disk ~23 GB free, ~4.5 GB per target — cost: some tasks wait for a slot.
Ruling R4 (owner 2026-12-05): objc2 / objc2-app-kit / objc2-foundation used directly for the runtime app icon, at the versions already in Cargo.lock.

## Tasks
Batch A dispatched (BASE 43b901e): T1 ../22nd-p3-t1 (opus), T2 ../22nd-p3-t2 (sonnet).
Task 2: implementer DONE b5ffa4a (no RED on record; cfg_attr dead_code on step_font_size/dim_level/settings_changed until T3/T4; Windows App has no settings field — view applies scheme); review dispatched
Task 2: review Approved (minors → final triage: unreadable/non-UTF-8 settings.json returns defaults without moving aside → next save overwrites (data-loss-ish, fix in final wave); .bad overwritten; unknown enum value dropped on save; no dir fsync; failed save not retried; gate reads env per frame; 17 fields in 5 places; unused Deserialize derive; draw::ui_size untested).
Task 2: complete (43b901e..b5ffa4a, review clean).
Disk 8.3 GB free → deleted target/debug/incremental in idle worktrees (11 GB). Ruling R6: max 3 building agents at once; new dispatches use CARGO_INCREMENTAL=0 — why: disk — cost: slower rebuilds.
Task 4 dispatched in ../22nd-p3-t4 (slot from T2), BASE 1d81d6e.
Task 1: implementer DONE_WITH_CONCERNS dc7d5af — HOST=Viewport both platforms; +1.7–2.7 MB, idle 0.26–0.60 % with Settings open; Windows run + Mac hand checks (typing isolation, ⌘W, ⌘Q, reopen focus) not done; extra settings_window_ui call before accounts-screen early return; sheet would need ⌘W skip. Review dispatched.
Task 4: implementer DONE 0d9fdb6 (RED by disabling settings: 5/6 fail; OnHover = pointer in pane + topmost; MIN_PANE uses comfortable 36 px; compact keeps header left pad 16); review dispatched
Task 1: review Approved (minors → owner hand checks + final triage: ⌘Q from Settings — guard prompt drawn in main window behind Settings (send Focus to ROOT); Settings drawn only in root pass — minimized/occluded root may stall/close it; no test that open Settings adds no repaint; ⌘, path test belongs to T3 (drive real command); remove allow(dead_code) on is_open in T3).
Task 1: complete (43b901e..dc7d5af, review clean). Owner checks pending: Mac typing isolation, ⌘W, ⌘Q via guard, reopen focus, minimized root; Windows run.
Task 1 merged into ui-refresh-p3 (additive conflicts main.rs/workspace_view.rs: kept both). Workspace 1373 ok, light 624, 3 clippy + fmt clean.
Task 4: review Approved; Important = stray empty crates/app/src/orkspace_view.rs → controller removed it on ui-p3-t4 (file deletion only, no logic). Minors → final triage: Prefs::dim_level unclamped (clamp ≤100; floor for 4.5:1 is owner/spec call), Outline::White = t().fg is dark in Light (rename or token), compact 26/8 literals not tokens, outline_colors matches any 1.5 pt stroke.
Task 4: complete (1d81d6e..HEAD of ui-p3-t4, review clean).
Batch B: T3 ../22nd-p3-t3, T6 ../22nd-p3-t6 dispatched, BASE 6d476f6. T5 queued (slot).
P3 Task 5 slot ready ../22nd-p3-t5 (BASE 6c6d6b7); dispatch when a builder finishes (R6, disk 7.1 GB).
Task 6: implementer DONE 25cc77a (app-side tests written after code; RED via disabling focus gate; idle CPU not measured; contrast lift vs cell bg (term_bg) not pane fill; daemon suites NotFound in that worktree, also on base — verify at merge). Review dispatched. T5 held until P4 T8 finishes measuring (builds would skew its CPU numbers).
Task 6: review Needs fixes — Important: contrast lift uses term_bg not the on-screen backdrop (surface/pane fill) for default cells. Fix round 1/5 sent to implementer (+ minors: clamp font_size in view, assert rows at 24, drop `let _ = out`). Deferred minors: SGR faint undone by improve-contrast (doc/test), cache keyed by theme name, step_font_size caller lives in T3.
Task 6: fix round 1/5 (4 addressed, 0 open — contrast backdrop, font clamp, rows assert, leftover; commits 25cc77a..0eb0825). Controller checked ContrastCache::lift key = (fg, caller's backdrop).
Task 6: complete (6d476f6..0eb0825, review clean after round 1). Merged before T3 (ruling: disjoint regions; plan order 3→4→6→5 was conflict-minimising only).
T5 dispatched ../22nd-p3-t5 BASE 31ab401. T6 slot idle (detached) for T7–T9.
Task 3: implementer DONE_WITH_CONCERNS 4ffc6a7 (accounts screen removed → Manage accounts opens empty page until T7; 13 accounts_screen_tests ignored naming T7; icon substitutes; 'outline' search test deferred to T9; ⌘⇧= = ⌘+; Settings/font keys work during reconnect; dead-code allows for T7–T9; not tried in a real window). Review dispatched.
Task 3: review Approved. GATE for T7 (plan-mandated interim regression): restore account management on the Accounts page, un-ignore all 13 accounts_screen_tests (or ported equivalents), remove screen_ui/open_screen dead-code allows and notify_glue.rs:505 screen_open() check; nothing reaches main before T7.
Task 3 minors → final triage (or T7/T9 where noted): no repaint after font chord (workspace_view.rs:1905 — add ctx.request_repaint()); Nav Esc consumed in embedded fallback; Windows Ctrl+- no longer reaches terminal (^_) — note for T10; hover fill contrast not tested; ComboBox popup radius/fill unchecked (T9); info_row senses click; to_lowercase not full folding.
Task 3: complete (6d476f6..4ffc6a7, review clean).
Batch C: T7 ../22nd-p3-t7, T9 ../22nd-p3-t9 dispatched BASE 8a08a57; T8 queued for a slot.
Task 9: implementer DONE_WITH_CONCERNS c7180a7 (dim levels offered only if 4.5:1 in current theme: Dark 50–90, Light 60–90; stored unoffered level shown as own entry; White outline labelled 'Text colour'; cursor preview own row; rows.rs dropdown popup radius 8 / items 6, list sized to entries; 'outline' search test added; daemon client tests NotFound in worktree — integration passes). Review dispatched.
Task 9: review Approved (minors → final triage: dimming_levels_stay_readable first loop vacuous, pin per-theme offered sets; Default dim not checked (R17); preview laid out twice; 'white' not searchable after rename).
Task 9: complete (8a08a57..c7180a7, review clean).
Task 8 dispatched ../22nd-p3-t8 (slot from T9) BASE b20d6d0.
Task 5: implementer DONE_WITH_CONCERNS 659122e (Windows Hidden bar: toggle/eye/⌘ shortcut-only; OnHover top bar hides eye/⌘; side/bottom bars not drag areas; fixed phase-2 bug: Mac toggle press+drag moved window → chrome::icon_button takes drag; CPU not measured; worktree NotFound quirk; diff_view flake once). Review dispatched.
Task 5: review Approved.
Ruling R7: Windows + tab bar Hidden + sidebar hidden → 36 px strip holding the toggle (extend the Mac exception) — why: otherwise no mouse path back to the sidebar/Settings; spec call 3's 12 px strip assumed a reachable toggle — cost: 24 px more chrome in that combination. → final fix wave.
Task 5 minors → final triage: eye/⌘ follow OnHover only in Above (pick one rule); show_idle drag area dead (doc/test comment); MIN_GROUP ignores side column (bump for Left/Right); launcher anchor stale/far with Hidden/OnHover/Below/Left/Right; tests missing vertical gap targeting, Below view-level drag, OnHover Left/Right.
Task 5: complete (31ab401..659122e, review clean).
T5 merged 83167c4 (import conflict). title_row_shows_tab_capsules failed once in dark full run, 3/3 isolated + full rerun → load flake, noted.
Task 8: implementer DONE_WITH_CONCERNS 818dec6 (Windows reveal via system32_exe(root, ..xplorer.exe); no RED; interface test fixture fields made pub(crate)). Review dispatched.
Task 8: review Approved (minors → final triage: system32_exe(..\\explorer.exe) hack — add windows_dir_exe; reveal test `contains("Windows")` case-sensitive → fails on C:\WINDOWS hosts (fix in final wave); no test for data-folder click / reopen toggle reaching settings.json; Fx fields pub(crate)).
Task 8: complete (b20d6d0..818dec6, review clean).
Integration after P4-T8 merge: workspace --no-fail-fast 1448 ok + 1 known term flake (cursor_position_reply); daemon detail 3/3 on rerun. Worktree 'spawn daemon: NotFound' root cause: moved/copied target dirs keep old CARGO_BIN_EXE paths — touch test sources or cargo clean -p to rebuild. Note: removed ../22nd-p4-t8 with --force (agent had committed; spike had no untracked artefacts).
Task 7: implementer DONE_WITH_CONCERNS 0be3120 (gate met: 12 ported same names, the_back_button_returns deleted, 0 T7 ignores left; band open in Settings still blocks main-window typing (needs ruling); add band 'esc cancels' overlaps buttons at 640 pt; rows.rs section_sub/block + dropdown sub-line overlap fix; refresh copy 15 min; Keychain switch Mac-only). Review dispatched.
Task 7: review Needs fixes — gate PASSED (12 ported real, Back test deletion justified, dead code removed). Important: open accounts band in Settings (native viewport) drops all main-window keyboard input (workspace_view.rs:882, 2882, launcher 2047). Fix round 1/5 sent (+ minors: stale login-failure problem never clears → ⚙ dot stuck; Add button "Log in…" → "Add…"; include!'d test file fmt slips). Deferred minors: account blocks searchable only by tool name; accounts shape audit narrower than assert_frame_shapes; two tests cover sheet host only.
Task 7: fix round 1/5 (4 addressed, 0 open — band blocks main keyboard (accounts_band_here: sheet host only), stale login problem (Dismiss), Add…, test-file fmt; commits 0be3120..8d06ca7). Deferred: add-band caption overlaps buttons at 640 pt.
Task 7: complete (8a08a57..8d06ca7, review clean after round 1).
Phase 3 T7 merged ec392e4: workspace 1486/0, light 723, 3 clippy + fmt clean. T10 dispatched ../22nd-p3-t10 BASE ec392e4.
Task 10: DONE — fix 19080c4 (⌘Q in Settings focuses main so the quit prompt isn't hidden). RSS 120.1 closed / 122.0 open (phase 2 120.0); idle CPU 0.20/0.10 closed, 0.20–0.26 open; busy ~5.7–7.3 % (load 85–225 %, indicative). Hand checks: typing isolation OK, ⌘W only Settings, ⌘, single focused window, ⌘Q fixed (daemon case quits immediately), minimize main keeps Settings. settings.json round-trip byte-identical; .bad path works.
T10 findings → final fix wave: search field text sits too high; no-hits search leaves page body empty (Review Focus 5 expects "No results"); Large UI text clips sidebar header ("…JECTS"); TWENTY2ND_OPEN_SETTINGS opens behind main. Owner design list: mono font vs mockup's proportional; page differences per report.
Task 10: complete (ec392e4..19080c4). Phase 3 implementation complete.
P3 T10 fix merged 1d618e5 (controller-verified 6-line fix + test; settings_window tests 66 ok, clippy clean). Removed ../22nd-p3-t10.
FINAL whole-branch review dispatched on 43b901e..0a938bb (both plans), parallel to P4 T10 (read-only).
== MERGED into main (owner chose 1.a, 2026-12-06).
