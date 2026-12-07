### Task R4: daemon parking for Undo Close (M)

**Files:** Modify `crates/daemon/src/{park.rs, registry.rs, conn.rs}`, `crates/client/src/in_process.rs` (park in memory; sessions die with the app).

**Interfaces:**
- Consumes: A1 plumbing; `Registry::kill_then` (`registry.rs:672`).
- Produces: `MAX_PARKED = 16`, `MAX_PARK_TTL = 600 s`; `Registry::{park(id, ttl) -> anyhow::Result<()>, unpark(id) -> anyhow::Result<()>, expire_parked(now)}` (from `tick`); a parked session keeps running, is detached from every client, is left out of `list` and its `Info` / `Report` events are held until unparked (then one fresh `Info`); the 17th park kills the oldest; `freeze_all` kills parked sessions first; an exited session cannot be parked (`Error`); unpark of an expired or unknown id answers `no_such_session`.
- [ ] **Step 1: Tests:** `parked_session_killed_at_deadline` (ttl 1 s, a `sleep 1000` child: process gone after ≤ 1.5 s), `seventeenth_park_kills_oldest`, `list_hides_parked`, `unpark_restores_info_and_screen`, `unpark_after_expiry_is_no_such_session`, `takeover_kills_parked_first` (`crates/daemon/tests/handoff.rs`), `exited_session_cannot_be_parked`, `ttl_is_clamped_to_600`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-daemon`, Main Gate, commit `daemon: park closed sessions for undo`.

