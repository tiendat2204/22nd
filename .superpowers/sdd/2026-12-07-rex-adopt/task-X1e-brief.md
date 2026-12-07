### Task X1e: docs/handoff/KNOWN-GAPS.md (doc only)

**Files:** new `docs/handoff/KNOWN-GAPS.md`; one pointer line at the top of `crates/app-gpui/KNOWN-GAPS.md`.

- Source: `.superpowers/sdd/2026-12-07-rex-adopt/x1-gaps-triage.md` (G01–G29 and the Codex notes C1–C4), the X1 brief's
  Step 2 list, and "Owner hand checks still pending" in `docs/handoff/2026-12-07-session-handoff.md`. Read the reports
  the triage cites when a line needs more detail. Verify the file:line references you keep.
- Structure:
  1. Short intro: what this file is (Rex-adopt and Ghostty accepted gaps after X1, plus owner hand checks), date, branch.
  2. "Fixed in X1": G02, G03, G04, G14, one line each (tasks X1b, X1a, X1d, X1c).
  3. "Open gaps", grouped by area (terminal and OSC, programs and hooks, notifications, rebuild and handoff, shells),
     each with what it is, where, and what a fix would be. Mark Unix-only or macOS-only where it applies.
  4. "Left for the Mac": G15, G29 (flow tests, parity P47–P58, RSS budgets, screenshots), GE5–GE11.
  5. "Owner hand checks": every hand check, as a checklist (`- [ ]`).
  6. "For the owner to decide": C3, and the `osc_notify` default (agents only vs `All` like Rex).
- Plain, short sentences. No marketing. Do not edit any code.
- Gate: none beyond `git diff --check`.
- Commit: `docs: KNOWN-GAPS after Rex-adopt X1 (X1e)`.
