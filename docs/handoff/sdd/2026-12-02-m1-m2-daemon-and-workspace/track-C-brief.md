# 22nd: M1 Daemon + M2 Workspace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Terminals that live in a separate `22nd-daemon` (they survive closing the app and upgrading 22nd), and an app with a repo → worktree sidebar, tabs and splits per worktree, child-worktree create/delete, and quick status (branch, dirty, ahead/behind, agent running/waiting).

**Architecture:** `22nd-daemon` owns every PTY (`twenty2nd_term::Session`) and serves length-prefixed postcard frames on a Unix socket; the app mirrors screens from row diffs. The app codes against a `Backend` trait (in-process or daemon) and a `Workspace` trait (memory fake or `git` CLI), so UI, daemon, git and agent detection are built in parallel tracks and joined at the end. On upgrade the new daemon takes over PTY master fds (SCM_RIGHTS) plus serialized alacritty grids from the old daemon; children are never signalled.

**Tech Stack:** Rust stable, eframe/egui 0.38, alacritty_terminal 0.26 (`serde` feature, default), portable-pty 0.9, serde 1.0, postcard 1.2 (`use-std`), serde_json 1.0, libc 0.2, anyhow 1, tempfile 3.27 (dev). std threads only: no tokio, no mio.

**Spec:** `docs/superpowers/specs/2026-12-02-22nd-design.md` (binding: section "Quyết định cho M1-M2").

## Tracks and dependency graph

```
T0 (contracts, sequential) ──┬─> A  daemon + DaemonClient ──┐
                             ├─> B1 freeze/adopt + fdpass ───┼─> B2 upgrade takeover ─┐
                             ├─> C  git crate ───────────────┼────────────────────────┼─> I integration
                             ├─> D  app UI ──────────────────┤                        │
                             └─> E  agent detection ─────────┴────────────────────────┘
```

- **T0** first, alone, merged into branch `m1-m2` (cut from `m0-terminal` after the final-review fixes land: `Cell.dim`, `CommandSpec.env_remove`, `selection.rs`, font fallbacks, Shift+Enter).
- **A, B1, C, D, E** run concurrently, each in its own worktree: `git worktree add ../22nd-<track> -b m1m2/<track> m1-m2`. Merge into `m1-m2` in any order (suggested C, E, B1, A, D); each rebases on `m1-m2` before merging.
- **B2** after A and B1 are merged. It cannot run in parallel with A: it edits A's `server.rs`, `main.rs` and `client/src/daemon.rs`, and its tests need a working daemon.
- **I** last, after everything else is merged.

| Track | Tasks | Owns (only this track edits these while it runs) |
|---|---|---|
| T0 | 4 | root `Cargo.toml`, `Cargo.lock`, every `Cargo.toml`, `crates/term/src/{lib,screen,session}.rs`, `crates/proto/**`, `crates/client/src/{lib,backend,in_process,workspace}.rs`, every crate's `lib.rs`, stub files listed in Task 0.4, call-site edits in `crates/app/src/{main,terminal_view}.rs` |
| A | 4 | `crates/daemon/src/{main,server,conn,registry,kill,lockfile}.rs`, `crates/daemon/tests/{daemon,client}.rs`, `crates/client/src/daemon.rs` |
| B1 | 3 | `crates/term/src/{session,state}.rs`, `crates/term/tests/handoff.rs`, `crates/daemon/src/fdpass.rs`, `crates/daemon/tests/fdpass.rs` |
| C | 5 | `crates/git/src/{cmd,registry,worktree,status,git_workspace}.rs`, `crates/git/tests/*.rs` |
| D | 6 | `crates/app/src/**` (new and existing), `crates/app/assets/**` |
| E | 3 | `crates/agent/src/{probe,detector}.rs`, `crates/agent/tests/*.rs` |
| B2 | 2 | `crates/daemon/src/handoff.rs`, `crates/daemon/tests/handoff.rs`; edits `crates/daemon/src/{main,server,registry}.rs`, `crates/client/src/daemon.rs` |
| I | 3 | `crates/daemon/src/agent_probe.rs`, `crates/daemon/src/main.rs`, `crates/daemon/tests/daemon.rs`, `crates/app/src/wiring.rs`, `scripts/measure-rss.sh`, `docs/m1-m2-report.md`, `README.md` |

