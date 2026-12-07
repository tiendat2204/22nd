# Task R4 report: daemon parking for Undo Close

Worktree `/Users/admin/WebstormProjects/22nd-rx-r4`, branch `rx-r4`.
Commits: `3f094f6` `daemon: park closed sessions for undo`, then `ec6df03` (merge of `gpui-port` at `7e97cef`, as the coordinator asked; clean, no conflicts).

## Contract (for R5 / the client)

- **Unpark ordering.** On success the asking connection gets the session's fresh `Info`, then `Unparked`. Both go through that connection's writer queue (new `RegistryEvent::Frames`), so they also come after the `Removed` its park queued there. `Report` is S7's job: it belongs in `park::unpark_reply`, between the `Info` and the `Unparked`.
- **Park.** Every connection gets `Removed(id)`, the parking one included. The writer also drops the session from each connection's `attached` set. The asking connection gets `Parked`. A retried `Park` of an already-parked id answers `Parked` again and keeps the original deadline.
- **Refusals.** These answer `Error { req: Some(req) }`:
  - an exited session ("… has exited; only a running session can be parked")
  - an unknown id (`no_such_session`)
  - a park sent while a takeover drains the daemon (`DAEMON_DRAINING`)
- **Unpark errors.** Unpark answers `no_such_session` for an unknown id, a live (not parked) id, an id being killed, and an id past its deadline (that session is then killed at once, before the tick gets to it). It gives the same answer while draining, because a takeover kills parked sessions.
- **Kill of a parked session.** `Kill` and `KillReq` work. `KillReq` answers `Killed` once the process tree is gone. While it is being killed, a parked session stays hidden from `list`.
- **Caps.** `MAX_PARKED = 16` and `MAX_PARK_TTL = 600 s`. Parking a 17th session kills the oldest by park order. A TTL above 600 s is clamped, and a TTL of 0 expires at the next tick.
- **Expiry.** `Registry::tick` (the existing 250 ms ticker) calls `expire_parked(now)`, which kills each session past its deadline. A parked session counts toward `is_empty`, so the daemon does not exit idle while one is parked. Quitting the app therefore leaves parked sessions running until their deadline.
- **Takeover.** `freeze_all` kills every parked session right after it sets `draining`. Its existing wait for `terminating` then covers those kills. Parked sessions never reach `HandoffMsg`.

## What was done

- **proto** (`msg.rs`):
  - New constants `MAX_PARKED: usize = 16` and `MAX_PARK_TTL_SECS: u32 = 600` (the controller allowed defining them in proto).
  - The doc of `ClientMsg::Park` now names both constants.
- **core** (`workspace/undo_close.rs`): `pub const MAX_PARKED: usize = twenty2nd_proto::MAX_PARKED;`. This is a re-export, so the core and daemon values cannot drift. Value and type are unchanged.
- **daemon/park.rs**:
  - Module contract docs.
  - `MAX_PARKED`, `MAX_PARK_TTL`, `clamp_ttl`.
  - A generic `Parking<T>` that tracks deadlines, park order, eviction and due ids.
  - `park()` (a wrapper) and `unpark_reply(registry, req, id) -> Vec<DaemonMsg>`.
  - Unit tests.
- **daemon/registry.rs**:
  - Parked entries leave `sessions` and go into `Inner::parked`. As a result `get`, `contains`, `list`, `tick`, attach, input, screen and `Info` all skip them without per-call checks.
  - New methods in a separate `impl Registry` block: `park(id, ttl) -> Result<()>`, `unpark(id) -> Result<SessionInfo>`, `expire_parked(now)` and the private `kill_all_parked()`.
  - `kill_then` also finds parked entries.
  - `Terminating` gained a `parked: Option<Slot>` field. It hides the session from `list`, and an unconfirmed kill parks it again with the same deadline. During draining, an unconfirmed kill puts the session back among the live ones so it is handed over, not abandoned.
- **daemon/conn.rs**:
  - The `Unpark` arm sends `RegistryEvent::Frames(unpark_reply(..))` to its own writer.
  - The writer emits those frames in order.
  - `Park` is unchanged.
