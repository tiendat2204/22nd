A1: DONE a97436b (protocol 7, golden bytes, Backend stubs; concerns: core link.rs passthrough → sent to A0; client forgets session on Parked → R4 must Info after Unparked; QUERY_REPLY bytes from web fetch — verify). Review dispatched.
A1 review Needs fixes — Important 1 link.rs forward (assigned to A0 with park→clear Attachments, off-epoch empty); Important 2 Info BEFORE Unparked contract (A1). A1 fix round 1/5 sent (+ drop late Report/Notice, reports.retain on resync, fake hides parked + typed NoSuchSession, R4 notes). QUERY_REPLY verified vs spec.
A1 re-review ADDRESSED; merged b15f843. Carry to S7/R4: Info-before-Report rule also for spawn and watcher broadcasts (client drops Report for unknown ids); fake kill of parked doesn't clear parked.
Batch 1 early start (A1-only deps): S1, S2, S4 on b15f843.
S1: DONE e36cee9 (22 tests incl. 40k random bytes; Unsupported no longer produced). Review dispatched.
S2: DONE f91ce76 (7501 dispatch test #[ignore] until S1; RIS only from ground; 9;4 no percent = 0). Review (with S1) dispatched.
S4: DONE be664a3 (hooks can't open /dev/tty: ENXIO → owner picks fallback A tty-path export vs B daemon socket+token; event table changes: PermissionRequest, PostToolUse→working, idle_prompt→nothing; --settings coexists unless user passes own; Codex from docs only; owner hand checks H1–H6).
S1 review: Needs fixes (U+2028/2029 + wider invisible set; id fallback; key order; fuzz cap; Deserialize). S2 Approved (+ follow-ups: RIS mid-OSC vte, 9;4;4 no pr keep previous). Plan sanitize list updated. Controller design note for S8: folded view should surface descendant Blocked/Error, not only root. Owner on hook transport: 'follow Orca or Rex' → research agent dispatched.
RULING hook transport B (owner: follow Orca/Rex) → plan section added; A1b scaffold patch next.
S1 re-review ADDRESSED; merged 6bb9c59. Note: ZWJ U+200D stripped by design (emoji ZWJ sequences split) → KNOWN-GAPS at X1. A1b dispatched.
S2 merged cb211db (RIS after aborted OSC matches vte; bare 9;4;4 = Paused(0) gap — type can't keep previous → note for A1 type / X1; 7501 dispatch test enabled).
A1b: DONE 57fd018 (HookReport idx 17, daemon first-frame accept → stub, client send_report 1 s; token 16 B hex; carries to S5: client dep for daemon, strip OSC prefix; S7: arc4random_buf).
A1b approved; merged a17f77b. Carry: first-frame total deadline / cap tag-17 frame (minor), Linux MSG_NOSIGNAL, two send_report error tests.
Batch 1 (10) dispatched off rx-a0 6063dcc before A0 review (owner: more parallel): A2 S3 S5 N1 R1 R2 R3 P1 V1 U1. Disk pruned to 21 GB (kept newest 6 hash dirs per crate).
A0: DONE 6063dcc (main 1895 pass, gpui 362; undo_close_secs not written at 30; empty state structs on WorkspaceCore; fillers check flags in tick hooks; S8 status_counts name clash; error header/ERR badge contrast pairs → A2). Review dispatched.
A0 review: Needs fixes (#1 S8 status_counts clash → phase_counts; #2 Codex opt-in home → ruling: Settings::codex_hook default false, not written while false; #3 N2 set_features call sites + R5 on_new_epoch hook). Merged A0 67a4f12 so batch-1 can merge; A0b scaffold patch dispatched.
R1: DONE 1235698 (UNDO_CAP 10 items vs daemon 16 sessions; restore None if pane id reused → R5). Review dispatched.
R1 review Needs fixes (id clash → remap; focused repair; subtree+ratio fidelity; session-aware cap MAX_PARKED 16 shared with R4; docs/tests). Fix round 1/5 sent.
R2: DONE 029d24a (sidebar order = sorted path order of LayoutFile.worktrees). Review dispatched.
N1: DONE fa03f5f (Working never notifies; notices no sound decision → N3). Review dispatched.
R2 review Needs fixes (explicit priority order; tab-granular cap returning dropped panes; skipped list for missing worktrees; R6 notes). Fix round 1/5 sent.
V1: DONE 63b2269 (private age_text now/Ns/Nm/Nh/Nd; descendant fold → S8/G7). R3: DONE 1329d3c (navigate must call back/forward then focus; visit from track_focus). Reviews dispatched.
S3: DONE 1c08b07 (OSC 7 host localhost; tests via script -q; early precmd; 133 emitter check only first prompt; owner hand check p10k/omz). Review dispatched.
U1: DONE 5190a0f (title_tools_rects, title_cell_tools; + tooltip borrows OpenLauncher hint). Review dispatched.
N1 review Needs fixes (Reason::Working; wants_sound_for(&Notification) + notice badge via Blocked row; exact rate-limit test; more tests; cap body/title). Fix round 1/5 sent.
V1, R3 review Needs fixes → fix rounds sent (V1: age_short into models::clock, tiebreak, docs, tests; R3: delete latch, R7 contract doc, tests). A2: DONE 587cf2c (6 actions bound in Workspace now swallow ⌘↑ ⌘↓ ⇧⌘T ⌘. ⌥⌘[ ⌥⌘] before fillers; UndoClose not fires_once; G8 drag regions). Review dispatched.
U1 review Needs fixes (+ label NEW_TAB_TIP not NewTab; height guard None on Windows; tests). Fix round 1/5 sent.
A2 review Approved (+ follow-ups: fires_once UndoClose/ToggleActivity, Clicks wake handle for G3, launcher contrast hook for G6, report fix).
S5: DONE 340ffe0 (hook via socket per ruling; spike event table; env missing → exits without reading stdin; H3 unverified). Review dispatched.
N1 fix round verified by controller (grep: Reason::Working, wants_sound_for, caps, exact test); merged c1c0245.
R2 fix round verified (RebuildPlan{respawn,dropped,skipped}, order param, tab-granular cap; stops at first non-fitting tab); merged fd8c418. R6 must use new signature.
S3 review Needs fixes (typeset -g globals; per-prompt emitter detection w/ ]133; match + remove suffix; A in PS1 prefix; drop marks_first; promptpercent; builtin; -t 1; unset env; tests). Fix round 1/5 sent.
V1 fix verified (age_short in clock, no private age_text); merged 73d461d.
R3 fix verified (latch gone, R7 contract doc); merged c44d93e.
R3 merged. S5 review Needs fixes (drain stdin to EOF; argv cap; budget split; tests; S7 ordering note). Plan hook constraint updated.
R1 fix verified (remap ids, focused repair, sibling+ratio, MAX_PARKED 16 shared with R4); merged 412b639.
P1: DONE bd43732 (SettingAction no Hash; apply_setting empty until P2; empty query keeps Terminal first). Review dispatched.
A2 follow-ups done 3aba492; merged 252b0d9.
S3 re-review: Important regression — venv PS1="(venv) $PS1" makes wrapper stand down (own marks detected). Fix round 2/5 sent (strip own marks anywhere / distinct byte form; tests).
P1 review Needs fixes (labels match settings_nav; Glass gated by glass::supported; shared label consts/test; toggle detail empty; coverage test). Fix round 1/5 sent. Notes for G4/G6/P2 in report.
S5 fix verified (drain stdin, 1 MiB argv cap, 700 ms budget); merged d6d3495. S7 carry: apply HookReport on accept thread or stamp accept time.
U1 fix done 9bfb4ab (NEW_TAB_TIP, height guard, tighter tests); merged ef92355.
S3 fix round 2 verified with real zsh (7/7 pass incl. venv/conda, foreign emitter, hook theme, allexport, gating, term parser aid=); merged 6f37ec4. Owner hand check: real p10k/omz with instant prompt, real venv activate.
P1 fix verified (labels, glass gate, name-check test); merged b2ea31e. BATCH 1 COMPLETE except A0b scaffold patch.
Batch 2 early: S6 S7 R4 R6 R7 P2 dispatched off b2ea31e (no A0b deps). S8 S9 N2 R5 wait for A0b.
A0b merged + controller fixed P1 test literal (codex_hook) 7e97cef; core 679 pass. Dispatching S8 S9 N2 R5.
R7: DONE a9fa509 (prune every 64 ticks; navigate uses select+focus_pane until N2 focus_session). Review dispatched.
NOTE: R7 claimed merge of 7e97cef but branch is on b2ea31e (no merge happened). Controller merges at integration. Diff regenerated from b2ea31e.
S6: DONE 7d111fc base 7e97cef (Scan trait; 7501;? flood → writer queue unbounded concern; sync update CSI ?2026 note for P3). Review dispatched.
S6 review Needs fixes (Important: unbounded reply queue → byte budget incl. alacritty replies; minors: drop_live doc for S7, 2 flaky tests, events shrink, OSC 7 gethostname, OSC 9;9 Windows-only, memchr optional). Fix round 1/5 sent.
P2: DONE 564b967 (rows_options helper; apply_setting real body; stale Settings window until redraw; blocked msg from Backend::report until S8). Review dispatched.
P2 Approved, merged dc65a00. Carry G6: Effects::settings_touched → shell notifies SettingsStore (like font_step); S8: replace blocked_msg double report() with attention(). Disk pruned to 22 GB.
R6: DONE aed19b8 (moved undo_on_new_epoch above rebuild early return; Tab::set_session; missing worktree panes removed; owner hand checks). Review dispatched.
R4 review Needs fixes (HIGH: 17th park eviction leaks process tree; phantom Info after Removed; unkillable retry backoff; timing margin; S7 notes). Fix round 1/5 sent.
R6 review Needs fixes (Major: launch rebuild before accounts settle → no shims; defer to maybe_start; minors: is_dir retry, summary count, no save with placeholders, exact test, lockfile split). Fix round 1/5 sent.
S6 fix verified (64 KiB reply budget incl. alacritty replies, gethostname, 9;9 Windows-only); merged 38ba9ee.
N2: DONE 38d5099 (reads backend report directly; reporting sessions don't feed detector; background worktree blocked via detector only; unread dot cleared on first report; badge vs phase_counts check after S8). Review dispatched.
S7: DONE b6b8f97 (fixed A1b set_read_timeout bug dropping all hook reports; daemon issues token + env vars itself, strips inherited; hook records in daemon not Session; tokens lost on takeover; 2 tests ignored until S6). S9 told shim must not export. Review dispatched.
S8: DONE fe6fca4 (reads reports for all known sessions; changed Records::view in term to surface descendant Blocked/Error; S1 test updated). S9: DONE d288b35 (resuming with S7 interface correction). Review S8 dispatched; S7 reviewer asked about report fan-out.
S8 review Needs fixes (descendant Error gated on seq; title fallback; Done at attach = seen (controller ruling); doc; blocked_msg → attention() after merging P2). Fix round 1/5 sent. N2 must iterate infos in phase_facts (S7 broadcasts Report) — add to N2 fix round.
R5: DONE f222130 (gpui parks on close; 3 gpui close-band tests now accept kill or park; worktree delete leaves parked items until TTL). Review dispatched.
R4 fix verified, R7 follow-ups done; merged both → 6aea4d0. S7 review Needs fixes (enable ignored tests on S6 base; in-process token strip; narrow EINVAL; List-only client test; merge with R4 incl. unpark Report + drop parked notices). Plan S9 text corrected.
N2 review Needs fixes (Codex Done-only, staleness rule, policy mute set, sound-only row, phase_facts iterate infos) → fix round 1 sent. S9 follow-up done (shim pass-through only), review dispatched; e2e waits S7.
R5 review Needs fixes (M1 layout-only wt, M2 delete kills parked, M3 split order, L1-L5, confirm copy) → fix round 1 sent. Disk pruned → 19G (new cargo layout build/<crate>/<hash>: keep 3).
S9 review Ready → merged (worktree kept for e2e after S7). Lows for X1: shim var prefix _22_, write_if_changed create_new/O_NOFOLLOW, hooks write after failed shim install, translocated exe path (hand check), looks_like_ours loose, Claude accepts PostToolUseFailure/StopFailure/Elicitation keys (hand check).
Owner: build terminal around Ghostty like Rex → spike dispatched (worktree ../22nd-rx-gvt, branch rx-ghostty-spike): libghostty-vt API map, FFI proof, bench vs alacritty, Windows/Zig, migration shape → docs/research/2026-12-07-ghostty-vt-spike.md. Migration only after GO + owner OK.
gpui-port clippy fix (S6 extend_with_drain). S8 fix round 1 done f841de3 → re-review.
S7 fix round 1 done 7fb55f4 (merge w/ 6aea4d0) → re-review dispatched.
S8 re-review Ready → merged 62deb3f. X1: stale child Error after prompt (program.rs:173); epoch-reset test can't distinguish.
S7 re-review Needs fixes (hook lookup incl parked; unpark/tick race; refused park keeps notices; in-process drain) → fix round 2 sent.
R6 re-review Ready → merged 9d0f19e (clippy ok, core 716/0). Follow-up sent (due rebuild vs new epoch, empty deferred rebuild fallback, comment, drop guard). Note: RebuildState new field accepted. R5 merge: keep R6 order (undo_on_new_epoch before rebuild).
N2 re-review Needs fixes (late held WAIT after Done + hand-back; test gap cancel_wait; Idle cancel; set_features clear; branch not actually merged) → fix round 2 sent.
S7 re-review Ready → merged bdcef15; workspace 2105/0 (run_to_wait_notifies_once flaked once, passes alone). X1: unpark reorder window, token valid until tick after exit-while-parked.
R6 follow-up a0b42a5 merged (controller-checked diff).
R5 re-review: only L1 half-fixed (+copy nit) → fix round 2 sent. Deviations a-d accepted (no known flag; parked in delete kill set; old pane ids; close_copy+undo_secs).
Ghostty spike GO (flagged TermEngine, ~14 tasks, HANDOFF 4 w/ v3 accept, Windows DLL) → merged doc. Awaiting owner.
Owner: Ghostty GO, parallel with batch 3; Windows keeps alacritty (ghostty macOS only, TermEngine trait keeps both). Planner dispatched → docs/superpowers/plans/2026-12-07-ghostty-engine.md.
Batch 3 dispatched (base a86a29d): P3, P4, G1, G6, G7, G8, G9. Waiting on N2: N3, G2, G3, G4. Waiting on R5: G5.
LESSON: do not prune shared target dirs while agents build (R5 hit missing build files). Prune only between waves.
R5 round 2 (32b72e4) controller-checked → merged 65c5b84 (clippy ok, core 737/0). G5 dispatched.
N2 round 2 re-review Ready → merged 5cd2a80. S9 E2E (3e30a28) → merged 8589ad8. Gate: clippy ok, workspace 2154/1 (delete_band_focuses_cancel flake, passes 3/3 alone). P4 review Ready → merged (2 tests ignored until P3; lows: until_list comment/drain, doc "parked", in-process scroll wakeup). Owner OK'd deleting ~/.gradle/caches (done).
BATCH 2 COMPLETE.
P3 review Needs fixes (resize shifts marks — Important; alt-screen same-chunk; un-ignore P4 tests) → fix round 1 sent. G8 Ready → follow-up (test tighten, dedupe), merge after G1. GE2/G9 review in flight.
Disk: twenty2nd-gpui build had 408 hash dirs (16G) → kept 40 → 18G free. Recurring: prune twenty2nd-gpui/ui/daemon hash dirs to newest N.
G9 Ready → follow-up (Esc order, no-write asserts, codex toggle w/o program); merge after G4. G6 done 6a39c40, G7 done 2b25f5f → reviews dispatched. GE2 review Needs fixes (alt_screen in trait, held-output alacritty-only, tag test, conformance) → round 1 sent.
Dispatched (base 7213972): N3, G2, G3, G4, G5; GE1 (ghostty build).
G6 review Ready-with-fixes (string-compare blocked detection → core blocked_msg pub) → round 1 sent. G7 review Needs fixes (focus_session swap, list_wants_keys, Enter hands keys to terminal [controller call, Rex-like], sidebar hide/unhide, scroll, set_features) → round 1 sent. Merge order gpui: G1 → G8 → G7 (status_mark None) → G6; G4 → G9.
G1 review Needs fixes (pump Seen lacks program view → stale pie/msg; sidebar still when watched [controller call]; tolerance; msg cap; tests) → round 1 sent.
OWNER STOP: all agents stopped (P3 review, G1, G6, G7, G8, G9 fix rounds; N3, G2, G3, G4, G5, GE1 in progress, uncommitted work stays in worktrees).
OWNER CONTINUE: pruned build dirs (24G free); resumed all 12 agents (P3 review, G1/G6/G7/G8/G9 fixes, N3, G2, G3, G4, G5, GE1).
Disk hit 519M (twenty2nd-gpui 509 hash dirs, 20G) → kept 60 → 17G. Auto-pruner running in bg (scratchpad/prune.sh, every 3 min, keeps 60 twenty2nd*/12 others, skips dirs touched <20 min).
G5 = tests only (R5 wired all) e362347 → controller-checked, merged. X1: undo notice uses warning colour; make neutral (core).
G2 review Ready → merged. X1: badge shown-before-sink, Error/Done row test.
G6 re-review Ready → merged 97a565a (no file overlap with G1/G7/G8). A0 owns Effects::settings_touched now.
P3 round 2 re-review Ready → merged 00d9e89 + controller fix (engine ScrollCount/resize_counted). X1/GE: alt-resize at full scrollback clears marks; width change near cap. GE4 brief amended, dispatching.
G1 re-review Ready → merged 33fe7b5; G8 merged 63cad92 (groups.rs use-lines union); gpui gate 397/0.
N3 review Ready → merged b25c529. G3 review Ready → merged 18858f6. clippy ok, core 766/0.
Follow-up FU1 (rx-fu1, base 18858f6): G3 silent Player in tests, epoch stamped at queue time, worktree fallback closes CHANGES; N3 duplicate notice suppression (controller: drop notice within 5 s of same-session phase/state notification), blank-text drop, drain notices when osc_notices turns on. osc_notify default stays Agents (plan).
GE1 review Needs fixes (prefix rm -rf guard, hash all headers) → round 1. G4 done 1181067 → review. G7 round 1 done → re-review after merging gpui-port (status_mark None).
G4 review Needs fixes (Nav extra-label search leaks into egui) → round 1 sent. Redraw deferral = correct (gpui re-entrancy).
G7 re-review Ready → merged 76fe074 (gpui clippy ok). Follow-up sent (Activity spinner still, scroll reset).
G4 round 1 (53483fb, controller-checked: egui Nav default, gpui with_extra_labels) → merged e99cf53. G9 merged f75a035 (extra_labels union). core+egui 1203/0.
FU1 review Needs fixes (suppression hides Error; sound-only row swallows notice; global bridge epoch shared across tests) → round 1 sent. G4/G9/G7-fu merged → batch 3 code complete except FU1.
FU1 re-review Ready → merged. BATCH 3 COMPLETE. X1 (batch 4) dispatching.
OWNER STOP + push (2026-12-07): X1, GE5, GE6, GE7 stopped before any edits (worktrees clean, branches at base). gpui-port pushed.
WINDOWS SESSION (2026-12-07): X1 resumed on Windows. Triage of all gaps → x1-gaps-triage.md (G01–G29; S9 lows 1–3 already fixed in 3e30a28). Codex review of the branch: C1/C2/C4 rejected (by design or known gap G26), C3 left for the owner. Owner approved the split: X1a G03 (term/program.rs), X1b G02 (term/osc.rs), X1c G14 (core, new Notice::Info — owner OK), X1d G04 (core test), X1e docs/handoff/KNOWN-GAPS.md. app-gpui part of X1 (flows, parity, budgets, shots, G15) left for the Mac. Rules: x1-windows-dispatch.md. Toolchain installed (rustup stable MSVC, VS Build Tools).
OWNER (2026-12-07): macOS first, then Windows. X1a–X1d are shared term/core code (macOS gets them too); their gpui side is verified on the Mac before X1 counts as done. No Windows-only (egui) work until the macOS side is done.
OWNER STOP (Windows, 2026-12-07): X1a–X1d stopped mid-work on owner's order (macOS first). Uncommitted WIP left in worktrees ../22nd-rx-x1a..d (program.rs, osc.rs, core status.rs + tests/undo_close.rs, tests/program.rs); branches still at 95ced4c. Note: Windows checkouts are CRLF (core.autocrlf). X1e (doc) continues.
OWNER (2026-12-07, later): option 3 — write macOS work on Windows, owner tests on the Mac tomorrow. Cross-target clippy works for app-gpui and term --features ghostty (rules: ../mac-from-windows.md). Mac batch now: GE5, GE6, GE7 (ghostty plan) + X1g (gpui flows + G15) + X1h (parity rows + README). X1a–X1d resume after. X1e done (acbc04c + fix 4090881), merge waits until X1a–X1d land (its section 2 must match).
X1h review Needs fixes (H-P48 date check vs Claude rewriting ~/.claude.json; flow test count) → round 1 c903006 controller-checked → merged 9381e37. X1e review Ready + minors → 0c37166, merge waits for X1a–X1d.
X1g review Ready (minors: idle test runs window-inactive so Working/pie can't add renders — note only; attach replay only reached from unit test; no settle before 'Nothing to undo') → merged a6ce966. NOT verified: GPUI gate + 9 tests owed on the Mac.
X1a review Ready (minors: test 2 first assert repeats test 1; no test for mark advancing over a 2nd prompt / reset; daemon cross-clippy for macOS clean, hook records unaffected) → merged 0403c1d.
X1b review Ready (minors: bare 9;4;2 keeps Error(None), ConEmu keeps pct — consumer ignores it; doc wording) → merged d240eec. Codex round 2 on X1a (on_exit sets the mark → hook child Error hidden) rejected: hook reports only use id None (agent/hook.rs:258), so the child filter never applies to hook records; hiding superseded OSC child errors at exit is the S8 rule, reviewer Ready. X1d done 9ae8a62 (core lib 8 failures pre-exist on Windows at base: CRLF fixtures, .exe name, unix-only shim/path, lock_refuses_second_holder) → review.
X1d review Ready (minor: no-gap state unreachable via tick today, guards future reorder) → merged 23560ef. Windows core failures recorded as G30 in x1-gaps-triage.md (later).
X1c review Ready (minor: no test that 'could not reopen' stays Warning; info_message outlives a cleared message, harmless) → merged 6632a84. X1a–X1d all merged. G30 now 11 Windows failures. X1e: section 2 to be updated to 'Fixed', then merge.
X1e round 3 8964128 (X1a–d merged; Fixed in X1; Windows G30 section) + controller fix P53 stale G14 note → merged 0b85422. X1 Windows part COMPLETE; X1 overall waits for the Mac run (GPUI gate, X1g tests, RSS budgets, shots).
MAIN GATE on gpui-port b5f351d (Windows host): fmt ok; workspace clippy -D warnings clean; cargo test --workspace: 12 failures, all Windows-only pre-existing (G30: core 8, egui app 2, ui fonts 1, git glob-name 1), none in code X1 touched. macOS cross-clippy: workspace --all-targets clean, term --features ghostty clean, app-gpui --all-targets clean.

- 2026-12-07: owner OK to push. `gpui-port` pushed to origin (7efe02d..485bb49, fast-forward). Handoff note updated to match.
