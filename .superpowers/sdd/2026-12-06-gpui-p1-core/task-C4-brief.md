### Task C4: daemon link, wiring, gate state, quit guard, startup `Stage` (S-M)

**Files:**
- Create: `crates/core/src/daemon/{mod.rs, link.rs, wiring.rs, scope.rs, gate.rs, quit.rs, stage.rs, bundle_paths.rs}`
- Modify: `crates/core/Cargo.toml` (`twenty2nd-client`, `-proto`, `-term`, `-git`, `-accounts`, `-agent`, `-os`, `anyhow`); `crates/app/src/{daemon_link.rs, wiring.rs, bundle_paths.rs}` (re-exports); `crates/app/src/daemon_gate.rs` (keeps `BAND_*` colours, `DaemonGate` drawing as `pub fn gate_ui(gate: &mut DaemonGate, ui: &mut egui::Ui) -> Option<Wiring>`, and `pub fn quit_ui(guard: &mut QuitGuard, ctx: &egui::Context)`); `crates/app/src/main.rs` (`Stage` → `twenty2nd_core::daemon::Stage<WorkspaceView>`); `crates/app/src/workspace_view.rs:117-131` (`EpochFn`, `ScopeFn`, `identity_scope` imported from core)
- Test: the moved tests: `daemon_link.rs` 4, `wiring.rs` 15, `bundle_paths.rs` 4, and the `daemon_gate.rs` tests that need no `Ui` (the rest stay in app)

**Interfaces:**
- Produces `twenty2nd_core::daemon::scope`: `pub type EpochFn`, `pub type ScopeFn`, `pub fn identity_scope(backend: Arc<dyn Backend>) -> ScopeFn` (moved verbatim from `workspace_view.rs`).
- Produces `twenty2nd_core::daemon::link`: `DaemonLink`, `retry_delay`, `upgrade_banner`, `UPGRADE_KEPT`, `cfg(unix)` as today.
- Produces `twenty2nd_core::daemon::wiring`: the whole public API of `wiring.rs` (`Args`, `parse_args`, `daemon_exe`, `Wiring`, `in_process`, `FailureKind`, `DaemonFailure`, `Startup`, `WiringKind`, `wiring_kind`, `make`, `connect`, `accounts`, `shell_spec`, `bare_launch_line`, `deferred_launch_line`, `ShellEnvSource`, `IN_PROCESS_BANNER`).
- Produces `twenty2nd_core::daemon::bundle_paths` (from `app/src/bundle_paths.rs`).
- Produces `twenty2nd_core::daemon::gate`: `DaemonGate` (`new`, `offers_in_process`, `busy`, `poll`, `copy`), with `act(&mut self, action: GateAction, waker: Option<&Waker>) -> Option<Wiring>` replacing `Option<&egui::Context>`; `GateAction`; `RUN_WITHOUT_DAEMON`.
- Produces `twenty2nd_core::daemon::quit`: `QuitGuard` (`new`, `on_close_requested`, `asking`, `confirm`, `cancel`) and `quit_message`.
- Produces `twenty2nd_core::daemon::stage`: `pub enum Stage<W> { #[cfg(unix)] Gate(DaemonGate), Running(Box<W>) }`.
- `dll_search.rs` stays in `app` (it runs at process start and is Windows-only).

- [ ] **Step 1:** Move the tests into the core modules (they fail to compile). Add `stage_holds_any_frontend` (`Stage::<u8>::Running(Box::new(7))` matches `Running`).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core daemon::`. Expected: FAIL.
- [ ] **Step 3: Implement** the move and the app adapters.
- [ ] **Step 4: Run** the tests (PASS), then the Gate. Also run the Windows clippy line again, since `wiring` has `cfg(windows)` branches.
- [ ] **Step 5: Commit** `core: daemon link, wiring, gate and startup stage`.

