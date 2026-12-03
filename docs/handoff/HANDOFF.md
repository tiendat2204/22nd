# 22nd: handoff (updated 2026-12-03)

Read this first, then the milestone reports in `docs/` (`m0-report.md`, `m1-m2-report.md`, `m3-report.md`, `m4-report.md`, `m5-report.md`).

## State

All code for M0 to M5 exists and is merged on the integration branch **`m4`** (M1-M2 + M3 + M4 + M5 + the fix waves). `m4-v` (this verification and docs track) is on top of it. On `m4-v`: `cargo test --workspace` 956 passed, 0 failed, 7 ignored (with `RUST_TEST_THREADS=4`), clippy clean, release build and `scripts/bundle.sh` OK. Idle RSS of app + daemon is 79.6 MB (1 shell) and 84.4 MB (4 shells, 2 groups) against the 150 MB target; warm start about 0.5 s.

Platform: **macOS arm64 only** (PTY via `libc`, Unix sockets, `SCM_RIGHTS`, CoreGraphics icon generator, `codesign`, zsh shims). Windows can read and edit the code but not build or test it.

## How to resume

1. `git fetch --all`; check out `m4-v` (or `m4` once `m4-v` is merged).
2. Spec: `docs/superpowers/specs/2026-12-02-22nd-design.md`. Plans: `docs/superpowers/plans/`. Ledgers and track reports: `docs/handoff/sdd/`. The M5 ledger, reports and the final integration review are in the main checkout under `.superpowers/sdd/m5/` (not committed).
3. Process used: superpowers subagent-driven-development, one implementer and one reviewer per track, parallel tracks in their own worktrees. Owner preference: at most 5-6 subagents at once; Sonnet for reviews and simple tracks, Opus only for hard tracks.

## Branches

| Branch | State |
|---|---|
| `main` | M0 bootstrap only |
| `m0-terminal` | M0 complete, PR #1 open; owner hand-check pending |
| `m4` | **Integration branch**: M1-M2, M3, M4 (UI, icon, bundle) and M5 (groups, launcher, find, CHANGES, quota, notifications), plus the final fix waves |
| `m4-v` | Verification, screenshots, reports, README, this handoff. Merge into `m4`, then `m4` into `main` |
| `m1-m2`, `m1m2/*`, `m3-merge`, `m3/*`, `m4-*`, `m5-*`, `fix/*` | Per-track and fix branches, all merged into `m4` (checked with `git merge-base --is-ancestor <branch> m4`); safe to delete after the owner agrees |

## What is done

- M1-M2 daemon and workspace; M3 accounts with shims; M4 restyle on `crates/ui`, icon, `.app` bundle with in-place daemon upgrade.
- M5: tab groups (layout v2), launcher, Cmd+F search in the daemon (protocol 5), CHANGES view, Accounts screen with quota (Claude Keychain exception, Codex app-server), notifications and keep-awake.
- Final integration review: 3 MUST and most SHOULD items fixed (see `docs/m5-report.md`).
- Verification: numbers, screenshots in `docs/screens/`, README.

## What is left

1. **Owner hand-checks** (none of these can be done by an agent): Telex typing, real `claude` UI, flood responsiveness, copy, Shift+Enter (M0); agent-detection rule 4 (spinner in the title = running) with a real logged-in `claude`; M3 real-agent checks (shared `settings.json` link survives rewrites; two Codex accounts signed in at once); real `claude` / `codex` through the launcher; icon in Finder and the Dock; macOS notification permission and the banner click; Keychain prompt (choose Allow) and the quota off switches; ⌘⌥T and ⌘⌥ arrows on a real keyboard; whether group close should stay merge-only.
2. **CI**: GitHub Actions is blocked by an account billing lock (ledger M0 R6). Until fixed, local runs are the only evidence. The workflow runs `cargo test` and `scripts/tests/bundle-test.sh`.
3. **Small follow-ups found while verifying:**
   - `scripts/measure-rss.sh` adds terminals with ⌘T, which now opens the launcher; send ⌘T then Return (or use the launcher) so it measures 3 terminals.
   - `scripts/measure-startup.sh` and the startup probe (plan task V1) were never written; startup was measured with a window poll instead.
   - Three timing tests are flaky under heavy load (`no_answer_for_a_session_removed_during_the_scan`, `slow_daemon_never_blocks_a_frame_on_spawn`, `a_settled_view_asks_for_no_repaint`); loosen the wall-clock windows.
   - RSS is far below the M3 number (80 vs 133 MB); the reason was not found. A `vmmap --summary` comparison with an `m3` build would explain it.
   - System Events keystrokes drop characters on the owner's Mac (an input method seems to interfere). Only matters for scripted UI checks.
4. **Deferred review items** (none blocks release): the daemon-hardening list and the M3 minors in `.superpowers/sdd/m5/final-review-m4m5.md`; find accent matching is one-sided; the notification click opens Script Editor; proxy support is limited to `HTTPS_PROXY` / `ALL_PROXY` / `NO_PROXY`.
5. **Release**: merge `m4-v` into `m4`, `m4` into `main`; tag; build with `scripts/bundle.sh`. No notarisation (no Apple Developer account); a downloaded bundle needs right-click Open.

## Privacy note

The spec (public on GitHub) lists the owner's local repo names under "Cách chủ dự án dùng Orca". Remove them if they are client names. All committed screenshots use fake names (`repo-1` ...).

## Paused 2026-12-03 (owner moves to the Windows machine)

- Everything is merged into `m4` and pushed. Last full run on the Mac: `cargo test --workspace` 965 passed before the last test-timing fix; daemon 81/81 after it. Clippy clean.
- M5 ledgers, reports and the final review are copied to `docs/handoff/sdd/m5/` (`progress.md` lists merges, Codex triage and CODEX-REJECT reasons).
- Left: owner hand-checks (see `docs/m5-report.md`); timing tests that flake only under heavy load (`slow_daemon_never_blocks_a_frame_on_spawn`, `a_settled_view_asks_for_no_repaint`) could get looser windows; merge `m4` into `main` when the owner agrees; delete merged branches/worktrees when the owner agrees.
- On Windows you can read, plan and edit; build and tests need macOS (see the platform warning above).
