### Task S7: report and notice transport: daemon → client, foreground-exit rule (M)

**Files:** Modify `crates/daemon/src/{report.rs, registry.rs, conn.rs}`, `crates/client/src/{daemon.rs, in_process.rs}`.

**Interfaces:**
- Consumes: A1 plumbing; S6 `Session` methods (A1 stubs until S6 merges; the end-to-end test runs last).
- Produces: `RegistryEvent::Report(SessionId)` coalesced like `Dirty` (at most one queued per session, `crates/daemon/src/registry.rs:88`) and `RegistryEvent::Notice(SessionId, TermNotice)` (bounded: dropped when 8 are queued for a connection); the connection sends `DaemonMsg::Report` with the latest `SessionReport` on attach and on change, `Notice` as they come; `report::on_tick` remembers the foreground pgid seen with the first live record and calls `drop_live_records` when it changes (programs that exit without OSC 133, e.g. plain zsh); `InProcessBackend` serves `report` / `take_notices` from its sessions directly.
- [ ] **Step 1: Tests:** `client_sees_report_after_attach_and_change` (daemon test harness), `notices_reach_client_bounded`, `foreground_change_drops_working_record`, `report_and_notice_never_reach_handoff` (`HandoffMsg` bytes for a session with records equal those without), `in_process_serves_reports`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-daemon -p twenty2nd-client`, Main Gate, commit `daemon: program reports and notices to clients`.

