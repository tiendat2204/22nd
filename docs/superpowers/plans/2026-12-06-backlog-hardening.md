# Backlog hardening: flaky tests, daemon, Find

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Each track is one task; its requirements are the audit file named below plus this plan's rulings.

**Goal:** close the open items found by three audits (2026-12-05) of deferred findings from earlier review rounds.

**Sources (requirements, read in full):** `.superpowers/sdd/backlog/flaky-audit.md`, `daemon-audit.md`, `find-audit.md` in the main repo (git-ignored scratch; copied to `docs/handoff/sdd/backlog/` at the end).

## Global Constraints
- Never write to `~/.claude`, `~/.codex`, `~/.claude.json`; never log, print or store credentials or tokens.
- Tests never touch the real data root (`TWENTY2ND_HOME` temp dirs, `test_env`) or the network.
- Both platforms: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings`, `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo test --workspace --no-fail-fast`, `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` all clean.
- No new crates. Idle CPU/RAM not measurably higher; nothing repaints continuously while idle.
- Daemon upgrades keep running sessions (existing `--takeover` / handoff path); an N-1 app must keep working with an N daemon where the protocol already allows it.
- Fix root causes; never weaken assertions or just raise timeouts.

## Rulings
- B1 (owner, 2026-12-06 "dựa vào Rex"): Find in daemon mode uses a protocol bump 5 → 6 with a rows-scrolled counter in `ScreenUpdate` (exact, no idle cost), not periodic re-search.
- B2: the "oversized screen handed over blank" item is closed (unreachable with current caps) unless the audit's evidence shows a reachable path — record the reasoning in a code comment or test.
- B3: tracks run in parallel in separate worktrees; Find (protocol) and Daemon both edit `crates/daemon` — keep edits in their own functions; merge Daemon → Flaky → Find.

## Task 1: Flaky tests (flaky-audit.md)
Fix every catalogued test: test-only races with the in-flight-poll pattern (`Harness::no_refresh_in_flight` / a `Harness::edit_info` helper), `exited_zoomed_session_clears_zoom` wait on `zoomed_alive`, `delete_band_focuses_cancel` (likely a real UX race — stable id / re-arm focus; fix the product), `outside_click_closes_popover` wait for accounts idle, daemon `detail_follows_foreground_change` without sleep timing, Cargo.lock test reads the manifest dir at runtime; for the two unexplained groups (term session.rs timeouts; diff_view list) add diagnostics, reproduce under CPU burners, fix if found, else leave the diagnostics in and report. Verify: 8 consecutive `cargo test --workspace --no-fail-fast` runs with a CPU burner running, zero failures in the fixed tests.
Commit style: `tests: …` / `app: …`.

## Task 2: Daemon hardening (daemon-audit.md)
Fix the 8 open items (nohup/background job groups on terminate and worktree delete; tracker keeps pre-detection spinner/BEL; adopted tracker uses the restored title; delete waits for pending spawns; unconfirmed kill stays in the registry until confirmed; login spawn during upgrade drain retries; rollback keeps trimmed scrollback consistent; oversized-screen per B2) and settle the unclear one (takeover during a terminating kill) with a test, fixing it if the process survives. No protocol change. Each item: failing test first.
Commit style: `daemon: …`.

## Task 3: Find edge cases (find-audit.md)
In-process: `navigate()` before `track_output()` one-row shift (find_bar.rs). Daemon mode (ruling B1): PROTOCOL_VERSION 6 with a rows-scrolled counter in `ScreenUpdate`, the app uses it to rebase matches and refresh when output lands off-screen while scrolled back; ScrollTo uses a stable reference. Upgrade/compat per the existing pattern for protocol bumps (check how 4 → 5 was handled, including the N-1 handoff test). Tests in-process and daemon mode.
Commit style: `find: …`, `proto: …`.

## Task 4: Check
All Global-Constraints commands; one release build sanity run (launch, Find while scrolled back with streaming output in daemon mode, nohup job killed on pane close); idle RSS/CPU vs 125.5 MB / 0.2–0.3 %.
