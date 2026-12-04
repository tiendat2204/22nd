### Task K3: app wiring on Windows (first whole-workspace green)

**Files:** `crates/app/src/{main,wiring,chrome,bundle_paths,daemon_gate,workspace_view}.rs`, `crates/app/src/{accounts_panel,accounts_screen,accounts_screen_tests}.rs` (gate Unix-only test fixtures only)

**Interfaces (produces):**
```rust
// main.rs
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// the macOS default-menu block behind #[cfg(target_os = "macos")]
// wiring.rs
#[cfg(unix)] use std::os::unix::net::UnixStream;
pub fn make(args: &Args, paths: &Paths) -> Startup;   // Windows: Startup::Ready(in_process(ws)) with
                                                      // banner IN_PROCESS_BANNER, in_process = true
pub fn shell_spec(cwd: &Path, accounts: Option<&AccountsHome>, user_path: Option<&OsStr>) -> CommandSpec;
                                                      // Windows: CommandSpec::default_shell() + cwd
/// What the launcher types to start `tool` when accounts are unavailable (today's None branch):
pub fn bare_launch_line(tool: Tool) -> String;        // "claude\r" / "codex\r"
// chrome.rs
pub fn traffic_lights_width(p: Platform) -> f32;      // Mac 62.0 (TRAFFIC_LIGHTS_WIDTH), Windows 0.0
// bundle_paths.rs
pub fn daemon_exe(app: &Path) -> io::Result<PathBuf>; // Windows name "22nd-daemon.exe" (used from W2)
// workspace_view.rs tests: the `h.cmd(Key, shift)` helper presses `shortcuts::chord_for(CURRENT, ..)`
//   through a new `h.command(Command)`; Q-quit tests become #[cfg(target_os = "macos")].
```

- [ ] **Step 1: Failing tests:** `windows_startup_is_in_process_with_banner` (pure `make_for(Platform::Windows, ..)` returning the wiring kind), `windows_shell_spec_is_powershell` (via an injected env/probe), `bare_launch_line_text`, `traffic_lights_zero_on_windows`, `daemon_exe_name_per_platform`; existing workspace_view tests switched to `h.command(..)` still pass on the Mac.
- [ ] **Step 2: Run** `cargo test -p twenty2nd` → FAIL. **Step 3: Implement.**
- [ ] **Step 4: Run** GM; **GW `--workspace`** (from here on, every task uses `--workspace`); flip the `continue-on-error` in `ci.yml` (T0.1) to strict.
- [ ] **Step 5: Commit** `feat(app): run on Windows in-process with PowerShell (W1 K3)`.

