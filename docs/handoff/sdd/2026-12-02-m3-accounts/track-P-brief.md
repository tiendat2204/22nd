# 22nd: M3 Claude Code / Codex Accounts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Several Claude Code and Codex accounts in 22nd, each with its own login, all sharing the owner's config in `~/.claude` / `~/.codex`; typing `claude` or `codex` in any 22nd shell, including tabs opened earlier, uses the account currently selected per tool.

**Architecture:** A new crate `twenty2nd-accounts` keeps an account registry and one private config dir per account under the 22nd data root (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`), filled with symlinks to every non-private entry of `~/.claude` / `~/.codex`. It generates `claude` and `codex` shim scripts that read the per-tool selection file at each run and `exec` the real binary further down `PATH`, plus a zsh `ZDOTDIR` wrapper that keeps the shim dir first on `PATH` after the owner's rc files run. The app gives every shell it spawns that env, shows a per-tool account picker, and logs an account in by typing the login command into a new terminal tab.

**Tech Stack:** Rust stable, serde 1.0, serde_json 1.0, POSIX `sh` (shims), zsh (wrapper), eframe/egui 0.38 (picker), tempfile 3.27 (dev), `twenty2nd-term` (dev, PTY acceptance tests). No new third-party dependency.

**Spec:** `docs/superpowers/specs/2026-12-02-22nd-design.md` (binding: "Mục tiêu" item 4, the accounts line in "Các quyết định đã chốt", and "Quyết định cho M3"). Builds on `docs/superpowers/plans/2026-12-02-m1-m2-daemon-and-workspace.md` (names, data root, `Backend`, `CommandSpec`, app structure).

## Research that fixes the design (checked 2026-12-02 on the owner's machine, no secret read)

- Claude Code 2.1.331: `CLAUDE_CONFIG_DIR` moves the whole config dir, including `.claude.json` (a fresh dir gets its own `.claude.json`; `claude auth status --json` reports `configDirectory`). Docs: "Each directory has its own settings, session history, and claude.ai login".
- macOS Keychain service is `Claude Code-credentials` for the default dir and `Claude Code-credentials-<first 8 hex of sha256(CLAUDE_CONFIG_DIR string)>` otherwise (verified by hashing Orca's 3 profile paths against service names; values not printed). So per-account credentials need nothing from 22nd except a stable dir path. Fallback store `<dir>/.credentials.json` (0600) when the Keychain refuses.
- `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `CLAUDE_CODE_OAUTH_TOKEN` take precedence over the stored login.
- `claude auth status --json` returns non-secret fields `loggedIn`, `email`, `orgName`, `subscriptionType` (and others); exit 0 even when signed out. `claude auth login` / `claude auth logout` exist.
- `~/.claude.json` holds user-scope MCP servers (`mcpServers`) next to per-account data (`oauthAccount`, trust state), so it can be neither linked nor left out.
- Codex 0.172.0: `CODEX_HOME` moves the home; login stored in `$CODEX_HOME/auth.json` by default (`cli_auth_credentials_store = file | keyring | auto`). `codex login status` exits 0 signed in, 1 signed out; its text can include a masked API key, so 22nd uses the exit code only. `codex login` / `codex logout` exist.
- Orca (behaviour reference): `claude-profiles/<id>/home` symlinks `plugins`, `projects`, `skills`, `hooks`, `plans`, `todos`, `history.jsonl`, … into `~/.claude`, keeps `.claude.json`, `policy-limits.json*`, `remote-settings.json*`, `sessions`, `state`, `cache` private, and copies `settings.json` with a key-sync list; `codex-accounts/<id>/home` symlinks `AGENTS.md`, `sessions`, `memories`, … and keeps `auth.json` and every `*.sqlite*` private. Orca shells use a `ZDOTDIR` wrapper.
- The owner's shell is `/bin/zsh`; `~/.zprofile` and `~/.zshrc` rewrite `PATH` (15 lines), and `/etc/zprofile` runs `path_helper`. An env-only `PATH` prepend would be undone before the first prompt, which is why the wrapper exists.

## Decisions this plan takes

- Decision: link every entry of `~/.claude` / `~/.codex` except a fixed private list (below), instead of an allow-list. New files the tools add later are shared without a 22nd update; the private list is what Orca and the docs show to be per-login or per-process.
- Decision: `~/.claude.json` is never linked; 22nd copies only its top-level `mcpServers` value into each account's `.claude.json` (on add, select and app start). MCP servers added with `claude mcp add` under an account stay in that account; the picker hint says to add them from a shell with account `system`.
- Decision: the account dir *is* the config dir (`<root>/accounts/claude/<id>`), never moved or renamed, because the Keychain item is keyed to its path string. Ids are slugs fixed at creation; renaming changes only the label.
- Decision: shims are POSIX `sh` scripts with the data root baked in, honour a one-shot override `TWENTY2ND_CLAUDE_ACCOUNT` / `TWENTY2ND_CODEX_ACCOUNT`, and in account mode unset `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `CLAUDE_CODE_OAUTH_TOKEN` (names only) so the account's login wins. Selection `system` runs the binary unchanged.
- Decision: a selected account whose dir is gone makes the shim refuse (exit 1, message) rather than fall back to another login, so usage is never billed to the wrong account silently.
- Decision: identity = user-entered label (required). Claude also shows `email` from `claude auth status --json` (parsed into a struct with only the four fields above, kept in memory, never persisted or logged). Codex shows signed in / not signed in from the exit code.
- Decision: "Log in" opens a new tab in the selected worktree (or `$HOME`) and types `TWENTY2ND_CLAUDE_ACCOUNT=<id> claude auth login` (Codex: `TWENTY2ND_CODEX_ACCOUNT=<id> codex login`), so the owner sees exactly what runs and the tab is not pinned to that account afterwards.
- Decision: a newly added account becomes the selected one. Removing an account signs it out first through its own CLI (`claude auth logout` / `codex logout`, 15 s timeout) so no Keychain item is orphaned; 22nd never calls `security` itself. Removing the selected account resets the selection to `system`.
- Decision: the app finds the owner's real `PATH` once per run with `$SHELL -l -i -c` (marker-delimited output, 5 s timeout), because a Finder-launched app has a minimal `PATH`; status and logout run the shim with that `PATH`.
- Decision: full shim-first guarantee for zsh only (the owner's shell); other shells get a plain `PATH` prepend.
- Decision: no daemon change. The daemon spawns whatever `CommandSpec` the app sends; the app builds every shell spec through one function.

Private (never linked) entries, exact:
- Claude, names: `.claude.json`, `.claude.json.backup`, `.credentials.json`, `.anthropic`, `config.json`, `backups`, `cache`, `daemon`, `daemon.log`, `downloads`, `ide`, `sessions`, `state`, `statsig`, `telemetry`, `mcp-needs-auth-cache.json`, `stats-cache.json`, `.last-cleanup`, `.last-update-result.json`, `.DS_Store`; prefixes `policy-limits.json`, `remote-settings.json` (org-scoped); suffix `.lock`; names containing `.tmp`.
- Codex, names: `auth.json`, `installation_id`, `models_cache.json`, `version.json`, `log`, `tmp`, `.tmp`, `app-server-control`, `app-server-daemon`, `ipc`, `session_index.jsonl`, `.personality_migration`, `.sandbox_migration`, `chrome-native-hosts-v2.json`, `.DS_Store`; prefix `.codex-global-state.json`; suffixes `.sqlite`, `.sqlite-wal`, `.sqlite-shm`, `.lock`; names containing `.tmp`.
- Everything else is linked, e.g. Claude `CLAUDE.md`, `RTK.md`, `settings.json`, `skills`, `plugins`, `hooks`, `projects` (memory and transcripts), `history.jsonl`; Codex `AGENTS.md`, `config.toml`, `hooks.json`, `skills`, `rules`, `plugins`, `memories`, `sessions`, `history.jsonl`.

## On-disk layout (all under `Paths.root`, i.e. `$HOME/Library/Application Support/22nd/` or `TWENTY2ND_HOME`)

```
accounts/                      0700
  accounts.json                {"version":1,"accounts":[{"id":"work","tool":"claude","label":"Work","created_unix":1764633600}]}  0600
  selected-claude              one line: account id, or empty = system   (written temp + rename)
  selected-codex
  claude/<id>/                 CLAUDE_CONFIG_DIR, 0700: private files + symlinks into ~/.claude
  codex/<id>/                  CODEX_HOME, 0700: private files + symlinks into ~/.codex
bin/claude, bin/codex          shims, 0755, first line after shebang: "# 22nd-shim v1 tool=<tool>"
shell/zsh/.zshenv              ZDOTDIR wrapper, 0644
```

## Tracks and dependency graph

```
M1/M2 T0 merged ─> S (crate contract) ──┬─> P  registry, selection, dirs ─┐
                                         ├─> L  links, mcp copy ───────────┼─> F facade + PTY acceptance ─┐
                                         ├─> W  shims, zsh wrapper ────────┤                               │
                                         └─> X  status, login-shell PATH ──┘                               ├─> I integration
M1/M2 D merged + S + P ─────────────────────> U  picker view (unwired) ────────────────────────────────────┤
M1/M2 I merged ────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **S** first, alone, on branch `m3` cut from `m1-m2` right after M1/M2 Task 0.4 merges (so the workspace `members` line and `Cargo.lock` do not conflict later).
- **P, L, W, X** run concurrently with each other and with M1/M2 tracks A–E (they touch only `crates/accounts`): `git worktree add ../22nd-m3-<track> -b m3/<track> m3`; merge into `m3`.
- **F** after P, L, W, X are merged into `m3`.
- **U** after M1/M2 Track D is merged into `m1-m2` and P is merged into `m3`: branch `m3/ui` from `m1-m2`, `git merge m3` (crate types, `validate_label`); merged together with `m3` at I.
- **I** last: after M1/M2 Track I is merged, branch `m3/integration` from `m1-m2`, merge `m3` and `m3/ui`, then run I1–I3.

| Track | Tasks | Owns (only this track edits these while it runs) |
|---|---|---|
| S | 1 | root `Cargo.toml` (`members` line), `Cargo.lock`, `crates/accounts/Cargo.toml`, `crates/accounts/src/{lib,model,layout}.rs`, every stub in `crates/accounts/src/` |
| P | 2 | `crates/accounts/src/store.rs`, `crates/accounts/tests/store.rs` |
| L | 2 | `crates/accounts/src/{link,mcp}.rs`, `crates/accounts/tests/{link,mcp}.rs` |
| W | 2 | `crates/accounts/src/{shim,zsh}.rs`, `crates/accounts/tests/{shim,zsh}.rs`, `crates/accounts/tests/common/mod.rs` |
| X | 1 | `crates/accounts/src/{runner,status}.rs`, `crates/accounts/tests/status.rs` |
| F | 2 | `crates/accounts/src/home.rs`, `crates/accounts/tests/{home,acceptance}.rs` |
| U | 1 | `crates/app/src/accounts_view.rs`, the `mod accounts_view;` line in `crates/app/src/main.rs`, the `twenty2nd-accounts` line in `crates/app/Cargo.toml` |
| I | 3 | `crates/app/Cargo.toml`, `crates/app/src/{wiring,sidebar,workspace_view,main}.rs` (edits listed per task), `docs/m3-report.md`, `README.md` |

Additions to M1/M2 interfaces (Tracks U and I only, nothing else changes): `twenty2nd` (app) depends on `twenty2nd-accounts` (U); new `wiring::shell_spec`, used by every app call site that today builds `CommandSpec::login_shell()`; the sidebar draws `accounts_view` in a bottom section; `Backend`, `Workspace`, protocol and daemon are untouched.

## Global Constraints

- macOS arm64 only. No webview/Chromium in any form. License MIT on the new crate.
- Package `twenty2nd-accounts`, lib `twenty2nd_accounts`. Dependencies pinned as in M1/M2: `serde = { version = "1.0", features = ["derive"] }`, `serde_json = "1.0"`; dev `tempfile = "3.27"`, `twenty2nd-term = { path = "../term" }`. Parallel tracks never edit a `Cargo.toml` or `Cargo.lock`; S declares everything for the crate, U adds the one app dependency line.
- Never read, print, log, persist or send credential contents: no reading of `auth.json`, `.credentials.json`, Keychain items or token env values; env vars are only unset by name. Command stdout from status checks is parsed in memory into the fields named above and dropped; stderr is discarded. `mcpServers` values are copied byte-for-byte JSON and never logged.
- Never write inside `~/.claude`, `~/.codex` or `~/.claude.json`; 22nd only lists them and reads `~/.claude.json`. Deleting an account removes only `<root>/accounts/<tool>/<id>` and never follows a symlink.
- Tests: `TWENTY2ND_HOME`/root, `HOME` and the "shared" `~/.claude`/`~/.codex` are temp dirs; `PATH` is `<temp fake bin>:/usr/bin:/bin`; `claude`/`codex` are fake `#!/bin/sh` scripts written by the test. No test runs the real binaries, touches real credentials, the real `~/.claude`/`~/.codex` or the real data root.
- UI: colours `BG #09090b`, `FG #fafafa`, `DIM #a1a1aa`, `FAINT #71717a`, `SURFACE #27272a`, `GREEN #4ade80`, `YELLOW #facc15` (from `theme.rs`); IBM Plex Mono only; square corners; 1 px hairlines.

## Review Focus

1. The real data root contains a space (`Application Support`); a root with a space, a `'` and Vietnamese must still produce working shims. Test in W1 (`shim_works_under_root_with_space_quote_and_vietnamese`).
2. The owner's `.zshrc` puts `/opt/homebrew/bin` (real `claude`) and `~/.local/bin` (real `codex`) in front of `PATH`; the shim must still win at the prompt. Test in W2 (`rc_files_reordering_path_do_not_hide_shim`).
3. Two shim dirs on `PATH` (22nd started from a 22nd terminal with another `TWENTY2ND_HOME`) or no real binary at all must not loop. Tests in W1 (`two_shim_dirs_on_path_do_not_recurse`, `no_real_binary_exits_127`).
4. Removing an account whose dir is full of symlinks into `~/.claude` must leave `~/.claude` byte-identical, and a crafted id or a symlinked account dir must be refused. Tests in P2 (`remove_keeps_shared_targets`, `remove_refuses_symlinked_account_dir`, `ids_cannot_escape_accounts_dir`).
5. Claude or Codex may save a linked `settings.json`/`config.toml` by writing a temp file and renaming it over the link, silently un-sharing it; 22nd must report it and never overwrite the account's copy without a backup. Test in L1 (`regular_file_in_place_of_link_is_reported_not_replaced`) and L2 (`relink_backs_up_then_links`).

---


# Track P: registry, selection, account dirs (parallel)

### Task P1: Registry and selection files

**Files:**
- Modify: `crates/accounts/src/store.rs`
- Create: `crates/accounts/tests/store.rs`

**Interfaces:**
- Consumes: `Layout`, `Account`, `AccountId`, `Selection`, `Tool` (S1).
- Produces: `pub struct Registry { pub version: u32, pub accounts: Vec<Account> }` (serde, `Default`, version 1); `pub fn load_registry(layout: &Layout) -> Registry` (missing → empty; unparsable or unknown version → file renamed `accounts.json.bad`, empty); `pub fn save_registry(layout: &Layout, reg: &Registry) -> Result<(), AccountError>` (creates `accounts/` 0700, writes temp + rename, file 0600); `pub fn validate_label(label: &str) -> Result<String, AccountError>` (trimmed, 1..=40 chars, no control chars); `pub fn make_id(label: &str, existing: &[Account]) -> AccountId` (lowercase ASCII alnum kept, every other run of chars → one `-`, trimmed of `-`, cut to 24; empty → `account`; `system` reserved; taken (any tool) → `-2`, `-3`, …); `pub fn read_selection(layout: &Layout, tool: Tool) -> Selection` (missing, empty or invalid id → `System`); `pub fn write_selection(layout: &Layout, tool: Tool, sel: &Selection) -> Result<(), AccountError>` (content `<id>\n` or empty; temp + rename in the same dir).

- [ ] **Step 1: Write failing tests:** `registry_round_trip`, `missing_registry_is_empty`, `corrupt_registry_is_backed_up` (garbage → `load` empty, `accounts.json.bad` exists), `registry_file_is_private` (mode `0o600`, dir `0o700`), `make_id_cases` (`"Work"` → `work`; `"Tài khoản 2!"` → `t-i-kho-n-2`; `"   "` handled by `validate_label` → `InvalidLabel`; `"system"` → `system-2`; existing `work` → `work-2`, then `work-3`; 60-char label → id length ≤ 24), `validate_label_cases` (`" Work "` → `"Work"`; 41 chars → Err; `"a\nb"` → Err), `selection_round_trip` (System → file empty → System; `work` → file `work\n` → `Account(work)`), `selection_invalid_content_is_system` (file `../x` → System), `selection_write_is_atomic` (no `selected-claude.tmp*` left after write).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-accounts --test store`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 9 PASS.**
- [ ] **Step 5: Commit** `feat(accounts): account registry and per-tool selection files`

### Task P2: Create and remove account dirs safely

**Files:**
- Modify: `crates/accounts/src/store.rs`, `crates/accounts/tests/store.rs`

**Interfaces:**
- Produces: `pub fn create_account_dir(layout: &Layout, tool: Tool, id: &AccountId) -> Result<PathBuf, AccountError>` (parents 0700, the dir 0700; already exists → `Io("exists")`); `pub fn remove_account_dir(layout: &Layout, tool: Tool, id: &AccountId) -> Result<(), AccountError>`.

`remove_account_dir` rules, in order: path = `layout.account_dir(tool, id)`; `symlink_metadata` of it must be a real directory (a symlink → `UnsafePath`; missing → `Ok`); its parent's canonical path must equal `canonicalize(layout.tool_dir(tool))` (else `UnsafePath`); then walk depth-first with `symlink_metadata`: symlinks and files are unlinked, real dirs recursed then removed. Never call anything that follows a link.

- [ ] **Step 1: Write failing tests:** `create_account_dir_is_private` (mode `0o700`), `create_twice_errors`, `remove_keeps_shared_targets` (Review Focus 4: account dir holds symlinks `CLAUDE.md` and `skills` into a temp "shared" dir and a private file; snapshot the shared tree (paths, sizes, mtimes) before; after remove the account dir is gone and the snapshot is identical), `remove_refuses_symlinked_account_dir` (`accounts/claude/evil` is a symlink to another temp dir → `Err(UnsafePath)`, target untouched), `ids_cannot_escape_accounts_dir` (`AccountId::parse("../x")` is `Err`, so no path outside `accounts/<tool>` is ever built), `remove_missing_is_ok`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 15 PASS** (P1 + P2).
- [ ] **Step 5: Commit** `feat(accounts): private account dirs with symlink-safe removal`

---

