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

## Fix round 2

Commit `0c37166` (`docs: KNOWN-GAPS, triage IDs on hand checks (X1e round 2)`), a new commit with nothing amended.
- Hand checks now cite their triage IDs: G23 (glass, traffic lights), G24 (held ⌘T, drag, Telex), G25 (permission
  prompt, sounds, unbundled osascript), G27 (worktree trash), G28 (minisign key).
- Intro line 5 now says "for `gpui-port`, on `rx-x1e` at base 95ced4c".
- Gate: `git diff --cached --check` clean.

## Fix round 3

Commits on `rx-x1e`, new commits only (nothing amended):
- `ed6224d`: `git merge --no-ff gpui-port` (tip 6632a84), with no conflicts. It brings in X1a–X1d, X1g, X1h and
  GE5. I checked that all ten named commits are ancestors.
- `8964128` (`docs: KNOWN-GAPS, X1a-X1d and G15 fixed; Mac and Windows leftovers (X1e round 3)`).

Changes to `docs/handoff/KNOWN-GAPS.md`:
- **Intro:** X1a–X1d are merged, the gpui and Ghostty parts still owe a Mac run, refs point at gpui-port 6632a84,
  and the IDs now run G01–G30.
- **Section 2 is now "Fixed in X1".** Each line gives the rule that shipped, taken from the merged code and the
  X1a/b/c/d reports:
  - X1b: `last_pr`; a bare 9;4;4 gives `Paused(last)`; 9;4;0 and RIS clear it.
  - X1a: `dropped_root` mark; `view()` hides child Errors that are not newer than it; records are kept.
  - X1c: `Notice::Info` through `set_info` and the `info_message` tag.
  - X1d: test only.

  The section notes that the core and term tests ran on Windows and the gpui side is checked on the Mac. G15
  moved here (X1g), marked not verified until the Mac run.
- **New "Minors left by the X1 reviews":** a bare 9;4;2 gives `Error(None)` (ConEmu keeps the percentage), and
  no test checks that "could not reopen" stays a Warning.
- **"Left for the Mac" rewritten:**
  - X1g's GPUI gate and its 9 new or changed tests, by name;
  - the X1c visual check;
  - a main gate on macOS, because the daemon's hook records also go through X1a's `on_exit`;
  - P47–P58 "Mac run" results;
  - RSS budgets and screenshots;
  - GE5 (merged, not verified), GE6 and GE7 (in progress), GE8–GE11.
- **New "Windows (later, owner: macOS first)":** the 11 G30 tests with their causes, and the CRLF note
  (`core.autocrlf=true`, no `.gitattributes`; suggested fix `eol=lf`).
- **Dock badge hand check:** adds X1g's relaunch replay check.

Refs: every cited file that the merge did not change has an empty `git diff 95ced4c HEAD`, so those refs still
hold. I re-read the refs in the changed files (`program.rs`, `osc.rs`, `app_icon.rs`, `shell/mod.rs`, core
`status.rs`/`core.rs`/`models.rs`/`undo_close.rs`/tests) at HEAD. G01 moved from `program.rs:490` to `:509`.

Gate: `git diff --cached --check` clean.

For the controller:
- `docs/handoff/gpui-parity.md` P53 still says "warning colour until X1c: KNOWN-GAPS G14". That is stale now, but
  it is outside this task's files, so I did not change it.
- The merge brought gpui-port's committed copy of this report into `rx-x1e`. rx-x1e does not change it.