## Global Constraints

- macOS arm64 only. No webview/Chromium in any form.
- Packages `twenty2nd-proto`, `twenty2nd-client`, `twenty2nd-daemon`, `twenty2nd-git`, `twenty2nd-agent` (lib names with `_`). Binaries `22nd` and `22nd-daemon`. License MIT on every crate.
- Colours: background `#09090b`, text `#fafafa`, dim `#a1a1aa`, faint `#71717a`, surface `#27272a`. No rounded corners anywhere. Status colours reuse the terminal palette: running `#4ade80`, waiting `#facc15`.
- Never log, print, persist or send agent credentials or tokens. The daemon logs no input bytes, no env values and no argv (only session id, program basename and exit code). Git stderr shown to the user is redacted (`scheme://user:pass@` → `scheme://***@`).
- Never write to Claude Code or Codex config. Agent state is inferred from PTY output and process info only.
- Parallel tracks must not edit any `Cargo.toml` or `Cargo.lock` (T0 declares every dependency up front). A track that needs a new dependency stops and asks the coordinator, who adds it on `m1-m2`.
- Dependencies are pinned to exact minor versions: `serde = { version = "1.0", features = ["derive"] }`, `postcard = { version = "1.2", features = ["use-std"] }`, `serde_json = "1.0"`, `libc = "0.2"`, `tempfile = "3.27"`; existing pins stay.
- App data root: `$HOME/Library/Application Support/22nd/` (mode 0700); overridable with `TWENTY2ND_HOME`. Tests always set `TWENTY2ND_HOME` to a temp dir created under `/tmp` (Unix socket paths must stay ≤ 103 bytes).
- Every test that spawns a process cleans it up; no test touches the real app data root or the owner's repos.
- Launching Claude/Codex from a button and account switching are M3, not here. The user types `claude`/`codex` in a shell.

## Decisions this plan takes (spec left them open or silent)

- Git runs in the app process (`twenty2nd-git` on a worker thread), not in the daemon. The spec's locked line puts "trạng thái worktree" in the daemon; git state is cheap to recompute and keeping it out halves the protocol. The v2 CLI can call `twenty2nd-git` itself.
- Non-git folders can be added as `Folder` repos (one worktree, no status, no child worktrees): the owner's Orca has two folder workspaces in use.
- Child worktree path: `<repo parent>/<repo name>-<sanitized branch>`, numeric suffix on collision.
- The delete dialog also counts commits that exist only on the branch being deleted (one extra git call; same single confirmation).
- Sessions adopted on upgrade report exit code "unknown": the new daemon is not the children's parent.
- Upgrade is detected by build id (version + size + mtime of the daemon binary) and triggered by the app when it connects.
- The daemon exits after 300 s with no sessions and no clients.
- Wire format: postcard frames with a u32 length prefix.

## Review Focus

1. A frozen or suspended app (stalled client socket) must never block the daemon reading the PTY, or an agent would hang on a full PTY buffer. Test in Task A3 (`stalled_client_does_not_block_session`).
2. Agents run `git` in the same worktrees; 22nd's periodic status must not take `index.lock` or prompt for credentials. Test in Task C1 (`git_env_disables_optional_locks_and_prompts`).
3. An agent streaming output during an upgrade must keep running, lose no lines, and not get SIGHUP. Test in Task B2.1 (`takeover_during_flood_loses_nothing`).
4. Repo paths with spaces or Vietnamese, or added via a subdirectory or a child worktree, must register the main worktree once. Test in Task C1 (`add_repo_normalizes_subdir_and_child_worktree`, `paths_with_spaces_and_vietnamese`).
5. Deleting a worktree while its terminals still run inside it: sessions are killed first, then the directory and branch are removed. Test in Task D6 (`delete_kills_sessions_before_removal`).

---


# Track C: git and repo registry (parallel)

Every git call goes through one builder so env rules hold everywhere. Tests create real repos under a temp dir with `git init -b main`, `user.name`/`user.email` set locally, and a bare "remote" repo for upstream cases.

### Task C1: Git runner and repo registry

