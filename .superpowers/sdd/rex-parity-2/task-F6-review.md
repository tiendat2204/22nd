# Task F6 review: ports chip (rx-f6, 1de6d89)

Reviewed: `git diff 0d6e59a...rx-f6` (21 files; the code is in agent, daemon, proto, client, core and app-gpui), against
`f-batch.md` F6, `common.md` and `task-F6-report.md`. The daemon, `agent::ports` and app-gpui are macOS-only, so I
read them and did not run them. I did not run cargo: no question needed a run. The author's gate lines are taken as
reported.

## Critical

None.

## Important

1. **A protocol-7 client built before F6 cannot decode variant 15 and reconnects forever.**
   - Where: `crates/client/src/daemon.rs:632-646`. `read_loop` treats every `read_frame` error as a lost connection,
     including `FrameError::Decode`. The daemon sends the new variant from `crates/daemon/src/conn.rs:279` (every
     `Attach`) and from `registry.rs:413` (`poll_ports` broadcasts to every connection).
   - Scenario: main (b79d210) is already at protocol 7. The owner has a build from main or from gpui-port before F6
     open, such as the egui app, which uses the daemon on macOS. They start an F6 build.
     1. `connect_upgrading` sees another build id and takes the daemon over.
     2. The old app's reader reconnects. `Hello` passes, because the protocol is still 7.
     3. `resync` re-attaches every mirror, and the daemon answers each `Attach` with `Ports` (index 15).
     4. The old client fails to decode it with `FrameError::Decode` and reconnects. Back to step 3.
   - Result: every 200 ms (`RECONNECT_RETRY`) the old app lists, attaches and redraws each screen in full, and its
     panes flip between Reconnecting and Connected until it is quit. The rex-adopt plan's guarantee no longer holds:
     "an old client never receives a variant it cannot decode because the daemon rejects its Hello". Appending without
     a bump is exactly the case it misses.
   - Nothing on the daemon side can tell clients apart without a protocol change. `Hello.build` is `CARGO_PKG_VERSION`,
     so builds are not ordered. Builds from before F6 stay affected whatever this branch does.
   - Fix: in `read_loop`, on `Err(FrameError::Decode(_))` skip the frame and keep reading. The payload was read in
     full, so the stream stays framed. This lets F6-era clients survive F1's variant 16 and later appends. Also add a
     controller note to KNOWN-GAPS: "quit apps built before F6 before running an F6+ build".

## Minor

1. **Session membership misses detached servers (a known gap; say so in KNOWN-GAPS).**
   - Where: `crates/agent/src/ports.rs:271-273`. A process is in the session when `getsid(pid)` equals the leader's pid.
   - Not missed: `nohup` does not call `setsid`, so `nohup vite &` stays in the session and is found. So are `vite`,
     `next dev`, `python -m http.server` and `npm run dev`, which are ordinary children.
   - Missed, so no chip:
     - `setsid`/`daemon(3)` servers.
     - Anything started inside tmux or screen in the pane: their server process calls `setsid`.
     - `brew services` and launchd jobs.
     - `docker run -p 8080:80`: the listener belongs to Docker Desktop's backend, not to the session.
     - Servers run under `sudo`: `proc_pidinfo` returns EPERM for another uid, and the code skips them silently.
   - Pid reuse is not a problem:
     - While the leader is unreaped its pid cannot be handed out.
     - After it is reaped, `exited()` is `Some` and the session reports `[]`.
     - XNU does not reuse a pid that still names a live session or process group, so orphans keep it reserved.
     - Leaders adopted after a takeover can only be seen exited at the next tick. In that window of 250 ms or less, a
       wrapped-around pid could show a wrong chip for one poll, as the report says. That is negligible.
2. **The narrow-pane check in the gpui test can pass without testing anything.**
   - Where: `crates/app-gpui/tests/header.rs:298-307`. After `h.resize(520.0, 700.0)` the loop asserts only
     `if let Some(chip)`.
   - Scenario: if `ports_chip_fits` were inverted, or never ran, the test would still pass.
   - Fix: assert `plan.ports.is_none()` for at least one pane at a width where `HEADER_TITLE_MIN + gap + chip` cannot
     fit. Also assert the chip is still there at the full width, which the first half already does.
3. **The struct decode has no pure fixture test.**
   - Where: `crates/agent/src/ports.rs:250-256`. The design asked for "the parser on fixture output (pure)". With
     `proc_pidfdinfo` there is no text to parse. Only the const asserts (size and five offsets) and the Mac test check
     the read path.
   - Fix (optional): factor out `fn listen_port(&SocketFdInfo) -> Option<u16>`. Test it on a zeroed struct with
     `soi_kind = 2`, `tcpsi_state = 1` and `insi_lport` holding big-endian bytes, plus the negative cases:
     `soi_kind = 1` (UDP or IN), `tcpsi_state = 4` (ESTABLISHED) and a short `n`.
4. **A server bound to one non-loopback address gets a chip that does not work.**
   - Where: `crates/agent/src/ports.rs:254`. Every TCP LISTEN socket counts, whatever its `insi_laddr`.
   - Scenario: `vite --host 192.168.1.5` shows `:5173`, but `http://localhost:5173` is refused.
   - Fix: skip listeners whose local address is neither unspecified nor loopback (`insi_vflag` with `insi_laddr`),
     or note it as a gap.
