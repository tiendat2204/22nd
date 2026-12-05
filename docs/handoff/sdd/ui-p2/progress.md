# SDD ledger — plan: docs/superpowers/plans/2026-12-05-ui-refresh-p2.md
Spec: docs/superpowers/specs/2026-12-04-ui-refresh-design.md (sections 4, 5). Phase-1 rulings R1–R9 bind (docs/handoff/sdd/ui-p1/progress.md).
Integration branch ui-refresh-p2 at ../22nd-p2, base f37c7cf. Owner approved plan 2026-12-05 ("tiếp tục").

## Pre-flight scan
| Pair / task | Shared | Finding |
|---|---|---|
| T1→T3,T5 | display_title | consistent |
| T2→T5,T6 | Command::ZoomPane/ToggleSidebar, sidebar_hidden, frame_layout(..,sidebar_hidden) | consistent |
| T2 vs T4 | crates/app/src/panes.rs (zoom vs split_rect gap), workspace_view.rs | conflict risk (R10) |
| T3→T5 | Program enum, icon helper | consistent |
| T3 vs T6 | first group bar left slot | plan: T6 owns, T3 adds `leading: f32` |
| T4→T5 | pane header height/padding tokens | consistent |
| each task self | tests vs code | agree |
Ruling R10: T2 implements zoom as a Tab-level layout override (new method, don't touch split_rect); T4 owns split_rect/DIVIDER gap changes — why: both edit panes.rs — cost: a small merge conflict at most.
Batch A dispatched: T1 ../22nd-p2-t1, T2 ../22nd-p2-t2, T4 ../22nd-p2-t4 (all base f37c7cf).

## Tasks
Task 1: complete (f37c7cf..9556b83, controller-reviewed 72-line single-file diff: matches brief, 4 tests). Merged into ui-refresh-p2.
Codex on T1 CONFIRMED (only first glyph stripped; plan says glyphs plural) → controller fix 13fe4e0 (loop + table cases '✻ ⠋ Editing', '● *foo'); tabs tests 15 ok, clippy clean.
Task 2: implementer DONE 4ca4aa6 (flag in LayoutFile.sidebar_hidden via WorkspaceView::sidebar_hidden()); review dispatched
Task 2: review Approved (minors: split-while-zoomed refusal, weak exit-test assertion, stale reveal). Fix round 1 sent for those three; Windows toggle placement → Task 6.
Task 2: complete (f37c7cf..201f9d7, review clean after fix round 1 verified by controller). Merged into ui-refresh-p2 (7b3f2b0); app tests 544 ok. Batch B: T3 ../22nd-p2-t3, T6 ../22nd-p2-t6 dispatched (base 7b3f2b0), parallel to T4.
Task 4: implementer DONE c1bb626 (ui-p2-t4); review dispatched. Merge note: assert_frame_shapes needs frame_layout sidebar_hidden arg after T2.
Task 4: review Approved (minors: empty states not rounded, drag dead zone in gap, MIN_GROUP ignores gap, ANSI black on lighter pane in Dark noted). Fix round 1 sent for the first three.
== STOPPED by owner ("stoptask"), 2026-12-05 ==
Merged into ui-refresh-p2: T1 (+13fe4e0 glyph-loop fix), T2 (+fix round). Not pushed.
T4: c1bb626 + fix round 9cb6d75 on ui-p2-t4 — review Approved, fix-round re-review was stopped mid-way; Codex flagged a possible panic: group_view.rs ~149 `x.clamp(bar.min.x, bar.max.x - MARK_W)` panics when a target bar is narrower than MARK_W (gap targeting can pick a tiny bar) → fix: cap marker width at bar width / skip for zero-width bars, before merging T4. Merge also needs frame_layout(.., sidebar_hidden) reconciliation in assert_frame_shapes.
T3 (tab capsules, ../22nd-p2-t3) and T6 (sidebar toggle, ../22nd-p2-t6): implementers stopped mid-work, uncommitted WIP in their worktrees — unreviewed; resume or redo.
Remaining: T4 fix + merge, T3, T6, T5, T7, final review.
== RESUMED 2026-12-05 ==
Task 4: clamp panic fixed ea26510 (mark width = min(MARK_W, bar width); test for 0/1 px bars, reproduced panic first). Merged into ui-refresh-p2 (conflicts: assert_frame_shapes → frame_layout(.., false) once; dividers keep T2 zoom skip + T4 no paint). Workspace tests 1288 ok, clippy + fmt clean. Not pushed.
Remaining: T3, T6 (WIP in worktrees, base 7b3f2b0 — pre-T4, rebase/merge needed), T5, T7, final review.
Batch B resumed: T3, T6 worktrees fast-forwarded to 8638684, WIP reapplied (T6 audit conflict resolved: pane || toggle). BASE for both = 8638684.
Ruling R11: T3 and T6 run in parallel in separate worktrees (plan "Parallel batches" B; owner asked for parallel subagents) — why: disjoint main regions — cost: tabs.rs `leading` hunk conflict at merge, T3's version wins.
Ruling R12: implementers finish the existing WIP rather than redo — why: T3 WIP ~750 lines, builds — cost: implementer must audit WIP against brief.
Merge order: T3 → T6 → T5 → T7.
Task 6: implementer DONE d21dbe8 (fixed 2 WIP bugs: hidden-sidebar bar under traffic lights, audit hidden layout); review dispatched
Task 6: review Approved (minors: title_cell tooltip hardcodes Platform::Mac; Windows toggle slot geometry rebuilt in 3 places (toggle_slot cfg(test), workspace_view ~643, group_tests toggle_center); vague doc; hidden_sidebar test hardcodes 36.0; drop onto Windows toggle slot counts as bar; no hover-plate audit test) → final review triage.
Task 6: complete (8638684..d21dbe8, review clean). Merged into ui-refresh-p2 before T3.
Ruling R13: merge order T6 → T3 (was T3 → T6) and T5 starts now in ../22nd-p2-t5 (branch from integration with T6) in parallel with T3 — why: owner asked for more parallelism; T5 only needs T3's Program enum + icon helper — cost: T5 uses a temporary local icon fn, swapped to T3's helper at merge; tabs.rs `leading` + TabInfo conflicts at T3 merge.
Task 3: implementer DONE_WITH_CONCERNS cf998bd (icon follows focused session; 13px mono not Inter; Codex tint 14%; audit finds bars by height); review dispatched
Task 3: review Approved (minors: audit finds bars by clip height 30-36 not position; drag_reorder test weak final assert; program_tint magic alphas, Codex 0.14 vs ~0.2; contrast test omits status marks on card/surface + glyph on tint; launcher tab_icon now follows focused session — owner flag). Concern (b) mono font OK per spec line 66.
Task 3: complete (8638684..cf998bd, review clean).
Task 3 merged into ui-refresh-p2 (08e0239) + merge fix: duplicate `TabBarOptions.leading` field/initializer and double leading offset in tabs::show (T6's shift on top of T3's after_leading) removed. Workspace 1303 ok; clippy Mac/non-test/Windows + fmt clean.
FLAKE: launcher_tests::picking_a_tab_or_worktree_focuses_it failed 1 of ~7 full light runs (0/12 isolated) — load/timing; → final review triage (check whether T3 title/TabInfo source change exposed it).
Task 5: implementer DONE 3320147 (concerns: own run_since tracker vs SessionDetail.fg_started_unix; out-of-scope deletions controls.rs StopPane, status_line.rs test line; audit 26x26 r6 plates in header rows; status text drops <96px; exited N gone). Launcher flake also seen on pre-T3 base (typing_filters_...) → launcher flakes pre-existing. Review dispatched.
Task 5: review Approved (minors: run_since = first-seen in this process, wrong age after restart — fg_started_unix exists; status width growth can flip a button at thresholds; `exited N` cue dropped from header — confirm elsewhere; group_tests texts helpers read sections[0] only) → final review triage.
Task 5: complete (476c798..3320147, review clean).
Task 5 merged into ui-refresh-p2: conflict = T3's tab_info test next to T5-deleted header tests (kept T3's); paint_header_icon now takes tabs::Program (Program::of); header_shows_icon_title_status_and_buttons filtered to the header (capsule shows same title). App 574 ok dark+light, clippy + fmt clean.
FLAKE (pre-existing, launcher_tests): typing_filters_tabs_worktrees_and_commands_across_worktrees and picking_a_tab_or_worktree_focuses_it fail only under full-workspace parallel load (0 fails in 6 launcher-only + 5 app-only runs). → Task 7 / final review.
Remaining: T7, final review.
Cleanup (owner asked, disk 1.1 GB free): removed worktrees+branches ui-p2-t3/t4/t5/t6 (all ancestors of ui-refresh-p2) → 20 GB free. Their review-*.diff packages went with them (regenerable).
Task 7: complete (no commits; checks clean except known launcher flake; idle RSS 120.0 MB vs 120.2, idle CPU 0.40/0.10 vs 0.30/0.10; busy CPU ~5-7% indicative only, load 500-950%; mockup diffs listed in task-7-report.md: hatched empty tab row, top-right split icons+chord text vs eye/command icons, idle grey dot only in header, pale 20% icon tints in Light).
Owner 2026-12-05: fix all four Task-7 mockup differences "Rex style" → owner-rex-brief.md. Folded into the single final-review fix wave.
Ruling R14: eye button → Command::ToggleChanges with accent dot when Δ>0; ⌘ → OpenLauncher — why: Rex/mockup show eye+⌘, 22nd has no "attention" command and the diff view is the closest "look at it" action — cost: if owner meant eye = jump to waiting session, a new command later.
Ruling R15: group split plates + chord text leave the bars (launcher/shortcuts keep them); non-sole groups keep an icon-only close button — why: mockup shows only eye+⌘; groups must stay closable by mouse — cost: split-group less discoverable by mouse.
Ruling R16: solid program plates use t() colours with ink_on glyph (Rex style), header icon unchanged — why: Rex capsules are solid colour plates — cost: palette tweak if owner wants mockup's dark plates.
FINAL REVIEW (f37c7cf..06c9372): With fixes. Important: I1 run age first-seen (use fg_started_unix), I2 Light inactive dim 3.86:1 < 4.5. Minors 3-11 (exited zoom, one-pane maximize, header cmds mid-loop, duplicate logo painter, status width flip, Windows toggle under Changes, tooltip hints, audit hidden frames, flake cause → sent to flake agent).
Ruling R17: Light inactive dim 0.62 (Dark 0.55) — why: binding Global Constraint R6 (4.5:1) beats spec §5's 55 % — cost: Light inactive panes slightly less dimmed than spec.
Ruling R18: one fix wave = all final-review findings 1-10 + cheap deferred (T6 36.0, toggle slot helper) + owner Rex brief; deferred-list items the reviewer marked "can stay deferred" stay deferred — why: single wave rule — cost: none.
Fix wave dispatched in ../22nd-p2 (base 06c9372): fix-wave-brief.md.
Flake fix: 7405143 on ui-p2-flake (Harness::no_refresh_in_flight before direct view.infos edits; root cause = in-flight sessions_poll overwrites edit, confirmed: 5/40 fail under 14 burners before, 0/60 after). Controller-reviewed 12-line test-only diff: correct. Workspace 7/8 clean; other pre-existing load flakes seen: term tests/session.rs:49 (dim_flag, combining_marks_kept timeout), delete_band_focuses_cancel, accounts_screen_tests::outside_click_closes_popover → deferred list. Merge after the fix wave commits (same files).
Fix wave: b66600f 3439801 f214ac3 2c30412 (1321 ok). Flake fix merged e79f237 (1321 ok, clippy+fmt clean). Removed ../22nd-p2-flake + branch. Re-review + screenshot agent dispatched.
Fix wave re-review: all A1-A11, B1-B4 ADDRESSED, no new Critical/Important. Minors: eye hidden while CHANGES covers the bar (Esc/BACK still close); reviewer's rustfmt-on-file note refuted — cargo fmt --all --check clean on e79f237. FINAL REVIEW CLEAN pending owner screenshot check.
== MERGED into main (owner chose option 1, 2026-12-05).
