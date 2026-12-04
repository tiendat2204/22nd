### Task T5: `ConPtyPort`, Windows `Session`, Windows kill

**Files:** `crates/term/src/port/conpty.rs` (`cfg(windows)`), `crates/term/src/session/mod.rs`, `crates/term/src/kill.rs`, `crates/term/tests/api_parity.rs` (drop its `cfg(unix)`), `crates/term/tests/windows_session.rs` (new, `#![cfg(windows)]`)

**Interfaces (produces):**
```rust
#[cfg(windows)]
pub(crate) struct ConPtyPort { master: Option<Box<dyn portable_pty::MasterPty + Send>>,
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>, pid: Option<u32>, job: twenty2nd_os::job::Job }
#[cfg(windows)]
impl ConPtyPort {
    /// openpty(size) -> spawn_command(builder from CommandSpec: TERM=xterm-256color, TERM_PROGRAM=22nd,
    /// COLORTERM=truecolor, then cmd.env; env_remove; cwd) -> Job::new_kill_on_close + assign(child
    /// handle) before returning. Assign failure kills the child and errors (no unjobbed sessions).
    pub(crate) fn spawn(cmd: &CommandSpec, size: Size) -> anyhow::Result<ConPtyPort>;
}
#[cfg(windows)] impl PtyPort for ConPtyPort { .. }     // terminate = twenty2nd_os::job::terminate_confirmed
#[cfg(windows)] pub type Session = crate::port::PortSession<ConPtyPort>;
#[cfg(windows)] impl Session { pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session>; }
// kill.rs, Windows arm:
#[cfg(windows)] pub const KILL_CONFIRM: Duration = Duration::from_secs(2);
#[cfg(windows)] pub fn terminate_session(s: &Session, _grace: Duration) -> bool { s.terminate(KILL_CONFIRM) }
```
`LANG` is not set on Windows (ConPTY is UTF-16 inside; PowerShell output encoding is set by the script: `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` is added to the T2 script in this task, with a T2 test update `script_sets_utf8_output`).

- [ ] **Step 1: Failing tests** (`windows_session.rs`, run on Windows only): `pwsh_prompt_emits_osc` (spawn `default_shell()`, wait for `ShellState.integrated` and `cwd` = the spawn cwd), `echo_roundtrip_utf8` (`Write-Output 'Tiếng Việt'` appears on screen), `resize_reaches_conpty` (`$Host.UI.RawUI.WindowSize.Width` after resize), `exit_code_reported` (`exit 7`), `terminate_kills_child_tree` (`Start-Process ping -ArgumentList '-n','30','127.0.0.1' -NoNewWindow`; `terminate_session` true; the ping pid no longer exists). Mac: `api_parity.rs` now checks for both targets.
- [ ] **Step 2: Run** GW `-p twenty2nd-term` → FAIL (no Windows `Session`).
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** GM; GW `-p twenty2nd-term -p twenty2nd-proto -p twenty2nd-agent` (agent should now check clean; fix only cfg-level issues there).
- [ ] **Step 5: Commit** `feat(term): ConPTY session with job object on Windows (W1 T5)`.

---

# Track C

