# Task X1a report: no stale child Error after a prompt (G03)

Worktree `D:/bai tap/22nd-rx-x1a`, branch `rx-x1a`, base 95ced4c (gpui-port). Commit: `ca65339`
(`term: a prompt clears a stale child Error (X1a)`). The only file changed is `crates/term/src/program.rs`. osc.rs was not touched.

## What changed and why

- `Records` has a new private field, `dropped_root: Option<(u64, u64)>`. It holds the `(seq, touched)` of the newest
  live root record that `on_prompt` (and so `on_exit`) dropped. It only ever moves forward (`max`), so the repeated
  `on_exit` calls from `Tracked::settle` after exit do not clear it. `reset()` clears it.
- `view()`, no-root branch: it skips descendant Error records whose `(seq, touched)` is `<=` that mark. All other
  records fold as before. If nothing is left, the result is `None`.
- **Rule chosen: ignore such records in `view()`. Do not drop them in `on_prompt`.**
  1. The spec (and the ghostty doc in our bindings) says to keep done/error records until the user has seen them. So
     the store keeps them and only the fold changes.
  2. Dropping them would break the existing test unchanged. In `old_child_error_does_not_outrank_a_newer_root`, the
     check `assert_eq!(r.len(), 2)` comes after the prompt and the stale "lint" Error is older than the dropped root,
     so the drop rule would make `len` 1.
  3. The rule matches the root-present branch from S8 fix round 1: a child Error shows over the root only when it is
     newer than the root, compared by the same `(seq, touched)` key. After the prompt, the same comparison runs
     against the root that was dropped.
- What is not stale: a child Error reported after the prompt (it has a newer `touched`), one that is newer than the
  dropped root, a stale child that reports its Error again, and any child Error when there was no live root at the
  prompt.

## Tests (crates/term/src/program.rs)

- `prompt_clears_stale_child_error`: a Working root and an older child Error, then a prompt. `view()` is `None` and the
  record is kept (`len() == 1`). It does the same for `on_exit`. **Failed before** (it showed `Some(Error)`). Passes after.
- `child_error_after_the_prompt_still_shows`: a new child Error after the prompt shows, with its msg. The stale child
  re-reporting shows. A child Error newer than the dropped root shows before and after the prompt. With no root at the
  prompt, the child Error still shows. **Failed before** (its first `view() == None` check). Passes after.
- `old_child_error_does_not_outrank_a_newer_root` (the test at the old line 1175) and
  `prompt_and_exit_drop_live_records_only` are unchanged and pass.

## Gate (on ca65339)

- `cargo fmt --all -- --check`: ok
- `cargo clippy -p twenty2nd-term --all-targets -- -D warnings`: clean
- `cargo test -p twenty2nd-term`:
  - lib: `test result: ok. 160 passed; 0 failed`
  - api_parity: `ok. 1 passed`
  - contract / handoff / session: `ok. 0 passed` (Unix-only on Windows)
  - windows_session: `ok. 6 passed`
  - doc-tests: `ok. 0 passed`
  - No flakes.

## Left over

- The daemon (`crates/daemon/src/report.rs`) also calls `Records::on_exit` on its hook records, so the same rule
  applies there. The daemon is Unix-only and was not built or tested here (needs macOS gate).
- app-gpui does not touch `Records` internals: the new field is private and `Records` is only ever built through
  `Default`. No public API changed.
