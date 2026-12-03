# Track A report: daemon + DaemonClient (Tasks A1-A4)

Status: **DONE**. Branch `m1m2/a` in `/Users/admin/WebstormProjects/22nd-a`, rebased onto `m1-m2` @ `589b5d9`, not pushed.

| Commit | Subject |
|---|---|
| `9d32081` | feat(daemon): socket server lifecycle, lock, hello, idle exit |
| `6a7f868` | feat(daemon): session registry and process-group kill |
| `df7d77a` | feat(daemon): attach with coalesced row-diff screen push |
| `f8917a5` | feat(client): daemon client with launch-on-demand and reconnect |
| `996deaf` | fix(daemon): clamp session grids to what clients accept (MAX_CELLS) |

The fifth commit applies the coordinator's contract update (`MAX_CELLS`, `Screen.wrapped`) after rebasing.

Final state: `cargo fmt --check` clean. `cargo clippy --workspace --all-targets -- -D warnings` clean. `cargo test --workspace` gives **121 passed, 0 failed**. Daemon crate: `tests/daemon.rs` 18 passed, `tests/client.rs` 6 passed. After every run `pgrep` found no leftover `22nd-daemon`, `sleep` or `cat` processes.

## Final test runs (`cargo test -p twenty2nd-daemon`)

- Runs 1-3 (the required three): 6/6 client and 18/18 daemon each time, about 1.3-2.0 s per suite.
- 12 more back-to-back runs: 0 failures.
- See Concerns item 6 for one unexplained failure early in A1.

## Task A1: server lifecycle

**What was built**
- `lockfile.rs`: `DaemonLock`, `try_lock(path)`. It opens with mode 0600 and calls `flock(LOCK_EX|LOCK_NB)`. `EWOULDBLOCK` returns `Ok(None)`. The holder writes its pid into the file, for humans only.
- `server.rs`: `ServerConfig { paths, idle_exit, build, probe_factory }` and `run(config)`. Startup order is as planned:
  1. `ensure()`
  2. lock (if held: return `Ok(())`, exit 0)
  3. path length check (`socket path too long (N bytes, max 103): <path>`)
  4. remove the stale socket
  5. bind, then chmod 0600
  6. accept thread
- The main thread is the 250 ms ticker. It calls `registry.tick()` and checks idleness (no clients and no sessions for `idle_exit`). It then removes the socket, drops the lock and returns.
- Peers whose `getpeereid` uid ≠ `geteuid()` are dropped.
- `pub fn log(fmt::Arguments)` writes one timestamped line to stderr.
- `conn.rs` handshake:
  - The first frame must arrive within 5 s.
  - `Hello` with protocol 1 gets `Welcome { protocol, build, pid }`.
  - Any other protocol gets `Error { req: None, "protocol mismatch: daemon 1, client N" }`, then the socket closes.
  - `Takeover` gets `Error "takeover is not supported by this daemon"`; B2 replaces this.
- `main.rs`:
  - With any argument: prints usage and exits 2. With no arguments it serves.
  - Calls `paths.ensure()`, then `dup2`s stderr onto `daemon.log` (append, 0600).
  - `TWENTY2ND_IDLE_EXIT_SECS` sets the idle timeout (default 300). `build = build_id(current_exe)`. Probe is `null_probe_factory()` (Track I wires the real one).
  - Exit codes: 0 on idle exit or when the lock is held; 1 on a fatal error, which is logged.

**TDD evidence**
- RED: 7 tests failed. The placeholder binary exits 2, so the tests reported "daemon socket never came up".
- GREEN: 7/7 passed. These are the 7 planned tests.

## Task A2: registry and process-group kill

