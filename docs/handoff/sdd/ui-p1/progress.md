# SDD ledger — plan: docs/superpowers/plans/2026-12-04-ui-refresh-p1.md
Spec: docs/superpowers/specs/2026-12-04-ui-refresh-design.md
Worktree: /Users/admin/WebstormProjects/22nd-ui, branch ui-refresh-p1, base a023bfc

## Pre-flight scan
| Pair / task | Shared file or interface | Finding |
|---|---|---|
| T1→T2 | Theme, dark(), light() | consistent |
| T1→T3 | Theme.ansi/term_fg/term_bg | consistent; T3 adds Rgb8 + term_color (pure method) |
| T2→all later | t(), set_for_test | global mutable theme + parallel tests: race risk (R1) |
| T1→T7 | repo_hues | consistent |
| T5→T7,T8,T9 | Icon variants, Logo, texture() | consistent |
| T6→T7 | PaneStatus, paint::status_mark(MarkKind) | consistent |
| T7→T9 | SidebarAction::OpenSettingsPopover, gear_badge | consistent; T7 ignores accounts tests, T9 un-ignores |
| T8→T9 | active_usage, ProviderUsage, draw_bar, reset_text | consistent after swap |
| T8 vs Global | WARN 60 / DANGER 85 / BADGE 80 | consistent with spec 7 + calls |
| T2 self | tests mutate global theme | see R1 |
| T4 self | caps_labels_use_dim: verification method loosely specified | R2 |
| T10 self | TWENTY2ND_SCHEME "debug builds only" but measure-rss uses release | R3 |
| T1,T3,T5,T6,T7,T8,T9 self | tests vs code | agree |

Ruling R1: T2 adds a pure `pub fn resolve(ctx:&egui::Context, scheme:Scheme)->&'static Theme`; `apply` = set(resolve) + style. Tests assert `resolve`, never the global, except one test guarded by a `static TEST_LOCK: Mutex<()>` in the ui tests file — why: parallel tests share the process-global theme — cost if wrong: a flaky test, easy to fix.
Ruling R2: T4 implementer may verify label colour through any existing harness (shape collection or a pure fn returning the label colour) — why: plan leaves method open — cost: weaker test, reviewer judges.
Ruling R3: `TWENTY2ND_SCHEME=light|dark|auto` read in all builds as an override until phase 3 Settings replaces it — why: T10 screenshots run release builds — cost: one undocumented env var for a while.

