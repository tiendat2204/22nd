# M1-M2 report: daemon and workspace

Status: **code complete; owner hand-check pending.** Everything below marked PASS was run by the implementer on a release build, under a temp `TWENTY2ND_HOME` and a fake `HOME` in `/tmp`, with 9 temp git repos. Items marked PENDING OWNER need a real agent (`claude`, `codex`), real typing, or the owner's eyes.

## What works

- **Two binaries.** `22nd` (egui app) and `22nd-daemon` (owns every PTY). `cargo build --release` puts both in `target/release/`. The app launches the daemon on demand; `22nd --in-process` keeps terminals in the app instead (they close with it).
- **Terminals outlive the app.** Quit 22nd (Cmd+Q), reopen it: the same tabs and splits come back attached to the same shells, scrollback included.
- **Upgrade in place.** When the app finds a daemon of another build, it starts the new daemon with `--takeover`. The new daemon receives every PTY master (SCM_RIGHTS) plus the serialized screens and keeps the session ids; children are never signalled. If the upgrade cannot happen but the old daemon works, the app keeps it and says so in YELLOW in the status line.
- **Epoch safety.** Session ids are only meaningful within one daemon lineage (epoch). Every command that names a session (attach, input, resize, scroll, kill) goes through `DaemonClient::scoped(epoch)` for the epoch the view believes in, and is refused, atomically with the send, once another lineage answers. `layout.json` records the epoch; at start the saved panes are bound only if the live daemon has the same epoch, otherwise tabs are rebuilt from the live sessions' worktree tags.
- **Workspace.** Repo → worktree sidebar with branch, dirty count, ahead/behind and agent state (RUN green, WAIT yellow, IDLE); tabs and splits per worktree; add repo (git or plain folder); create a child worktree from a new or existing branch; delete a worktree.
- **Safe delete.** One confirmation listing what will be lost (uncommitted files, branch-only commits, open terminals). Then:
  - a fresh preview is compared with the one shown: a different branch or commit, or more files or commits to lose, refreshes the dialog instead of deleting (fewer losses still pass, so it never asks forever);
  - a branch checked out in another worktree is refused up front, before any terminal stops;
  - the worktree's terminals are stopped off the UI thread, under the confirmed epoch; a session list that cannot be read, or a kill the daemon refuses or does not acknowledge, aborts the delete;
  - right before git removes it, the preview is checked once more (the stopped terminals may have written files);
  - git itself deletes the branch only at the confirmed commit (compare-and-swap), and refuses a branch checked out elsewhere;
  - the worktree's layout is forgotten only once git succeeded.
- **No frame waits on the daemon.** Spawn, list, kill and the delete's stop run on job threads. A pane being closed stays until its kill is acknowledged; a refused kill keeps the pane and says the program may still be running.
- **Agent status in the daemon.** The daemon runs the agent tracker per session and reports running/waiting; idle CPU stays near zero.
- **Accounts (M3) wired in.** Every shell 22nd opens waits for the account shims to install, then gets them; see `docs/m3-report.md`.

## Numbers vs targets

Measured with `scripts/measure-rss.sh` (release build, Apple Silicon, 9 repos, 3 shell tabs, 10 s idle). The sum counts `22nd` + `22nd-daemon`; shells are listed apart, as the spec counts them.

| Metric | Run 1 (cold, right after build) | Run 2 | Run 3 | Target |
|---|---|---|---|---|
| `22nd` RSS | 130.0 MB | 124.7 MB | 125.1 MB | |
| `22nd-daemon` RSS | 7.6 MB | 7.7 MB | 7.8 MB | |
| **Sum** | **137.6 MB** | **132.4 MB** | **132.9 MB** | **≤ 150 MB** (PASS) |
| 3 shells (not in sum) | 9.8 MB | 9.8 MB | 9.9 MB | |
| Idle CPU, 22nd / daemon | 0.9% / 0% | 0.2% / 0.1% | 0.4% / 0.1% | ~0 |
| Launch → daemon listening | 778 ms | 31 ms | 35 ms | |
| Launch → first shell spawned | 1185 ms | 424 ms | 428 ms | **< 1 s** (PASS warm; cold first launch after a build is over) |

