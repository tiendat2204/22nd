# SDD ledger — plan: docs/superpowers/plans/2026-12-05-ui-refresh-p4.md
Spec: docs/superpowers/specs/2026-12-04-ui-refresh-design.md (§1, §8 Themes/General, §9–11, Phasing 4). Consumes phase-3 names (p3 plan "Contract refinements" + this plan's list). Integration branch: ui-refresh-p3 (ruling R2 in the p3 ledger). Owner approved 2026-12-05; objc2 approved (p3 ledger R4).

## Pre-flight scan
| Pair / task | Shared | Finding |
|---|---|---|
| T1↔T2 | crates/ui/src/lib.rs mod lines | trivial; merge 1 → 2 |
| T1→T3 | builtins(), ThemeDef, Theme.inactive_dim, derivation fn | consistent |
| T2→T3,T4 | parsers in theme_import | consistent |
| T5→T6 | UpdateChecker core | consistent |
| T8→T9 | spike PASS/FAIL per platform | T9 conditional |
| T3,T6,T7,T9 | settings.rs additive fields, main.rs, workspace_view.rs, general.rs (6 top, 7 after), interface.rs (4, 9) | conflict risk, additive; merge 3 → 6 → 7, 4 → 9 |
| B tasks vs phase 3 | need phase-3 names on ui-refresh-p3 | B starts after phase 3 complete (p3 ledger R2) |
| each task self | tests vs code | agree on read |
Batch A (T1, T2, T5, T8) shares worktree slots with phase-3 batch A (p3 ledger R3).

## Tasks
Batch A part 1 dispatched (BASE 43b901e): T1 ../22nd-p4-t1 (opus), T5 ../22nd-p4-t5 (sonnet). T2, T8 queued for free slots (p3 ledger R3).
Task 5: implementer DONE 257c5e3 (no separate RED; ProxyEnv::vars() added in usage/claude.rs; allow(dead_code) until T6); review dispatched
Task 5: review Approved; spec ❌ only for undeclared ProxyEnv::vars() in usage/claude.rs.
Ruling R5: accept ProxyEnv::vars() — why: proxy names are private and CurlSource must forward them; 4-line accessor — cost: none. Minors → final triage: CurlSource::get untested (fake curl script), duplicates ClaudeFetcher spawn/cap without wall-clock backstop, redundant status recheck, restore ignores stored channel (doc), spawn-fail no wake, lenient parse_tag, module-wide allow(dead_code) to remove in T6.
Task 5: complete (43b901e..257c5e3, review clean). Merging early (independent of T1/T2).
Task 8 dispatched in ../22nd-p4-t8 (slot reused from T5), BASE a5d8516
Task 1: implementer DONE 584bd90 (light-theme hover/pressed derivation toward black 15/30 % (brief value gave Paper hover 4.11:1); Mist ANSI yellow #a16207 (brief #ca8a04 2.68:1); extra tests; new load flake exited_zoomed_session_clears_zoom 15 s timeout); review dispatched.
Task 1: review Approved; deviations (a) light hover/pressed toward black, (b) Mist yellow #a16207 accepted by reviewer (R6).
Ruling R6: plan-mandated test builtins_need_no_correction is near-vacuous (derive already corrects) → final wave strengthens it to assert built-in fg/dim/faint/status equal their uncorrected derivation — why: reviewer flagged plan-level gap — cost: one test.
Minors → final triage: hard-coded 55/62 duplicates dark()/light().inactive_dim; inactive_dim test only checks floor; correct() omits hatch_base/secondary_hover/pressed backgrounds (imports); apply_with test leaks theme on failure.
Task 1: complete (43b901e..584bd90, review clean).
P4 Task 2 held: disk 7.9 GB with 3 builders running; dispatch in ../22nd-p4-t1 slot when one finishes.
Task 2 dispatched in ../22nd-p4-t2 (slot from T1), BASE c20cbac
Task 2: implementer DONE 8043164 (iTerm dup key first-wins vs Ghostty last-wins; to_ghostty strips newlines in name); review dispatched
Task 2: review Approved (minors → final triage: iTerm duplicate keys first-wins (make last-wins like Ghostty/plistlib); sub-parsers skip MAX_BYTES (doc); malformed_input_never_panics asserts nothing; CRLF multi-line, duplicate-key, Ansi 16, malformed-plain-no-Dark-fallback tests missing; empty-name round trip; Calibrated/P3 treated as sRGB per brief).
Task 2: complete (c20cbac..8043164, review clean).
Task 8: implementer DONE deb06f3 — macOS PASS (RAM +0.8 MB; pane pixels identical; CPU/GPU measured under load → re-measure in T10), Windows FAIL until owner runs spikes/glass/README.md. Carry-overs for T9: raise Metal layer above blur view once; two-frame toggle sequencing; Windows DirectComposition swapchain (untested; --glow fallback). Extra file flash_probe.swift.
Ruling R7: P3 (no flash/lag) judged against the Classic baseline — resize lag 1–3 frames exists equally in Classic, Glass doesn't add it — cost: if owner wants literal zero-lag, Glass fails on macOS too.
Task 8 review dispatched.
P4 Task 3 dispatched ../22nd-p4-t3 BASE cf7959a (phase-3 names present; T7 pending doesn't affect it).
Task 8: review Approved. Rulings: R8 objc2/raw-window-handle direct deps in the spike crate covered by owner's objc2 approval (p3 ledger R4) and already in the lock; R9 Windows 10 → Classic (spec P6), not Acrylic — for T9. Controller checked app eframe features unchanged after spike joins workspace (no glow).
T9 carry-overs: re-raise Metal layer on surface recreate; light-scheme appearance (NSVisualEffect follows system appearance — set appearance per scheme / per-scheme tint); real Retina 2× check in T10; README branch name stale; flash probe ~43 fps limit.
Task 8: complete (a5d8516..deb06f3, review clean). Merged.
Task 3: implementer DONE_WITH_CONCERNS 881d61b (unknown theme id kept as written, resolves to 22nd Dark/Light at runtime; store write failure on import returns Ok (no I/O variant) — logged; allow(dead_code) until T4; contrast cache keyed by theme address). Review dispatched.
Task 6 dispatched in new worktree ../22nd-p4-t6 BASE 20a5076.
Task 3: review Approved. Carried into T4: Imported.stored: bool (warn on store failure); log file names with {:?}; Windows reserved names (con/aux/nul/com1…) → prefix; non-ASCII names collapsing to one slug → short hash suffix. Deferred minors: bidi/zero-width in names; create_new for temp + stale .tmp cleanup + dir fsync; load_all TOCTOU (O_NOFOLLOW); duplicate slugs order; allow→expect; ContrastCache lift(&'static Theme); missing tests (symlink skip, failed-write no temp, Auto pair member).
Task 3: complete (cf7959a..881d61b, review clean).
P4 T3 merged f752cb9; workspace 1462 ok + known flake delete_band_focuses_cancel.
P4 Task 4 dispatched ../22nd-p4-t4 BASE f752cb9.
P4 Task 7 dispatched ../22nd-p4-t7 BASE ec392e4.
Task 6: implementer DONE c775b92 (restore_for(last, channel); allow(dead_code) removed; spawn-failure wake; base predates P3-T7 needs_attention(usage, warn_pct) — merge fix needed; channel change mid-check ignored; RED compile-only). Review dispatched.
Task 6: review Approved (minors → final triage: channel change mid-check shows old channel's result until Check now; failed re-check hides a known Available update (badge drops); spawn-failure repaint untested; gear badge test weak).
Task 6: complete (20a5076..c775b92, review clean).
P4 T6 merged (conflicts: settings.rs theme+update field blocks kept both; gear_badge = needs_attention(quota, warn) || accounts || updates). Workspace 1501/0, light 738, 3 clippy + fmt clean.
Task 7: implementer DONE b0425b7 (objc2* default-features=false to avoid new lock packages; first-frame redundant apply; IconSync::started_with unused; icon_section at top of general.rs; Terminal >_ glyph lopsided; Dock path untested, Windows clippy-only). Review dispatched.
Task 7: review Approved (minors → final triage: delete or wire IconSync::started_with; Auto assumes dark at start (brief Night icon on light); release_stale per-frame + late free; 1.55 s sleep test; Terminal >_ glyph lopsided — owner design check; settings.rs field adjacency).
Task 7: complete (ec392e4..b0425b7, review clean).
P4 T7 merged (general.rs: imports union, LABELS update card → App icon → Startup, both fn blocks; settings.rs field blocks kept). Workspace 1509/0, light 746, 3 clippy + fmt clean.
Task 4: implementer DONE f473644 (native pickers osascript / PowerShell untried by hand; Tint row in first Interface card per brief (where T9 Glass goes); non-ASCII slug 6-char hash; picked file imported next time Themes page draws if Settings closed; import doesn't select). Review dispatched.
Task 4: review Approved (minors → final triage: per-frame imported() clone+sort in list(); no "dialog open" feedback on Import…; picked file waits for next Themes draw; spawn failure only to stderr; no wrap test with many imports; radii 3/4 unverified against whitelist). Owner hand checks: osascript / PowerShell dialogs.
Task 4: complete (f752cb9..f473644, review clean).
P4 T4 merged (conflicts: PageCx updates+themes, Fx fixture, rows.rs section sub (P3-T7) + section mark (T4) combined). Workspace 1527/0, light 764, 3 clippy + fmt clean.
P4 Task 9 (Glass, macOS only) dispatched ../22nd-p4-t9 BASE cfd6e0c.
Task 9: implementer DONE_WITH_CONCERNS d88c5b4 (chrome_bg: sidebar/title/tab bars made translucent — outside brief files; window_fill stays opaque (popups); set_glass_tint + Prefs.tint_with_theme; one blur-only frame possible after surface loss; no RAM/CPU taken; toggle not hand-tried). Review dispatched.
Task 9: review Needs fixes — Important: R6 contrast under Glass unverified (faint est. 4.2:1 over white desktop at alpha 140; tint-off alpha 0 uncontrolled).
Ruling R10: Glass tint alpha chosen per measurement so faint ≥ 4.5:1 over white and black backdrops for every built-in; tint-off keeps 22nd Dark/Light bg tint at the safe alpha (not 0) — why: R6 is a binding global constraint, brief's 140/0 was a guess — cost: Glass slightly less see-through.
Fix round 1/5 sent (+ minor: record SURFACES_RECREATED in apply). Deferred: macOS Classic always transparent window (T10 must measure Classic idle CPU/GPU on macOS); classic_frame_unchanged not a golden check; content-view pointer compare.
Task 9: fix round 1/5 (2 addressed, 0 open — Glass contrast: per-theme alpha ≥140 for 4.65:1 over measured materials, tint-off never 0 (22nd Dark 168); surfaces recorded in apply; commits d88c5b4..6bf9a59). Owner check: Light-system material (measured with Aqua forced on Dark system).
Task 9: complete (cfd6e0c..6bf9a59, review clean after round 1).
P4 T9 merged 0a938bb (workspace 1539/0, light 773, 3 clippy + fmt clean). Task 10 dispatched ../22nd-p4-t10 BASE 0a938bb.
FINAL whole-branch review dispatched on 43b901e..0a938bb (both plans), parallel to P4 T10 (read-only).
Final review A: With fixes (A1 unreadable settings.json overwritten; A2 Esc on dropdown closes Settings; minors A3–A10). List in final-fix-list.md.
Final review B: With fixes (B1 R7 Windows hidden-bars toggle missing; B2 launcher anchor in Below/Left/Right; minors B3–B6). Appended to final-fix-list.md.
Final review C: With fixes (C1 glass spike build path broken → Windows Glass can never be enabled; C2–C7 minors; R11 named colours basic set). Appended. Fix wave waits for P4 T10 (measuring) to finish.
Task 10: DONE_WITH_CONCERNS fix 6a97858 (App icon tile height for Auto caption). Release, quiet: Classic RSS 125.1–125.6 MB (phase 3 120.1; +5 MB unexplained, <150), idle 0.2–0.3/0.1–0.2 %, app GPU 0.04 %, WindowServer 1.5 %; Glass +0.3–1.1 MB, CPU noise, WS GPU +0.2 pp → passes. Hand checks pass: theme import dialog, Glass toggle, Check now (1 request), once-a-day, offline text, Glass Light readable on white/black/red. Unverified: Retina 2×, Dock icon change. Owner design: Glass Light barely tints over white; first launch checks GitHub.
Task 10: complete. Phase 4 implementation complete.
Final fix wave dispatched in ../22nd-p34-fixw (branch ui-p34-fixw, base 5064126) with final-fix-list.md.
Final fix wave: DONE_WITH_CONCERNS 5064126..64a94d5 (9 commits). C7 premise false: all 7 derived built-ins need correction (26 text colours move) → test pins which move. T1: no regression (phase-3 merge also ~125.5 MB; +5 MB was vs older baseline). B3 lock covers Harness frames only. Scoped re-review dispatched.
Final fix wave re-review: all A1–A10, B1–B6, C1–C7, R11, T1 ADDRESSED; no new Critical/Important.
Parked residual minors (ruling R12: no second fix wave per process; owner sees them): B4 divider clamp — with Left/Right tabs split areas narrower than 2×min_w (~626 px) get no clamp (fix: clamp to min(min_w, extent/2)); TEXT_SIZE_LOCK covers Harness frames only (flake risk); NotYet glass retry may show blur-only up to ~0.5 s before failing closed; "No results" shown twice (list + body); data path cut at the end not the left; README sentence break / stale Cargo.toml comment; PageCx.data_root empty fallback (pre-existing); B3 test last assert weak.
Owner decision: C7 — built-in derived themes have 26 text colours auto-corrected for contrast (pinned by test); retune seeds vs accept.
== MERGED into main (owner chose 1.a, 2026-12-06).
