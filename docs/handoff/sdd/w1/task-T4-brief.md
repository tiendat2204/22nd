### Task T4: `PtyPort` and generic `PortSession`, tested on the Mac

**Files:** `crates/term/src/port.rs`, `crates/term/src/port/fake.rs` (`cfg(test)`), `crates/term/src/lib.rs` (`#[cfg(any(windows, test))] mod port;`)

**Interfaces (produces):**
```rust
pub(crate) trait PtyPort: Send + 'static {
    type Reader: std::io::Read + Send + 'static;
    type Writer: std::io::Write + Send + 'static;
    type Waiter: ChildWaiter;
    /// Once, right after spawn.
    fn split(&mut self) -> anyhow::Result<(Self::Reader, Self::Writer, Self::Waiter)>;
    fn resize(&self, size: Size) -> anyhow::Result<()>;
    fn pid(&self) -> Option<u32>;
    /// Close the pseudoconsole: ConPTY only ends the reader's pipe after this. Idempotent.
    fn close(&mut self);
    /// Kill everything the session started; true once confirmed gone within `confirm`.
    fn terminate(&mut self, confirm: Duration) -> bool;
}
pub(crate) trait ChildWaiter: Send + 'static {
    /// Blocks until the child exits.
    fn wait(self) -> Exit;
}
/// Threads: `22nd-pty-reader` (blocking read -> bounded channel, READ_QUEUE_CHUNKS), `22nd-pty-parser`
/// (OscScanner then the shared parse_loop), `22nd-pty-writer` (owns Writer; started first, so the
/// ConPTY `CSI 6n` at startup is answered), `22nd-pty-waiter` (wait -> record Exit -> port.close()).
pub struct PortSession<P: PtyPort> { .. }
impl<P: PtyPort> PortSession<P> {
    pub(crate) fn start(port: P, size: Size) -> anyhow::Result<Self>;
    // + every method in api_parity.rs except `spawn`, with the same signatures;
    //   foreground_pgid() -> None; pid() from port; exited() from the waiter's record.
    pub(crate) fn terminate(&self, confirm: Duration) -> bool;
}
impl<P: PtyPort> Drop for PortSession<P> { /* terminate(KILL_CONFIRM-equivalent 2 s), close, join reader/parser/writer with a bound; never blocks forever */ }
```
`FakePort` (test only): reader/writer from `std::io::pipe()`, a `Arc<Mutex<Vec<Size>>>` resize log, an exit channel the test fires, `close()` drops the output pipe's write end, `terminate` returns a scripted bool and records the call.

- [ ] **Step 1: Failing tests** (Mac): `output_reaches_screen`, `write_reaches_child_input`, `startup_dsr_is_answered` (fake child writes `ESC[6n`; the fake input receives `ESC[1;1R`), `resize_updates_grid_and_port`, `exit_closes_port_and_reader_ends` (fire exit 3 → `exited() == Some(Exit{code:Some(3)})`, `close` called once, wakeup fires), `osc_marks_update_shell_state` (feed T1 bytes, split across chunks), `bell_and_title_events_reach_hook`, `search_and_scroll_work` (reuse a T0 search case), `terminate_result_is_ports`, `drop_terminates_then_closes_in_bounded_time` (< 3 s even if the fake reader never ends).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-term port` → FAIL. **Step 3: Implement signatures.** **Step 4: Run** GM.
- [ ] **Step 5: Commit** `feat(term): generic PTY port session with fake-port tests (W1 T4)`.

