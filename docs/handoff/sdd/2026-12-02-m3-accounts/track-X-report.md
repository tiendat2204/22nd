# Track X report (Task X1)
Status: DONE. Branch m3/x (worktree 22nd-m3x), one commit `feat(accounts): status, sign-out and login-shell PATH via subprocess`, not pushed.
Files: crates/accounts/src/{runner,status}.rs, crates/accounts/tests/status.rs (6 integration tests + 1 inline parser test = 7).
RED first (compile failure), then GREEN. fmt, clippy -D warnings clean; cargo test --workspace passed 3 runs after fix.
Notes: run_with_timeout does not wait on the stdout reader past the deadline (grandchild holding pipe). Test status_timeout_is_unknown was flaky once under load (fake killed before writing pid file); test now tolerates a missing pid file. No secrets stored; codex uses exit code only.
Deviations: none.
