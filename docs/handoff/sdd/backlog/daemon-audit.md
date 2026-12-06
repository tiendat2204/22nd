# Daemon-hardening audit (branch ui-refresh-p3, /Users/admin/WebstormProjects/22nd-p3)

Method: read-only. Deferred lists from docs/handoff/sdd/m5/final-review-m4m5.md (section "Deferred / CODEX-REJECT items"),
m5/progress.md, m1-m2/progress.md (B1/B2 minors), m3/progress.md. Code read in crates/daemon, crates/term, crates/agent,
crates/client, crates/git, crates/app. Nothing was built or run. PROTOCOL_VERSION is 5 (crates/proto/src/msg.rs:46).

## Summary table

| # | Item | Status | Impact | Likelihood | Proto change |
|---|------|--------|--------|-----------|--------------|
| 1 | Daemon ticker without catch_unwind | FIXED | - | - | - |
| 2 | git without timeout | FIXED | - | - | - |
| 3 | Stale session ids across epoch change | FIXED | - | - | - |
| 4 | Startup list-then-epoch race | FIXED | - | - | - |
| 5 | Concurrent second-client kill during grace sees NoSuchSession | FIXED | - | - | - |
| 6 | Pane removed by reconcile during pending kill | FIXED (mitigated) | - | - | - |
| 7 | Handoff rollback restores trimmed scrollback | OPEN | data loss (scrollback only) | very low | no |
| 8 | Oversized screen handed over blank | OPEN (by design) | wrong UI | very low | no |
| 9 | Spawn pending during delete | OPEN | orphaned process (transient) | low | no |
| 10 | Background job groups (nohup, own pgid) not killed | OPEN | orphaned processes | medium for nohup users | no |
| 11 | Unconfirmed kill removed from registry | OPEN | orphaned process / wrong UI | very low | no |
| 12 | Daemon refuses login spawn during upgrade drain | OPEN | wrong UI (error, retry works) | low | no |
| 13 | Tracker drops pre-detection spinner/BEL | OPEN | wrong UI (badge, missed notification) | medium | no |
| 14 | Adopted tracker ignores restored title | OPEN | wrong UI (badge after upgrade) | medium after each upgrade | no |
| 15 | Takeover during a terminating kill | UNCLEAR | wrong UI | very low | no |

Counts: 6 fixed, 8 open, 1 unclear.

## Fixed (evidence)

1. Ticker panic: `survive()` at crates/daemon/src/server.rs:59, used for the tick (server.rs:237), accept loop (:310) and
   kill thread (registry.rs:690). Commit 2179ddd "a panic in the ticker, accept loop or a kill no longer ends the daemon".
2. git timeout: `timeout_for` / `run_with_timeout` / `capture` in crates/git/src/cmd.rs:243-361 (Unix) and :530-630
   (Windows Job Object), killing the git process group on timeout. Commit 7af530a. Every non-test `Command::new("git")`
   goes through it (the rest are test helpers in diff.rs and diff_view.rs).
3. Stale ids across epoch: `EpochScoped` / `DaemonClient::scoped` (crates/client/src/daemon.rs:285-312, 815),
   `Attachments` (crates/app/src/daemon_link.rs:40-70), layout stores `epoch` (crates/app/src/layout.rs:27).
   Commits a37ab56, 2b87ccc, 5f177b4, 0f054f9, 8ca797c.
4. List-then-epoch race: the session poll is tagged `(epoch, sessions_gen)` and dropped if either moved
   (crates/app/src/workspace_view.rs:1194-1231, 1260); the saved layout binds to sessions only once the epoch is known
   (workspace_view.rs:455, 531). Commit c68f3ee.
5. Second-client kill during grace: `kill_then` joins `Terminating.waiters` (crates/daemon/src/registry.rs:661-664) and
   `list` keeps reporting terminating sessions (registry.rs:442-447). Commit 78e5c61.
6. Reconcile during pending kill: the session stays listed until confirmed gone (78e5c61), and the Close band and closing
   panes are keyed by session id, not index (8ca797c; `closing` holds `id`, workspace_view.rs:165). Remaining gap is
   item 11.

