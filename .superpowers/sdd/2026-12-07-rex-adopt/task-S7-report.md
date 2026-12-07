# Task S7 report: report and notice transport (daemon → client), foreground-exit rule, hook tokens

Worktree `/Users/admin/WebstormProjects/22nd-rx-s7`, branch `rx-s7`. The base was `b2ea31e`; `gpui-port` `7e97cef` (A0b) was merged in by fast-forward before the gate.
Commit: `b6b8f97 daemon: program reports and notices to clients`. Not pushed.

## What was done

### Daemon: reports and notices (`report.rs`, `registry.rs`, `conn.rs`)

- **`RegistryEvent::Report(SessionId)`** is coalesced like `Dirty`: the `Coalescer` keeps a `report` set, so at most one is queued per session per connection. The consumer calls `Coalescer::take_report(id)`.
- **`RegistryEvent::Notice(SessionId, TermNotice)`** is bounded per connection. The `Coalescer` counts notices it has sent and not yet taken. Once `MAX_QUEUED_NOTICES = 8` are queued, later notices are dropped. `take_notice()` frees a place. `Removed` also clears the session's queued report.
- **Per-session state:** `Entry::report: Mutex<report::ReportState>` holds:
  - the hook token
  - the hook `Records`
  - the last hook accept stamp
  - the last `report_gen` folded in
  - the remembered foreground pgid
  - the current `SessionReport`
  - the `announced` and `exit_seen` flags

  The state dies with the entry, so nothing leaks after a kill.
- **Folding:** `SessionReport { program: merge(session.program(), hook.view()), cwd: session.cwd() }`. `merge` keeps the more urgent view (Blocked > Error > Working > Done > Idle). On a tie the hook's view wins.
- **Info before Report:**
  - `report::announce` runs right after the spawn's `Info` broadcast, and in `insert_adopted` after `tick_one` has broadcast `Info`.
  - Until a session is announced, no `Report` is broadcast for it and its notices stay queued in the session.
  - `Registry::report(id)` returns the current report.
- **The connection sends `DaemonMsg::Report`:**
  - **on change:** the writer gets `Report(id)` and sends the latest `registry.report(id)`;
  - **on `Attach`:** the reader queues `Report(id)` on its own channel after the `Dirty`;
  - **after `List`:** the reader writes `Sessions` itself, then queues `Report(id)` for every listed session. These reports therefore always follow `Sessions` on the wire, and a newer report can never be overtaken by an older one.
  - `Notice` frames are sent as they arrive.
