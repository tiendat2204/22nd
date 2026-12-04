### Task G2: `run_capture` on Windows: job kill, bounded drain

**Files:** `crates/git/src/cmd.rs` (tests inline), `crates/git/tests/timeout.rs` (Windows variant of the slow command)

**Interfaces (produces):**
```rust
// Unix `Drain` and `run_capture` bodies stay as they are, behind #[cfg(unix)].
#[cfg(windows)]
// Spawn -> Job::new_kill_on_close + assign (assign failure: kill git, Err). Timeout or output cap ->
// terminate_confirmed(&job, 2 s) (only processes git started; never by pid). Readers are plain
// blocking threads; after git exits they get READER_GRACE, then the job is terminated (closing any
// grandchild that holds the pipes) and joined; a reader still blocked after that is detached and
// counted (never leaks unboundedly: one per stuck call).
pub fn run_capture(cwd: &Path, args: &[&str], timeout: Duration, max_stdout: usize) -> Result<Capture, WorkspaceError>;
/// Shared by both platforms; pure: what to do at each poll.
pub(crate) enum Step { Wait, Finished, KillTimeout, KillFull }
pub(crate) fn next_step(exited: bool, stdout_full: bool, now: Instant, deadline: Instant) -> Step;
```

- [ ] **Step 1: Failing tests:** `next_step_table` (exited wins over full; full before deadline → KillFull; past deadline → KillTimeout), Windows-only `timeout_kills_hook_tree` (a `pre-commit` hook running `ping -n 30` is gone after `TimedOut`), `output_cap_truncates_and_kills` (`git log` on a 2 000-commit fixture with `max_stdout = 1024`).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement** (Unix loop refactored to call `next_step` with identical decisions; all existing timeout tests unchanged). **Step 4: Run** GM; GW `-p twenty2nd-git`.
- [ ] **Step 5: Commit** `feat(git): job-object kill and bounded drain on Windows (W1 G2)`.

---

# Track A