## Open items

### 7. Handoff rollback restores trimmed scrollback
- Where: `Session::freeze` exports state with `state::export` (crates/term/src/session/unix.rs:384), which drops oldest
  history to fit `MAX_STATE_BYTES` = 8 MiB (crates/term/src/state.rs:26,129-134). `restore()` (crates/daemon/src/handoff.rs:405)
  re-adopts from that same `Frozen.state`, so a failed upgrade loses history the live session had.
- Repro: session with scrollback above the 8 MiB budget (200+ cols, full scrollback), upgrade where the new daemon
  refuses or times out. After rollback, scrollback is shorter than before.
- Impact: scrollback only; live screen and process intact. Only large sessions on a failed upgrade.
- Smallest fix: keep an untrimmed export in `Frozen` for local rollback (`local_state`), send the trimmed one on the
  wire. Costs memory during takeover. No proto change. Or accept and close.

### 8. Oversized screen handed over blank
- Where: crates/daemon/src/handoff.rs:267-278 clears `state` when the frame exceeds `MAX_FRAME`. The export budget (8 MiB)
  keeps this rare: only a state with no history left and two giant grids can exceed 16 MiB (state.rs:94-95).
- Repro: not realistically reachable after the B1 budget fix; needs grids above the `clamp_size` bounds.
- Impact: blank screen for one session after upgrade (the program repaints on the SIGWINCH nudge, server.rs:169).
- Fix: none needed; optional retry with halved history before blanking. No proto change. Recommend closing.

### 9. Spawn pending during delete
- Where: `delete_verified` (crates/app/src/workspace_view.rs:3585-3600) cancels only `Queued`-or-provisional spawns by
  flag; a spawn job already `Running` on the daemon is not waited for. `poll_spawns` (:1474-1520) kills it when it lands
  (`cancelled` -> `stop_session`), but by then `stop_worktree_sessions` (dialogs.rs:169) has already listed the sessions,
  and git may already have removed the worktree.
- Repro: press "New terminal" in a worktree, press Delete + confirm within the daemon round trip (tens of ms), or on a slow
  daemon. The new shell starts with a cwd that is being deleted and is killed a moment later.
- Impact: transient orphan shell (killed on arrival); if the app quits in that window the shell lives on in a deleted dir.
- Fix: in `delete_verified`, refuse (note "a terminal is still starting; press Delete again") while any
  `pending_spawns` entry with `Running` job belongs to the worktree. App only, no proto change. Note the launcher
  (launcher.rs) adds more spawn paths; this check covers them if they share `pending_spawns`.

### 10. Background / nohup job groups not killed
- Where: `confirmed_groups` (crates/term/src/kill/unix.rs:66-78) signals only the leader's group and the PTY's current
  foreground group. A `nohup cmd &` or disowned job runs in its own pgid, is not foreground, and is never signalled.
  `delete_worktree` then removes the directory under it.
- Repro: in a session `nohup npm run dev > /dev/null 2>&1 &`, then delete the worktree or close the pane. The dev server
  keeps running with its cwd deleted / port held.
- Impact: orphaned processes (resource and port leak), no data loss. Likelihood medium if the owner uses nohup/disown
  (the m5 review said revisit then).
- Fix: at kill time also enumerate processes whose session id equals the leader pid (`getsid(pid) == leader`, scan via
  `proc_listallpids` on macOS / `/proc` on Linux) and add their pgids (only those, only while they still answer, as the
  existing code already does for reuse safety). nohup keeps the session id unless the job calls setsid. No proto change.

### 11. Unconfirmed kill removed from registry
- Where: `Registry::finish_kill` (crates/daemon/src/registry.rs:~700) removes the terminating entry and broadcasts
  `Removed` whether or not `confirmed`; the kill thread has already dropped the `Session` (registry.rs:693), which
  SIGKILLs and reaps off-thread. The in-process backend does the opposite: an unconfirmed session stays listed and the
  kill is `Err` (crates/client/src/in_process.rs:275-285). Docs in `kill_then` promise "stays listed" only in the
  confirmed case.
