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


# Track I: integration (last)

### Task I1: Agent status in the daemon

**Files:**
- Modify: `crates/daemon/src/agent_probe.rs` (re-export `twenty2nd_agent::detector::tracker_factory` as the daemon default), `crates/daemon/src/main.rs` (pass `tracker_factory()` in `ServerConfig`)
- Test: `crates/daemon/tests/daemon.rs`

- [ ] **Step 1: Write failing tests:** `daemon_reports_agent_running_then_waiting` (same fake `claude` script as E3, spawned through the daemon: `Info.status` goes `Running` then `Waiting` with `attention`), `status_change_sent_once` (no duplicate `Info` frames for an unchanged status across 2 s).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: pass.
- [ ] **Step 5: Commit** `feat(daemon): report agent running/waiting per session`

### Task I2: App on the daemon and real git

**Files:**
- Modify: `crates/app/src/wiring.rs`

`wiring::make`: default → `DaemonClient::connect_upgrading(paths, current_exe().parent()/22nd-daemon)` and `GitWorkspace::open(paths.repos())`; `--in-process` → `InProcessBackend::with_probe(tracker_factory())` + `GitWorkspace`. If the daemon cannot start, fall back to in-process and show a one-line banner in `YELLOW`: `daemon unavailable: terminals will close with the app`. A `Reconnecting` state shows `reconnecting…` in `FAINT` in the tab bar.

- [ ] **Step 1: Write failing test:** `parse_args_defaults_to_daemon` (no args → `in_process == false`).
- [ ] **Step 2: Run, expect FAIL** (if D already covered it, extend with `--in-process` → true and keep).
- [ ] **Step 3: Implement.** `cargo build --release` produces `target/release/22nd` and `target/release/22nd-daemon` side by side.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace -- -D warnings`.
- [ ] **Step 5: Commit** `feat(app): use the daemon and git workspace by default`

### Task I3: End-to-end check, RAM, report

**Files:**
- Create: `scripts/measure-rss.sh`, `docs/m1-m2-report.md`
- Modify: `README.md` (status `M1-M2: daemon and workspace`; build/run notes for both binaries)

- [ ] **Step 1: Write `scripts/measure-rss.sh`:** builds release; creates `TWENTY2ND_HOME` in `/tmp`; registers 9 repos (the owner's paths when `--owner-repos` is passed, else 9 temp git repos); writes a `layout.json` with 3 shell tabs; starts `22nd`; after 10 s idle prints RSS (MB) of `22nd`, of `22nd-daemon`, and their sum, via `ps -o rss= -p`; also prints time from launch to the first `22nd-daemon` socket accept as a start-time proxy. Shells are reported separately, not in the sum (spec counts `22nd` + `22nd-daemon`).
- [ ] **Step 2: Run** `scripts/measure-rss.sh`. Expected: sum ≤ 150 MB. If over, record the number and the top heap users (`vmmap --summary`) in the report instead of tuning here.
- [ ] **Step 3: Manual checklist** (owner or implementer; record pass/fail in `docs/m1-m2-report.md`):
  1. Add repo by path (incl. one with a space); sidebar shows branch, `~N`, `↑/↓`.
  2. Cmd+T, Cmd+D, Cmd+Shift+D, Cmd+W, Cmd+1…9, Cmd+Alt+arrows behave as in D4.
  3. Run `claude` in a pane, quit 22nd (Cmd+Q) mid-answer, reopen: same tabs/splits, `claude` still answering.
  4. Rebuild with a trivial change, reopen 22nd: daemon pid changes, `claude` keeps running, screen intact.
  5. Sidebar square turns green while `claude` works and yellow when it waits for input.
  6. Create a child worktree from a new branch and from an existing branch; it appears next to the repo.
  7. Make 2 files dirty in it, delete: the dialog says `2 uncommitted files will be lost.`; after Delete the directory and branch are gone and its terminals are closed.
  8. RSS line from Step 2.
- [ ] **Step 4: Write the report** with results and any failures as follow-ups.
- [ ] **Step 5: Commit and push** `docs: M1-M2 report`; CI green.
