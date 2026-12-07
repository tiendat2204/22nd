# SDD ledger — plan: docs/superpowers/plans/2026-12-06-gpui-p1-core.md
Spec: docs/superpowers/specs/2026-12-06-gpui-port-design.md (decisions 1–11). Integration branch gpui-port at ../22nd-gp from main. Owner approved design ("agree") and said "continue"/"chia subagent làm cho nhanh".
## Pre-flight
Batches per plan: 1 C1 → 2 C2,C4,C5 → 3 C3,C10 → 4 C6,C8,C9a,C9b,C9c → 5 C7,C11 → 6 C12a → 7 C12b. workspace_view.rs import/conversion edits only until C12. Spike S5: egui+gpui can't share a build → core/design standalone check (scripts/check-standalone.sh) on every task. Max 3–4 building agents (disk ~20 GB; gpui spikes share their own target).
## Tasks
C1 dispatched ../22nd-gp-c1 BASE da8b553
C1: implementer DONE aa77151 (tempfile optional under test-util feature; null_device copied into core; ToEgui/ToCore allow(dead_code) until used; NOTHING rect excluded from one sample (egui NaN panic)). Review dispatched. Main now 780e6c8 (codex fixes) — merge main into gpui-port before batch 2.
C1: review Approved (minors → phase-1 final triage: egui_adapt NaN/NOTHING coverage via to_bits; check-standalone.sh `|| true` fails open on cargo tree errors (fix soon — gate reliability); jobs_wake_once test doesn't pin "once"; settle loop unconditional assert).
C1: complete (da8b553..aa77151, review clean).
CODEX (main, kill/rollback): #1 rollback trimmed >32 MiB rejected (accepted trade-off), #2 post-reap descendants rejected (misses only, safety first), #3 pgid reuse within 50 ms poll rejected (pre-existing standard, ~100k forks needed).
Batch 2: C2 ../22nd-gp-c2, C4 ../22nd-gp-c4, C5 ../22nd-gp-c5 dispatched, BASE 48a09e1.
C4: implementer DONE 8cfa1f4 (DaemonGate failure_message/failure_kind accessors; gate/link cfg(unix)). Review dispatched.
C4: review Approved (minors → final triage: waker built per gate frame; anyhow unused on Windows (cfg(unix) dep); allow(unused_imports) glob re-exports transitional; no tests for accessors/gate_ui).
C4: complete (48a09e1..8cfa1f4, review clean).
C4 merged b57c29c (1597 ok, clippy Mac/Win, standalone ok). C5: implementer DONE 71c420d (22 shortcut + 24 translation tests moved 1:1; +6 new; Key::ALL added; rest of terminal_view input tests stay in app (drive egui widget)). Review dispatched.
C5: review Approved (minors → final triage: shortcuts::Chord glob type vs egui wrapper return mismatch (local type alias); fragile Key::Clear discriminant assert; ImeEvent::Other doc wording; per-frame string clones). Known quirks carried (Option+arrow = plain arrow; dead key + arrow leak) → follow-up after parity.
C5: complete (48a09e1..71c420d, review clean).
C5 merged eea762d (1603 ok, light 730, 3 clippy, standalone ok). C2: implementer DONE 4af7b5d (colour snapshot on base) + c25dde4; 9 new tests; icons tests partly stay in ui; small edits in theme_store.rs, settings_window/themes.rs, visual_check.rs, terminal_view.rs tests. Review dispatched.
C9c dispatched ../22nd-gp-c9c BASE eea762d (needs only C1). Removed merged c5 worktree.
C2: review Approved (minors → final triage: snapshot omits untinted variants + glass_alpha per theme; apply_with/resolve_with Mutex+HashMap per frame via egui_of; stale comments make-icon.swift / theme_store.rs; RED skipped (fixture committed first); test leaves "mirror-test" registered).
C2: complete (48a09e1..c25dde4, review clean).
Batch 2 done (C1,C2,C4,C5) → d7b98cf. C3 dispatched ../22nd-gp-c3; G1 (phase 2) dispatched ../22nd-gp-g1; C10 queued for C9c's slot (disk).
C9c: implementer DONE c15d9b0 (no report file — controller wrote it from the summary; RED skipped). Review dispatched.
C9c: review Approved (minors → final triage + note for gpui G8: DiffState metrics default 0 until set_metrics — make constructor args; Files/Doc expose JobHandle; is_ready_for_test feature gating).
C9c: complete (eea762d..c15d9b0, review clean).
C3: implementer DONE 72c106a (fixtures captured on unmodified main; Pos2::ZERO added; split_rect pub; update_check::fake pub under test-util). Review dispatched.
C3: review Approved (minors → final triage: layout fixture has no zoomed pane (Tab::zoomed is serde(skip) — note it); report test numbers loose (static 733→609); tab_rects test helper; group_view.rs untouched).
C3: complete (c8d378d..72c106a, review clean).
C3 merged a89a07b (lib.rs models+prefs). Workspace 1621/0, light 604, 3 clippy, fmt, standalone ok.
C6 dispatched ../22nd-gp-c6 BASE a89a07b.
C10: implementer DONE 0dc23ef (60 tests moved; 4 quota tests stay until C9a; AddDialog/RemoveDialog pub; panel drawing fns in accounts_panel.rs; core depends on design; edited status_line.rs + 1 line launcher.rs). Review dispatched.
C10: review Approved. Minors → final triage: AddDialog/RemoveDialog pub mutable fields (validation still enforced; tighten to accessors); row_ui unused param + make helpers private; free fns not in accounts_ui namespace (accepted deviation; real path accounts_panel::*); test not test-first; cfg(unix) panel helpers.
CARRY to C9a: NotifyChip/StatusAction now live in core::notify (status_line re-exports) — don't re-add; move status_line::clock_of/cell + 3–4 quota tests (unknown_after_success_is_dash depends on usage_items) into core.
CARRY to C8: PickerRow::detail_color is Rgba now (launcher.rs ~722 uses c32) — keep conversion or take Rgba.
C10: complete (f342a4a..0dc23ef, review clean).
C10 merged 5732a78 (Cargo.toml/lib.rs additive). Workspace 1621 ok + 1 one-off (ui icons subset_font_holds_exactly_the_icons; 5/5 on rerun — new flake to watch). light 544, 3 clippy, fmt, standalone ok.
Batch 3 done. C9a dispatched ../22nd-gp-c9a BASE 5732a78 (with C10 carry). C8, C9b queued (disk).
C6: implementer DONE 06e9540 (TerminalView derefs to TerminalState; pub fields; Pos2::new; RunStyle pub). CARRY to phase-2 G2: bg-run merging, cursor shape/colour, per-row selection + find marks, blink clock, preedit drawing still in the egui renderer; italic ignored. Review dispatched.
C6: review Approved (minors → final triage: TerminalView Deref to TerminalState (prefer delegates when C7 touches it); two set_pane (Color32 vs Rgba) — rename egui one; TerminalState::session undocumented; RunStyle/Marks public API noted; Pos2::new duplicates pos2).
C6: complete (a89a07b..06e9540, review clean).
C6 merged 6ce4ae2. C8 dispatched ../22nd-gp-c8 (with C10 carry: PickerRow::detail_color is Rgba).
C8 HELD: disk 7 GB; dispatch after C9a.
C9a: implementer DONE be0ac54 (BadgeKind/badge_text → design::status; fit_width_by core helper; SideRegions generic; C10 quota carry done). Review dispatched.
C9a: review Approved (minors → final triage + G4/G6 notes: fit_width_matches_painter can't diverge (add Strong/Mono case); PainterMeasure SideHead/Body untested — gpui G4 check side_title face for WORKTREES; Measure has one consumer).
C9a: complete (5732a78..be0ac54, review clean).
C9a merged d43c6d8 (Cargo.lock regenerated). Workspace 1625 ok; doctest "unresolved BadgeKind" + popover failure were phantom (shared ../22nd/target raced with G1's build of another branch) — passed after touch. Ruling R2: on the shared main target, touch crates/core + crates/design before every check; cost: slower incremental rebuilds.
C8 (../22nd-gp-c8) and C9b (../22nd-gp-c9b) dispatched, BASE d43c6d8.
C8: DONE e717020 (core API widened: sub_row/select/close_sub/set_sub_selected/rank/accept/pick_sub/open_sub; flake delete_band_focuses_cancel once). Own target deleted (disk 7.3 GB). Review dispatched.
C7 dispatched (../22nd-gp-c7, base 1cad061, shared target).
C8 review Approved (minors: doc fixed by controller; twin test names/report counts; G7 notes: rank after set_query, set_rects clumsy, select unbounded until rank). Merged 9197a86; app-gpui Cargo.lock refreshed 56da27b. Worktree removed.
C11 dispatched (../22nd-gp-c11, base 56da27b, shared target).
C9b: DONE 7ee4e46 (TabBarRects two fields under existing ids; workspace_view adapter + draw.rs re-export edit outside list; CapsuleLayout/FrameLayout generic rects). Own target deleted. Review dispatched.
C9b review Approved (minors: TabBarRects two entries may pair stale new_plate — carry to C12b/G5: replace whole per-group TabBarRects each frame, new_plate None when no plate; CapsuleLayoutExt cosmetic; API narrowed to cfg(test)). Merged 98b2089. Worktree removed.
C7: DONE 22f88a1 (API widened: query/case_sensitive/visible_only/platform/field_gained_focus/found_nothing/navigate; same-frame lost leaves retry NaN — pre-existing). Review dispatched.
C11: DONE b6250c2 (glass failure latch thread-local under test/test-util; DaemonRow color asserts via c32; IconSync wrapper; workspace run reported 1507 tests — verify). Review dispatched.
C7 review Approved (minors: doc dup + screenshots doc fixed by controller f1844b1; visible_only_mut can desync fingerprint — drop or test-only at G7). Merged bfedf3c. Gate after C8+C9b: 1670 passed 0 failed (earlier 1598 = shared-target race with C7/C11 builds).
C11 review Approved (minors: report counts wrong — app 469→466, core +13; test-util latch only via dev-deps, harmless). Merged 77ee15f.
Gate on 77ee15f (C7+C11): 1670 passed (1 Cargo.lock path artefact, rerun ok), light 437+3 ignored, clippy x3, fmt, standalone, gpui 21. C12a dispatched (../22nd-gp-c12a, base 77ee15f, shared target).
RESUMED by owner: C12a (WIP kept), G3 (fresh), G4 (WIP harness), G6 (WIP quota helpers), G9a (fresh). G4/G6/G9a fast-forwarded to 4b9922f first.
C12a: DONE a4e2823 (tick order follows egui ui; some C12b items moved early: select/initial_selection/worktree_order/other_keys/new_tab/open_shell_tab + fields; mutation-checked). Review dispatched.
C12a review Needs fixes — Important: tick lacks first-start gate (maybe_start) + accounts.on_focus_gained. Fix round 1/5 sent (+ clock accessor, Tick.messages doc, terminal_or_insert).
C12a re-review ADDRESSED all; merged 9ad2b22. CARRY to C12b: tick must poll accounts (move poll_accounts) — tick-only frontend never settles otherwise; items already moved early (select, initial_selection, worktree_order, other_keys, new_tab, open_shell_tab, fields accounts/started/pending_select/removing); per-group TabBarRects replaced whole each frame.
C12b: DONE 331937b+c0ee6d9+1333b65 (1773 pass; 81/~150 app tests twinned in core; extra Effects fields close_popover/toggle_popover/focus_window, DialogOutcome::Submit, core owns CHANGES worktree, focused_body -> Rect; two logins raise window once (behaviour change); cfg(test) edits in G6 files controls.rs/status_line.rs). Review dispatched.
C12b review Needs fixes — Important: agent_badge copied not moved (controls.rs); 16 session/epoch + 6 login tests claimed twinned but missing (tick path untested for G5a). Fix round 1/5 sent with merge gpui-port first (+ minors 4 toggle_changes doc, 5 tick computes focused, 6 tick doc of frontend-wired pieces, 7 kill surviving mutation). Accepted: one raise per poll, settings_sheet read, focused_body Rect.
C12b fix round 1 done (merge e116337 + a50a247; 1800 pass, 24 new core tests); re-review dispatched.
C12b re-review ADDRESSED all; merged 706f586. PHASE 1 TASKS COMPLETE. Pending: phase-1 whole-branch review + fix wave.
PHASE-1 FINAL REVIEW: ready. Important #1 (pump steps: reveal take, settings_shown, run_shortcut/popover_opened doc) → folded into G5a. Important #2 (FindFrame.pass egui-shaped) + Minor #3 standalone fail-open + #5 now_unix x3 + #6 time-unit docs → fix wave FW1 (../22nd-gp-fw1). Deferred: #4 fit_left_by/status widths into core (after G5a, touches app-gpui sidebar/status_line); #7 G7 must use WorkspaceCore::launcher_* (put in G7 prompt); #8 plan tick signature; #9 unused API; open carries list in review.
FW1: DONE 19a321a/09fdfd9/ad933d6/81bcfed (FindBar::hidden(); now_unix once; standalone fail-closed + banned list; docs). Review dispatched.
FW1 review Approved (minors: egui per-session pass count left in temp memory; app crates hand-roll now_unix; standalone could guard empty tree / ban skrifa). Merged 2353cda. PHASE 1 DONE (whole-branch reviewed, fix wave merged).
FW2: DONE 2579147 (fit_left_by/fit_left, status widths in core; egui sidebar::fit left — not identical). Review dispatched.
FW2 review Approved; HOLD merge until G5a merged (based on gp-g5a). Carry: egui sidebar::fit vs core fit_width_by differ at tiny rooms (1-char overflow, max_w < …) — gpui sidebar uses fit_width_by → parity gap; align semantics later (G12 or FW3).
