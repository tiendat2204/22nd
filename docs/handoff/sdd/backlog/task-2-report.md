# Task 2 report: daemon hardening

Branch `bl-t2` (worktree /Users/admin/WebstormProjects/22nd-bl-t2), base 450d6ce. Not pushed or merged.
PROTOCOL_VERSION stays 5 and HANDOFF_VERSION stays 3. The wire format is unchanged.

## Commits (oldest first)
| Commit | Item |
|---|---|
| b44d188 daemon: tracker keeps a BEL or spinner title seen before agent detection | 13 |
| e303572 daemon: kill also ends background jobs in their own groups (same session id) | 10 |
| 04f8265 daemon: an adopted session's tracker starts from the restored title | 14 |
| 3f802f0 daemon: a takeover waits for kills in progress before handing over | 15 (unclear item) |
| f00f660 daemon: an unconfirmed kill keeps the session listed and killable | 11 |
| ce7f282 daemon: a spawn refused during a takeover drain is retried by the client | 12 |
| 8059401 daemon: worktree delete waits for a shell still being spawned in it | 9 |
| 3ed84b1 daemon: handover state keeps rollback history and fits without blanking | 7 + 8 |

## Per item

### 13. Tracker drops a BEL or spinner seen before detection: CONFIRMED, FIXED
- Fix: `Detector::set_agent` (crates/agent/src/detector.rs) now resets state only when an agent was already set (it exited, or another agent took over). Going from None to Some keeps `attention`, `spinner_title` and `last_output`. The shell case is still safe: launching an agent from a shell needs typed input, and `input()` clears `attention`.
- Tests: `detection_keeps_bell_and_spinner_seen_before_it` was RED (Waiting, expected Running) and is now GREEN. `agent_exit_clears_state` guards the Some -> None reset and passed before and after the fix.

### 10. Background / nohup job groups not killed: CONFIRMED, FIXED
- Rule chosen: **same session id as the leader**, nothing wider. The PTY leader is a session leader, so sid = leader pid. Every process in that session is a descendant of the session's shell that never called `setsid`, so it belongs to this terminal. Two things are deliberately excluded:
  - processes that left the session (`setsid`, daemons);
  - processes found only because their cwd is inside the worktree. I chose not to do a cwd scan because it could hit the user's other tools (an editor, or a shell in another terminal).
- PID-reuse safety: a session id cannot be reused while the session has members. The sid is trusted only while one of these holds:
  - `leader_group_owned()` is true (the leader is not reaped, or its group was never seen empty);
  - the previous scan, one 50 ms poll earlier, still found members.

  Once a scan finds no members after that, the sid is never scanned again. Groups found this way are followed exactly like the existing ones: they are signalled only while `group_exists`, and SIGKILL goes to every group still answering.
- Implementation: `SessionScan`, `session_groups`, `all_pids` in crates/term/src/kill/unix.rs.
  - macOS: `proc_listallpids` + `getsid` + `getpgid`.
  - Linux: `/proc` + `getsid` + `getpgid`.
  - The scan runs only during a kill (no idle cost). This one function covers both terminate and worktree delete, in the daemon and in-process.
