### Task A1: wire scaffold: `term::program` types, `ScanEvent`, protocol 7, `Backend` defaults, daemon / client plumbing (M)

**Files:**
- Create: `crates/term/src/program.rs` (types, `QUERY_REPLY`, `parse_report` returning `Err(Reject::Unsupported)`), `crates/daemon/src/{park.rs, report.rs}` (stubs), `crates/client/src/reports.rs` (`ReportCache`: latest `SessionReport` per session and a notice queue capped at 32, drop-oldest)
- Modify:
  - `crates/term/src/{lib.rs, osc.rs}` (`ScanEvent`, `feed_events` that today emits only `Shell` events; `feed` built on it), `crates/term/Cargo.toml` (`base64`)
  - `crates/term/src/session/{mod.rs, unix.rs}` and `crates/term/src/port.rs`: stub `Session` methods `program(&self) -> Option<ProgramView>`, `cwd(&self) -> Option<String>`, `take_notices(&self) -> Vec<TermNotice>`, `report_gen(&self) -> u64`, `drop_live_records(&self)`, `jump_prompt(&self, dir: i8) -> bool`
  - `crates/proto/src/{msg.rs, lib.rs}` (variants appended, `PROTOCOL_VERSION = 7` with its doc line, re-exports), `crates/proto/tests/proto.rs` (golden bytes)
  - `crates/client/src/{backend.rs, daemon.rs, in_process.rs, lib.rs}` (trait defaults; `DaemonClient` decodes `Report` / `Notice` into `ReportCache`, sends `Park` / `Unpark` with the `KillReq` request pattern and `JumpPrompt` fire-and-forget; `InProcessBackend` keeps stubs)
  - `crates/daemon/src/{conn.rs, registry.rs, lib.rs}` (dispatch arms to `park::park / unpark` and `report::jump_prompt` stubs answering `Error`; registry calls `report::on_tick(&entry)` stub from `tick_one`)
  - `crates/core/src/fake_backend.rs` (records `park` / `unpark` / `jump_prompt` calls; `set_report(id, SessionReport)`, `push_notice(id, TermNotice)` test setters)

**Interfaces:**
- Consumes: nothing new.
- Produces: Shared names for A1; `client::reports::ReportCache::{update(id, SessionReport), get(id) -> Option<SessionReport>, push_notice(id, TermNotice), drain() -> Vec<(SessionId, TermNotice)>, forget(id)}`.

- [ ] **Step 1: Write the failing tests:**
  - proto: `wire_layout_is_pinned` gains the seven new variants' bytes and keeps every old byte; `new_variants_are_appended` (index of `ClientMsg::Park` = 14, `Unpark` 15, `JumpPrompt` 16, after `ScrollTo` = 13; `DaemonMsg::Report` = 11, `Notice` 12, `Parked` 13, `Unparked` 14); `protocol_is_7_handoff_is_3`; `debug_redacts_report_text` (`{:?}` of a `Report` with `msg = "secret"` contains no `secret`).
  - term: `feed_events_offsets_point_past_terminator`; `feed_matches_feed_events_shell_marks` (every existing `osc.rs` test input gives the same `ShellMark`s through both).
  - client: `report_cache_keeps_latest_and_caps_notices` (40 notices → 32, oldest dropped), `daemon_client_decodes_report_and_notice` (fake socket), `park_waits_for_parked_or_error`.
  - daemon: `park_and_jump_answer_unsupported_until_implemented` (`Park` → `Error { req: Some(_) }`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-proto -p twenty2nd-term -p twenty2nd-client -p twenty2nd-daemon`. Expected: FAIL.
- [ ] **Step 3: Implement** the plumbing only.
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate (Windows clippy covers `port.rs`).
- [ ] **Step 5: Commit** `wire: protocol 7 scaffold (reports, notices, park, prompt jump)`.

