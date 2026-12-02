# 22nd — handoff (paused 2026-12-02)

Work was paused mid-flight to continue on another machine. Everything is committed and pushed. A new Claude Code session should read this file first, then the ledgers under `docs/handoff/sdd/`.

## How to resume (new session)

1. `git fetch --all` and check out the branch you want to work on (see "Branches").
2. Read the spec `docs/superpowers/specs/2026-12-02-22nd-design.md` (owner decisions for M1-M4 are in sections "Quyết định cho M1-M2", "Quyết định cho M3", "Quyết định cho M4").
3. Read the plan and its ledger for the milestone you resume:
   - M1+M2: `docs/superpowers/plans/2026-12-02-m1-m2-daemon-and-workspace.md`, ledger `docs/handoff/sdd/2026-12-02-m1-m2-daemon-and-workspace/progress.md`
   - M3: `docs/superpowers/plans/2026-12-02-m3-accounts.md`, ledger `docs/handoff/sdd/2026-12-02-m3-accounts/progress.md`
   - M4: `docs/superpowers/plans/2026-12-02-m4-polish-and-bundle.md`, ledger `docs/handoff/sdd/2026-12-02-m4-polish-and-bundle/progress.md`
4. Track briefs (`track-*-brief.md`) and implementer reports (`track-*-report.md`) are next to each ledger. The ledgers list every ruling, review outcome and deferred minor.
5. Process used: superpowers subagent-driven-development, one implementer + one reviewer per track, each parallel track in its own git worktree. Owner preference: **at most 5-6 subagents at once**; Sonnet for reviews and simple tracks, Opus only for hard tracks.

## Platform warning (Windows)

22nd is **macOS arm64 only** by design: PTY via Unix `libc`, Unix sockets, `SCM_RIGHTS`, CoreGraphics/Swift icon generator, `codesign`, zsh shims. On Windows you can read, plan, review and edit code, but `cargo build`/`cargo test` for `twenty2nd-term`, `twenty2nd-daemon`, `twenty2nd-accounts` (and the app) will not compile or pass there. Implementation and verification must run on the Mac (or a macOS CI runner — GitHub Actions is currently blocked by an account billing lock, see ledger M0 R6).

## Branches (all pushed to origin)

| Branch | State |
|---|---|
| `main` | M0 bootstrap only |
| `m0-terminal` | M0 complete, PR #1 open (owner hand-check of Telex/claude still pending, see `docs/m0-report.md`) |
| `m1-m2` | Integration branch for M1+M2. Merged: T0 contracts (+fixes), C git, E agent detection, B1 freeze/adopt. Also holds the M1-M4 plans, spec and this handoff. |
| `m1m2/a` | Track A daemon. Reviewed: **Needs fixes**; fix round 1 was in progress — last commit `wip:` is partial (I3 idle-exit race test was being written). Remaining: I1 kill escalation to all groups, I2 bounded stalled-client queue, I3 idle-exit vs launch race, M5 daemon epoch in Welcome, M6 client-side clamp, M7 client write timeout. Check which are done by reading the diff vs `996deaf`. |
| `m1m2/d` | Track D app UI. All 6 tasks committed (D1-D6); the implementer was doing the final visual check when paused. **Not reviewed yet.** Owner changed the sidebar to the spec-sheet style (see spec "Quyết định cho M4"). |
| `m1m2/b1`, `m1m2/c`, `m1m2/e` | Done and merged into `m1-m2`. |
| `m3-merge` | M3 core (S, P, X, L, W, F) merged and reviewed. Last commit `wip:` is F fix round 3 in progress (C1 case-insensitive private names, C2 relink path validation) — finish and run `cargo test -p twenty2nd-accounts`. |
| `m3/*` | Per-track M3 branches, already merged into `m3-merge`. |
| `m4` | M4 G1 mockups, K icon, B1-B2 bundle, T0+S ui crate/style system — merged and reviewed. |
| `m4-*` | Per-track M4 branches, already merged into `m4`. |

## What is left, in order

1. Finish A fix round 1 → scoped re-review → merge `m1m2/a` into `m1-m2`.
2. Review D → fixes → merge into `m1-m2` (rebase: `Screen.wrapped` field; concealed-cell fix was requested).
3. M1+M2 Track B2 (upgrade takeover; after A and B1) → Track I (integration: daemon client in the app, real git, soft-wrap copy join + selection anchored to scrollback, RAM measurement).
4. Finish M3 F fix round 3 → M3 Track U (account picker UI, after D) → M3 Track I (after M1+M2 I). AccountsHome calls can block up to 15 s during a remove — run them off the UI thread.
5. M4 Tracks P, B3 (after M2 merged), R restyle (after S, P, M2 D+I, M3 U+I; harden the shape audit, keep 1 px `#27272a` popup hairline), V verification.
6. Owner hand-checks still pending: M0 Telex typing / `claude` UI / flood responsiveness / copy / Shift+Enter; agent-detection rule 4 (spinner in title = running) against a real logged-in `claude`; M3 real-agent checks (shared `settings.json` link survives Claude/Codex rewrites; two Codex accounts signed in at once); icon in Finder/Dock.

## Privacy note

The spec (already public on GitHub) lists the owner's local repo names under "Cách chủ dự án dùng Orca". Remove them if they are client names.