- Test: `terminate_kills_nohup_background_job_in_own_group` (crates/term/src/kill/mod.rs). It starts `set -m; nohup sleep 300 &` (own pgid, same sid, SIGHUP ignored) and also checks that an outside process (the test's own child) survives. RED: "nohup job survived the kill". Now GREEN.
- Limitation: a nohup job left behind after the shell itself has already exited and its group has emptied is not tracked. Tracking it would need a process-table scan per tick, which costs idle CPU.

### 14. Adopted tracker ignores the restored title: CONFIRMED, FIXED
- Fix: `Registry::insert_adopted` replays `TermEvent::Title(session.title())` into the new probe. It reads the title while holding the probe lock, so a newer title (set first, then hooked under the same lock) cannot be overwritten by the replay.
- Test: `adopted_probe_sees_restored_title` (registry.rs). RED: `[]`, expected `["⠋ work"]`. Now GREEN.

### 15. (UNCLEAR) Takeover during a terminating kill: CONFIRMED (the child survives), FIXED
- Verdict: real. The old daemon `_exit`s while its kill thread is still in the SIGHUP grace, so a child that ignores SIGHUP never gets its SIGKILL and keeps running. The new daemon does not list it, so the pane goes away.
- Fix:
  - `freeze_all` waits until `terminating` is empty, then takes the sessions. This is bounded by `KILL_GRACE + KILL_CONFIRM`, about 3 s, which is under the 10 s handoff step.
  - `kill_then` refuses new kills while draining, as its doc already promised.
- Test: `takeover_during_a_kill_still_kills_the_child` (daemon/tests/handoff.rs). It uses a `trap ... HUP` child, waits for the kill's SIGHUP to land (a trap file), runs `--takeover`, and waits for the child to be gone. RED: "timed out waiting for the child to be killed" (the child survived the takeover). Now GREEN.
- Caveat: on a very loaded machine the takeover may only start after the 1 s grace. The test would then pass without exercising the race (a false green). It cannot flake red.

### 11. Unconfirmed kill removed from the registry: CONFIRMED, FIXED
- Fix: the kill thread hands the entry back to `finish_kill(id, confirmed, entry)`.
  - Unconfirmed: the entry goes back into `sessions` in the same lock section that removes `terminating`. `Info` is broadcast (no `Removed`), waiters get `false`, and a later kill retries. This matches the in-process backend. During a takeover, such a session is then frozen and handed over.
  - Confirmed: behaviour is unchanged (drop, then `Removed`).
- Test: `unconfirmed_kill_keeps_the_session`. It uses a `#[cfg(test)] terminate_hook`, the same pattern as the existing search hooks, because D-state cannot be produced in a test. With the hook wired in but no fix, it was RED: "an unconfirmed kill dropped the session". Now GREEN, and the retry confirms and removes the session.

### 12. Login spawn refused during an upgrade drain: CONFIRMED, FIXED
- Fix: the drain message is now `twenty2nd_proto::DAEMON_DRAINING`, a shared const next to `no_such_session`. The wire format is unchanged. `DaemonClient::spawn` retries for up to 15 s, polling every 100 ms:
  - it retries when the daemon answered with the drain message;
  - it also retries on a connection error (new typed `ConnectionError`) to that **same** daemon pid, which refused while draining and exits once the takeover commits;
  - it waits through `Reconnecting`;
  - it stops if the epoch changed (a different daemon, not an upgrade), the connection is `Lost`, or the error is anything else.

  Spawn jobs already run off the UI thread.
- Test: `spawn_during_a_takeover_is_retried` (daemon/tests/handoff.rs). A raw peer starts a takeover and holds it after Begin. `DaemonClient::spawn` must still be waiting after 500 ms, and must succeed once the peer drops (rollback). RED: answered with "the daemon is being upgraded; try again in a moment". Now GREEN.
- Not covered by a test: the commit path (the old daemon exits and the client reconnects into the same epoch). There is no deterministic harness for it. The logic is described above.

### 9. Spawn pending during delete: CONFIRMED, FIXED (app)
- Fix: `PendingSpawn` carries the spawn's `tag`. `delete_verified` refuses with the note "a terminal is still starting; press Delete again" (`STARTING_NOTE`) while any `Running` spawn has the worktree's tag. This also covers spawns from panes closed earlier, which are not in the layout any more. Queued spawns with that tag are cancelled, so they never start. Both spawn paths (`spawn_shell_typing`, `login_tab`) go through `spawn_session`, and the launcher uses them.
- Test: `delete_waits_for_a_spawn_in_flight_in_the_worktree` (workspace_view.rs). RED: "terminals were stopped while a shell was still starting". Now GREEN, and it checks that the second Delete kills the new shell and deletes.

### 7. Handoff rollback restores trimmed scrollback: CONFIRMED, FIXED
- Fix: `Frozen.local_state: Option<Vec<u8>>` holds the untrimmed export. It is produced only when the budgeted export had to drop something, so the extra memory is paid only for oversized sessions during a takeover. `Session::adopt` prefers it. It is never sent: the new daemon builds `Frozen` from the wire with `local_state: None`. `state::export_within(term, title, budget)` replaces the internal loop. `export` remains as a test-only wrapper.
- Test: `local_readopt_keeps_history_the_wire_state_trimmed` (term/tests/handoff.rs, 300-column session, about 4 to 8 s). RED: 2500, expected 5000. Now GREEN, and it also checks that the wire state is at most `MAX_STATE_BYTES`.

### 8. Oversized screen handed over blank (ruling B2): REACHABLE after all, FIXED
- Reachable path: every cell of an OSC 8 hyperlink serializes its own copy of the URI. vte 0.15 with std has no OSC length limit, and the Arc is shared only in memory. A 100x30 screen of text linked with a 10 KB URI and **no history** exports to 29.9 MB, which is over the 16 MiB `MAX_FRAME`, so `hand_over` would blank it.
- Fix: once history is exhausted and the state is still over budget, `export_within` drops cell extras (hyperlinks, combining marks, underline colours) and keeps the text. The blank fallback in `hand_over` stays as a last resort, and its comment records why: the remaining size is bounded by the grid caps (plain cells, two screens at the largest size `clamp_size` allows).
- Test: `linked_screen_without_history_fits_budget` (state.rs). RED: 29855937 bytes. Now GREEN, and the text survives the round trip.

## Verification (all in bl-t2, CARGO_INCREMENTAL=0, debug only)
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo clippy --workspace -- -D warnings`: clean.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- `cargo test --workspace --no-fail-fast`: 1568 passed, 0 failed, 8 ignored.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 792 passed, 0 failed, 3 ignored.
- No test processes were left running afterwards (pgrep check).

## Concerns / notes for merge
- The Task 3 overlap is small:
  - crates/proto/src/msg.rs: one const added after `no_such_session`, about 10 lines below `PROTOCOL_VERSION`.
  - crates/daemon/src/handoff.rs: `receive_sessions` (one `local_state: None` line) and a comment in `hand_over`.
  - registry.rs: changes are in `spawn`, `insert_adopted`, `freeze_all`, `kill_then` and `finish_kill`, plus tests. ScreenUpdate, ScrollTo and detail.rs were not touched.
- New tests were appended at the end of daemon/tests/handoff.rs. Task 1 edits test helpers, so expect at most a trivial append conflict.
- The `kill_then` refusal while draining is now enforced for live sessions too, not only frozen ones. A delete that lands within the up-to-about-3 s drain gets "being handed over; try again" (already shown for frozen sessions before).
- The term test for item 7 takes about 4 to 8 s in debug, because it parses roughly 1.5 MB of output.
