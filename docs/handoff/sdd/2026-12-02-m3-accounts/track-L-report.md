# Track L report: shared config links, re-link, `mcpServers` copy (Tasks L1, L2)

Status: DONE
Branch: `m3/l` (worktree `/Users/admin/WebstormProjects/22nd-m3l`), on top of S `7b3d498`. Not pushed.
Commits:
- `e3f9b39 feat(accounts): share config by linking non-private entries` (L1)
- `048f871 feat(accounts): re-link diverged entries, copy user MCP servers` (L2)

Files: `crates/accounts/src/{link,mcp}.rs`, `crates/accounts/tests/{link,mcp}.rs` only. No Cargo changes.

## Verification
- TDD: both tasks RED first (unresolved imports), then GREEN.
- Before each commit: `cargo fmt --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` all pass (L1: 103 passed, L2: 113 passed, 0 failed).
- Track tests run 3 times after the last commit: `--test link` 13/13, `--test mcp` 7/7 each time.
- All tests use `tempfile` dirs as fake `~/.claude` / account dir / `~/.claude.json`; nothing touches the real home or credentials.

## Contract (as planned)
- `link::is_private(Tool, &str) -> bool`: exactly the plan's name / prefix / suffix lists plus "contains `.tmp`".
- `link::SyncReport { linked, unchanged, pruned, diverged, shared_missing }` (Debug, Clone, Default, PartialEq, Eq).
- `link::sync_links(tool, shared, account_dir) -> Result<SyncReport, AccountError>`: plan's algorithm. Sorted names; absolute links `shared.join(name)`; a link into `shared` pointing at another entry is re-pointed (link removed, never its target); regular file / real dir / foreign symlink → `diverged`, untouched; dangling links into `shared` → removed, `pruned`. `shared` not a dir (following symlinks, since `~/.claude` may itself be a link) → `shared_missing`, nothing changed.
- `link::relink(shared, account_dir, name, now_unix) -> Result<PathBuf, AccountError>`: renames the account entry to `<name>.22nd-<now_unix>.bak`, links, returns the backup path. If the symlink call fails the backup is renamed back.
- `mcp::sync_mcp_servers(home_claude_json, account_claude_json) -> Result<bool, AccountError>`: copies only the top-level `mcpServers` value (compared as `serde_json::Value`, written `to_string_pretty`), removes it when the home file/key is absent, home unparsable or not an object → `Err(Io("~/.claude.json is not valid JSON"))` and account untouched. Write = `create_new` temp with mode 0600 in the same dir + `sync_all` + rename; only when the value differs (mtime kept otherwise). No value is ever logged or put in an error.

## Deviations / additions (additive, no signature change)
- Extra tests beyond the plan's 16 (total 20): `link_to_other_shared_entry_is_repointed`, `foreign_symlink_is_reported_not_replaced`, `relink_never_overwrites_an_existing_backup`, `mcp_corrupt_account_file_is_not_overwritten`.
- Extra safety refusals: `sync_links`/`relink` return `UnsafePath` if the account dir is a symlink or not a dir. `relink` also errors (changing nothing) when the name is `""`, `.`, `..`, contains `/` or NUL (`UnsafePath`), is missing from `shared` or from the account dir, is already the correct link, or the `.bak` path already exists (never overwrites a backup).
- `sync_mcp_servers`: an account `.claude.json` that exists but is not a JSON object → `Err(Io(..))`, file untouched (protects `oauthAccount` etc.); neither side has `mcpServers` and the account file is missing → `Ok(false)`, nothing created.
- Note for F: `relink` takes no `Tool`, so it cannot check the private list itself; callers must pass only names from `SyncReport::diverged` (which never holds a private entry). Do not relink arbitrary names.

## Fix round 1 (security: `relink` must refuse private entries)

Commit: `daca92e fix(accounts): relink refuses private entries` on `m3/l` (not pushed).

- **New signature (Track F must use this):**
  `pub fn relink(tool: Tool, shared: &Path, account_dir: &Path, name: &str, now_unix: u64) -> Result<PathBuf, AccountError>`
  (`tool` first, same order as `sync_links(tool, shared, account_dir)`).
- If `is_private(tool, name)` → `Err(AccountError::UnsafePath(PathBuf::from(name)))`, checked before anything is touched: no backup, no link, account file left as is. The private list therefore can no longer be bypassed, e.g. `relink(Codex, .., "auth.json", ..)` or `relink(Claude, .., ".credentials.json" / ".claude.json", ..)`.
- Call sites: only the tests (`tests/link.rs`, 6 calls updated to pass `Tool::Claude`); no other code calls `relink` yet. Doc comment updated.
- TDD: new test `relink_refuses_private_names` (Codex `auth.json`, Claude `.claude.json`, `.credentials.json`; each present in both shared and account, asserts `UnsafePath(name)`, account file still a regular file with its own content, no `.bak`, shared untouched). RED = compile error E0061 (relink took 4 args), then GREEN.
- Commands, all in `/Users/admin/WebstormProjects/22nd-m3l`:
  - `cargo fmt --check`: clean
  - `cargo clippy --workspace --all-targets -- -D warnings`: clean
  - `cargo test -p twenty2nd-accounts` ×3: 26 passed, 0 failed each time (model 5, link 14, mcp 7)
  - `cargo test --workspace`: 114 passed, 0 failed
