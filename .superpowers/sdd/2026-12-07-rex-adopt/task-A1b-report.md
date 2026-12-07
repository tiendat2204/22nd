# Task A1b report: hook report wire message (scaffold patch)

Worktree `/Users/admin/WebstormProjects/22nd-rx-a1b`, branch `rx-a1b` (HEAD before: `aaa0641`, contains `6bb9c59`).
Commit: `wire: hook report frame and token type (scaffold)` (`57fd018`). Not pushed.

## What was done

- **proto** — new `crates/proto/src/hook.rs` (`pub mod hook`; types re-exported from `msg`, so `twenty2nd_proto::{HookToken, HookReportBody}` work):
  - `HookToken([u8; 16])`. On the wire it is 16 raw bytes, with no length prefix. Its methods:
    - `from_bytes` (a const fn) and `as_bytes`.
    - `to_hex`: 32 lowercase hex chars. This is the env value.
    - `from_hex`: accepts exactly 32 hex digits in either case, otherwise `None`. It never slices UTF-8.
    - `ct_eq`: a constant-time XOR-fold that goes through `black_box`.
  - `PartialEq` for `HookToken` is written by hand and uses `ct_eq`. There is deliberately **no `Hash`**, so S7 compares against each live token instead of hashing attacker bytes. There is no `Display`, and `Debug` prints `HookToken(<redacted>)`.
  - `HookReportBody` is a bounded `String` with `MAX_HOOK_REPORT = 4096` (= `osc::MAX_PAYLOAD`). Its methods:
    - `new(impl Into<String>) -> Option` refuses a body over the cap.
    - `as_str`, `into_string`, `len`, `is_empty`.
  - `HookReportBody` serializes as a plain postcard string. Its custom `Deserialize` checks the length **before copying**, so an oversized report does not decode.
  - `Debug` of `HookReportBody` prints `N bytes`.
  - Env-name constants `HOOK_SOCKET_ENV = "TWENTY2ND_HOOK_SOCKET"` and `HOOK_TOKEN_ENV = "TWENTY2ND_HOOK_TOKEN"`, for S7 and S9 to share.
  - `ClientMsg::HookReport { token: HookToken, report: HookReportBody }` is appended at **index 17**. Nothing else moved. `PROTOCOL_VERSION` stays 7; its doc line and the module docs (first-frame rule, Debug redaction) mention it.
  - The hand-written `ClientMsg` Debug redacts both fields of `HookReport`.
- **daemon**
  - New `crates/daemon/src/hook.rs`, which is S7's to fill. It holds `pub(crate) fn on_hook_report(&Registry, HookToken, HookReportBody)`. The stub drops the report and logs nothing. A `#[cfg(test)]` thread-local counter lets the conn tests see that a report arrived. I added a `&Registry` parameter that the brief's signature did not have, because S7 needs it.
  - `conn::handshake`: `HookReport` as a first frame returns the new `First::Hook(token, report)`. `serve` passes it to `hook::on_hook_report` and returns, which drops the stream and closes the connection:
    - nothing is sent back
    - no subscription
    - no `Welcome`/`Epoch`
    - no takeover
  - The connection still passes through `accept_one`, so the 0600 socket mode and the `same_user` (`getpeereid`) check apply unchanged. Its `ClientGuard` holds the idle-exit counter only for the milliseconds the connection lives.
  - `HookReport` sent **after** `Hello` gets `Error { req: None, "a hook report must be a connection's first frame" }` and is not applied. This mirrors how a late `Hello`/`Takeover` is handled.
  - An oversized report fails to decode in the handshake, so the connection closes silently and never reaches the stub.
  - `registry.rs`: one `#[cfg(test)] subscriber_count()` accessor, nothing else.
- **client** — new `crates/client/src/hook.rs` (`cfg(unix)`):
  - `pub fn send_report(socket_path, &HookToken, report: &str, timeout) -> anyhow::Result<()>`, with `MAX_TIMEOUT = 1 s`. The effective deadline is `min(timeout, 1 s)` and covers connect plus write.
  - A report over 4096 B is refused before connecting.
  - The socket is non-blocking and set to `FD_CLOEXEC` and `SO_NOSIGPIPE`.
  - Connect: an `EINPROGRESS` is followed by `poll` until the deadline. `ECONNREFUSED`, `ENOENT` and `EAGAIN` (a full backlog) fail at once.
  - The write is bounded by `poll(POLLOUT)` against the same deadline.
  - It waits for no reply, prints nothing and returns errors to the caller.
