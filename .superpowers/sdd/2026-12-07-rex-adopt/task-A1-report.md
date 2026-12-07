# Task A1 report: wire scaffold (protocol 7)

Worktree `/Users/admin/WebstormProjects/22nd-rx-a1`, branch `rx-a1`, base `408fac1`.
Commit: `wire: protocol 7 scaffold (reports, notices, park, prompt jump)` (`a97436b`).

## What was done

- **term**
  - New `crates/term/src/program.rs` (`pub mod program`): `ProgramState`, `BlockKind`, `Record`, `Report`, `Reject` (`Unsupported`, `Malformed`, `MissingState`, `UnknownState`, `BadId`, `BadValue`, `TooLong`), `Progress94`, `ProgramView`, `SessionReport` (Default), `TermNotice`, `Records`, `QUERY_REPLY`, `MAX_RECORDS = 256`. All types derive Serialize + Deserialize + Clone + PartialEq + Eq. The `Debug` impls for `Record`, `ProgramView` and `TermNotice` are written by hand and print `title` / `msg` / `body` as byte lengths only.
  - Stubs whose bodies S1 fills: `parse_report` returns `Err(Reject::Unsupported)`. `Records::{apply, on_prompt, on_exit, reset, apply_progress94, view, len, is_empty}` are no-ops or return None / 0. `sanitize` returns None for any control character and otherwise the text unchanged; the bidi and invisible-character stripping is left to S1.
  - `QUERY_REPLY = ESC ] 7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth ESC \`, taken from the spec's Feature detection section.
  - `osc.rs`: `ScanEvent { Shell, Program, Progress, Notice, Reset }`. `OscScanner::feed_events(&mut self, &[u8], &mut Vec<(usize, ScanEvent)>)` gives each event the offset just past its terminator, counted inside the current chunk. `feed` keeps its signature and output and is built on `feed_events`. `parse_payload` now returns `Option<ScanEvent>`, so S2 adds its new OSCs there. The old parser moved unchanged into `parse_shell_mark`.
  - `Session` stubs on Unix (`session/unix.rs`) and on the Windows port (`port.rs`), with the same signatures:
    - `program() -> Option<ProgramView>` (None)
    - `cwd() -> Option<String>` (`shell_state().cwd`, so None on Unix and the real value on Windows)
    - `take_notices() -> Vec<TermNotice>` (empty)
    - `report_gen() -> u64` (0)
    - `drop_live_records()` (no-op)
    - `jump_prompt(i8) -> bool` (false)

    `tests/api_parity.rs` pins all six.
  - `base64 = "0.22"` added to `crates/term/Cargo.toml`. It resolves to 0.22.1, already in both locks; each `Cargo.lock` gains one line.
- **proto**
  - `PROTOCOL_VERSION = 7`, with a doc line.
  - New `ClientMsg` variants are appended: `Park { req, session, ttl_secs: u32 }` (14), `Unpark { req, session }` (15), `JumpPrompt { session, dir: i8 }` (16).
  - New `DaemonMsg` variants are appended: `Report { session, report }` (11), `Notice { session, notice }` (12), `Parked { req, session }` (13), `Unparked { req, session }` (14).
  - The program types are re-exported from `msg` (`BlockKind, ProgramState, ProgramView, Progress94, SessionReport, TermNotice`).
  - The hand-written `ClientMsg` Debug covers the new variants. The module docs mention the program-text redaction.
  - `HANDOFF_VERSION` stays 3. No type reachable from `HandoffMsg` changed.
- **client**
  - New `reports.rs`: `ReportCache::{update, get, push_notice, drain, forget, clear}` and `MAX_NOTICES = 32`. When the queue is full, the oldest notice is dropped.
  - New `Backend` methods, all with defaults:
    - `report` returns None.
    - `take_notices` returns an empty list.
    - `park(id, Duration)` and `unpark` return Err ("not supported by this backend").
    - `jump_prompt` returns false.
  - `DaemonClient`:
    - The reader decodes `Report` / `Notice` into the cache. The cache is cleared on an epoch change and forgets a session on `Removed` / `Killed` / `Parked`.
    - `EpochScoped::{park, unpark, jump_prompt}` and the `Backend` overrides. `park` and `unpark` follow the `KillReq` pattern: a request id, a 5 s reply and a typed `NoSuchSession`. `jump_prompt` is fire-and-forget.
    - `Parked` makes the client forget the session's info, mirror and search, as `Killed` does, because the daemon hides it from the list. For the same reason `unpark` skips the local-cache check: it uses the new `SessionCommand::Unpark`, as kill already did.
  - `InProcessBackend` is unchanged and uses the trait defaults.
- **daemon**
  - New `park.rs`: `park(&Registry, id, Duration)` and `unpark(&Registry, id)` return Err ("not supported … yet").
  - New `report.rs`: `on_tick(&Entry)` (no-op) and `jump_prompt(&Registry, id, i8)` (Err).
  - `conn.rs` arms:
    - `Park` answers `Parked`, or `Error { req: Some(req) }`.
    - `Unpark` answers `Unparked`, or `Error { req: Some(req) }`.
    - `JumpPrompt` answers `Error { req: None }` on Err, the same pattern as `ScrollTo` and `Input`.
  - `registry.rs`: `Entry` and its `session` field are now `pub(crate)`. `tick_one` calls `report::on_tick(&e)`.
- **core**: only `fake_backend.rs`.
  - New `Call` variants: `Park(id, Duration)`, `Unpark(id)`, `JumpPrompt(id, i8)`.
  - New fields: `reports`, `notices`, `fail_park`, `jump_moves`.
  - New setters: `set_report(id, SessionReport)` and `push_notice(id, TermNotice)`.
  - New overrides: `report`, `take_notices`, `park`, `unpark`, `jump_prompt`. `ScopedFake` forwards all of them behind its epoch check.

## Tests

New tests:
- proto: `wire_layout_is_pinned`.
  - It now asserts 7.
  - Every old byte is kept.
  - It adds golden bytes for all seven new variants: `Report` both full and default, and `JumpPrompt` with `dir = -1` encoded as `0xff`.
  - It also pins the index of every `ProgramState` / `BlockKind` value.
- proto: `new_variants_are_appended`, `protocol_is_7_handoff_is_3`, `debug_redacts_report_text`. The round-trip lists include the new variants.
- term: `feed_events_offsets_point_past_terminator`, `feed_matches_feed_events_shell_marks` (every `osc.rs` test input), plus `program::tests::{parser_is_a_stub_until_implemented, debug_prints_lengths_only, query_reply_is_one_st_terminated_osc}`.
- client: `report_cache_keeps_latest_and_caps_notices`, `daemon_client_decodes_report_and_notice` (a real socket pair driven through `read_loop`), `park_waits_for_parked_or_error`.
- daemon: `park_and_jump_answer_unsupported_until_implemented` in `tests/daemon.rs`. The two "protocol 6" assertions there now read 7.

Gate results:
- `cargo fmt --all -- --check`: ok.
- Clippy `--workspace --all-targets`, `--workspace`, and `--workspace --target x86_64-pc-windows-msvc --all-targets`, all with `-D warnings`: clean.
- `cargo test -p twenty2nd-proto -p twenty2nd-term -p twenty2nd-client -p twenty2nd-daemon`: 303 passed, 0 failed. This includes `--test handoff` (23, among them `upgrade_across_protocol_versions_keeps_sessions`), `--test client` (12) and `--test daemon` (24).
- `cargo test -p twenty2nd` in the default and light schemes: 423 passed each.
- `scripts/check-standalone.sh`: ok.
- app-gpui (its own target): `fmt --check` ok, clippy `--all-targets -D warnings` clean, `cargo test` 361 passed, 0 failed.
- egui freeze: `git diff --stat -- crates/app crates/ui` is empty.

Two problems in `cargo test --workspace --no-fail-fast`, both seen twice:
- About 52 daemon integration tests failed with "protocol mismatch: daemon 6, client 7". The cause is the shared main target: another worktree, A0 on protocol 6, rebuilt `target/debug/22nd-daemon` while the run was going. Run alone right afterwards, the daemon suite passes 100%.
- An egui popover idle test flaked once in each run (`popover_keeps_keys_from_the_terminal_and_idles`, then `outside_click_closes_popover`, "repaint after 0ns"). Both pass on rerun.

## Deviations

- TDD order: the implementation was written next to the tests rather than after a recorded red run.
- `ScanEvent`, `program::*` and `Records` carry no `Serialize` on `ScanEvent`, which is not a wire type. All program types also derive `Eq`, because `DaemonMsg` derives `Eq`.
- `Records` and `sanitize` got stub bodies with the S1 signatures, so S2 and S6 can code against them. S1 replaces the bodies.
- `Reject` has more variants than the scaffold needs. S1 may use them or leave them unused, but should not need to add any.

## Concerns

1. **The core link does not forward the new methods yet.** `crates/core/src/daemon/link.rs` (`DaemonLink` / `ScopedLink`) does not forward `report` / `take_notices` / `park` / `unpark` / `jump_prompt`. The core therefore gets the trait defaults when it uses the daemon through the link. I did not touch it, because the brief limits core edits to `fake_backend.rs`. Someone (A0, or a one-commit scaffold patch) must add the forwards before S8, R5 and P2 are tested end to end. `EpochScoped::{park, unpark, jump_prompt}` are ready for `ScopedLink`.
2. **Behaviour choice for R4 / R5: `Parked` makes the client forget the session.** This prevents a stale mirror and an orphan tab. Unpark is still asked of the daemon. *(Corrected in fix round 1.)* On success the daemon sends the session's `Info` (and `Report`) **before** `Unparked`, on the same connection. Frame order then guarantees the client knows the id by the time `unpark()` returns, so `attach` / `send_session` work at once. Both the proto docs and `park.rs` state this contract.
3. **The shared main target is racy across parallel worktrees.** Daemon integration tests run whichever protocol's `22nd-daemon` binary was built last. Merge order A1 → A0 fixes this for later tasks.
4. **`QUERY_REPLY` comes from the spec as summarised by a web fetch.** The spec uses ST; the separators are `;` then `:`. S6's `only_the_feature_reply_is_written_back` compares against the constant, so it would not catch a wrong byte. The owner should check the bytes against the spec.

## Owner hand checks

- Confirm the `QUERY_REPLY` bytes against `https://www.superlogical.com/rex/docs/build/program-status` (Feature detection).
- Upgrade check: start an app built from `main` (protocol 6), then launch an app built from this branch. It should take the daemon over through `--takeover` and keep every pane. The `upgrade_across_protocol_versions_keeps_sessions` test covers the same path automatically.

