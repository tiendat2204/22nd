### Task 0.1: Term crate contract additions

**Files:**
- Modify: `crates/term/Cargo.toml` (+ `serde`, `libc`; dev + `serde_json`), `crates/term/src/screen.rs`, `crates/term/src/session.rs`, `crates/term/src/lib.rs`
- Create: `crates/term/src/state.rs` (one doc line: `//! Terminal state export/import. Owned by Track B1.`)
- Modify (call sites only): `crates/app/src/main.rs`, `crates/app/src/terminal_view.rs`
- Test: `crates/term/tests/contract.rs`

**Interfaces:**
- Produces:
  - `Serialize, Deserialize` on `Size`, `Rgb`, `Cell`, `Screen`, `CommandSpec` (all fields, including `Cell.dim` and `CommandSpec.env_remove`).
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] pub struct Exit { pub code: Option<i32> }` (`None` = unknown, used by adopted sessions).
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum TermEvent { Bell, Title(String), ResetTitle }`.
  - `Session::exited(&self) -> Option<Exit>` (signature change), `Session::pid(&self) -> Option<i32>`, `Session::foreground_pgid(&self) -> Option<i32>` (via `MasterPty::process_group_leader`), `Session::title(&self) -> Option<String>`, `Session::set_event_hook(&self, f: Box<dyn Fn(TermEvent) + Send + Sync>)`. The hook runs under the `Term` lock and must not block.
  - `pub struct Frozen { pub master: std::os::fd::OwnedFd, pub pid: i32, pub state: Vec<u8>, pub exit: Option<Exit> }` (data type only; B1 adds the methods that produce and consume it).
  - `lib.rs`: `pub mod state;` and `pub use session::{CommandSpec, Exit, Frozen, Session, TermEvent};`. After this task `lib.rs` is frozen for the parallel phase.

- [ ] **Step 1: Write failing tests** in `crates/term/tests/contract.rs`:
  - `screen_serde_round_trip`: snapshot of `printf 'a\033[31mb'` → `serde_json::from_str::<Screen>(&to_string(&s))? == s`.
  - `bell_and_title_events`: hook pushes into `Arc<Mutex<Vec<TermEvent>>>`; child `printf '\033]0;hi\007\007'` → events contain `Title("hi")` then `Bell`; `title() == Some("hi")`.
  - `pid_and_foreground_pgid`: `sh -c 'sleep 5'` → `pid().is_some()` and `foreground_pgid().is_some()`.
  - `exit_has_code`: `sh -c 'exit 3'` → `exited() == Some(Exit { code: Some(3) })`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-term --test contract`
- [ ] **Step 3: Implement.** Forward `Event::Bell`, `Event::Title`, `Event::ResetTitle` from `EventProxy` to the hook and store the title. Update the two app call sites: `exit_message(code: Option<i32>) -> String` returns `process exited (code N)` or `process exited`; update its test.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(term): serde snapshot types, exit info, bell/title events, pids`