- For comparison, Orca on the owner's machine measured about **983 MB** RSS across 11 processes, once, not rigorously (spec).
- The app's idle CPU is the 10 s git status refresh of 9 repos; there is no continuous repaint.
- After the upgrade step below, the app was at 112 MB and the new daemon at 3.4 MB (the adopted sessions had not been re-attached to every view yet).
- "Launch → first shell" includes the window, the first git snapshot and the account shim install; it is a start-time proxy, not time to first pixel.
- The app holds about 90% of the budget. Fonts and egui's texture atlas are the bulk (M0 measured 74-110 MB for one window alone). If M4 adds weight, `vmmap --summary` on the app is the place to start.

## End-to-end run (implementer)

Screenshots in `.superpowers/sdd/2026-12-02-m1-m2-daemon-and-workspace/i3-screens/` (temp repos only, neutral prompt).

| Step | Result |
|---|---|
| Launch with a fresh `TWENTY2ND_HOME`, 9 repos (one name with a space), 3 terminals (Cmd+T) | PASS: sidebar shows `09 REPOS · 09 TREES`, branch, Δ, IDLE |
| Type `echo i3-marker shell=$$` in tab 3 | PASS: `i3-before-quit.png` (shell pid 83399) |
| Cmd+Q, reopen | PASS: `i3-reopened.png`. Same 3 tabs, tab 3 active, marker on screen; daemon log shows no new spawn; the 3 shell pids are unchanged |
| Rebuild `22nd-daemon` (new build id), reopen 22nd | PASS: `i3-after-upgrade.png`. Log: `takeover: handing over 3 sessions`, `adopt id=1..3`, `took over 3 sessions`. Daemon pid 82880 → 4138; marker still on screen; `echo $$` in the same tab still prints 83399 |
| Cleanup | Only the app, daemon and shells started for the run were stopped; no shell left behind |

The brief's manual checklist:

| # | Item | Result |
|---|---|---|
| 1 | Add repo by path (incl. one with a space); sidebar shows branch, `~N`, `↑/↓` | Repos with a space: PASS (registered via `repos.json`). Adding through the dialog: PENDING OWNER |
| 2 | Cmd+T, Cmd+D, Cmd+Shift+D, Cmd+W, Cmd+1…9, Cmd+Alt+arrows | Cmd+T and Cmd+Q PASS (sent through System Events); the rest unit-tested (`shortcuts`, view tests), PENDING OWNER |
| 3 | `claude` mid-answer, Cmd+Q, reopen: still answering | Same path with a shell: PASS. With `claude`: PENDING OWNER |
| 4 | Rebuild, reopen: daemon pid changes, `claude` keeps running, screen intact | With a shell: PASS (above). With `claude` mid-answer: PENDING OWNER |
| 5 | Sidebar square green while `claude` works, yellow when it waits | Unit/daemon tests with a fake `claude`: PASS. Real agent: PENDING OWNER |
| 6 | Child worktree from a new and an existing branch | Tests against real temp repos: PASS. By hand: PENDING OWNER |
| 7 | 2 dirty files, delete: `2 uncommitted files will be lost.`; directory and branch gone; terminals closed | Tests: PASS. By hand: PENDING OWNER |
| 8 | RSS line | PASS: 132-138 MB |

## Known gaps

From the ledger, still open:

