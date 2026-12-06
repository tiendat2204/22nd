# SDD ledger — plan: docs/superpowers/plans/2026-12-06-backlog-hardening.md
Integration branch bl-hardening at ../22nd-bl, base main 450d6ce. Owner approved 2026-12-06 ("cứ dựa vào Rex mà làm", "chia ra subagent làm cho nhanh"). Audits copied here.
## Pre-flight scan
| Pair / task | Shared | Finding |
|---|---|---|
| T2↔T3 | crates/daemon (T2 registry/kill/tracker/handoff; T3 screen updates + proto) | conflict risk, separate functions; merge T2 → T1 → T3 |
| T1↔T2 | daemon tests/detail.rs (T1), daemon kill/registry tests (T2) | disjoint files |
| T1↔T3 | workspace_view Harness helpers (T1) vs find_bar tests (T3) | low |
| each task self | audit vs plan | agree |
Ruling B1 (owner via "Rex"): protocol bump for daemon Find. B2: oversized-screen item closed unless reachable. B3: parallel, merge order T2 → T1 → T3.
## Tasks
Dispatched T1 ../22nd-bl-t1, T2 ../22nd-bl-t2, T3 ../22nd-bl-t3 (BASE 450d6ce).
Owner 2026-12-06: "làm gpui trước" (UI moves to gpui like Rex, macOS first). T1 (egui flaky tests) STOPPED mid-work — partial commits/WIP kept on bl-t1, not reviewed; app-side egui fixes may be moot; daemon/term test fixes in it may be salvaged later. T2 (daemon) continues. T3 DONE f6e4715 88a7d3c d917646 (protocol 6) — review pending.
Main: eb6f58e Codex-confirmed fixes (same-label button ids, channel switch re-check, damaged settings never saved over).
Main 1f.. Codex #3 (newer version without backup never saved over) fixed with test; CODEX-REJECT #1 (gpui entry point = new work, design pending) #2 (two app processes — single-process app, M3 ruling). T2 DONE b44d188..3ed84b1 (8 items + unclear 15 real, fixed; B2 oversized screen reachable → export drops links/combining marks). Review pending.
Task 3: review Approved (minors deferred: takeover-gap heuristic for scrolled count (transient; optional epoch tag); N-1 test uses advertised-version override, not a real v5 binary; poll() re-reads count (one-frame mismatch); no daemon-path test for ScrollTo with restarted count).
Task 3: complete (450d6ce..d917646, review clean). Merge after T2.
Task 2: review Approved (minors deferred: nohup job outlives an already-exited shell (cheap fix: sid==leader pid & start time ≤ leader exit); narrow duplicate-spawn window on retry; kills refused during drain without client retry; export drops history before links; race test may not hit race under load; queued tabs cancelled if delete aborts; no test for spawn retry commit path).
Task 2: complete (450d6ce..3ed84b1, review clean).
Integration bl-hardening 12e577e: T2+T3 merged, workspace 1578/0, light 797, 3 clippy + fmt clean. Awaiting owner OK to merge into main.
== MERGED into main (owner OK 2026-12-06). T1 stopped (owner chose gpui first); its WIP stays on bl-t1.
