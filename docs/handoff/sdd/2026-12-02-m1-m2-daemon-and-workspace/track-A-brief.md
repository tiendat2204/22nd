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


# Track A: daemon and DaemonClient (parallel)

Threads, no event loop: one accept thread; per client one reader thread and one writer thread; one ticker thread (250 ms: exit polling, probe polling); the term crate's 3 threads per session. With 3 terminals and one app this is under 20 threads.

All daemon tests start the real binary (`env!("CARGO_BIN_EXE_22nd-daemon")`) with `TWENTY2ND_HOME` = a fresh `/tmp` temp dir and kill it in a guard's `Drop`.

### Task A1: Server lifecycle (lock, socket, hello, idle exit)

**Files:**
- Create: `crates/daemon/src/{main,server,lockfile,conn}.rs` bodies, `crates/daemon/tests/daemon.rs`

**Interfaces:**
- Consumes: `Paths`, `ClientMsg::Hello`, `DaemonMsg::Welcome/Error`, frames (Task 0.2); `ProbeFactory` (Task 0.4).
- Produces: `pub struct ServerConfig { pub paths: Paths, pub idle_exit: Duration, pub build: String, pub probe_factory: ProbeFactory }`; `pub fn server::run(config: ServerConfig) -> anyhow::Result<()>` (returns on idle exit); `pub struct DaemonLock` + `pub fn lockfile::try_lock(path: &Path) -> io::Result<Option<DaemonLock>>` (`flock(LOCK_EX | LOCK_NB)`); `main.rs`: no args = serve, `idle_exit` from `TWENTY2ND_IDLE_EXIT_SECS` (default 300), `build = build_id(current_exe)`, stderr appended to `daemon.log`.

Startup order: `paths.ensure()` → lock (held → exit 0 quietly) → path length check (> `MAX_SOCKET_PATH` → error naming the path) → remove existing socket file (lock proves it is stale) → bind, chmod 0600 → accept. Reject peers whose `getpeereid` uid differs. First frame must be `Hello` with `PROTOCOL_VERSION`, else send `Error { req: None, message: "protocol mismatch: daemon 1, client N" }` and close. Idle exit: no sessions and no clients for `idle_exit`.