- Repro: kill a session whose child is in uninterruptible sleep (hung NFS/FUSE). The app gets "still running after
  SIGKILL" (conn.rs:296), the delete aborts, but the pane vanishes and the daemon can no longer retry or show it.
- Impact: orphan process invisible to the UI; a retried delete then succeeds with the stuck process still inside the
  worktree. Very rare (D state).
- Fix: when `!confirmed`, keep the `Entry` (do not drop it) in `sessions`, broadcast `Info`, and let the next kill retry;
  needs the kill thread to hand the entry back. No proto change.

### 12. Daemon refuses login spawn during an upgrade drain
- Where: `Registry::spawn` bails while `draining` (crates/daemon/src/registry.rs:292-294). The app shows the error on the
  status line and does not retry (`login_in_new_tab`, workspace_view.rs spawn path `poll_spawns` Err branch :1521).
- Repro: start an account login at the moment a takeover freezes sessions (a few hundred ms to seconds).
- Impact: wrong UI only; a retry works. Applies to every spawn, not just login.
- Fix: retry the spawn in `DaemonLink`/`DaemonClient::spawn` for up to ~3 s when the error text is the drain message, or
  make the error typed (a new `DaemonMsg` error code would be a protocol change; string match is not). No proto change
  needed for the retry version.

### 13. Tracker drops pre-detection spinner / BEL
- Where: `Detector::set_agent` (crates/agent/src/detector.rs:29-35) resets `attention`, `spinner_title` and `last_output`
  whenever the agent changes, including None -> Some. Detection happens in `poll` (250 ms ticker, registry.rs tick),
  after the process probe sees the agent, so a BEL or spinner title that arrived before that poll is erased.
- Repro: launch `claude`; if its first BEL or braille-spinner title lands before the first poll that classifies the
  foreground process, the first "waiting"/"needs input" is missed (notifications depend on the tracker; m5 review
  flagged "missed first WAIT").
- Impact: wrong badge / missed first notification. Medium likelihood on fast agent start-up.
- Fix: reset only on Some -> different agent; keep `attention`/`spinner_title` across None -> Some. One-line change in
  `set_agent` plus a test. No proto change.

### 14. Adopted tracker ignores restored title
- Where: `Registry::insert_adopted` (crates/daemon/src/registry.rs:352-363) builds a fresh probe via `entry_for`; the
  restored title lives in the `Term` (`Session::title()`) but no `TermEvent::Title` is replayed into the probe, so a
  spinner title present at takeover is unseen until the program changes it.
- Repro: upgrade the daemon while an agent shows a braille spinner title and is quiet on output; the badge shows Waiting
  until the next title change.
- Impact: wrong badge after each upgrade for sessions in that state.
- Fix: in `insert_adopted`, after `entry_for`, call `probe.on_event(&TermEvent::Title(t), now)` when `session.title()`
  is `Some`. No proto change.

### 15. (UNCLEAR) Takeover during a terminating kill
- `freeze_all` takes only `sessions` (registry.rs:384-392); a terminating session is not in `frozen_list` and the old
  daemon `_exit`s while its kill thread may still be signalling (handoff.rs:226). The new daemon never lists it, so the
  app drops the pane on resync, and the kill waiter sees a dropped connection (Err). The m5 review said "the app keeps
  the pane"; the code suggests the pane is dropped instead, and the process may survive if SIGHUP had not been sent yet.
- What would settle it: a test that starts a kill with a slow-to-die child, triggers a takeover during the grace, and
  checks the child and the new daemon's list. Likelihood very low.
- Fix sketch if confirmed: refuse the takeover (`Refused`) while `terminating` is non-empty. No proto change.

## Not audited (low value, listed in the m5 review)
Partial escape across handoff (B1; parser state is not exported, cosmetic one-frame glitch), B2 minors (idle-recheck leaks
one accept thread per cancelled idle exit, server.rs:249-256; input dropped while draining; freeze > 10 s; leaked session on
re-adopt), M3 minors (single process, owner-only data).
