### Task GE9: A/B engine selection per new session (S)

**Files:** Modify `crates/term/src/lib.rs`, `crates/term/src/session/unix.rs` (spawn), `crates/term/src/port.rs` (always alacritty), the daemon spawn site in `crates/daemon/src/registry.rs` (one log line only), `.github/workflows/ci.yml` (Ghostty Gate line 3).

**Interfaces:**
- Produces: `engine_for_new_sessions()`. It reads `TWENTY2ND_ENGINE` once per process: `alacritty` or `ghostty`, case-insensitive and trimmed. An unknown value or an unavailable engine falls back to the platform default and logs once to stderr `"22nd: engine {v} unavailable, using {default}"`. The platform default is `Alacritty` until GE11. Spawn logs `"spawn: id={id} engine={kind.tag()}"`. Adopted sessions never consult it.
- [ ] **Step 1: Failing tests:** `engine_env_parsing` (pure fn `parse_engine(Option<&str>, available: impl Fn(EngineKind)->bool, default) -> EngineKind` with cases `None`, `"ghostty"`, `" Alacritty "`, `"foo"`, and `"ghostty"` when unavailable) and `spawned_session_reports_engine`.
- [ ] **Step 2–4:** red, implement, green. Then Ghostty Gate line 3: the whole `tests/session.rs`, `tests/contract.rs`, `tests/api_parity.rs` and the daemon tests pass with `TWENTY2ND_ENGINE=ghostty`. Fix only test construction that assumed alacritty. Engine bugs found here go to the owning GE task's files, and the report says so.
- [ ] **Step 5:** Commit `term: TWENTY2ND_ENGINE picks the engine of new sessions`.



**Controller sequencing (GE3 review):** the `TWENTY2ND_ENGINE=ghostty` switch must not merge before GE5, GE6 and GE7 have replaced every `todo!()` in GhosttyEngine; add a test that a ghostty session's screen/history/export all work end to end.