**Files:**
- Modify: `crates/git/src/{cmd,registry}.rs`
- Create: `crates/git/tests/registry.rs`

**Interfaces:**
- Produces: `pub fn cmd::git(cwd: &Path, args: &[&str]) -> std::process::Command` (env `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`, stdin null); `pub fn cmd::run(cwd: &Path, args: &[&str]) -> Result<String, WorkspaceError>` (non-zero exit → `Git { command: "git <args>", stderr: redact(stderr) }`); `pub fn cmd::redact(s: &str) -> String`. `pub struct Registry` with `Registry::load(path: &Path) -> Registry` (missing → empty; unparsable → renamed to `repos.json.bad`, empty), `save(&self) -> io::Result<()>` (temp file + rename), `add(&mut self, path: &Path) -> Result<Repo, WorkspaceError>`, `remove(&mut self, root: &Path) -> Result<(), WorkspaceError>`, `repos(&self) -> &[Repo]`. File: `{"version":1,"repos":[{"name":"…","root":"…","kind":"git"|"folder"}]}`.

`add` rules: expand leading `~`; canonicalize (missing → `NotFound`); `git rev-parse --is-bare-repository` true → `BareRepo`; inside a work tree → root = parent of `git rev-parse --path-format=absolute --git-common-dir` (the main worktree, even when given a child worktree or a subdirectory); not a repo → `RepoKind::Folder` with root = the path; name = root's last component; adding an existing root returns it unchanged.

- [ ] **Step 1: Write failing tests:** `git_env_disables_optional_locks_and_prompts` (Review Focus 2: `git(..).get_envs()` contains `GIT_OPTIONAL_LOCKS=0` and `GIT_TERMINAL_PROMPT=0`), `git_error_redacts_url_credentials` (`redact("fatal: https://u:tok@h/r")` == `"fatal: https://***@h/r"`), `add_repo_normalizes_subdir_and_child_worktree` (Review Focus 4: adding `repo/src` and a child worktree both yield root == `repo`, registry has 1 entry), `paths_with_spaces_and_vietnamese` (repo at `<tmp>/Dự án 1` round-trips through save/load), `add_bare_repo_is_refused`, `add_folder_is_folder_kind`, `add_missing_path_is_not_found`, `registry_round_trip`, `corrupt_registry_is_backed_up`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-git --test registry`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 9 PASS.**
- [ ] **Step 5: Commit** `feat(git): git runner and persisted repo registry`

### Task C2: List worktrees and status

**Files:**
- Modify: `crates/git/src/{worktree,status}.rs`
- Create: `crates/git/tests/status.rs`; parser unit tests inline

**Interfaces:**
- Produces: `pub fn worktree::list(repo: &Path) -> Result<Vec<Worktree>, WorkspaceError>` (`git worktree list --porcelain -z`; first entry `is_main`); `pub fn worktree::parse_list(out: &str) -> Vec<Worktree>`; `pub fn status::status(wt: &Path) -> Result<WorktreeStatus, WorkspaceError>` (`git status --porcelain=v2 --branch -z --untracked-files=all`); `pub fn status::parse_status(out: &str) -> WorktreeStatus`.

`dirty_files` counts every entry line (`1`, `2`, `u`, `?`); `# branch.head (detached)` → `branch: None`; `# branch.ab +A -B` → ahead/behind and `has_upstream: true`; no `branch.upstream` → `has_upstream: false`, ahead/behind 0.

- [ ] **Step 1: Write failing tests:** `parse_list_main_child_detached_locked` (fixed porcelain string with 3 entries), `parse_status_headers_and_entries` (fixed string → branch `dev`, dirty 3, ahead 1, behind 2), `list_main_and_child` (real repo + `git worktree add`), `status_counts_dirty_and_untracked` (1 modified + 2 untracked in a new dir → 3), `status_ahead_behind` (against a bare remote), `status_detached_head`, `status_no_upstream`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 7 PASS.**
- [ ] **Step 5: Commit** `feat(git): worktree list and porcelain v2 status`

### Task C3: Create child worktree

**Files:**
- Modify: `crates/git/src/worktree.rs`
- Create: `crates/git/tests/create.rs`

