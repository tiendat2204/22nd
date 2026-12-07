# Task F6 report: ports chip (Rex `terminal.ports_changed`)

Branch `rx-f6` (worktree `D:/bai tap/22nd-rx-f6`), merged with gpui-port 0d6e59a as the coordinator asked (no rebase).
Commits: `14d3c3d` WIP (the proto tests), `e8dd39e` merge gpui-port, `1de6d89` the feature.

## Design

**What I built.** The MVP from f-batch.md:
- **Daemon.** The daemon polls each live session's listening TCP ports every 2 s. It does this only while a client is connected, and reports the set when it changes.
- **Core.** Core keeps the ports per session.
- **gpui header.** The pane header shows a chip, `:5173` or `:3000 +1`. A click opens `http://localhost:<first port>`.

**How ports are found.** I used `proc_pidinfo`/`proc_pidfdinfo` through libc, not `lsof`. It is the more robust choice:
- No child process and no timeout to manage.
- No dependence on lsof's output format.
- A poll costs about 1 ms: one `proc_listallpids`, one `getsid` per process, then one `PROC_PIDLISTFDS` plus one `PROC_PIDFDSOCKETINFO` per socket fd. The fd calls run only for the session's own processes. A poll every 2 s keeps the idle CPU of `measure-rss.sh` with a client attached negligible.

The `libc` crate lacks `socket_fdinfo`, so `crates/agent/src/ports.rs` declares the XNU `sys/proc_info.h` layout as `repr(C)`. Compile-time asserts check it: the size is 792 (`PROC_PIDFDSOCKETINFO_SIZE`), and the offsets of `psi`, `soi_kind`, `soi_proto`, `tcpsi_state` and `insi_lport` are pinned. The asserts also compile in host tests.

A socket counts when `soi_kind == SOCKINFO_TCP` and `tcpsi_state == TSI_S_LISTEN`, for IPv4 or IPv6. The port is `ntohs(insi_lport)`. The set is sorted, deduplicated (a dual-stack listener shows twice), has no 0, and holds at most 32 ports.

**Which processes belong to a session.** The kill path's rule: processes whose session id is the leader's pid, which is everything the shell started that did not call `setsid`. Only leaders that have not exited are used. An exited session's ports become empty, because its id no longer names its processes.

**Where it runs.** The poll runs on the daemon's existing ticker thread (`server.rs`), not a new thread. It is gated by `clients > 0` and `PORTS_POLL` = 2 s, and wrapped in `survive`. It never runs on a session thread. It takes only the registry lock (to copy the session list) and each entry's own small `ports` mutex.

**Protocol.** I appended `DaemonMsg::Ports { session: SessionId, ports: Vec<u16> }` as variant **15**, at the end of `DaemonMsg`. Nothing else in the protocol changed:
- `PROTOCOL_VERSION` stays 7 and `HANDOFF_VERSION` stays 4. The ports are not part of the handoff: a new daemon re-polls them.
- The golden bytes of existing variants are unchanged.
- New golden bytes: `Ports{300,[80,5173]}` = `[15, 0xac,0x02, 2, 80, 0xb5,0x28]`. The doc comment for version 7 now lists the variant.

**Flow.**
1. `registry.poll_ports()` broadcasts a coalesced `RegistryEvent::Ports(id)` (a new `Coalescer::take_ports`, like `Report`).
2. The connection writer sends `DaemonMsg::Ports` with the latest set. `Attach` also queues a `Ports`, so a client attaching later gets the current set at once.
3. The client (`twenty2nd-client`) stores it in `ReportCache` for known sessions only. It is forgotten on Removed, Killed, Parked or an epoch change.
4. Core reads it through a new `Backend::ports(id) -> Vec<u16>`. The default is empty, so the in-process backend, Windows and egui have no ports.
5. The core link forwards it, scoped by epoch.

**Core.**
- A new `Features::ports_chip` flag: on in `GPUI`, off in `NONE`.
- `WorkspaceCore::pane_ports(session)`: empty with the flag off or for a provisional session.
- Pure helpers in `workspace/models.rs`: `ports_chip_text`, `port_url`, and `ports_chip_fits`. The last keeps the title at `min(title_w, HEADER_TITLE_MIN)`, so the chip goes before any button. Constants `HEADER_CHIP_H/PAD_X/GAP`.
- No setting, no Command, no change to `diagnostics.rs`.