## Tasks
Task 1: dispatched base a023bfc implementer a49ced6ff3eeaaedb (sonnet)
Note: pre-existing flaky test launcher_tests::picking_a_tab_or_worktree_focuses_it (failed once in T1 full run, passed on rerun) — watch
Task 1: complete (commits a023bfc..f13aedd, review clean; minors: mid-grey contrast test, ANSI drift guard — deferred)
Task 2: dispatched base f13aedd implementer a70219fe3428555ef (opus; ~20-file migration)
Owner asked for more parallel subagents (2026-12-04). Tasks 5 and 6 run in parallel worktrees off f13aedd, merged into ui-refresh-p1 after Task 2.
Ruling R4: Task 5 `logos::texture(ctx, logo, px, dark: bool)` takes the dark flag instead of reading theme::t() — why: t() is Task 2's, not yet in its base — cost: callers pass t().dark, trivial.
Ruling R5: Task 6 puts the mark painter in new `crates/ui/src/status_mark.rs` as `status_mark(painter, center, kind: MarkKind, time: f64, theme: &Theme)` instead of paint.rs/t() — why: avoid merge conflict with Task 2's paint.rs migration and the missing t() — cost: one extra module; callers pass t().
Task 5: dispatched worktree ../22nd-ui-t5 branch ui-p1-t5 base f13aedd
Task 6: dispatched worktree ../22nd-ui-t6 branch ui-p1-t6 base f13aedd
Task 6: implementer DONE fe63f3a (branch ui-p1-t6); review dispatched
Task 6: review Approved (minors). Fix round 1 sent: repaint_after 50ms + named consts + 3 tests. Ruling: Running→Waiting unfocused leaving Done after wait clears is intended ('stopped running while nobody looked') — cost: an extra green dot, harmless.
Task 5: implementer DONE ff966fd (branch ui-p1-t5, resvg =0.50.0 build-dep); review dispatched
Task 5: review Approved (minors). Controller verified SVGs byte-identical, icons font test 7/7. Fix round 1 sent: resvg default-features=false, nearest px fallback + debug_assert, cache id tests.
Task 6: complete (commits f13aedd..6181a98 on ui-p1-t6, review clean after fix round 1; 2 naming nits parked). Merge into ui-refresh-p1 after Task 2.
Task 2: implementer DONE 3d51e9b (Codex 4 points addressed); review dispatched (opus)
Task 5: fix round 1 re-review Needs fixes (snap 40→32 tie bug, confirmed by Codex too). Ruling: drop debug_assert in snap (Codex #1 accepted) — why: owner-facing no-panic + boundaries testable in debug — cost: misuse not caught loudly, harmless. Fix round 2 sent.
Task 2: review Needs fixes (I1 ink_on fills, I2 Light palette text contrast, I3 tests not hermetic vs TWENTY2ND_SCHEME + minors). Ruling R6: every text colour ≥4.5 on {bg,pane,card,surface,selection} both themes; tune Light running→#166534, faint→#5f5f69, error darker if needed, Dark faint brightened minimally — why: spec contrast rule binds, spec lets builder tune — cost: Light greens darker than mockup. Codex T2 #2/#3 folded in; Codex #1 (gate dark) rejected. Fix round 1 sent.
Task 5: complete (commits f13aedd..86001bc on ui-p1-t5, review clean after 2 fix rounds; round-2 re-review done by controller on a 2-file 24-line diff: 24..=39 boundary, no debug_assert, boundary test). Merge after Task 2.
Parked for Task 7 (from Codex on T2): Δ0 label (badge.rs ~154, G5) on selected sidebar row is 1.83:1 in Dark — pre-existing; Task 7 must draw Δ0 in t().faint and test Δ text vs selection/hover row bg in both themes.
Task 2: complete (commits f13aedd..edc0422, review clean after fix round 1; Light disabled-ghost text = follow-up; Codex T2 #2 (error-colour confirm sentence 6.4:1) rejected: semantic colour text governed by R6 4.5)
Merged T5 (b4d6078) and T6 (cde490b) into ui-refresh-p1; full workspace tests 1187 passed; t5/t6 worktrees removed.
Task 3: dispatched in 22nd-ui base cde490b
Task 8: dispatched worktree ../22nd-ui-t8 branch ui-p1-t8 base cde490b
Codex on T6 (post-merge) — both CONFIRMED by controller:
 #1 detector (crates/agent/src/detector.rs:68-80) emits only Running/Waiting while an agent is present (Waiting = quiet), never "agent present + NoAgent"; Task 6's Done branch is unreachable in production, and quiet always shows Waiting.
 Ruling R7: PaneStatus from production signals — Waiting (yellow) iff attention (bell); Running iff state Running && !attention; quiet (state Waiting, no attention) after a Running period while unfocused → Done (green) until focused → Idle; quiet otherwise → Idle; no agent → None (agent exit after running unfocused → None, acceptable). Tests must use detector-real statuses (agent Some + Running/Waiting ± attention). Why: matches spec's working/waiting-on-you/done with the signals we have. Cost if wrong: an agent that asks without ringing the bell shows green Done instead of yellow — still flags "needs you".
 #2 status_mark Running schedules repaint even when clipped: only request repaint when the spinner rect intersects painter.clip_rect() (and painter is visible).
 Both fixes go FIRST in Task 7's dispatch (Task 3 is committing in the same worktree now; avoid concurrent commits).
Task 3: implementer DONE ba7bb2b (incl. Codex #3 inverse-under-selection fix); review dispatched
Task 6b (R7 + clip repaint fixes): dispatched in 22nd-ui (pane_status.rs, status_mark.rs only), parallel to T3 review and T8. Removed from Task 7 dispatch scope.
Codex on T3 #1 CONFIRMED (Light ansi[0] #18181b == light term_fg → default fg on SGR 40 invisible). Queue for Task 3 fix round: if remapped fg/bg contrast < 1.5 (or equal) and cell not hidden, draw fg as ink_on(bg); regression test default fg on ANSI black, both themes. Codex T3 #2/#3 = Task 6b scope.
Task 3: review Approved (minors: 3 hash lookups/cell/frame, truecolor==palette remapped doc, 256-cube passthrough limit, light ansi test vs term_bg + slots 0/7/8/15, unfocused cursor fg readability). Fix round 1 queued after 6b finishes (same worktree): Codex #1 SGR40 invisible + test vs term_bg + doc wording + unfocused cursor readability.
Task 8: implementer DONE 886eb07 (ui-p1-t8); review dispatched
Task 8: review Approved (Important: narrowing loop untested). Fix round 1 sent (extract+test narrowing, Ok-with-no-windows → dash bars, stale docs). Note for Task 9: provider_usage None for Disabled/no-report — popover must decide what to show for those (show provider row with grey '—' bars per spec).
Task 8: complete (commits cde490b..4603446 on ui-p1-t8, review clean after fix round 1; nits: attempt() recomputed once, synthetic widths in test). Merge after 6b finishes.
Task 6b: DONE 0a4a977; review dispatched. Merged T8 into ui-refresh-p1.
Task 6b: review Approved; fix round 1 sent (focused attention update clears Done; Codex #4 same).
Codex (post-T8 merge): #1 = Task 3 fix round (in flight). #2 CONFIRMED vs spec: Unknown/failed fetch must show dash, status bar hides — plan's last_ok fallback contradicted spec. Ruling R8: drop last_ok fallback; Unknown → pct None. #3 CONFIRMED: percent text coloured by level (spec 7). Task 8b dispatched (quota.rs, status_line.rs only, path-scoped commits). #4 = 6b fix round.
Three agents share 22nd-ui now with disjoint files and path-scoped commits (T3 fix: terminal_view/theme; 8b: quota/status_line; 6b: pane_status).
Codex round (5): #2 (remap contrast floor: <min(3, original) → ink_on) and #3 (find-match glyph over selection/cursor) CONFIRMED → added to T3 fix round. #5 = 6b fix round. #1 rejected: plan Review Focus 2 + ruling R8 — status bar hides on Unknown, popover shows dash. #4 (OSC 11 / colour-query replies still report Dark palette in Light) CONFIRMED but out of phase-1 scope (needs daemon/protocol: app must tell the session its palette) — PARKED for phase 4 Themes plan; known limit of Light in phase 1.
T3 fix round 1 8f07768 (items 1-4); A/B not included → fix round 2 sent. 6b fix 3850e56, 8b 0a53987 → combined re-review.
Task 8b: complete (0a53987, review clean). 6b round1 (3850e56) Approved; Codex then found was_running=!focused loses a run seen while focused when no unfocused Running tick arrives → 6b fix round 2 in flight. Note for Task 7: call StatusTracker::update every frame per session with current focus.
T3 round2 4f49527 (A,B). C,D (current-match marker over selection; secondary-match contrast floor) missed → round 3 sent. 6b round2 c26fecd (run remembered regardless of focus; one round-1 test renamed to _is_done per R7) → re-review together with T3 round 2/3.
Owner asked again for more parallel subagents. T4 and T7 run in parallel worktrees off c26fecd; T9 after T7.
Ruling R9: Task 4 does NOT touch crates/app/src/sidebar.rs; Task 7 applies the 13 px / dim-label sizing to the sidebar as part of its restyle — why: both would rewrite sidebar.rs → conflicts — cost: T4's sidebar label test moves to T7.
Task 4: dispatched ../22nd-ui-t4 branch ui-p1-t4 base c26fecd
Task 7: dispatched ../22nd-ui-t7 branch ui-p1-t7 base c26fecd
Task 6b: complete (0a4a977..c26fecd, review clean after 2 rounds).
Task 4: implementer DONE acf4128 (ui-p1-t4); find_bar rig 800x600→800x700 (merge watch vs T3 round 4 find_bar edits); review dispatched
Task 3 rounds 2-4 (4f49527, d15b317, 5f31196): combined review dispatched
Task 4: review Approved. Follow-ups PARKED: accounts_screen fixed sizes/row heights → phase 3 (Settings Accounts page rebuild); tabs.rs MIN_TAB_W vs 13 px → phase 2 (tab capsules rewrite). Fix round 1 sent (status_size 13, 10.5→cap token, launcher faint→dim, token comment alignment).
Task 3 rounds 2-4: review Approved (findings: Dark double-work per cell, unpinned find_bar test → round 5 sent; ink_on max ~4.1-4.3 on mid-luminance fills — accepted, floor rule is 3:1 for remapped terminal pairs; no selection+match paint-order render test — minor, parked).
Task 4: complete (c26fecd..e213341 on ui-p1-t4, review clean; fix round verified by controller on a 3-file diff). Merge after T3 round 5 (both touch find_bar.rs tests).
Task 3: complete (cde490b..c42cc1e incl. rounds 1-5; review clean; round 5 = Dark fast path + pinned find test, verified by controller on a 2-file diff).
Merged T4 into ui-refresh-p1; t4 worktree removed.
Codex on T4: #1 CONFIRMED — 5 sites still < 11 px (accounts_screen 516/517/561 at 10.0, accounts_view 338 and diff_view 657 at 10.5) → tiny fix agent dispatched. #2 rejected: sidebar captions are Task 7 scope under R9 (in flight).
== STOPPED by owner ("stop task"), 2026-12-04 ==
Sub-11px fix: ec3d767 on ui-refresh-p1 (5 sites → FONT_CAP_SIZE; app tests 487 ok, clippy macOS ok) — not yet re-reviewed / Windows clippy not run.
Task 7: implementer DONE 5a6852c on ui-p1-t7 (worktree ../22nd-ui-t7) — NOT reviewed, NOT merged. Concerns: shape audit relaxed inside sidebar (assert_sidebar_shapes); ⚙ opens Accounts screen as stand-in; gear_badge via quota::needs_attention (≥80%); tracker ignores app-window focus; MIN_W 200.
Remaining: review T7 → merge; Task 9 (popover); Task 10 (phase-1 check); final whole-branch review. Nothing pushed.
RESUMED 2026-12-05. Task 7 review dispatched (opus).
Sub-11px fix ec3d767: complete (controller verified 3-file diff; Windows clippy clean).
Task 9: dispatched in ../22nd-ui-t9 branch ui-p1-t9 = ec3d767 + merge of ui-p1-t7 (pre-review). T7 review fixes will be merged into t9 later.
T9 base merge conflict in draw.rs resolved: T7's draw.rs + UI = tokens::FONT_BODY_SIZE (T7 removed CAPS/caps_width/fit_caps_left now unused) → merge commit 1e2e8b8; clippy clean. Task 9 implementer dispatched (opus).
Task 7: review Needs fixes (I1: tracker focus misses window focus/CHANGES/Accounts-screen gap → use focused_session_now + viewport focus, update before early return). Fix round 1 sent incl. minors 2 (tighten sidebar audit) and 4 (idle dot at 0). Parked: white folder glyph 3.09-5.70 on hues (≥3:1 non-text, OK); MIN_W unenforced until phase 2 resizable sidebar.
Task 7: complete (c26fecd..62f28df, review clean after fix round 1). Merged into ui-refresh-p1 (27ca25d; draw.rs = T7 version + token UI); clippy clean; workspace 1232 passed. t7 worktree removed. T9 branch has 5a6852c only — merge main into it after T9 finishes.
Task 9: implementer DONE 401e314 (ui-p1-t9); review dispatched. Side fix: Esc on accounts dialog over workspace.
Merged ui-refresh-p1 (T7 fix) into ui-p1-t9; conflict in workspace_view resolved (keep popover_ui, drop old focused_session, use update_pane_statuses(ctx)); clippy clean; workspace 1245 passed.
Codex on T9 (queued for T9 fix round): #1 CONFIRMED popover/picker has no height cap/scroll (many accounts clip at 800x500) → cap to space above gear, scroll provider sections, keep header + Manage visible; #2 CONFIRMED vs spec ('Last refresh is the time of the last successful report') → refresh label from newest last_ok.fetched_at; bars keep using latest (dash on Unknown).
Task 9: review Needs fixes (I1 one Esc closes band+popover via shortcut-opened workspace dialog; I2 dialog tests cover unreachable state). Fix round 1 sent incl. Codex A (height cap + scroll) and B (refresh label from last_ok, per spec) + minor 4 (dim on surface contrast). Note: implementer works on top of baad3de.
Task 9: complete (1e2e8b8..253d97f, review clean after fix round 1; N1 dead-field claim refuted by forced non-test rebuild: no warnings). Merged into ui-refresh-p1 c7fdae2: clippy macOS+Windows clean, fmt clean, workspace 1248 passed. Codex T9 Tab-into-clipped-rows rejected (popover never takes keyboard focus; terminal focus-lock owns Tab). Next: Task 10.
Task 10 (controller): fmt/clippy macOS+Windows/tests 1248 green. measure-rss (release, 22nd repo, 3 terminals): 22nd 112.5 + daemon 7.7 = 120.2 MB ≤ 150; idle CPU 0.30%/0.10%; cold first shell 1365 ms, warm 300 ms. Screenshots dark (Auto) + light (TWENTY2ND_SCHEME=light): sidebar/footer/counts/popover per mockup; light terminal palette readable incl. 30;47, 0;40, reverse. Quota bars show "—" in this test env: Accounts screen reports Claude "no credentials" (keychain item exists, no prompt shown for the new ad-hoc build) and "codex error" — env/permission, same path as unchanged Accounts screen; verify on owner's install. Noted for phase 4: Light ANSI white (#52525b) makes 30;47 render light-on-dark-grey. Tabs/panes still old style (phase 2).
Task 10: complete. Next: final whole-branch review.
Codex (post-merge T9): #1 CONFIRMED Esc with expanded picker closes whole popover (quota_popover.rs:98-103) → first Esc folds picker; #2 CONFIRMED vs spec 6 ('or an account needs attention'): gear_badge should also light when a selected account is AccountStatus::SignedOut (accounts_panel.rs:810) → both into the final-review fix wave. #3 rejected (popover is an overlay; pane visible; same watched rule as notifications, consistent with earlier launcher ruling).
Final review: With fixes (I1 status vocab, I2 gear badge accounts, I3 paint cost + measure; minors). Ruling: all Important + Codex C1 + Minors 4-13 go in ONE fix wave (final-fix-brief.md); 5 (audit radii) included now since phase 2 needs it. Fix base c7fdae2.
Final fix wave: c7fdae2..5b5ae78 (1381a48 I1, 3da42c9 I2, c1f8920 C1, 61a7134 I3, 5b5ae78 minors); 1261 passed; CPU busy-terminal Light 12.3→8.0 focused. Scoped re-review dispatched.
Final fix wave re-review: all 15 fixed; residual minors only. Ruling: popover inner radii 4/6 stay whitelisted — spec Constraints approve Rex rounded language incl. 6–8 px rows — cost: if owner wants square inner plates, small restyle. Ruling: spinner-unfocused CPU saving left unmeasured — code path tested, idle CPU measured — cost: none expected.
FINAL REVIEW CLEAN. Branch ui-refresh-p1 head 5b5ae78.