- **`report::on_tick(registry, id, entry)`** (its signature changed from the scaffold's `on_tick(&Entry)`):
  - On child exit: forget the token, run `on_exit` on the hook records, and fold.
  - Fold again when `report_gen` changed.
  - **Foreground-exit rule:** while the folded view is live (idle, working or blocked), remember the foreground pgid seen first. When the pgid changes, call `session.drop_live_records()`, run `on_exit` on the hook records, and fold.
  - Broadcast `Report` on change. Once the session is announced, broadcast `take_notices()` one by one.
- **Helpers in `registry.rs`:**
  - `broadcast` and `get` are now `pub(crate)`.
  - New: `entries()`, `set_hook_socket(PathBuf)`, `report(id)`.
  - `server::serve` sets the hook socket to `paths.socket()`.

### Daemon: hook tokens (`hook.rs`, `server.rs`)

- **Issued at spawn:** `hook::prepare_spawn(&mut CommandSpec, socket)`.
  - It always strips `TWENTY2ND_HOOK_SOCKET` and `TWENTY2ND_HOOK_TOKEN` from the spec's `env` and adds both to `env_remove`. A client cannot choose a token, and a daemon started from inside a 22nd terminal does not pass its parent's token on.
  - It issues a token only when the spec's env has a non-empty `TWENTY2ND_AGENT_HOOKS` or `TWENTY2ND_CODEX_HOOK` (`hook::HOOK_REQUEST_ENV`) and the daemon has a socket.
  - The token is 16 bytes from `libc::arc4random_buf`. The function then sets `TWENTY2ND_HOOK_SOCKET=<daemon.sock>` and `TWENTY2ND_HOOK_TOKEN=<to_hex()>`.
- **Forgotten** on child exit (in `on_tick`) and with the entry on kill or takeover.
- **Lookup:** `on_hook_report(registry, token, body, stamp)` works as follows.
  1. It runs `program::parse_report`. Errors and `Query` are dropped, since there is no way to reply.
  2. It compares the token against every live session's token with `HookToken::ct_eq`, without stopping at the first match.
  3. It calls `report::apply_hook`, which does `Records::apply(report, stamp)` and then folds and broadcasts.
  4. Nothing is logged at any step.
- **Arrival order:**
  - `hook::accept_stamp()` is a strictly increasing `AtomicU64` counter. `server::accept_one` takes the stamp on the accept thread, before it spawns the connection thread, and passes it to the new `conn::serve_stamped`. `conn::serve` keeps its signature and stamps on entry.
  - `apply_hook` drops a report whose stamp is not newer than the last one applied to that session, so a late PreToolUse cannot overwrite the PermissionRequest that followed it.

### Bug fixed in A1b's handshake (`conn.rs`)

`handshake` called `stream.set_read_timeout(...)?`. On macOS this fails with EINVAL once the peer has closed its socket, and the hook client (`send_report`) closes right after writing its frame. **Every real hook report was dropped silently.** A1b's tests did not catch it: the unit test only shuts down the write side, and the integration test does not check that the report was applied.

The fix ignores that one error and reads anyway: a peer that has shut down cannot stall the read. New test `hook_report_from_a_peer_already_gone_is_still_read`, verified red without the fix and green with it.

### Client (`in_process.rs`)

- `InProcessBackend::report` builds a `SessionReport` from the session's `program()` and `cwd()`. It returns `None` when the report is empty.
- `take_notices` collects `take_notices()` from every session.
- In-process sessions get no hooks: they need the daemon socket.
- `daemon.rs` needed no change: A1 already decodes `Report` / `Notice` and drops them for unknown ids.

## Token interface for S9 (to consume)

- **What S9 must do:** put `TWENTY2ND_AGENT_HOOKS` (Claude) and, when opted in, `TWENTY2ND_CODEX_HOOK` (non-empty) into the `SpawnSpec` env. This already happens through `feature_env` / `codex_hook_env` (A0 / A0b).
- **What the daemon then does:** at spawn it sets both variables in the session's environment:
  - `TWENTY2ND_HOOK_SOCKET` (`twenty2nd_proto::hook::HOOK_SOCKET_ENV`): the absolute `daemon.sock` path;
  - `TWENTY2ND_HOOK_TOKEN` (`HOOK_TOKEN_ENV`): `HookToken::to_hex()`, 32 lowercase hex digits.
- **The shim exports nothing.** The shim, the agent and the `22nd-daemon hook` children inherit both variables from the session. The shim must not overwrite or unset them. The token never appears on argv.
- **Sessions without hooks get neither variable:**
  - sessions that did not ask for hooks;
  - in-process sessions;
  - spawns where the socket path is not UTF-8.

  The hook then exits 0 silently (S5).
- **Lifetime:** one token per session, valid until the session's child exits. It is not carried across a daemon takeover (see Concerns).

## Tests

New tests:
- daemon unit tests:
  - `hook::tests::token_and_socket_are_exported_only_when_hooks_are_asked_for`
  - `hook_report_reaches_only_the_session_with_its_token`
  - `hook_reports_apply_in_accept_order`
  - `token_is_forgotten_when_the_session_exits`
  - `report::tests::merge_prefers_the_more_urgent_then_the_hook`
  - `report_events_coalesce_and_notices_are_bounded_per_connection` (the brief's `notices_reach_client_bounded`, at the coalescer level)
  - `foreground_change_drops_working_record`: a real `sh -i`; `sleep 30` takes the foreground and the working record is dropped; a done record survives a later foreground change.
  - `report_and_notice_never_reach_handoff`: the `HandoffMsg::Session` bytes (with pid zeroed) of a session that has hook records and OSC 7501 / 9 output equal those of a session without them, and contain no "secret".
  - `conn::tests::hook_report_from_a_peer_already_gone_is_still_read`
- daemon integration tests (`tests/daemon.rs`, real binary):
  - `client_sees_report_after_attach_and_change`:
    - the session's env carries the socket and token;
    - a plain session has neither;
    - a `send_report` reaches the attached client;
    - a second client gets the report on attach after `List`;
    - a change reaches both clients;
    - a wrong token changes nothing.
  - `terminal_report_and_notices_reach_client_bounded`: `#[ignore = "needs S6"]`.
- client: `in_process_quiet_session_reports_nothing`; `in_process_serves_reports` is `#[ignore = "needs S6"]`.

Gate results:
- `cargo fmt --check`: ok.
- clippy ×3 (`--workspace --all-targets`, `--workspace`, Windows `--all-targets`, all `-D warnings`): clean.
- `cargo test -p twenty2nd-daemon --lib`: 26 passed.
- client lib `in_process`: 5 passed, 1 ignored.
- `--test daemon client_sees_report…`: passed.
- `cargo test --workspace --no-fail-fast`: 85 result lines, 2014 passed, 10 ignored, 2 failed. Both failures came from the environment, not the code:
  - `client_sees_report_after_attach_and_change` failed because another worktree's build overwrote the shared `target/debug/22nd-daemon` mid-run (the socket variable was empty, so the binary lacked S7). In a private target dir (`cargo test -p twenty2nd-daemon -p twenty2nd-client`), everything passed: daemon lib 25; `--test daemon` 32 passed, 1 ignored; `client` 12; `handoff` 23; client lib 21 passed, 1 ignored.
  - The egui flake `run_to_wait_notifies_once_unread_dot_clears_on_select` passed on rerun.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `check-standalone`: ok.
- `git diff b2ea31e..HEAD -- crates/app crates/ui`: empty.
- app-gpui gate: not run. app-gpui was not touched and the core API did not change.

## Deviations

1. **Hook records live in the daemon, not in `Session`.** The scaffold has no `Session` method to apply an outside report, and the `term` session files belong to S6, which runs in parallel. The daemon therefore keeps its own `Records` per session for hooks, fed through the same `parse_report` → `Records::apply` path, and folds it with `session.program()`.

   Consequences:
   - The hook records do not see OSC 133 `on_prompt` or RIS.
   - They are cleared by the foreground-exit rule, by child exit and by the hook's own `clear` (Claude `SessionEnd`).

   If the owner wants one store, a `Session::apply_report(Report)` scaffold method would be needed; `apply_hook` would then call it.
2. **`report::on_tick` signature** changed to `(registry, id, entry)`. The only caller is `tick_one`.
3. **`conn::serve_stamped`** was added, and `server::accept_one` uses it. `serve` keeps its signature.
4. **Reports are also sent after `List`,** so a newly started app sees existing statuses without attaching every session.
5. **The A1b handshake fix** above is in `conn.rs`, not one of S7's listed functions.
6. **Tokens are issued only for spawns that ask for hooks** (not for every spawn), so unused tokens never exist.
7. **Two tests are `#[ignore]` until S6** (terminal path and in-process). The coordinator should un-ignore them after S6 merges.
8. **TDD order:** the tests were written right after the code, except the EINVAL fix, which was run red first.

## Concerns

1. **The token is lost on a daemon takeover.** `HANDOFF_VERSION` stays 3, so after an upgrade, hooks of adopted sessions report nothing until a new spawn. → KNOWN-GAPS at X1. A fix needs either a handoff field or a token derived from a persisted secret.
2. **The foreground rule is coarse.** "Live" is judged on the folded view. A program that hands the terminal to a child job (an editor started with job control) drops its working record. Claude's Bash tools do not take the foreground.
3. **A one-tick window remains** (≤ 250 ms) between a program's exit and the drop of its working record.
4. **R4 merge:** `registry.rs` and `conn.rs` are both touched. The `RegistryEvent` match arms in `write_loop` and `Subscriber::deliver`, and the `Entry` field, need the union. R4's "hold Info / Report while parked" should also gate `Report` / `Notice` (and `announce`), and must send `registry.report(id)` before `Unparked`.
5. **Shared target race:** during this task, another worktree's build overwrote `target/debug/22nd-daemon` mid-run, and a workspace test run once lost rlibs (55 doctest targets failed with missing externs). Both were reruns, not code failures.

## Owner hand checks

- After S9 merges, inside a 22nd terminal with Features on, run `env | grep TWENTY2ND_HOOK`: it shows the socket and a 32-hex token. In a plain shell (egui / Features off), it shows nothing.
- With live Claude, a permission prompt shows "Allow …?" on the tab. Quitting Claude with `^C` while it is working clears the working state within about 0.25 s (foreground rule).

## Fix round 1

Base: I merged `gpui-port` `6aea4d0` (S6 + R4) into `rx-s7`. Conflicts were in `registry.rs`:
- `RegistryEvent`: `Report` / `Notice` against R4's `Frames`.
- `Subscriber::deliver`: the arms.

And in `conn.rs`: the arms of `write_loop`. I kept both sides in each.

R4 interplay:
- **`park::unpark_reply`** now answers with `[Info, Report(registry.report(id)), Unparked]`.
- **`Registry::unpark`** broadcasts `Info`, then `Report(id)`, both under the registry lock, as R4 does for `Info`.
- **`report::on_park`** drops the session's queued notices when it is parked.
- **`report::on_unpark`** drops the notices raised while parked (the ticker skips parked sessions), then folds the report again, so the reply and the broadcast carry the current one.
- Hook reports for a parked session are dropped, because `entries()` lists only live sessions.
- Test `report::tests::unpark_sends_report_after_info_and_drops_parked_notices` checks the reply order, Info before Report among the broadcasts, and no notice sent after unpark. It fails if `on_unpark` does not drop the notices.

Fixes:
1. **The two `#[ignore = "needs S6"]` tests are removed** and pass:
   - `terminal_report_and_notices_reach_client_bounded`: it now drains 2 s and checks for a Working report and 1–8 notices, because the first Report after attach may be the empty one.
   - `in_process_serves_reports`.

   `foreground_change_drops_working_record` passes on the S6 base.
2. **In-process sessions no longer inherit a token.** `InProcessBackend::spawn` calls `strip_hook_env`, which removes both names from `env` and adds them to `env_remove`. Test: `in_process_sessions_get_no_hook_token`.
3. **The handshake fix is narrowed.** `set_read_timeout` failing with EINVAL leads to `set_nonblocking(true)` and a read of what is buffered. Any other error returns `Err`. `hook_report_from_a_peer_already_gone_is_still_read` still passes.
4. **New check:** `client_sees_report_after_attach_and_change` adds a third client that only calls `List` and never attaches. It receives the Blocked change too.

Not mine: **`crates/term/src/session/mod.rs:732`**. Clippy `-D warnings` failed on the merged base with `extend_with_drain` in S6's test helper, and still failed after a touch and a rerun. I changed `self.1.extend(self.0.seen.drain(..))` to `self.1.append(&mut self.0.seen)`. This is a test-only, one-line change. `gpui-port` likely has the same failure.

KNOWN-GAPS for X1:
- A prompt mark (OSC 133) or RIS does not clear a hook record. Only the foreground-exit rule, child exit and the hook's own `clear` do.
- Hook tokens are lost on a daemon takeover. A possible future fix is a secret file in the data root plus a token derived as HMAC(secret, session id).
- The in-process backend has no foreground-exit rule and no hooks.

Gate (fix round 1): see the end of this section.

Commit: `7fb55f4`. This is one merge commit: the conflict resolution and the round-1 fixes are in the same commit, because the conflicting files also carry the fixes.

Gate:
- `cargo fmt --check`: ok.
- clippy ×3: clean, after the S6 lint fix above.
- `cargo test --workspace --no-fail-fast`: 85 result lines, 2091 passed, 0 failed, 8 ignored.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `check-standalone`: ok.
- In a private target dir, before the workspace run: `cargo test -p twenty2nd-daemon -p twenty2nd-client` all passed (daemon lib 37, `--test daemon` 37, client lib 25, 0 ignored).

## Fix round 2

The merge of `gpui-port` (S8, S9 and the clippy fix) needed no manual resolution. Fixes are in commit `213b151`.

1. **Hook reports while parked:** `Registry::hook_entries()` (live plus parked) replaces `entries()`, which was removed. A report for a parked session is applied to its hook store but not broadcast: `broadcast_if_live` refuses while the session is parked. The unpark answer and broadcast then carry it. Test: `hook_report_while_parked_shows_after_unpark`.
2. **Park/unpark races:**
   - `on_unpark` (drop notices, fold the report) now runs under the registry lock, before the entry goes back into `sessions`.
   - New `Registry::broadcast_if_live(id, &entry, events)` broadcasts only while that exact entry is live, checked under the registry lock that park and kill hold while they broadcast `Removed`.
   - `on_tick` (Report + Notices), `apply_hook` and `announce` all use it.
   - Test `nothing_follows_removed_of_a_parked_session`: a tick that began before the park sends nothing after `Removed`. Screen `Dirty` wakeups are ignored here, because the writer filters them (R4).
3. **`on_park` placement:** it now runs inside the second lock block, after the draining and same-entry re-checks, so a refused park keeps its notices. These refusals happen only in a race, so this has no deterministic test. The existing park tests cover the success path.
4. **In-process backend:** `park` and `unpark` drop pending notices. Test: `park_and_unpark_drop_pending_notices`.

Also: `Parking::get` (R4) is no longer `#[cfg(test)]`, because the token lookup uses it.

Gate:
- `fmt`: ok.
- clippy ×3: clean.
- `cargo test --workspace --no-fail-fast`: 86 result lines, 2094 passed, 0 failed, 8 ignored.
- Light scheme: 423 passed.
- check-standalone: ok.
- Private target: daemon lib 39, `--test daemon` 37, `handoff` 24, client lib 26, all passed.