- **client/in_process.rs**: parking in memory.
  - `park` hides the session, clamps the TTL and evicts the oldest past 16.
  - `unpark` returns the typed `NoSuchSession` after expiry, for an unknown id, and for an id that was never parked.
  - `kill` also kills parked sessions.
  - The ticker kills sessions past their deadline and keeps running while any are parked.
  - Parked sessions are dropped (and their children killed) with the backend, i.e. with the app.

## Tests

- **daemon unit** (`park::tests`):
  - `ttl_is_clamped_to_600`
  - `parking_evicts_oldest_and_reports_due`
  - `caps_match_the_core_and_the_wire`
  - `exited_session_cannot_be_parked`
  - `list_hides_parked` (also covers no `Info` while parked, `Removed` broadcast, kill while parked stays hidden, and the idempotent retry)
  - `unpark_after_expiry_is_no_such_session`
  - `expire_parked_kills_at_the_deadline`
  - `seventeenth_park_kills_oldest` (checks the real pid is gone)
  - `unpark_restores_the_live_session`
  - `freeze_all_kills_parked_first`
- **daemon e2e** (`tests/daemon.rs`):
  - `parked_session_killed_at_deadline` (TTL 1 s, child `sleep 1000`, gone within 1.5 s of `Parked`)
  - `unpark_restores_info_and_screen` (the other connection sees `Removed` then `Info`; attach is refused while parked; `Info` comes before `Unparked` with no `Removed` after it; the screen survives; input works)
  - `kill_of_parked_session_is_answered`
  - `exited_session_park_is_refused_on_the_wire`
  - A1's `park_and_jump_answer_unsupported_until_implemented` lost its park half and is renamed `jump_answers_unsupported_until_implemented`. P4 will touch it; on merge, keep the union.
- **handoff** (`tests/handoff.rs`): `takeover_kills_parked_first`. The parked pid is dead after the takeover, the live session is handed over, and unparking the old id on the new daemon answers `no_such_session`.
- **client unit**: `in_process_park_hides_and_unpark_restores`, `in_process_park_expires_and_is_capped`.

Gate:
- `cargo fmt --all -- --check`: ok.
- Clippy, all with `-D warnings`, after a touch and rerun for a stale shared-target proto artefact: `--workspace --all-targets` clean, `--workspace` clean, `--workspace --target x86_64-pc-windows-msvc --all-targets` clean.
- `cargo test --workspace --no-fail-fast` (shared target): 2100 passed, 5 failed.
  - All 5 failures are my new wire tests (4 in `tests/daemon.rs`, 1 in `handoff.rs`). Each failed with "parking is not supported by this daemon yet", which means `CARGO_BIN_EXE_22nd-daemon` in the shared target had been overwritten by another worktree's stub build.
  - Touching and rerunning reproduced it, because parallel worktrees keep relinking `target/debug/22nd-daemon`.
  - In a private scratch target, the same tests ran after the merge: `-p twenty2nd-daemon -p twenty2nd-client` all green (daemon lib 26, daemon e2e 35, handoff 24, client 22+8, and the rest). The scratch target has since been deleted.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `scripts/check-standalone.sh`: ok.
- app-gpui gate not run. app-gpui is untouched, and the core API is unchanged: `MAX_PARKED` keeps the same value and type.

## Deviations

- `Registry::unpark` returns `Result<SessionInfo>`, not `Result<()>`, so the connection can send that `Info` before `Unparked`. A1's `park::unpark` stub is replaced by `park::unpark_reply`.
- New `RegistryEvent::Frames(Vec<DaemonMsg>)`, a per-connection, never-broadcast event that keeps the unpark answer ordered after the `Removed`. It is a daemon-internal enum, not a wire change.
- New proto constants `MAX_PARKED` and `MAX_PARK_TTL_SECS`, and the core constant now re-exports the proto one.
- Some tests were written alongside the code, not strictly red-first.

## Concerns

