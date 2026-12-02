# SDD ledger — plan: docs/superpowers/plans/2026-12-02-m1-m2-daemon-and-workspace.md

Spec: docs/superpowers/specs/2026-12-02-22nd-design.md (reachable). Branch m1-m2 cut from m0-terminal 89c0006 + spec + plan.
Owner: "làm luôn M1 M2", "chia subagent ra làm cho nhanh" (explicit parallel subagents).

## Rulings
- R1: Git runs in the app process (plan decision) — accepted; the "daemon holds worktree state" line in the spec was the assistant's call, not the owner's; lower RAM, smaller protocol — cost if wrong: move git calls behind the daemon later.
- R2: Per-track execution — one implementer per track does its tasks sequentially (TDD, one commit per task), then one reviewer per track diff (not per task) — owner asked for speed — cost if wrong: coarser review, more found at final review.
- R3: Parallel tracks A, B1, C, D, E each run in their own git worktree ../22nd-<track> on branch m1m2/<track> cut from m1-m2 after T0; controller merges in order C, E, B1, A, D.
- R4: Owner has not hand-checked M0 yet (spec notes the risk). Proceeding per owner instruction.

## Preflight
Ownership table (plan lines 28-37): T0 ∩ B1 = crates/term/src/session.rs (sequential, no conflict). B2 edits A's files (sequential after A). I edits daemon main + app wiring (last). No parallel overlap found.

## Progress
T0: implemented 1f3fff1..f5cc356 (e966c9d cd6edde 31af2fd f5cc356), 88 tests pass. Deviations additive only (see report).
Ruling R5: T0 review runs concurrently with tracks A/B1/C/D/E (owner asked for speed); contract findings get broadcast to all tracks — cost if wrong: tracks rework against changed contracts.
Ruling R6: Track D builds the M2 UI structure in M4's chosen layout (terminal-native: tree sidebar, tmux tabs, stacked panes, agent info panel) to avoid restructuring later; M4 restyles only — owner already picked layout 2 — cost: none.
Worktrees: ../22nd-{a,b1,c,d,e} on m1m2/{a,b1,c,d,e} from c831987.
T0 review: Approved; Important I1 wire-layout rules undocumented, I2 Debug may leak input/env, I3 InProcessBackend no wake on status change; Minor trailing bytes. Fix round 1 dispatched (resume T0 implementer on m1-m2).
T0: minor (deferred): Attach/Kill carry no req (A must validate locally); C needs private DTO for repos.json; Paths HOME-unset fallback; build_id version from proto crate; in-process kill SIGHUP only; app build does not produce 22nd-daemon (note in I README).
Codex: soft-wrap copy inserts newline (real, daily use) → T0 adds Screen.wrapped (fix round 1); selection.rs join-on-wrap scheduled for Track I (D owns selection.rs; do after D merged). Codex in-process kill SIGHUP-only → already deferred minor (daemon escalates).
Codex: concealed text revealed by selection/cursor → sent to Track D. diff.rs oversized full update → sent to T0 fix round (MAX_CELLS). Selection anchored to viewport under scroll → scheduled for Track I with soft-wrap join (selection.rs).
T0 fix round 1 done: 550e40e (wire layout pinned, redacted Debug, status ticker, strict frames, Screen.wrapped, MAX_CELLS). Track D must set `wrapped` in Screen literals.
C done: m1m2/c fa832f3..b583e61 (31 tests). E done: m1m2/e 9ed1ad6..85d14a5 (12 tests; rule-4 spinner-title PENDING OWNER). Reviews dispatched.
Ruling R7: flood_does_not_block 50ms limit flakes at load avg ~40 with parallel builds → relax to 250ms (still catches a reader holding the lock for the whole flood) — cost: weaker bound.
Ruling R8 (owner): cap 5-6 concurrent agents. Queue: (1) combined review C+E+K (sonnet); (2) small-fix batch: B codesign redirect, flood test 250ms, P reject "system" id. Launch when running count < 5.
Codex: MAX_CELLS enforced only on receiver → B1 adds max clamp in Session normalize (spawn+resize); A also told to clamp. Accepted.
B1: done m1m2/b1 a675f52 1c6940d 075f1d9 (handoff 10, fdpass 5); children never signalled (trap test). Concerns: input unwritten 500ms into freeze dropped; partial escape/UTF-8 lost; scroll region/OSC colours/kitty stack not carried. MAX_CELLS clamp in progress.
B1: +191ab60 grid cap (MAX_CELLS/MAX_COLS in twenty2nd_term::state). Review dispatched.
Review C: Needs fixes (I1 detached commits uncounted, I2 repo-wide prune, I3 remote suffix match; +option injection, registry load error). Fix round 1 dispatched.
Review E: Needs fixes (I1 cached None never rechecked → exec claude missed; I2 probe_caches_by_pgid real-clock flake → probe_at(now)). QUEUED (cap). Minors: interpreter argv prefix loose; set_agent not resetting spinner_title; typing suppresses agent output; live.rs kill before assert.
K: Approved (m4). Minors: small icon inset 87.5% vs 80.5%, off-centre by floor, byte-compare brittle, hatch comment.
C: fix round 1/5 f3b4ae8 (5 new tests, 36 pass); re-review pending (batch with E). E fix round 1 dispatched.
E: fix round 1/5 d47e2ef (periodic re-probe 250ms→2s, probe_at, spinner reset). Re-review C+E dispatched.
C: complete (re-review clean) — merged into m1-m2. E: complete (re-review clean) — merged into m1-m2.
C,E merged into m1-m2 (f3b4ae8, d47e2ef on top of 589b5d9).
B1 review: Needs fixes — I1 state payload no budget (>16MiB at 200+ cols), I2 failed freeze kills child, I3 adopt hard-fails on import error. Fix round 1 dispatched (+freeze lock doc, start thread-leak, optional pending escape tail). Minors deferred: grid row validation/catch_unwind, writer cut mid-message, pid reuse in adopted Drop, freeze-under-flood test, CLOEXEC race.
A: done m1m2/a 9d32081..996deaf rebased on 589b5d9 (24 daemon tests x15). Review dispatched.
B1: fix round 1/5 b490486 (MAX_STATE_BYTES soft 8MiB, freeze never kills, adopt falls back blank + state_restore_error, alacritty version in header). Partial escape tail not carried (known gap). Re-review dispatched.
B1: complete (re-review clean; controller ran term+daemon tests: all pass) — merged into m1-m2. Minor: soft 8MiB budget can exceed at MAX_CELLS alt+primary dense colour → B2 should fall back to empty state if export > MAX_FRAME.
A review: Needs fixes — I1 kill escalation keyed on leader only (HUP-ignoring agents survive), I2 stalled-client queue unbounded by count, I3 idle-exit vs launch race; + M5 daemon epoch in Welcome, M6 clamp in client, M7 client write timeout. Fix round 1 dispatched.
