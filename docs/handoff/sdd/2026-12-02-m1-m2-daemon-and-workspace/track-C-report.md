# Track C report: git crate (C1-C5)

Status: DONE. Branch m1m2/c in /Users/admin/WebstormProjects/22nd-c, not pushed.
Commits: C1 git runner + registry; C2 list/status; C3 create; C4 delete; C5 GitWorkspace (see `git log m1m2/c`).
Tests: twenty2nd-git 31 passed (2 unit + 9 registry + 5 status + 7 create + 6 delete + 2 workspace), run 3x green. Workspace: 119 passed. fmt and clippy -D warnings clean.

Deviations / notes
- Did not run a separate RED step per task (tests and impl written together, then run); all tests are real-git and pass.
- Shared test helpers in crates/git/tests/common/mod.rs.
- `rev-list --exclude=<branch>` must be relative to refs/heads (plan's full refs/heads/<b> form matches nothing with --branches); fixed.
- Registry.add falls back to `--show-toplevel` when git-common-dir is not named `.git` (submodules).
- In GitWorkspace, status/delete_preview return FolderRepo only when the path is a registered Folder root.
- delete: also prunes after removal and tolerates a missing directory.
Concerns
- One run of term `session` tests (21/22) failed once while the machine was loaded by a parallel cargo build; passed on rerun (not my code).
- Remote-only branch lookup assumes remote names without '/'.

## Fix round 1
RED (before fix, `cargo test -p twenty2nd-git --no-fail-fast`): 5 failures: preview_counts_detached_commits, delete_does_not_prune_other_worktrees, existing_branch_matches_exact_remote_ref, create_rejects_option_like_names, unreadable_registry_is_not_overwritten.
Fixes (worktree.rs, registry.rs):
- I1: detached preview counts `HEAD --not --branches --remotes`.
- I2: `delete` no longer runs repo-wide `worktree prune` when `worktree remove --force --force` succeeded; prune only in the fallback (remove failed with dir gone, or dir left behind).
- I3: `remote_ref` matches exactly `refs/remotes/<remote>/<name>` for each remote from `git remote`.
- M: `create` rejects empty or `-`-prefixed branch names and bases with `WorkspaceError::Git` before running git.
- Registry: non-NotFound read error is remembered; `save` then returns an error instead of overwriting (load signature kept as plain `Registry` per the Task C1 interface).
GREEN: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` clean ("No issues found"), `cargo test -p twenty2nd-git` run 3x: all pass (36 tests, 0 failed).