## Fix round 1

Commit: `ca9edeb` on `rx-a1`.

- **Unpark ordering contract (item 2).** The doc comments of `ClientMsg::Unpark` and `DaemonMsg::Unparked` now say the daemon sends `Info` (and `Report`) first, then `Unparked`, on the same connection. Concern 2 above is corrected; it had the order reversed.
- **Late frames (item 3).** `DaemonClient` drops `Report` / `Notice` frames for a session that is not in `infos`, i.e. frames still in flight after `Killed` or `Parked`. `daemon_client_decodes_report_and_notice` covers this with frames for an unknown id.
- **Same-epoch reconnect (item 4).** `resync` now keeps only the reports and notices of sessions in the new list, through the new `ReportCache::retain`. New test: `same_epoch_resync_keeps_only_live_reports`. `report_cache_keeps_latest_and_caps_notices` now also covers `retain`.
- **FakeBackend (item 6).**
  - It has a new `parked` set: `park` adds to it, `sessions()` hides parked ids, and `unpark` removes from it.
  - `unpark` fails with the typed `NoSuchSession` when the id was never parked or `fail_park` is set.
  - To make that type usable in the platform-neutral core, `NoSuchSession` moved from `client::daemon` to `client::backend`. It is re-exported at `twenty2nd_client::NoSuchSession` and still at `twenty2nd_client::daemon::NoSuchSession`, so existing paths are unchanged.
  - New test: `fake_park_hides_and_unpark_errors_are_typed`.
- **R4 contract (item 7).** The module doc of `crates/daemon/src/park.rs` now states it:
  - `Unpark` sends `Info` / `Report` before `Unparked`.
  - `Kill` / `KillReq` of a parked session must work.
  - Parking tells every other connection the session is gone (`Removed` or an equivalent).
  - The client forgets the session on `Parked`. If the `Park` answer arrives after the client's 5 s timeout, the session stays parked in the daemon and forgotten in that client, while the park reported an error. It is then killed at its deadline or unparked by id.
- **Scanner allocation (item 5, optional, done).** `feed` and `feed_events` both run one internal `scan(bytes, emit)`, so `feed` no longer allocates a `Vec` per chunk.
- `crates/core/src/daemon/link.rs` was not touched (it is now A0's job).

Gate:
- fmt ok.
- The three clippy runs are clean.
- `cargo test --workspace --no-fail-fast`: 1837 passed, 0 failed. No "daemon 6, client 7" this time.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed. The first try hit a shared-target artefact (core compiled against a stale `twenty2nd_client` without `NoSuchSession` at the root); after a touch and a rerun it passed.
- check-standalone ok.
- app-gpui: fmt ok, clippy clean, 361 passed.