5. **Poll cost has no bound per poll on the ticker thread.**
   - Where: `ports.rs:183` and `:233-257`, on the ticker thread through `server.rs:247`.
   - Scenario: a session runs 8 worker processes with about 4,000 open sockets each, as in a load test. Each poll
     makes about 32,000 `proc_pidfdinfo` calls on the thread that also detects exits and idleness, which delays ticks
     by tens of ms every 2 s.
   - Other points:
     - The cost over every process on the system is one `getsid` each, which is cheap. The fd calls scale only with
       the session's processes.
     - Panics are caught (`survive("ports")`).
     - The poll also runs while only the egui app, which never shows the chip, is connected.
   - Fix: cap the socket-info calls per poll (for example 2,000), or stop reading a process's fds once one listener is
     found past the first N. Optional.

## What was checked and holds

- **XNU layout, checked against Apple's public `bsd/sys/proc_info.h`** (apple-oss-distributions/xnu main, read only,
  nothing copied):
  - `proc_fileinfo` is 24 bytes: `off_t fi_offset` at 8.
  - `vinfo_stat` is 136 bytes: 8 time fields and `vst_qspare[2]`.
  - `sockbuf_info` is 24 bytes.
  - `in_sockinfo` is 80 bytes: `rfu_1` at 28, `insi_faddr` and `insi_laddr` at 32 and 48 (4-aligned `in6_addr`),
    `insi_v4` at 64, `insi_v6` at 68 to 80.
  - `tcp_sockinfo` is 120 bytes: `tcpsi_state` at 80, `TSI_T_NTIMERS = 4`, `tcpsi_tp` at 112.
  - `socket_info`: `soi_kind` at 232 and `soi_proto` at 240. The largest union arm is `un_sockinfo`: 16 + 2 × 255
    (`SOCK_MAXADDRLEN`) = 526, padded to 528.
  - Total: 24 + 768 = 792 = `PROC_PIDFDSOCKETINFO_SIZE`.
  - Constants: `SOCKINFO_TCP = 2` covers both IPv4 and IPv6 TCP, `TSI_S_LISTEN = 1`, `PROC_PIDFDSOCKETINFO = 3`.
  - `SoiProto` keeps the union's alignment of 8 through `TcpSockinfo`'s `u64`. Reading `pri_tcp` only when
    `soi_kind == SOCKINFO_TCP` is the correct arm.
- **Port byte order**: the kernel copies `inp_lport`, an `in_port_t` in network order, into the `int`.
  `u16::from_be(lport as u16)` is correct, and the test builds the value the same way.
- **Dual stack**: a `::` listener and a `0.0.0.0` listener on the same port dedup to one entry.
- **Buffers**:
  - `proc_listallpids` returns a count, not bytes. It gets 64 spare slots, and the result is truncated to what came
    back.
  - `PROC_PIDLISTFDS` with a null buffer returns `(fd_nfiles + 20) * 8`. That is the table size, an upper bound.
  - The second call is truncated to `got / rec`, so a short read is handled. If the fd table grows between the two
    calls, the extra fds are missed for one poll; that is harmless.
  - `n == 0` gives a zero-size call, which fails and returns empty.
  - A `proc_pidfdinfo` result other than 792 bytes is skipped.
- **No UB found**:
  - `info` is zeroed and on the stack, so it is aligned.
  - The `fds` entries are initialised.
  - Every pid comes from `proc_listallpids`, is greater than 1, and belongs to a leader's session.
  - EPERM and ESRCH return 0 or -1, and both paths return empty.
- **Daemon**:
  - The poll runs only with `clients > 0`, on the existing ticker, every 2 s, inside `survive`.
  - The registry lock is held only to copy the list.
  - Change detection compares sorted vectors. An exited leader gives `[]` and one broadcast.
  - `Coalescer` handles `Ports` the same way as `Report`, and `Removed` clears it.
  - `Attach` always queues `Ports`, so a late client gets the current set. If clients reconnect after a gap, that set
    can be stale until the next poll, which comes within 250 ms because `ports_due` is already past.
  - Parked sessions are not polled.
  - A takeover re-polls, and handoff is untouched.
- **Proto**:
  - Variant 15 is at the end of `DaemonMsg`, and `PROTOCOL_VERSION` stays 7.
  - The golden bytes `[15, 0xac,0x02, 2, 80, 0xb5,0x28]` and the empty case are correct postcard varints.
  - `frame_round_trip` covers `u16::MAX` and an empty set.
  - No existing golden bytes changed.
  - Nothing reachable from `HandoffMsg` changed.
- **Client and core**:
  - `ReportCache` keeps only non-empty sets, for known sessions, and forgets them on Removed, retain and clear (epoch).
  - `ScopedLink` returns empty off-epoch.
  - `Backend::ports` defaults to empty, so the in-process backend, Windows and egui have none.
  - `Features::ports_chip` is on in `GPUI` and off in `NONE`. `pane_ports` checks both the flag and provisional ids.
  - No file under `crates/app` changed.
  - No new dependency and no logging.
- **gpui chip**:
  - The URL is `format!("http://localhost:{port}")` from a `u16`, with nothing user-controlled in it.
  - The click closure only calls `cx.open_url`, so there is no core access in it and no SharedCore issue. The plan is
    built from `&WorkspaceCore` during render.
  - `on_mouse_down` stops propagation, so no pane focus and no header drag starts.
  - The chip is placed after the buttons, mark and status, so it can never displace them. `ports_chip_fits` keeps
    `min(title_w, HEADER_TITLE_MIN)` for the title.

## Verdict

**Needs fixes.** Important 1 only: make the client skip undecodable frames instead of reconnecting. The fix is a few
lines in `read_loop`. The controller should also note, at merge, that builds from before F6 must be quit before an F6+
build runs. The Minor items do not block.