- [ ] **Step 1: Write failing tests:** `welcome_reports_protocol_and_build` (raw `UnixStream`: `Welcome.protocol == 1`, `build` non-empty, `pid` == child pid), `protocol_mismatch_is_rejected` (Hello protocol 999 → `Error` containing `protocol mismatch`, then EOF), `second_daemon_exits_when_lock_held` (second process exits 0 within 2 s, first still answers), `stale_socket_is_replaced` (pre-create a dead socket file → daemon still accepts), `socket_is_private` (socket mode `0o600`, dir `0o700`), `long_socket_path_is_reported` (`TWENTY2ND_HOME` of 120 chars → exit code ≠ 0, `daemon.log` mentions `too long`), `idle_daemon_exits` (`TWENTY2ND_IDLE_EXIT_SECS=1`, no clients → process exits within 4 s).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-daemon --test daemon`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 7 PASS.**
- [ ] **Step 5: Commit** `feat(daemon): socket server lifecycle, lock, hello, idle exit`

### Task A2: Session registry and process-group kill

**Files:**
- Modify: `crates/daemon/src/{registry,kill,conn}.rs`, `crates/daemon/tests/daemon.rs`

**Interfaces:**
- Consumes: `Session` API (Task 0.1), `StatusProbe`/`ProbeFactory`.
- Produces: `pub struct Registry` with `Registry::new(next_id: SessionId, probe_factory: ProbeFactory) -> Arc<Registry>`, `spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId>`, `list(&self) -> Vec<SessionInfo>`, `write(&self, id, bytes: &[u8]) -> anyhow::Result<()>` (also `probe.on_input`), `resize`, `scroll`, `kill(&self, id) -> anyhow::Result<()>`, `screen(&self, id) -> Option<Screen>`, `next_id(&self) -> SessionId`, `subscribe(&self, tx: mpsc::Sender<RegistryEvent>)`; `pub enum RegistryEvent { Dirty(SessionId), Info(SessionInfo), Removed(SessionId) }`. `pub fn kill::terminate(pid: i32, fg_pgid: Option<i32>, grace: Duration)`.

Kill algorithm (on its own thread, `kill` returns at once): SIGHUP to `-fg_pgid` (if any and ≠ pid) and to `-pid`; poll `kill(pid, 0)` every 50 ms up to `grace` = 1 s; then SIGKILL both groups; then drop the `Session`. `Info` events fire when exit, title or polled `AgentStatus` changes (ticker, 250 ms).

- [ ] **Step 1: Write failing tests** (raw frames via a small test helper): `spawn_list_kill` (Spawn → `Spawned`; List shows id and tag; Kill → `Removed`; List empty), `input_reaches_child` (`cat`, Input `hi\r`, attach, screen shows `hi` on two rows), `resize_reaches_child` (Resize 100x30 then Input `stty size\r` → screen contains `30 100`), `exit_is_reported` (`sh -c 'exit 7'` → `Info` with `exit == Some(Exit{code:Some(7)})`), `kill_terminates_process_group` (`sh -c 'sleep 300 & echo $! > F; wait'`; after Kill, pid in F gone within 3 s), `ids_are_never_reused` (spawn, kill, spawn → second id > first).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** Log only `spawn id=N program=<basename>` and `exit id=N code=…`.
- [ ] **Step 4: Run, expect 13 PASS** (A1 + A2).
- [ ] **Step 5: Commit** `feat(daemon): session registry and process-group kill`

### Task A3: Attach and screen push

**Files:**
- Modify: `crates/daemon/src/conn.rs`, `crates/daemon/tests/daemon.rs`

**Interfaces:**
- Consumes: `diff`, `ScreenUpdate` (Task 0.3); `RegistryEvent`.
- Produces: per-client writer behaviour that B2 and I rely on: `Attach` → one full `Screen` update; later `Dirty` → diffs; `Info`/`Removed` go to every client.

Writer algorithm: the writer thread owns `last_sent: HashMap<SessionId, Screen>` and an `mpsc::Receiver<RegistryEvent>`. Loop: block for one event, then drain all pending ones into a dirty set (coalescing), send `Info`/`Removed` first, then for each attached dirty session `diff(last_sent.get(id), &registry.screen(id))`, skip empty diffs, write, store. At most one screen send per session per 16 ms. A blocked socket write blocks only this writer; the registry never waits on a client (events go through an unbounded channel of ids, so memory stays bounded by the number of sessions after coalescing).

- [ ] **Step 1: Write failing tests:** `attach_sends_full_screen_then_diffs` (first update `full`, after one more `printf` line the next update is not `full` and has ≤ 2 rows), `two_clients_see_same_session` (both mirrors equal after output), `detach_stops_updates` (no `Screen` frames within 500 ms after Detach while output continues), `stalled_client_does_not_block_session` (Review Focus 1: client X attaches and never reads; session runs `yes | head -200000; echo done`; child exits within 5 s and client Y's mirror shows `done`).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 17 PASS.**
- [ ] **Step 5: Commit** `feat(daemon): attach with coalesced row-diff screen push`

### Task A4: `DaemonClient` (Backend over the socket)

**Files:**
- Modify: `crates/client/src/daemon.rs`
- Create: `crates/daemon/tests/client.rs`

**Interfaces:**
- Consumes: `Backend` (Task 0.4), protocol (Task 0.2), `apply` (Task 0.3).
- Produces: `pub struct DaemonClient`; `DaemonClient::connect(paths: &Paths) -> anyhow::Result<DaemonClient>`; `DaemonClient::connect_or_launch(paths: &Paths, daemon_exe: &Path) -> anyhow::Result<DaemonClient>`; `fn daemon_build(&self) -> String`; `fn daemon_pid(&self) -> u32`; `impl Backend for DaemonClient`.

Behaviour: a reader thread applies `Screen` updates to `HashMap<SessionId, Option<Screen>>` mirrors and `Info` to an info map, then calls the wakeup. `spawn`/`sessions` are request/response by `req` with a 5 s timeout. Launch: `Command::new(daemon_exe)` with `process_group(0)`, `pre_exec(setsid)`, stdin/stdout null, stderr appended to `daemon.log`, then retry connect every 50 ms for 3 s. Reconnect: on EOF set `Reconnecting`, retry every 200 ms for 10 s, send `Hello`, re-`Attach` every attached id, drop mirrors of ids no longer listed, then `Connected`; after 10 s `Lost(reason)`.

- [ ] **Step 1: Write failing tests** in `crates/daemon/tests/client.rs`: `connect_or_launch_starts_daemon` (no daemon running → client connects; `daemon_pid()` alive), `session_survives_client_disconnect` (client 1 spawns `sh -c 'printf A; sleep 1; printf B; sleep 30'` and is dropped; 1.5 s later client 2 lists the id, attaches, row 0 starts `AB`), `client_mirror_matches_daemon_screen` (after 50 lines of output, `screen(id)` equals a fresh full snapshot taken by a second client), `client_wakeup_fires_on_output`, `reconnects_to_new_daemon` (kill the daemon, start another → `connection()` returns `Connected` within 5 s and `sessions()` works).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-daemon --test client`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd-daemon && cargo clippy --workspace -- -D warnings`. Expected: 22 passed.
- [ ] **Step 5: Commit** `feat(client): daemon client with launch-on-demand and reconnect`

---

