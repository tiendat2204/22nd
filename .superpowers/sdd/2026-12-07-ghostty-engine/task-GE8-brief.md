### Task GE8: Handoff 4 with the v3 path (M)

**Files:** Modify `crates/proto/src/msg.rs` (`HANDOFF_VERSION = 4`, history line `4: frozen state is the engine-tagged envelope (state v2); a v4 daemon also serves and takes v3`), `crates/proto/tests/proto.rs` (the asserts at 580 and 734 go from 3 to 4), `crates/daemon/src/handoff.rs`, `crates/daemon/tests/handoff.rs`, and the `HANDOFF_VERSION` comment in `crates/daemon/src/hook.rs:19`.

**Interfaces:**
- Consumes: GE7 `legacy_v1`.
- Produces: `pub const ACCEPTED_HANDOFF: [u32; 2] = [3, 4];` in `handoff.rs`.
- `serve_takeover`: refuse unless the version is in `ACCEPTED_HANDOFF`. `Begin.handoff_version` echoes the peer's version. For 3, each `Session.state = legacy_v1(&f.state)`. For 4, the too-large fallback sends an empty envelope with the session's engine tag (not empty bytes), so the engine is kept.
- `take_over`: send 4, and retry once with 3 per D5.
- Test-only env `TWENTY2ND_ADVERTISE_HANDOFF=3` makes a daemon behave as v3 on both sides (refuse 4 with the v3 text, emit v1 state), like the existing `TWENTY2ND_ADVERTISE_PROTOCOL`.
- [ ] **Step 1: Failing tests** (`crates/daemon/tests/handoff.rs`):
  - `takeover_from_v3_daemon_keeps_screens` (Review Focus 1: old daemon with `TWENTY2ND_ADVERTISE_HANDOFF=3`, a session that printed a marker, takeover by the normal daemon, the marker on screen, child pid unchanged)
  - `v3_new_daemon_takes_over_from_v4` (the reverse: alacritty screen kept)
  - `takeover_refused_on_unknown_version` updated to version 5
  - ghostty-cfg: `mixed_engine_sessions_survive_takeover` (one alacritty and one ghostty session, each keeps its engine and screen) and `ghostty_session_to_v3_daemon_comes_back_blank_and_alive`
- [ ] **Step 2:** `cargo test -p twenty2nd-daemon --test handoff` and `-p twenty2nd-proto` → FAIL. **Step 3:** Implement.
- [ ] **Step 4:** Main Gate, Ghostty Gate, and `upgrade_across_protocol_versions_keeps_sessions` still green.
- [ ] **Step 5:** Commit `daemon: handoff 4 (engine-tagged state); still serves and takes v3`.