**What was built**
- `registry.rs` has the planned API: `Registry::new(next_id, probe_factory) -> Arc<Registry>`, `spawn`, `list`, `write` (calls `probe.on_input`), `resize`, `scroll`, `kill`, `screen`, `next_id`, `subscribe`, and `RegistryEvent { Dirty, Info, Removed }`.
- Extra methods: `is_empty`, `contains`, `tick`, `KILL_GRACE` (1 s), `clamp_size` / `MAX_COLS` / `MAX_ROWS`.
- Events:
  - The session wakeup feeds `probe.on_output` and broadcasts `Dirty(id)` through a `Weak` self-reference.
  - `resize` and `scroll` also broadcast `Dirty`, because the parser does not wake on those.
  - `Info` is broadcast on spawn, and from `tick()` whenever exit, title or polled status changes against the last value sent.
  - Subscribers are unbounded `mpsc::Sender`s, pruned when a send fails. The registry never waits on a client.
- `kill`: removes the entry and broadcasts `Removed` at once. A `22nd-kill` thread then runs the kill and drops the `Session`.
- `kill.rs`:
  - `terminate(pid, fg_pgid, grace)`: SIGHUP to `-fg` (if it is not `pid`) and to `-pid`, poll every 50 ms up to `grace`, then SIGKILL both groups.
  - `terminate_while(.., alive)`: the same with a custom liveness check. The registry uses it with `session.exited().is_none()`. The daemon is the child's parent, so `kill(pid, 0)` keeps succeeding on an unreaped zombie and would wait out the full grace period.
  - `pid_exists`.
- Logging: only `spawn id=N program=<basename>` and `exit id=N code=<n|unknown>` (once per session), plus lifecycle lines (listening, idle exit, accept errors, fatal error). Input bytes, argv, env and protocol messages are never logged or formatted with `{:?}`.
- `conn.rs` got its reader dispatch and writer thread in this task, because `input_reaches_child` needs Attach. See A3.

**TDD evidence**
- RED: the 6 new tests timed out waiting for `Spawned`.
- GREEN: 13/13 passed.

## Task A3: attach and coalesced screen push

**What was built** (`conn.rs`)
- Each client gets a reader (the connection thread) and a `22nd-conn-writer` thread.
- `Out { stream, attached: HashMap<id, gen>, next_gen }` sits behind one mutex:
  - `Attach` bumps the generation (so the next send is a full screen) and nudges the writer with `Dirty(id)` on the client's own registry sender.
  - `Detach` removes the id under the same lock. So once the daemon has handled a Detach, no screen frame for that session can follow it.
- The writer loop:
  1. Block on the event channel.
  2. Drain everything queued (coalescing).
  3. Write `Info`/`Removed` first.
  4. For each dirty attached session: `diff(last_sent if same gen, registry.screen(id))`. Skip if the screen equals the last one sent. Write the frame (encoded outside the lock). Store it.
- At most one screen per session per 16 ms: sessions not yet due stay pending, and the writer wakes at the earliest due time.
- The client socket has a 10 s write timeout. A client that accepts no bytes for 10 s is disconnected (the client side reconnects). This also bounds how many events can queue for a stalled client.
- The writer polls a `closed` flag every 500 ms, so it exits even when no events arrive.

**TDD evidence**
- The 4 tests passed when first run, because the writer had already landed in A2.
- To show they catch faults, I ran mutation checks (since reverted):
  - Always sending a full screen made `attach_sends_full_screen_then_diffs` fail.
  - Not removing the id on Detach made `detach_stops_updates` fail.
- 17/17 passed.
- `stalled_client_does_not_block_session` follows the plan. Client X attaches over a raw socket and never reads. The session runs `read x; yes | head -200000; echo done`. The child's exit `Info` arrives at Y within 5 s, and Y's mirror shows `done`.

## Task A4: DaemonClient

**What was built** (`crates/client/src/daemon.rs`)
- API: `DaemonClient::connect`, `connect_or_launch`, `daemon_build`, `daemon_pid`, `impl Backend`.
- Connect: handshake with a 5 s timeout, then a synchronous `List` to seed the info map, then the `22nd-daemon-reader` thread starts.
- The reader:
  - applies `Screen` frames to the mirrors (on an apply error it clears the mirror and re-sends `Attach`, which forces a full screen);
  - applies `Info` and `Removed` to the info map;
  - routes `Spawned`, `Sessions` and `Error{req}` to the waiting request;
  - calls the wakeup after every change.
