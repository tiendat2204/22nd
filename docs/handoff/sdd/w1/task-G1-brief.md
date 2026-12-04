### Task G1: resolved `git.exe`, Windows env, no console windows

**Files:** `crates/git/src/program.rs` (new), `crates/git/src/{lib,cmd}.rs`, `crates/git/tests/common/mod.rs` (null device), `crates/git/tests/registry.rs` (gate its Unix part)

**Interfaces (produces):**
```rust
// program.rs
/// Pure: absolute git.exe from rooted PATH entries, `.exe` only (twenty2nd_os::which).
pub fn resolve_git_windows(env: &[(String, String)], probe: &dyn FileProbe) -> Option<String>;
/// What `Command::new` gets: Unix "git" (unchanged); Windows the resolved path, cached in a OnceLock
/// at first use; unresolved -> Err(WorkspaceError::Git{command:"git", stderr:"git.exe not found on PATH"}).
pub fn git_program() -> Result<&'static std::ffi::OsStr, WorkspaceError>;
/// `NUL` on Windows, `/dev/null` elsewhere.
pub fn null_device() -> &'static str;
// cmd.rs
pub fn git(cwd: &Path, args: &[&str]) -> Command;   // signature unchanged; Windows: program from
// git_program() (an Err surfaces at spawn as NotFound, mapped by run_capture), + env
// GCM_INTERACTIVE=never, + creation_flags(CREATE_NO_WINDOW); Unix byte-identical.
/// The env pairs `git()` sets, for tests and review: Unix the four existing ones; Windows + GCM.
pub fn git_env(p: Platform) -> &'static [(&'static str, &'static str)];
```

- [ ] **Step 1: Failing tests:** `resolves_git_exe_not_cmd`, `ignores_relative_path_entries` (a `.\git.exe` in cwd never wins), `missing_git_is_none`, `windows_env_has_gcm_never`, `mac_env_unchanged` (exactly `LC_ALL=C, GIT_OPTIONAL_LOCKS=0, GIT_TERMINAL_PROMPT=0, GIT_PAGER=cat`), `null_device_per_platform`, `isolate_uses_null_device`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-git` → FAIL. **Step 3: Implement.** **Step 4: Run** GM; GW `-p twenty2nd-git` (lib may still fail in `run_capture`/`Drain` until G2: `--keep-going`, note it).
- [ ] **Step 5: Commit** `feat(git): resolved git.exe and Windows env (W1 G1)`.

