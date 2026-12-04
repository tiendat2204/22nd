### Task C1: client, daemon, agent compile on Windows; in-process backend works there

**Files:** `crates/client/src/{lib,backend,in_process}.rs`, `crates/client/tests/in_process.rs`, `crates/daemon/src/{lib,main}.rs`, `crates/daemon/tests/*.rs` (`#![cfg(unix)]`), `crates/agent/tests/live.rs` (`#![cfg(target_os = "macos")]` if not already)

**Interfaces (produces):**
```rust
// client/lib.rs
#[cfg(unix)] pub mod daemon;
// backend.rs, appended to Backend with a default body (daemon backend keeps None until W2):
/// Shell integration state (cwd, prompt phase, last exit) when the shell reports it.
fn shell_state(&self, _id: SessionId) -> Option<twenty2nd_term::ShellState> { None }
// in_process.rs: kill() uses twenty2nd_term::kill::terminate_session(&e.session, KILL_GRACE);
//   error text becomes platform-neutral: "session {id}: its processes were still running after the kill".
//   shell_state() returns Some(e.session.shell_state()).
// daemon/lib.rs: every `pub mod` behind #[cfg(unix)].
// daemon/main.rs:
#[cfg(windows)] fn main() { eprintln!("22nd-daemon: the Windows daemon arrives in W2"); std::process::exit(2) }
```

- [ ] **Step 1: Failing tests:** `in_process_reports_shell_state` (Unix: default `ShellState` for a `/bin/sh` session; asserts `Some(_)`), `kill_message_is_platform_neutral`; Windows-only `in_process_spawns_powershell_and_kills` (`#[cfg(windows)]`, run in V1/Z2).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-client` → FAIL. **Step 3: Implement.**
- [ ] **Step 4: Run** GM; GW `-p twenty2nd-client -p twenty2nd-daemon -p twenty2nd-agent`.
- [ ] **Step 5: Commit** `feat(client): in-process backend on Windows, daemon gated until W2 (W1 C1)`.

---

# Track G: git

