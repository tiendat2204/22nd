# SDD ledger — plan: docs/superpowers/plans/2026-12-04-windows-w1.md

Spec: docs/superpowers/specs/2026-12-04-windows-design.md (approved 2026-12-04).
Owner approved (2026-12-04 "oke"): Windows shortcut table as proposed; W1 in-process with banner+quit confirm; new tabs at worktree root; launcher uses system account until W3.
Integration branch: w1 (from m4 92958e8), worktree ../22nd-w1. Tracks in ../22nd-w1-<track>, branch w1-<track> (flat names: nested w1/<x> conflicts with branch w1).
Ruling: branch names w1-<track> instead of w1/<track> — git cannot have both w1 and w1/x refs — cost: none.
Task T0.1: implemented 92958e8..4480981 (DONE_WITH_CONCERNS: test written with crate; spikes member deferred to S0.1)
Ruling: wave 1 tracks (S0.1, O1, O3, T1, T3) branch from w1@4480981 while T0.1 review runs — owner wants speed; cost if review finds manifest issues: small rebase.
Ruling: O3 may add windows-sys features to crates/os/Cargo.toml only — plan says only T0 edits manifests; os is O's own crate — cost: none.
Dispatched: T0.1 review; S0.1 (sonnet, w1-s), O1 (sonnet, w1-o1), O3 (opus, w1-o3), T1 (sonnet, w1-t1), T3 (sonnet, w1-t3).
T0.1 review: spec ✅, 0 Critical / 2 Important (CI targets → fix round 1; continue-on-error removal tracked for K3) / 5 Minor. Ruling: commit trailer 'Claude Opus 5.5' is the session's required attribution — reviewer note dismissed.
T0.1 fix round 1: d3e3f55 (CI targets, usage libc comment, stub owners) — re-review by controller (6-line diff, verified). Task T0.1: complete (commits 92958e8..d3e3f55, review clean)
Task O1: implemented 4480981..1c0ea8d (DONE_WITH_CONCERNS: strip_verbatim returns Cow; PATHEXT casing). Flaky under load: diff_view::a_settled_view_asks_for_no_repaint — queue a timing fix in W1.
O1 review: spec ✅ (Cow deviation accepted — Ruling: strip_verbatim returns Cow<str>; UNC form can't be a substring — cost: none). 0C/2I/7m → fix round 1 dispatched (vacuous relative-entry test; system32_exe rooted fallback; name validation; PATHEXT empty; bare verbatim prefix).
Task S0.1: implemented 4480981..2e13e34 (compile-checked only).
S0.1 review: spec ❌ 2C/2I/3m (PtyWrite dropped → blank ConPTY; Ctrl+C/X arrive as Event::Copy/Cut in egui-winit 0.38) → fix round 1. Ruling (plan defect, plan line ~41/Decisions Ctrl+C): K2 must map Event::Copy → ^C when no terminal selection and Event::Cut → ^X; carry into K2 brief — cost if wrong: Ctrl+C dead on Windows.
Task T1: implemented 4480981..34a28e7 (DONE).
S0.1 fix round 1: 6c088df (PtyListener answers PtyWrite; Copy/Cut → ^C/^X; IME/clipboard log; README Ctrl+C/V) — scoped re-review by controller on diff. Task S0.1: complete (commits 4480981..6c088df, review clean)
T1 review: spec ✅ 0C/2I/5m → fix round 1 (overflow resync, fuzz test, cwd sanitising).
Task T3: implemented 4480981..746fade (TEMP ShellState stub to delete at merge with T1).
Flaky under parallel load (seen in W1 runs): a_takeover_interrupts_a_running_search, slow_daemon_never_blocks_a_frame_on_spawn, a_settled_view_asks_for_no_repaint — queue one timing-hardening task.
O1 fix round 1: cd05b9b — controller scoped check (tests proven red; 15/15). Task O1: complete (4480981..cd05b9b). Load avg ~37 with 6 agents → term session test flakes; cap concurrent builders at 5.
T3 review: ✅ 0C/0I/4m (T5 must drop #![cfg(unix)] in api_parity; reword shell_state doc). Task T3: complete (4480981..746fade, review clean). Merged O1, T3 into w1.
Task O3: implemented 4480981..f856d96 (windows-sys declared here — T0.1 had not; job-assign race documented).
Task O2: implemented d3e3f55..95d74e8 (DONE).
O2 review: ✅ 0C/0I/4m (docs) → doc fix commit requested; merge after.
T1 fix round 1: f962447 (resync, fuzz test fuzz_never_panics_and_finds_valid_sequences, cwd sanitising). Task T1: complete (4480981..f962447). Merged T1 (+removed T3 TEMP stub). O2 doc fix 357c249. Task O2: complete (d3e3f55..357c249). Merged O2. O3 review ✅ 0C/1I/4m → fix round 1. K1 BLOCKED on app→os dep: Ruling: coordinator committed the dep in w1-k1 (T0 role per plan) — cost: none. Ruling: chord_for returns Option; Ctrl+Alt chords ignored when the press yields text (AltGr).
Codex (spike): #1 relative PATH for pwsh, #2 combining marks not drawn → spike fix round 2. CODEX-REJECT #3 (sync-update deadline) and #4 (Ctrl+Insert also emits Copy) for the throwaway spike. Carry to K2: Event::Copy can come from Ctrl+Insert — map ^C only when the physical chord is Ctrl+C (check the key/modifiers), and Ctrl+Insert copies only. Carry to T4/T5: honour the sync-update deadline (stop_sync) in the Windows session.
O3 fix round 1: 6fdad2e (docs, MAX_CONFIRM clamp, terminate_confirmed_detail, test retry). Task O3: complete (4480981..6fdad2e). Merged O3. T2 implemented 1c26280; K1 implemented 509c3f7 (+coordinator manifest commit).
Spike fix round 2: 53d9d0a on w1 (absolute PATH only; zerowidth rendering). Pushed w1.
T2 review: ✅ 0C/2I/5m (0 clobbered before saved prompt; StrictMode LASTEXITCODE outside try) → fix round 1.
K1 review: ✅ 0C/1I/3m. Ruling: remove the frame-level AltGr Text guard — egui-winit emits no Text while Ctrl is held, so it never helps and drops legit chords; AltGr users are a hand-check item (owner types Vietnamese via Unikey on a US layout) — cost if wrong: one AltGr char shadowed by a shortcut on some layouts. Gate alt→physical-key rule to Mac. Ctrl+Insert copy via Event::Copy in K2. Uniqueness test covers alternates.
Task G1: implemented 98ed938 (git crate GW unverifiable until term compiles; NotFound→WorkspaceError mapping left to G2).
O3 fixture fix 0a1dbeb merged (cmd /d /q, assign, then ping via stdin).
G1 review: ✅ 0C/1I/4m → fix round 1 (env::vars panic; Minor1 promoted to Important: guessable C:\22nd-git-not-found fallback plantable). Carry to G2: creation_flags replaces flags — OR CREATE_NO_WINDOW with group flags; map unresolved git to WorkspaceError 'git.exe not found on PATH'.
Task T4: implemented 28e69e2 (Drop blocks ≤2.5s; leftover threads if kill fails).
K1 fix round 1: ed6c236 (AltGr guard removed, Mac-only physical-key rule, Ctrl+Insert removed, full uniqueness) — controller scoped check. Task K1: complete (00e45f4..ed6c236). Merged K1.
G1 fix round 1: b67e582 (var_os lossy; Err cached; fallback \?\NUL\22nd-git-not-found; G2 maps git_program().err()). Task G1: complete. Merged G1. T2 re-review: Important fixed; N1 UNC still wrong (Medium) → fix round 2.
Task P1: implemented 81ecdef.
T2 fix round 2: 08cee94 (UNC host via __22nd_uri + Rust vector table; saved prompt own try). Task T2: complete. Merged T2. P1 review ❌ (relative APPDATA accepted) → fix round 1.
Codex (T2/G1): #1 UNC cwd dropped by scanner host filter → T2 round 3 (emit OSC 9;9 for UNC). #3 git tests/registry.rs unix-only perms unguarded → added to G2. CODEX-REJECT #2 (lossy PATH conversion): only matters for a PATH dir with an unpaired UTF-16 surrogate; lookup then fails closed (probes a nonexistent U+FFFD path) — negligible, documented.
T4 review: ✅ 0C/4I/6m → fix round 1. Rulings: PortSession Drop non-blocking via reaper thread (match Unix) — cost: none; port traits pub+sealed for T5 alias. Carry to T5: check ConPTY close at shell exit doesn't drop last output.
T2 round 3: 233c056 on w1 (UNC via OSC 9;9 + scanner regression test). Pushed w1.
Task G2: implemented c481a41 (Windows code read-only verified; extra unix gating in diff.rs).
P1 fix round 1: 8b19415 (rooted APPDATA; relative TWENTY2ND_HOME rejected both platforms; non-Unicode policy tested; env-mutating tests removed). Task P1: complete. Merged P1.
T4 fix round 1: 5069439. Ruling: KILL_CONFIRM lives in kill/mod.rs (port.rs not compiled on macOS) — cost: none. Carry to T5: ConPtyPort locks internally, pub+doc(hidden)+Sealed.
G2 review: ✅ 0C/3I/6m → fix round 1. Ruling: keep GitT4 re-review: approve, 3 Minor carried to T5 (N1 trait concurrency contract, N2 ConPtyPort pub+Sealed, N3 close must not panic). Task T4: complete (8c46813..5069439). Merged T4.
Codex (P1): #2 mac root separator on Windows host → fixed on w1 (OsString push '/'). CODEX-REJECT #1 (relative TWENTY2ND_HOME on macOS now rejected): deliberate ruling in P1 round 1; TWENTY2ND_HOME is a dev/test override, no script uses a relative value. K2 review ✅ 0C/1I/5m → fix round 1. Task A1: implemented 7048c5b (term dev-dep blocks --all-targets GW until T5). Ruling: keep term as a normal dev-dep; T5 makes term compile on Windows — cost: none.
G2 fix round 1: 8d4654c (gated sh tests, hook started marker, honest race doc + Capture.unconfirmed, minors). Task G2: complete (Windows code re-gated after T5). Merged G2.
Codex (G2/P1): #2 unbounded child.wait after terminate → G2 round 2. #3 second half (mac override check used host Path::is_absolute → Windows-run test fails) → fixed on w1. CODEX-REJECT #1 (spawn→assign race for git): documented, follow-up PROC_THREAD_ATTRIBUTE_JOB_LIST in W2. CODEX-REJECT #3 first half (relative TWENTY2ND_HOME on macOS): deliberate P1 ruling. A1 review ✅ 0C/0I/4m (minors deferred). Task A1: complete. Merged A1.
Codex (A1): #2 Windows log_out/relink loaded registry before Unsupported → fixed on w1. CODEX-REJECT #1 (app imports unix runner::login_shell_path): app Windows compile is K3's scope. K2 fix round 1: 6092d72. Task K2: complete. Merged K2. Carry to K3: gate accounts_panel login_shell_path import, Windows probe reads inherited PATH.
Codex (K2/A1): #1 Ctrl+C decided by empty text, #4 find-bar tests use host platform with Mac chords → K2 round 2. #3 Windows select(Account) loaded registry first → fixed on w1. CODEX-REJECT #2 (LF inside bracketed paste): matches alacritty/xterm — bracketed paste sends text as-is; macOS bytes identical; hand-check item.
G2 round 2: 7d2a008 (reap_bounded 5 s). Merged. Pushed w1.
K2 round 2: f1da68f (selection.is_some; WorkspaceView.platform; Mac-chord fixtures pinned). Merged. CODEX-REJECT (Ctrl+Insert vs Ctrl+C indistinguishable in egui-winit) — documented, hand-check.
Task K2: complete (2529c81..f1da68f). CODEX-REJECT (two Ctrl+C in one frame over a blank selection): 16 ms window under lag; next press works.
Task T5: implemented 238eab6 (term/proto/agent clean on Windows; close settle 100ms/1s untested on Windows).
T5 review: ✅ 0C/1I/7m. Task T5: complete. Merged. Carry to K3: I1 SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) at app start (portable-pty loads conpty.dll by bare name). Carry to C1: M7 gate Frozen imports in daemon. T5 minors M1-M4,M6 → T5 agent follow-up.
Codex (T5): #1 conpty.dll bare-name load → K3 (SetDefaultDllDirectories before first openpty). #3 assign-failure ClosePseudoConsole without drain → T5 follow-up. CODEX-REJECT #2 (shell spawn→assign race): portable-pty has no suspended spawn; documented; JOB_LIST spawn follow-up in W2.
Task U1: implemented 59a87b2.
U1 review: ✅ 0C/0I/3m (cosmetic cfg placement; ClaudeFetcher::default built on Windows unused — deferred). Task U1: complete. Merged.
T5 follow-ups fd45d1b merged (drop_while_draining, catch_unwind openpty, run-time markers, native-exe UTF-8 test). Flaky list += diff_view::the_latest_selection_wins_and_stale_jobs_skip_git (2/4 full runs). Pushed w1.
Merged C1 (a9e9cde) and Z (6970dbc,32affd9,a2a5af4). Fixed git E0282 on w1. Windows check: only app (crates/app) fails → K3. Tasks C1, Z1, Z2 implemented (reviews: Z light; C1 review pending).
C1 review: ✅ 0C/0I/4m → minor follow-up. Task C1: complete. CODEX-REJECT (zip replace not atomic via Move-Item -Force): dev packaging script; a lost zip is rebuilt by rerunning — negligible. Codex zip stale-exe with CARGO_BUILD_TARGET → Z follow-up.
Z1 fix afa2c19 merged (explicit --target, stale-exe check). Tasks Z1, Z2: complete (PowerShell unexecuted until Windows).
Codex (zip): #1 stale check after own build → fixed on w1 (only -NoBuild). CODEX-REJECT #2 (-NoBuild freshness misses build-script inputs like design.tokens): -NoBuild is an opt-in heuristic, documented as such.
Task K3: implemented 2ab0c5b — WHOLE WORKSPACE GW CLEAN; CI Windows steps strict. Rulings: DLL hardening fail-open with log (failing closed could brick odd systems) — cost: weaker hardening on those; Windows title: keep native title bar, hide app's own title row on Windows (K4).
K3 review: ✅ 0C/0I/8m. Task K3: complete. Merged; Windows clippy workspace clean. Next: K4 + test-hygiene task (Mac-only tests gated for windows.yml; flaky timings; K3 minors 1,4,6).
K4: 20155ca + d83c1ee (drive/UNC prefix kept). Task K4: complete (controller scoped check; reviewer skipped — pure formatting + layout with tests). Merged.
Codex (K4): verbatim \? NC path lost server in header → fixed on w1 + test.
Hygiene merged (1190d09, ecadce7, b9af246): Mac 1135/0, clippy Mac+Windows clean. Next: final whole-branch review (w1 vs m4) + V1 owner hand-check doc.
Codex (hygiene): #1 failed_install_shows_banner test panics on Windows (Unsupported is quiet), #2 fix_tests case-sensitive PATHEXT compare, #4 PowerShell curly single quotes not escaped → queued for the W1 final-review fix wave. CODEX-REJECT #3 (launcher sends PowerShell syntax when the shell fell back to cmd.exe): cmd fallback only when neither pwsh nor System32 powershell.exe exists — not a real Win10 1809+ setup.
Final review W1: With fixes. MUST M1 git path normalisation (\?\ vs C:/), M2 Alt chords text/ESC prefix on Windows, M3 Ctrl+Shift+C → ^C, M4 Windows session tests load real profile/history. Fix wave: FA (git M1, term M4, static CRT), FB (app M2,M3,panic log, Codex #1 #2 #4, Mac paste bytes restore), V1 checklist doc. Deferred to W2 (deliberate): close pseudoconsole before job kill for graceful agent exit.
V1 doc: 467a5c7 (docs/windows/w1-checklist.md). Spike README branch fixed.
Fix wave B merged (c87746d, e732b21, d51a81f).
Fix wave A merged (9f05f22, 0a571b5, d84af0a). W1 COMPLETE on w1: Mac 1156/0, clippy Mac+Windows clean. Owner hand-check: docs/windows/w1-checklist.md.