1. **Shared target race.** Daemon e2e tests in the main target run whichever `22nd-daemon` binary was linked last. The review gate should rerun `cargo test -p twenty2nd-daemon` in isolation, or after merging, so it picks up this binary.
2. **S7 merge.** S7 should add the session's `Report` in `park::unpark_reply` between `Info` and `Unparked`. S7's report and notice sending must also skip parked sessions. `report::on_tick` only runs from `tick_one`, which never sees parked entries, so reports are held automatically. `RegistryEvent` gained a variant, so any new exhaustive match in S7 needs an arm.
3. **Output costs while parked.** A parked session's output still broadcasts `Dirty(id)`. Each writer drops it because the session is no longer attached. The cost is small: at most 16 sessions, and dirty events are coalesced.
4. **Unkillable parked process.** If a parked process cannot be killed (uninterruptible sleep), it stays parked, and every tick past its deadline retries the kill, logging each attempt. During a takeover it is handed over as a live, listed session. The client would then see an unknown session.
5. **In-process kill of a parked session.** The in-process `kill` forgets a parked session even when the kill is not confirmed. The session is then SIGKILLed when its handle is dropped.

## Owner hand checks

- With Undo Close on (once R5 and G5 land), close a pane running `top` and undo within 30 s. The screen should come back and keep updating.
- Close a pane, quit the app and wait more than 30 s. `ps` should no longer show the child, and the daemon should exit idle once nothing is left.
- Close a pane, then upgrade the app (takeover). The parked child should be gone and the other panes kept.

## Fix round 1

1. **HIGH: eviction leaked the oldest session's process tree.**
   - `Parking::insert` now returns the ids past the cap and leaves them parked.
   - `kill_then` is split into `begin_kill` (under the lock; `parked_only` takes the session only from `parked`, never a live one) and `run_kill` (the kill thread).
   - Park, expiry, unpark-past-deadline and takeover all go through `begin_parked_kills`, under the same lock that parks or checks the session, then through `run_parked_kills`.
   - So every evicted, expired or takeover-killed session goes into `terminating` and gets the full group kill. It is hidden from `list`, and it keeps the daemon from its idle exit until the kill is confirmed.
   - `seventeenth_park_kills_oldest` now gives the oldest session a background `sleep 1000 &` job and asserts that the job's pid is gone too.
2. **Phantom Info after Removed.**
   - `tick_one` now checks `sessions` and broadcasts `Info` under the registry lock.
   - `park` broadcasts `Removed` under the lock that moves the session out of `sessions`.
   - `unpark` computes the info outside the lock, then re-checks under the lock that the same entry is still live before it broadcasts. If the session was re-parked or killed meanwhile, unpark answers `no_such_session`.
   - Lock order is inner → subscribers. `deliver` never takes `inner`.
3. **Unkillable parked session.**
   - An unconfirmed kill parks the session again with a backoff of 10 s × the number of failed kills.
   - After `PARK_KILL_TRIES` (3) failed kills the daemon gives up: it drops the entry (which SIGKILLs and reaps the leader) and logs once, so the session no longer blocks the idle exit.
   - New test: `unconfirmed_parked_kills_back_off_then_give_up`.
4. **`parked_session_killed_at_deadline` margin.** The limit is now 2.5 s (ttl + two ticks + kill grace).

**Notes for S7**, also in the `park.rs` module doc:
- `Report` goes in `unpark_reply`, between `Info` and `Unparked`.
- The other connections also need the `Report`, after the `Info` that `Registry::unpark` broadcasts.
- Notices a parked session raises are dropped, not queued for its unpark.

**Gate:**
- Daemon tests in a private target, deleted afterwards: all pass. That is lib 27, daemon e2e 35 (including the 5 wire tests), handoff 24, plus client 12, detail 5, fdpass 7, panic 1 and search 5. Daemon clippy is clean.
- Shared target: fmt ok, and the three clippy runs are clean.
- `cargo test --workspace --no-fail-fast`: 2108 passed, 0 failed (no stale-binary failures this time).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed. `scripts/check-standalone.sh`: ok.