- `spawn` and `sessions` are request/response with a 5 s timeout.
- Following the coordinator's note, `attach` and `kill` check the id against the local info map and return `no such session: N` for unknown ids. To make that work, `spawn` adds a provisional info entry, since the daemon's `Info` may still be in flight.
- `attach` is idempotent.
- Launch:
  - `Command::new(exe)` with `TWENTY2ND_HOME=<paths.root>` set explicitly, stdin and stdout null, stderr appended to `daemon.log` (0600), and `pre_exec(setsid)`.
  - A reaper thread waits on the child so it never stays a zombie.
  - Connect is retried every 50 ms for 3 s.
- Reconnect:
  - On EOF or error the state becomes `Reconnecting`, and in-flight requests fail at once.
  - It retries every 200 ms. Each attempt does `Hello`, then `List`, drops mirrors of ids no longer listed, replaces the info map, re-`Attach`es the rest, and sets `Connected`.
  - After 10 s the state becomes `Lost("could not reconnect to the daemon for 10 s: <last error>")`.
- Drop sets `closed` and shuts the socket down, so the reader exits.

**TDD evidence**
- RED: compile error `unresolved import twenty2nd_client::daemon::DaemonClient`.
- GREEN: 6/6 passed. That is the 5 planned tests plus `unknown_session_is_an_error`.

## Deviations from the plan, with reasons

1. **`process_group(0)` is not used when launching the daemon.** In std, `setpgid` runs before `pre_exec`, and `setsid()` fails with EPERM for a process that already leads a group. `setsid` alone gives the daemon its own session and process group.
2. **The connection writer landed in A2, not A3.** A2's `input_reaches_child` attaches and reads the screen. A3's commit therefore holds only tests, and its RED step was shown by mutation instead.
3. **10 s write timeout on client sockets.** This is not in the plan. Without it, a client that stays stalled forever would let `Dirty` events queue without limit. Coalescing only happens when the writer runs, and it is blocked in `write`. A suspended app gets disconnected and reconnects on its own when it wakes.
4. **Extra items:**
   - `Info` is broadcast on spawn, so every client learns about new sessions.
   - Extra public helpers listed in A2.
   - Two extra tests (`unknown_session_is_an_error`, `grid_size_is_clamped_to_what_clients_accept`): 24 tests instead of 22.
5. **`stale_socket_is_replaced` no longer asserts the setup.** I removed the check that connecting to the stale socket fails. On macOS, std sets CLOEXEC after `socket()`/`bind()` in a separate step, not atomically. A daemon forked at that moment by another test briefly inherited the test's listener, and the assertion failed once. The daemon behaviour under test is unchanged.
6. **Contract update applied after the rebase.** Spawn and resize sizes are clamped to 2..=1000 cols and 1..=500 rows, which is exactly `MAX_CELLS`; there is a compile-time assert. `SessionInfo.size` reports the clamped size. Screens come only from `Session::screen()`, so `wrapped` is always set.
7. **A `Takeover` first frame gets an `Error`, not a takeover.** That handling is B2's job.

## Concerns

1. **Idle exit has a small race window.** A client that connects just as the socket is being removed gets EOF. `DaemonClient` then tries to reconnect, never relaunches, and reaches `Lost` after 10 s. The app (D/I) may want to relaunch when it sees `Lost`.
2. **Sessions spawned without a `cwd` start in the app's working directory.** The launched daemon inherits the app's environment and working directory, so `cwd: None` sessions start where the app was started. The app should always pass `cwd`.
3. **B2 note.** `conn::serve` is where `Takeover` must branch. `Registry::next_id()` and `Registry::new(next_id, ..)` are ready for the handoff.
4. **The client also reconnects on a decode error.** Under the new strict frames, any `FrameError` from the daemon triggers reconnect logic in the client; the daemon closes the connection on any `FrameError`.
5. **The 16 ms rate limit applies per client writer.** Several clients each poll `registry.screen()`, which means one snapshot per client per dirty session.
6. **One unexplained early failure.** During A1 there was one failure I could not explain, while other tracks were loading the machine; its output was not captured. It did not recur in more than 25 later runs, including the final 15 in a row with 0 failures.
