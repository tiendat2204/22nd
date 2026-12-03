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


# Track B2: upgrade takeover (sequential, after A and B1)

### Task B2.1: Daemon-to-daemon takeover

**Files:**
- Modify: `crates/daemon/src/handoff.rs`, `crates/daemon/src/server.rs` (dispatch `Takeover`; draining flag; insert adopted sessions), `crates/daemon/src/registry.rs` (add `freeze_all(&self) -> Vec<(SessionInfo, Frozen)>`, `insert_adopted(&self, info: SessionInfo, session: Session)`, `set_next_id(&self, id: SessionId)`), `crates/daemon/src/main.rs` (`--takeover` flag)
- Create: `crates/daemon/tests/handoff.rs`

**Interfaces:**
- Consumes: `Frozen`, `Session::adopt` (B1.1/B1.2), `send_with_fds`/`recv_with_fds` (B1.3), `HandoffMsg` (Task 0.2).
- Produces: `pub fn handoff::serve_takeover(conn: UnixStream, registry: &Registry, paths: &Paths) -> anyhow::Result<TakeoverOutcome>` (old side), `pub enum TakeoverOutcome { HandedOff, Aborted(String) }`; `pub fn handoff::take_over(paths: &Paths, build: &str) -> anyhow::Result<Vec<(SessionInfo, Session)>>` (new side, plus `next_id`).

Sequence:
```
new: lock is held by old → do not exit; connect socket; send ClientMsg::Takeover{HANDOFF_VERSION, build}
old: version unsupported → HandoffMsg::Refused, keep serving. Else set draining (reject new Spawn with Error),
     freeze_all, send Begin{old_pid, next_id, count}, then per session Session{info, pid, state} + 1 fd, then End
new: adopt each (Session::adopt); send Adopted{ids}
old: on Adopted: unlink socket, release lock, std::process::exit(0) (no destructors: Session Drop must not run)
     on EOF/error before Adopted: re-adopt its own Frozen values, clear draining, keep serving (Aborted)
new: wait for old_pid to exit (≤ 5 s), take the lock, bind, run the normal server with the adopted registry
     and next_id; for each session resize rows-1 then rows ("nudge") so full-screen programs repaint
```

- [ ] **Step 1: Write failing tests:** `takeover_keeps_child_alive_and_ids` (old daemon spawns `sh -c 'echo $$ > F; cat'` tagged `/w`, Input `one\r`; run `22nd-daemon --takeover`; old pid exits within 5 s; new client lists the same id and tag; pid in F alive; Input `two\r` → screen shows `one` and `two`), `next_id_continues_after_takeover`, `takeover_refused_on_unknown_version` (raw `Takeover{handoff_version: 99}` → `Refused`; old daemon still serves), `failed_takeover_keeps_sessions_on_old_daemon` (raw peer sends `Takeover`, reads `Begin`, disconnects → old daemon still answers and Input still reaches `cat`), `takeover_nudges_resize` (child `trap 'echo WINCH' WINCH` → `WINCH` on screen after takeover), `takeover_during_flood_loses_nothing` (Review Focus 3: child prints `line0`…`line2999` with a 1 ms sleep each, then `END`, then `cat`; takeover starts mid-stream; afterwards scrollback contains `line2999` and `END`, and the child got no HUP: a `trap 'echo HUP > G' HUP` leaves no G).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-daemon --test handoff`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd-daemon`. Expected: all A, B1 and 6 new tests pass.
- [ ] **Step 5: Commit** `feat(daemon): upgrade takeover without killing sessions`

### Task B2.2: Client-triggered upgrade

**Files:**
- Modify: `crates/client/src/daemon.rs`, `crates/daemon/tests/handoff.rs`

**Interfaces:**
- Produces: `DaemonClient::connect_upgrading(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<DaemonClient>`: `connect_or_launch`; if `daemon_build() != build_id(daemon_exe)`, spawn `daemon_exe --takeover` detached (same way as launch), wait for reconnect to a daemon whose build matches (≤ 10 s), keep mirrors and attachments (the A4 reconnect path). A protocol-version mismatch with the old daemon (it rejects `Hello`) is still upgraded through `Takeover`, which old daemons of the same `HANDOFF_VERSION` accept.

- [ ] **Step 1: Write failing tests:** `stale_build_triggers_takeover` (copy the daemon binary to `a/22nd-daemon` and `b/22nd-daemon`, set `b`'s mtime +60 s; launch `a`, spawn `cat`; `connect_upgrading(paths, b)` → `daemon_build() == build_id(b)`, session still listed, Input still echoes), `same_build_does_not_takeover` (daemon pid unchanged), `client_survives_takeover` (a client connected before the takeover reaches `Connected` again and its mirror updates afterwards).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 9 handoff tests PASS.**
- [ ] **Step 5: Commit** `feat(client): upgrade the daemon in place on build change`

---