**gpui (`shell/header.rs`).**
- `HeaderPlan.ports: Option<PortsChip { text, rect, url, tip }>`, placed just left of the status text and mark.
- The chip has a mono 11 pt dim label, a `rule` border and a `surface` plate on hover.
- Its tooltip reads `Open <url>`, and lists every port when there are more.
- A click calls `cx.open_url(url)` and stops propagation, so the pane is not focused.
- It is recorded as `hdr-<pane>-ports` for the harness.

**Left for later:**
- Linux port lookup (`/proc/net/tcp` plus fd inodes). On Linux the daemon reports nothing.
- Polling only the sessions a client mirrors. Today every live session is polled while any client is connected.
- A menu to choose among several ports. Today the chip opens the first (lowest) port, and the tooltip lists the rest.
- Filtering ports that agents open, such as an OAuth callback.

## Tests (red → green)

| Test | Crate | Red | Green |
|---|---|---|---|
| `frame_round_trip` (+2 `Ports`), `wire_layout_is_pinned` (+golden), `new_variants_are_appended` (+index 15) | proto | did not compile (WIP commit 14d3c3d) | green |
| `ports_chip_text_and_url`, `ports_chip_fits_only_beside_a_whole_title`, `pane_ports_need_the_feature` | core | 9 compile errors: missing fns, flag, `set_ports` | green |
| `normalize_sorts_dedups_drops_zero_and_caps`, `lport_is_network_byte_order`, `no_leaders_no_ports`, plus the XNU layout const-asserts | agent | written with the module | green on the host |
| `ports_follow_the_latest_set_and_are_forgotten_with_the_session` | client (`reports.rs`) | written with the code | green on the host |
| `daemon_client_keeps_ports_of_known_sessions` | client (`daemon.rs`, Unix) | | **Mac** |
| `own_listener_is_found_and_a_connection_is_not` | agent (macOS) | | **Mac** |
| `poll_finds_a_child_listener_and_broadcasts_changes_once` | daemon (`registry.rs`, macOS) | | **Mac** |
| `listening_port_reaches_attached_clients` | daemon (`tests/daemon.rs`, macOS) | | **Mac** |
| `ports_chip_shows_first_port_and_count` | app-gpui (`tests/header.rs`) | | **Mac** |

## Gate (all run here, Windows)

- `cargo fmt --all -- --check` at the root and in `crates/app-gpui`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (target dir `f6`): Finished, no warnings.
- `cargo test -p twenty2nd-proto`: 22 + 15 passed.
- `cargo test -p twenty2nd-agent`: 23 passed.
- `cargo test -p twenty2nd-client`: 4 + 3 passed.
- `cargo test -p twenty2nd-core`: 827 passed, 8 failed. These are the 8 known G30 Windows failures: `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`, `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`, `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`, `plan_covers_every_leaf_in_order`. None is in code this task touched.
- macOS cross-clippy, `CARGO_TARGET_DIR=…/mac-check`: `cargo clippy -p twenty2nd-daemon -p twenty2nd-agent -p twenty2nd-client -p twenty2nd-proto -p twenty2nd-core --all-targets --target aarch64-apple-darwin -- -D warnings` finished clean. Core and client are included because `daemon.rs` and `link.rs` are `cfg(unix)`.
- gpui cross-clippy, in `crates/app-gpui` with `…/gpui-mac-check`: `cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings` finished clean.
- Term was not touched, so no ghostty clippy was needed.

## Run on the Mac

- `cargo test -p twenty2nd-agent ports`: the real `proc_pidfdinfo` path. This is the test that matters for the hand-declared struct layout.
- `cargo test -p twenty2nd-daemon poll_finds_a_child_listener_and_broadcasts_changes_once`
- `cargo test -p twenty2nd-daemon --test daemon listening_port_reaches_attached_clients`
- `cargo test -p twenty2nd-client daemon_client_keeps_ports_of_known_sessions`
- In `crates/app-gpui`: `scripts/cargo.sh test --test header ports_chip_shows_first_port_and_count`, then the full GPUI gate from the handoff.
- `scripts/measure-rss.sh --app gpui`: the idle CPU should be unchanged.
- **Hand check.** In a gpui pane, run `python3 -m http.server 8000`. Within 2 s the header shows `:8000`, and clicking it opens `http://localhost:8000` in the browser. Ctrl-C the server and the chip disappears.

## Notes

- `docs/handoff/gpui-parity.md` was not updated: there is no existing row for this feature.
- A pid/sid reuse between the exited check and the scan could at worst show a wrong chip for one poll. The kill path holds the stricter rules, and nothing is signalled here.

## Fix round 1 (review: "Needs fixes", `task-F6-review.md`)

Commit `fb907a7` on `rx-f6`. gpui-port was not merged again.