- **Handoff fidelity.** A partial escape or UTF-8 sequence split at the handoff, the scroll region, OSC colours and the kitty keyboard stack are not carried over. A session whose state exceeds the frame limit is handed over with a blank screen (no test covers that fallback).
- **Input during a takeover.** Input typed during the ~0.5 s freeze, or while the old daemon drains, is dropped.
- **Failed takeover.** Sessions re-adopted by the old daemon report exit code "unknown" and their children can linger as zombies until it exits. Children writing output can block up to ~10 s on a full PTY while a takeover waits for `Adopted`.
- **`daemon.lock` keeps the old pid after a takeover** (seen in this run: the lock still named 82880 while 4138 held it). Cosmetic: the lock itself moves correctly.
- **Daemon housekeeping.** One accept thread leaks per cancelled idle exit; a takeover during the idle re-check can receive an unlinked listener; process-group reuse long after a reap relies on the kernel's `tcgetpgrp` (exact on macOS).
- **Agent status.** Rule 4 (spinner title = running) is unverified; the tracker drops spinner/BEL output seen before detection; an adopted tracker ignores the restored title.
- **First start after this build.** A `layout.json` written before the epoch was recorded is treated as another lineage: tabs come back from session tags, but split layout is lost once.
- **Delete.** If git refuses after the terminals were stopped, the worktree stays selected with no terminals (Cmd+T opens one). The branch-elsewhere check lists worktrees app-side until `DeletePreview` carries the field from the daemon/git hardening round 2; kill acknowledgements that wait for the processes to be gone, and a "busy" list during a takeover, are also round 2 (the app already treats any unconfirmed kill or unreadable list as "not safe to delete").
- **UI.** Agent info panel lacks pid, uptime, tokens and diff; no repo language tag; worktree and repo context menus are right-click only (no keyboard path to delete); a selection that jumps by exactly the whole area above the cursor in one frame is dropped; placeholder ids can be saved in `layout.json` if the app quits while a shell starts (dropped on the next start).
- **Start time.** The first launch after a build (cold disk cache) took 1.2 s to the first shell; warm launches take about 0.45 s.
- **Packaging.** The daemon is found next to the app binary; the `.app` bundle path is M4.
- **Synthetic typing under the Vietnamese IME** mangles characters (seen again in this run when keystrokes were injected with Telex active; pasting was used instead). Real typing needs the owner's check (M0 item 3).

## Owner hand-check list

M1-M2 (real agents, real typing):
1. Add a repo through the dialog (`⌘O`), including a path with a space or Vietnamese characters, and one given as a subdirectory or a child worktree: it registers the main worktree once.
2. Shortcuts: Cmd+T, Cmd+D, Cmd+Shift+D, Cmd+W (pane, then tab), Cmd+1…9, Cmd+Alt+↑/↓/←/→.
3. Run `claude`, ask something long, Cmd+Q mid-answer, reopen: same tabs and splits, `claude` still answering, screen intact.
4. With `claude` answering, rebuild (`touch crates/daemon/src/main.rs && cargo build --release`), reopen 22nd: daemon pid changes (`cat "$TWENTY2ND_HOME/daemon.log"`), `claude` keeps running, nothing lost.
5. The sidebar square turns green while `claude` works and yellow when it waits for you.
6. Create a child worktree from a new branch and from an existing one; each appears under its repo with a shell in it.
7. Make 2 files dirty in it, delete: the dialog says `2 uncommitted files will be lost.`; after Delete the directory and branch are gone and its terminals closed. While the dialog is open, dirty a third file and press Delete: the dialog must refresh to 3 instead of deleting.
8. Close a pane running `claude` (Cmd+W): the confirmation appears; after confirming the pane goes once `claude` has stopped.
9. `scripts/measure-rss.sh` (optionally `--owner-repos FILE` with the real repo paths, read only): sum ≤ 150 MB.

M0 items still pending (from `docs/m0-report.md`):
- 2 `claude` UI, arrows, Ctrl+C; 3 Telex `Tiếng Việt có dấu` typed once, correct (go/no-go); 4 `vim` restores the screen; 5 resize reflows (`tput cols`); 6 `yes | head -200000` keeps the window responsive (go/no-go); 7 wheel scrollback; 8 multi-line paste into `cat`; 9 `exit` message; 10 `codex` UI; 11 Claude Code glyphs, dim placeholder, Shift+Enter; 12 drag-select + Cmd+C (go/no-go); 13 CJK.
