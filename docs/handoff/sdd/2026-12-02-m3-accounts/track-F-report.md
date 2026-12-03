# Track F report (F1, F2)
Status: DONE. Branch m3-merge, worktree 22nd-m3s, not pushed.
Commits: 8bf305e feat(accounts): AccountsHome facade; 081ee07 test(accounts): selected account applies to old tabs, not running agents.
Files: crates/accounts/src/{home,lib}.rs, tests/{home,acceptance}.rs. No Cargo changes.
Tests: home 9/9, acceptance 3/3; full `cargo test -p twenty2nd-accounts` x3 green; fmt and clippy --workspace --all-targets -D warnings clean.
Deviations:
- F1 RED step skipped (tests and impl written together; tests then passed first run). 
- make_id keeps ids unique across tools, so acceptance tests look up account ids from the registry (labels "a claude", "b codex") instead of assuming id `a`.
- add() rolls back the new dir if saving the registry fails; remove() returns NotFound for unknown ids before signing out; relink() also requires the account to be in the registry.
- status/sign-out run via layout.shim(tool) with the caller's path_env; no logging of AccountStatus or mcpServers.

## Fix round 1
Status: DONE. Commit: see `git log` on m3-merge ("fix(accounts): add rollback, race-safe ordered remove, stronger acceptance").
- I1: add() rolls back registry entry and dir when select/link/mcp fails; test add_rolls_back_when_linking_fails (RED seen: 2 new tests failed first, then GREEN).
- I2: remove() re-checks membership under the lock (NotFound otherwise); missing dir counts as removed; test remove_twice_second_time_not_found.
- M3: account dir deleted before registry save; on dir failure registry entry is kept; test remove_keeps_registry_entry_when_dir_delete_fails.
- M5: acceptance running_agent test now asserts CFG=b on a later `claude` and has a screen_text failure message.
Tests: home 12/12, acceptance 3/3, crate x3 green, fmt+clippy clean.

## Fix round 2
Status: DONE. Commit: "fix(accounts): validate account path before logout/sync, lock remove, shim refuses symlinked parents" on m3-merge.
- R1: remove() holds the mutation lock from the membership check through sign-out and deletion (test slow_remove_cannot_delete_readded_account).
- R2: `validate_account_path` (accounts/, accounts/<tool>/ real dirs; account dir not a symlink) runs before sign-out; shim.rs now refuses (exit 1) when `$root/accounts` or `$root/accounts/<tool>` is a symlink. Tests remove_refuses_symlinked_tool_dir_before_logout, shim_refuses_symlinked_accounts_parent (in tests/home.rs).
- R3: validate_account_path runs in sync_one (used by select and sync_all) before link or mcp sync, even when the shared dir is absent (test mcp_sync_never_writes_through_symlinked_account_dir).
- RED seen: all 4 new tests failed before the fix. home 16/16; crate x3 green; fmt + clippy clean.
- Note: the lock hold means add/select/sync block up to 15 s during a remove's sign-out.