- **Reply decision:** no reply and no Ack. The hook is fire-and-forget (S5: "do not wait for a reply"), an Ack would add a read to the hook's latency budget, and a dropped report is harmless.

## Tests

New tests:
- proto (`tests/proto.rs`):
  - `wire_layout_is_pinned` gains golden bytes for `HookReport`: `[17, 0..16, 3, 'x','=','y']`.
  - `new_variants_are_appended` asserts index 17.
  - `HookReport` was added to the round-trip list.
  - `oversized_hook_report_is_rejected`: 4096 decodes; 4097 is a `Decode` error both through `decode_payload` and through `read_frame` inside `MAX_FRAME`.
  - `debug_redacts_hook_token`.
- proto unit tests: `hex_round_trips_and_rejects_bad_input`, `ct_eq_compares_every_byte`, `debug_hides_token_and_body`, `body_cap_on_construction`.
- daemon unit tests (`conn::tests`, `serve` driven on a socket pair):
  - `hook_report_first_frame_reaches_stub_and_closes_without_becoming_a_client`: stub count 1; no bytes back; no takeover; 0 subscribers; a following `List` frame is never served.
  - `oversized_hook_report_never_reaches_stub`.
  - `hook_report_after_hello_is_refused_not_applied`.
  - `other_first_frames_are_still_rejected`: `List`, `Attach` and `Input` each get "expected Hello".
- daemon integration test (`tests/daemon.rs`), `hello_less_hook_frame_is_accepted_only_as_first_frame`, against the real binary:
  - `send_report` succeeds.
  - A raw `HookReport` reads back `Closed` with no bytes.
  - A `List` first frame is refused.
  - After `Hello`, a `HookReport` gets the first-frame error, and the client stays usable (list empty).
- client (`hook::tests`):
  - `sends_one_hook_report_frame_and_closes`
  - `missing_socket_is_an_error_at_once`
  - `oversized_report_is_refused_before_connecting` (the listener sees no connection)
  - `never_reading_daemon_returns_within_bound` (a 30 s request is clamped to ≤ 1 s)
  - `write_to_a_peer_that_never_reads_times_out` (an 8 MiB write to a peer that never reads: TimedOut at about 200 ms)

Gate (main target, `CARGO_INCREMENTAL=0`):
- `cargo fmt --all -- --check`: ok.
- Clippy `--workspace --all-targets`, `--workspace`, and `--workspace --target x86_64-pc-windows-msvc --all-targets`, all with `-D warnings`: clean.
- `cargo test --workspace --no-fail-fast`: 1869 passed, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- `check-standalone`: ok.
- `crates/app`, `crates/ui`, `crates/core` and `crates/term/src/osc.rs` were not touched.
- app-gpui was not run: it was not touched, the core API did not change, and it never names `ClientMsg`.
- One shared-target artefact (the daemon lib test compiled against a stale proto): fixed by a touch and a rerun.

## Deviations

- **Token is 16 bytes, hex** (as the brief suggests), not the research note's 32 bytes base64url. 128 random bits is ample for routing a report to its session. S9 exports `to_hex()`, and S5 parses it with `from_hex`.
- `on_hook_report` takes `&Registry` in addition to `(token, report)`.
- TDD order: tests were written alongside the implementation, not after a recorded red run.
- No token generator is provided. S7 should fill 16 bytes with `libc::arc4random_buf` (the daemon already uses `arc4random` for the epoch) and call `HookToken::from_bytes`.

## Concerns

1. **Where S5 calls the helper:** `send_report` lives in `twenty2nd-client`. The `22nd-daemon hook` subcommand (S5, `crates/daemon/src/main.rs`) therefore needs `twenty2nd-client` as a normal dependency of the daemon. Today it is only a dev-dependency. There is no cycle, because the client does not depend on the daemon. If pulling `client` into the daemon binary is unwanted, the helper could move to `proto` (which would need `libc`) or `agent` without changing its API.
2. **What `report` carries:** it is the OSC 7501 **body** (the text after `7501;`, as `program::parse_report` takes it), not the full `ESC ] 7501 ; … ESC \` bytes. S5's `report_for` returns the full sequence, so S5 must strip the `ESC ] 7501;` prefix and the ST suffix before sending, or switch to returning the body.
3. Every hook connection holds a daemon thread for at most `HELLO_TIMEOUT` (5 s) if it stalls before sending. That is unchanged from any other connection.

## Owner hand checks

- None needed beyond the gate. Optional: run `nc -U ~/…/daemon.sock` (it sends no Hello), check that it is still refused, and that a running app is unaffected after a hook report is sent.