**I1, an undecodable daemon frame (blocked the merge).**
- **proto (`frame.rs`).** New `read_payload` reads one frame's payload whole, without decoding it; `read_frame` is now `read_payload` followed by `decode_payload`. The docs now say that a `Decode` error comes only after the whole payload was read, so the stream stays framed.
- **client (`daemon.rs`).** A new `Shared::next_msg` is used by both `read_loop` and the `resync` list loop. A `DaemonMsg` this build cannot decode is skipped and counted in `Shared::skipped_frames`. It is logged with only its variant index and byte length, never the payload, on the 1st, 2nd, 4th, 8th… skip so a stale build cannot flood the log.
- **Broken streams still reconnect.** An I/O error, a bad length (`TooLarge`) or EOF still returns an error, and the reader reconnects as before.
- **Effect.** Clients built from F6 on survive F1's variant 16 and any later appended variant.

**Minors fixed:**
- **gpui narrow-header test.** It now gives the panes long titles and walks the widths 1400/1000/900/820. Any header that dropped a button must have no chip, and at least one such header must occur. At least one wide header must keep its chip. An inverted `ports_chip_fits`, or a check that never ran, now fails the test. The reasoning: a dropped button means there was less room than the title minimum plus 28 pt, and the chip needs the title minimum plus 8 pt plus at least 45 pt.
- **Pure socket-info fixture.** `xnu::listen_port(&SocketFdInfo, n)` is factored out and tested on raw 792-byte buffers, with bytes written at XNU's offsets:
  - TCP LISTEN on IPv4 (5173) and on IPv6 (8080) are found.
  - Port `0x1234` reads back unswapped.
  - ESTABLISHED is ignored.
  - A non-TCP kind is ignored.
  - A short answer (`n` = 784) or a failed call (`n` = -1) gives nothing.
- **Per-poll cap.** `MAX_SOCKET_LOOKUPS` = 2000 `proc_pidfdinfo` calls per poll, shared by all sessions, through the pure `scan_sockets(sockets, &mut budget, probe)`. The per-process `MAX_FDS` of 4096 stays.

**Tests (red → green):**

| Test | Crate | Where it runs |
|---|---|---|
| `undecodable_frame_leaves_the_stream_framed` | proto | host |
| `socket_info_fixture_reads_listeners_only` | agent | host |
| `socket_lookups_stop_at_the_budget` | agent | host |
| `unknown_variant_is_skipped_and_the_connection_stays` | client (`daemon.rs`, Unix) | **Mac** |

The client test is: Ports → unknown variant 200 → Notice. Both known frames arrive, one frame is skipped, the state stays Connected and the reader keeps going. Then a length of `u32::MAX` ends the reader.

**Gate (Windows):**
- fmt is clean at the root and in app-gpui. Workspace clippy is clean.
- proto: 22 + 16 passed. agent: 25 passed. client: 4 + 3 passed.
- core: 827 passed, 8 failed, the same 8 known G30 Windows failures.
- macOS cross-clippy is clean for daemon, agent, client, proto and core (target dir `mac-check`). The gpui cross-clippy is clean.

**Run on the Mac, in addition:**
- `cargo test -p twenty2nd-client unknown_variant_is_skipped_and_the_connection_stays`
- `cargo test -p twenty2nd-agent ports`
- `ports_chip_shows_first_port_and_count` in app-gpui `tests/header.rs`, which was changed in this round.

### KNOWN-GAPS (for the controller's list)

- **Apps built before F6 must be quit before an F6+ daemon runs.** A build before F6 cannot decode `DaemonMsg::Ports` and reconnects in a loop: every 200 ms it lists, attaches and redraws, until it is quit. The daemon cannot tell builds apart: `Hello.build` is the package version, and the protocol stays 7. Builds from F6 on skip unknown variants.
- **Servers outside the shell's session get no chip:**
  - `setsid` and `daemon(3)` servers;
  - anything started inside tmux or screen in the pane;
  - `brew services` and launchd jobs;
  - `docker run -p` (the listener is in Docker Desktop's backend);
  - servers under `sudo` (another uid, so `proc_pidinfo` returns EPERM).

  `nohup` jobs and ordinary children (`npm run dev`, vite, `python -m http.server`) are found.
- **A server bound to one non-loopback address** (`vite --host 192.168.1.5`) gets a chip whose `http://localhost:<port>` is refused. Later: skip listeners whose `insi_laddr` is neither unspecified nor loopback, or open the bound address.
- **Linux:** no port lookup (`/proc/net/tcp` plus fd inodes is later).
- **Poll scope:** every live session is polled while any client is connected, including when only the egui app, which shows no chip, is connected.