**Interfaces:**
- Produces: `pub fn worktree::child_path(repo_root: &Path, branch: &str) -> PathBuf`; `pub fn worktree::create(repo: &Path, source: &BranchSource) -> Result<Worktree, WorkspaceError>`; `pub fn worktree::branches(repo: &Path) -> Result<Vec<String>, WorkspaceError>` (`git for-each-ref --format=%(refname:short) refs/heads refs/remotes`, drop `*/HEAD`, remote names `origin/x` reported as `x` when no local `x` exists; sorted, unique).

Placement (spec: next to the repo): `<parent of repo root>/<repo name>-<branch with every char outside [A-Za-z0-9._-] replaced by '-'>`; if taken, append `-2`, `-3`, …. Commands: `New` → `git worktree add -b <name> <path> <base or HEAD>`; `Existing` local → `git worktree add <path> <name>`; `Existing` remote-only → `git worktree add --track -b <name> <path> <remote>/<name>`.

- [ ] **Step 1: Write failing tests:** `child_path_is_sibling_and_sanitized` (`/w/app`, `feat/x y` → `/w/app-feat-x-y`; existing dir → `/w/app-feat-x-y-2`), `create_new_branch_places_sibling` (worktree exists, branch `x` exists, path is sibling), `create_new_branch_from_base`, `create_from_existing_local_branch`, `create_from_remote_only_branch_tracks` (upstream is `origin/r`), `create_with_branch_checked_out_elsewhere_errors` (`Err(Git{..})` with stderr mentioning `already`), `branches_lists_local_and_remote`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 7 PASS.**
- [ ] **Step 5: Commit** `feat(git): create child worktrees next to the repo`

### Task C4: Delete preview and delete

**Files:**
- Modify: `crates/git/src/worktree.rs`
- Create: `crates/git/tests/delete.rs`

**Interfaces:**
- Produces: `pub fn worktree::delete_preview(wt: &Path) -> Result<DeletePreview, WorkspaceError>`; `pub fn worktree::delete(repo: &Path, wt: &Path) -> Result<(), WorkspaceError>`.

`dirty_files` = C2's count. `unpushed_commits` = `git rev-list --count <branch> --not --exclude=refs/heads/<branch> --branches --remotes` (commits only on this branch; 0 when detached). `delete`: refuse when `wt` is the main worktree (`MainWorktree`); `git worktree remove --force --force <wt>` (second force covers locked); then `git branch -D <branch>` if not detached; if the directory still exists after remove, `remove_dir_all` it and `git worktree prune`.

- [ ] **Step 1: Write failing tests:** `delete_preview_counts_dirty` (2 modified + 1 untracked → 3), `delete_preview_counts_unpushed` (2 commits on the child branch only → 2), `delete_dirty_worktree_removes_dir_and_branch` (dir gone, `git branch --list x` empty, `worktree list` has 1 entry), `delete_main_worktree_is_refused`, `delete_detached_worktree_skips_branch`, `delete_locked_worktree`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 6 PASS.**
- [ ] **Step 5: Commit** `feat(git): delete worktree and branch with preview`

### Task C5: `GitWorkspace` (Workspace implementation)

**Files:**
- Modify: `crates/git/src/git_workspace.rs`
- Create: `crates/git/tests/workspace.rs`

**Interfaces:**
- Consumes: `Workspace` (Task 0.4); C1–C4.
- Produces: `pub struct GitWorkspace`, `GitWorkspace::open(repos_file: PathBuf) -> GitWorkspace`, `impl Workspace for GitWorkspace` (registry behind a `Mutex`, saved after add/remove; `Folder` repos: `worktrees` returns one main `Worktree { branch: None, head: "" }`, `status`/`create_worktree`/`delete_*` return `FolderRepo`).

- [ ] **Step 1: Write failing tests:** `workspace_end_to_end` (add repo, create `New{name:"t"}`, status of child clean, delete_preview 0/0, delete, `worktrees` back to 1, reopen from file → repo still listed), `folder_repo_has_single_worktree_and_no_status`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd-git && cargo clippy -p twenty2nd-git -- -D warnings`. Expected: 31 passed.
- [ ] **Step 5: Commit** `feat(git): GitWorkspace implements Workspace`

---

