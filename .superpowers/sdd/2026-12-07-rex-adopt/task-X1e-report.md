# Task X1e report: docs/handoff/KNOWN-GAPS.md

**Status:** DONE. Worktree `D:/bai tap/22nd-rx-x1e`, branch `rx-x1e`, base 95ced4c. One commit: `acbc04c`
(`docs: KNOWN-GAPS after Rex-adopt X1 (X1e)`). Not pushed. gpui-port not touched.

## What changed

- New `docs/handoff/KNOWN-GAPS.md` (269 lines), in the brief's order:
  1. Intro: what the file is, date, branch and base, sources, a note that `file:line` refs are at 95ced4c and
     each also names its function, and the Windows and Unix-only limits.
  2. Fixed in X1: G02 (X1b), G03 (X1a), G04 (X1d), G14 (X1c), one line each. (Round 1: now "Started, not
     finished".)
  3. Open gaps by area. Each says what, where, and what a fix would be:
     - Terminal and OSC: G01, G16, G26 with C2, and C4 (by design).
     - Programs and hooks: G05, G06, G07, G08, G09, G12, G19.
     - Notifications: G10, G21.
     - Rebuild and handoff: G20, and C1 (by design).
     - Shells: G17, G18.
     Unix-only and macOS-only are marked where they apply.
  4. Left for the Mac: G15; G29 (the six flow tests by name, P47–P58 row topics, `measure-rss.sh --idle 60
     --app gpui`, `crates/app-gpui/scripts/shots.sh`); GE5–GE11 with the handoff's amendments.
  5. Owner hand checks as a `- [ ]` checklist, grouped (shell and terminal, agent hooks, notifications, undo
     and rebuild, gpui window and input, Ghostty). It covers the handoff's pending list, G11/G13/G21–G28, the
     X1 Step 2 H rows, and the per-task "Owner hand checks" sections in the reports, condensed, each citing
     its report.
  6. For the owner to decide: C3 and the `osc_notify` default (`#[default]` on `Agents` at
     `crates/notify/src/config.rs:98`), plus one pointer to the handoff's other away-decisions.
- `crates/app-gpui/KNOWN-GAPS.md`: one pointer line under the title.

## Reference checks (against the worktree at 95ced4c)

All kept refs were read in the code. Corrections to the triage:
- G04: the epoch reset is at `core/src/workspace/program.rs:112`, not `:39` (39 is the `ProgramTrack` struct).
- G06: `report.rs:138` is in `apply_hook` (the `exit_seen` check). The ticker's exit handling is `on_tick`,
  158-168.
- G07: `handoff.rs:197` is only the version check. The doc cites `HandoffMsg::Session` at `handoff.rs:260`,
  which carries no token (no "token" anywhere in handoff.rs). `term/src/state.rs` carries no records or marks.
- G10: the drop happens in `notify/src/policy.rs` (`Verdict::Defer` at 445, `Event::Phase` at 328-347). The
  triage's `core/src/notify.rs:559` (`tick_phases`) is kept as the caller.
- G05: no detailed write-up existed (only progress:73). I described the window from the code:
  `registry.rs:1111` (back in `sessions`, first lock) vs `:1128` (`Info`/`Report` broadcast, second lock).
- G19 confirmed: Codex `notify` maps only `agent-turn-complete` (`agent/src/hook.rs:115-120`).
- `shots.sh` is under `crates/app-gpui/scripts/`, not `scripts/`.

## Gate

`git diff --cached --check`: clean. No code was edited.

## Unsure / for the controller

- (Superseded by fix round 1.) "Fixed in X1" described X1a–X1d as briefed, before they were stopped.
- Line numbers in `term/src/program.rs`, `osc.rs` and core's undo files will shift once X1a–X1d merge. The doc
  names functions for that reason. G01's `program.rs:490` is the one most likely to move.
- G15's first half ("counts a value as shown before its sink is attached") is paraphrased from progress:93.
  The G2 report has no detail. The missing Error/Done test half is confirmed from `badge_follows_matrix`.
- I put the README features list (in X1's file list, not assigned to X1a–X1e) under "Left for the Mac".
- The hand-check list includes the per-task report checks, not only the handoff's eight lines. I read the
  brief's "every hand check" that way. Trivial "egui: no change" lines are folded into one item.

## Fix round 1

Commit `4090881` (`docs: KNOWN-GAPS, X1a-X1d started not finished (X1e round 1)`), a new commit on top of
`acbc04c`. Nothing was amended.

- The owner stopped X1a–X1d partway through (macOS first), so G02, G03, G04 and G14 are not fixed. Section 2 is
  renamed from "Fixed in X1" to "Started, not finished". For each gap it gives:
  - the task ID;
  - the open-gap detail (where it is, what a fix would be);
  - the approach from the brief;
  - the status: "stopped on Windows, uncommitted WIP in worktree `../22nd-rx-x1<letter>`, finish and review
    on the Mac".
- I checked the four worktrees. Each is at 95ced4c with uncommitted changes only: x1a `program.rs`, x1b
  `osc.rs`, x1c `models/status.rs` and `tests/undo_close.rs`, x1d `tests/program.rs`.
- Intro: it now says the file covers the Windows part of X1, that X1 is not finished, and where to look.
- Every other section is unchanged.
- Gate: `git diff --cached --check` clean.
