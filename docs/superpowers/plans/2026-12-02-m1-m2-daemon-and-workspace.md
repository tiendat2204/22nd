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

# Track 0: shared contracts (sequential, first)

### Task 0.1: Term crate contract additions

**Files:**
- Modify: `crates/term/Cargo.toml` (+ `serde`, `libc`; dev + `serde_json`), `crates/term/src/screen.rs`, `crates/term/src/session.rs`, `crates/term/src/lib.rs`
- Create: `crates/term/src/state.rs` (one doc line: `//! Terminal state export/import. Owned by Track B1.`)
- Modify (call sites only): `crates/app/src/main.rs`, `crates/app/src/terminal_view.rs`
- Test: `crates/term/tests/contract.rs`

**Interfaces:**
- Produces:
  - `Serialize, Deserialize` on `Size`, `Rgb`, `Cell`, `Screen`, `CommandSpec` (all fields, including `Cell.dim` and `CommandSpec.env_remove`).
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] pub struct Exit { pub code: Option<i32> }` (`None` = unknown, used by adopted sessions).
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum TermEvent { Bell, Title(String), ResetTitle }`.
  - `Session::exited(&self) -> Option<Exit>` (signature change), `Session::pid(&self) -> Option<i32>`, `Session::foreground_pgid(&self) -> Option<i32>` (via `MasterPty::process_group_leader`), `Session::title(&self) -> Option<String>`, `Session::set_event_hook(&self, f: Box<dyn Fn(TermEvent) + Send + Sync>)`. The hook runs under the `Term` lock and must not block.
  - `pub struct Frozen { pub master: std::os::fd::OwnedFd, pub pid: i32, pub state: Vec<u8>, pub exit: Option<Exit> }` (data type only; B1 adds the methods that produce and consume it).
  - `lib.rs`: `pub mod state;` and `pub use session::{CommandSpec, Exit, Frozen, Session, TermEvent};`. After this task `lib.rs` is frozen for the parallel phase.

- [ ] **Step 1: Write failing tests** in `crates/term/tests/contract.rs`:
  - `screen_serde_round_trip`: snapshot of `printf 'a\033[31mb'` → `serde_json::from_str::<Screen>(&to_string(&s))? == s`.
  - `bell_and_title_events`: hook pushes into `Arc<Mutex<Vec<TermEvent>>>`; child `printf '\033]0;hi\007\007'` → events contain `Title("hi")` then `Bell`; `title() == Some("hi")`.
  - `pid_and_foreground_pgid`: `sh -c 'sleep 5'` → `pid().is_some()` and `foreground_pgid().is_some()`.
  - `exit_has_code`: `sh -c 'exit 3'` → `exited() == Some(Exit { code: Some(3) })`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-term --test contract`
- [ ] **Step 3: Implement.** Forward `Event::Bell`, `Event::Title`, `Event::ResetTitle` from `EventProxy` to the hook and store the title. Update the two app call sites: `exit_message(code: Option<i32>) -> String` returns `process exited (code N)` or `process exited`; update its test.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(term): serde snapshot types, exit info, bell/title events, pids`

### Task 0.2: `twenty2nd-proto`: messages, frames, paths, build id

**Files:**
- Create: `crates/proto/Cargo.toml`, `crates/proto/src/{lib,msg,frame,paths,build_id}.rs`, `crates/proto/tests/proto.rs`
- Modify: root `Cargo.toml` members (add `crates/proto`; Task 0.4 adds the other four with their skeletons)

**Interfaces:**
- Produces (`msg.rs`; every type derives `Debug, Clone, PartialEq, Serialize, Deserialize`):
  ```rust
  pub const PROTOCOL_VERSION: u32 = 1;
  pub const HANDOFF_VERSION: u32 = 1;
  pub type SessionId = u64;               // daemon-assigned, starts at 1, never reused, survives takeover
  pub struct SpawnSpec { pub command: CommandSpec, pub tag: String }   // tag = canonical worktree path
  pub enum AgentKind { Claude, Codex }
  pub enum AgentState { NoAgent, Running, Waiting }
  pub struct AgentStatus { pub agent: Option<AgentKind>, pub state: AgentState, pub attention: bool } // Default = None, NoAgent, false
  pub struct SessionInfo { pub id: SessionId, pub tag: String, pub title: Option<String>, pub size: Size, pub exit: Option<Exit>, pub status: AgentStatus }
  pub enum ClientMsg {
      Hello { protocol: u32, build: String },
      Takeover { handoff_version: u32, build: String },   // first frame of a takeover connection (B2)
      Spawn { req: u32, spec: SpawnSpec, size: Size },
      List { req: u32 },
      Attach { session: SessionId }, Detach { session: SessionId },
      Input { session: SessionId, bytes: Vec<u8> },
      Resize { session: SessionId, size: Size },
      Scroll { session: SessionId, lines: i32 },
      Kill { session: SessionId },                         // also removes an exited session
  }
  pub enum DaemonMsg {
      Welcome { protocol: u32, build: String, pid: u32 },
      Spawned { req: u32, session: SessionId },
      Sessions { req: u32, sessions: Vec<SessionInfo> },
      Screen { session: SessionId, update: ScreenUpdate },
      Info { info: SessionInfo },                          // title/status/exit changed
      Removed { session: SessionId },
      Error { req: Option<u32>, message: String },
  }
  pub enum HandoffMsg {                                    // after ClientMsg::Takeover
      Begin { handoff_version: u32, old_pid: u32, next_id: SessionId, count: u32 },
      Session { info: SessionInfo, pid: i32, state: Vec<u8> },  // frame carries exactly 1 fd: PTY master
      End,
      Adopted { ids: Vec<SessionId> },                     // new → old
      Refused { reason: String },
  }
  ```
- `frame.rs`: frame = `u32` little-endian payload length + postcard payload.
  `pub const MAX_FRAME: u32 = 16 << 20; pub const MAX_HANDOFF_FRAME: u32 = 512 << 20;`
  `pub enum FrameError { Io(std::io::Error), Closed, TooLarge(u32), Decode(String) }` (+ `Display`, `Error`);
  `pub fn write_frame<T: Serialize>(w: &mut impl Write, msg: &T) -> Result<(), FrameError>`,
  `pub fn read_frame<T: DeserializeOwned>(r: &mut impl Read, max_len: u32) -> Result<T, FrameError>`,
  `pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError>` (length prefix included),
  `pub fn decode_payload<T: DeserializeOwned>(payload: &[u8]) -> Result<T, FrameError>`.
- `paths.rs`: `pub struct Paths { pub root: PathBuf }` with `from_env() -> Paths`, `socket()` (`daemon.sock`), `lock()` (`daemon.lock`), `daemon_log()` (`daemon.log`), `repos()` (`repos.json`), `layout()` (`layout.json`), `ensure(&self) -> io::Result<()>` (create root, chmod 0700), `pub const MAX_SOCKET_PATH: usize = 103`.
- `build_id.rs`: `pub fn build_id(exe: &Path) -> io::Result<String>` = `"{CARGO_PKG_VERSION}-{len}-{mtime_secs}"` of the file.

- [ ] **Step 1: Write failing tests** in `crates/proto/tests/proto.rs`:
  - `frame_round_trip`: every `ClientMsg`, `DaemonMsg` and `HandoffMsg` variant written then read back equal.
  - `two_frames_back_to_back`: two writes into one `Vec`, two reads return both in order.
  - `eof_at_boundary_is_closed`: empty reader → `FrameError::Closed`; 2 bytes of header → `Io(UnexpectedEof)`.
  - `frame_too_large_is_error`: header `MAX_FRAME + 1` → `TooLarge(MAX_FRAME + 1)` without allocating.
  - `paths_respect_env`: with `TWENTY2ND_HOME=/tmp/x` → `socket() == /tmp/x/daemon.sock`; unset → ends with `Library/Application Support/22nd/daemon.sock`.
  - `ensure_creates_private_dir`: mode `0o700`.
  - `build_id_changes_with_mtime`: same file, `File::set_modified(+60s)` → id differs; contains `env!("CARGO_PKG_VERSION")`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-proto`
- [ ] **Step 3: Implement** per Interfaces. `paths_respect_env` mutates env: run it in its own test binary or guard with a static mutex.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-proto`. Expected: 7 passed.
- [ ] **Step 5: Commit** `feat(proto): wire messages, frames, paths, build id`

### Task 0.3: Screen row diff

**Files:**
- Create: `crates/proto/src/diff.rs`; tests inline (`#[cfg(test)] mod tests`)
- Modify: `crates/proto/src/lib.rs`

**Interfaces:**
- Produces: `pub struct ScreenUpdate { pub size: Size, pub cursor: (u16, u16), pub cursor_visible: bool, pub app_cursor: bool, pub alt_screen: bool, pub bracketed_paste: bool, pub display_offset: usize, pub full: bool, pub rows: Vec<(u16, Vec<Cell>)> }` (mirror every non-cell field `Screen` has after the M0 fixes); `pub fn diff(prev: Option<&Screen>, next: &Screen) -> ScreenUpdate` (full when `prev` is `None` or size differs, else only rows whose cells differ); `pub fn apply(base: &mut Option<Screen>, update: ScreenUpdate) -> Result<(), DiffError>`; `pub enum DiffError { NoBase, SizeMismatch, RowOutOfRange(u16) }`.

- [ ] **Step 1: Write failing tests:** `diff_full_when_no_prev` (`full`, rows == `size.rows`), `diff_only_changed_rows` (change row 5 → `rows.len() == 1 && rows[0].0 == 5`), `diff_no_change_is_empty` (rows empty, cursor still carried), `diff_full_on_resize`, `apply_reconstructs` (apply(diff(a,b)) onto a == b for 3 random edits), `apply_partial_without_base_errors` (`Err(NoBase)`), `apply_partial_size_mismatch_errors`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-proto diff`
- [ ] **Step 3: Implement** `diff.rs`.
- [ ] **Step 4: Run, expect 7 PASS.**
- [ ] **Step 5: Commit** `feat(proto): screen row diff and apply`

### Task 0.4: `twenty2nd-client` traits, in-process backend, memory workspace, crate skeletons

**Files:**
- Create: `crates/client/Cargo.toml`, `crates/client/src/{lib,backend,in_process,workspace}.rs`, `crates/client/src/daemon.rs` (doc line only, owned by A), `crates/client/tests/in_process.rs`
- Create skeletons (each stub file is one `//!` line naming its owner):
  - `crates/daemon/Cargo.toml` (lib `twenty2nd_daemon` + `[[bin]] name = "22nd-daemon"`), `src/lib.rs` declaring `pub mod server; pub mod conn; pub mod registry; pub mod kill; pub mod lockfile; pub mod fdpass; pub mod handoff; pub mod agent_probe;`, stubs for each, `src/main.rs` (prints `22nd-daemon: not yet implemented`, exits 2).
  - `crates/git/Cargo.toml`, `src/lib.rs` declaring `pub mod cmd; pub mod registry; pub mod worktree; pub mod status; pub mod git_workspace;`, stubs.
  - `crates/agent/Cargo.toml`, `src/lib.rs` (content below), stubs `probe.rs`, `detector.rs`.
- Modify: `crates/app/Cargo.toml` (+ `twenty2nd-proto`, `twenty2nd-client`, `twenty2nd-git`, `serde`, `serde_json`)

Dependencies declared now (no later track edits manifests): proto: `twenty2nd-term`, `serde`, `postcard`. client: `twenty2nd-term`, `twenty2nd-proto`, `twenty2nd-agent`, `anyhow`, `libc`. daemon: `twenty2nd-term`, `twenty2nd-proto`, `twenty2nd-agent`, `anyhow`, `libc`; dev `twenty2nd-client`, `tempfile`. git: `twenty2nd-client`, `serde`, `serde_json`; dev `tempfile`. agent: `twenty2nd-term`, `twenty2nd-proto`, `libc`.

**Interfaces:**
- Produces (`backend.rs`):
  ```rust
  pub type Wakeup = Arc<dyn Fn() + Send + Sync>;
  pub enum ConnectionState { Connected, Reconnecting, Lost(String) }
  pub trait Backend: Send + Sync {
      fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId>;
      fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>>;
      fn attach(&self, id: SessionId) -> anyhow::Result<()>;   // start mirroring; idempotent
      fn detach(&self, id: SessionId);
      fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()>;
      fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()>;
      fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()>;
      fn kill(&self, id: SessionId) -> anyhow::Result<()>;     // kill process tree, forget session
      fn screen(&self, id: SessionId) -> Option<Screen>;       // latest mirrored screen
      fn info(&self, id: SessionId) -> Option<SessionInfo>;
      fn connection(&self) -> ConnectionState;
      fn set_wakeup(&self, f: Wakeup);                         // any screen/info change
  }
  ```
  `in_process.rs`: `pub struct InProcessBackend`, `InProcessBackend::new() -> Self`, `InProcessBackend::with_probe(f: ProbeFactory) -> Self`; holds `Session`s, feeds the probe on output/input/events, polls it inside `info()`.
- `workspace.rs` (types derive `Debug, Clone, PartialEq, Eq`):
  ```rust
  pub enum RepoKind { Git, Folder }
  pub struct Repo { pub name: String, pub root: PathBuf, pub kind: RepoKind }   // root = main worktree, canonical
  pub struct Worktree { pub path: PathBuf, pub branch: Option<String>, pub head: String, pub is_main: bool, pub locked: bool, pub prunable: bool }
  pub struct WorktreeStatus { pub branch: Option<String>, pub dirty_files: u32, pub ahead: u32, pub behind: u32, pub has_upstream: bool }
  pub enum BranchSource { New { name: String, base: Option<String> }, Existing { name: String } }
  pub struct DeletePreview { pub path: PathBuf, pub branch: Option<String>, pub dirty_files: u32, pub unpushed_commits: u32 }
  pub enum WorkspaceError { NotFound(PathBuf), BareRepo(PathBuf), MainWorktree(PathBuf), FolderRepo(PathBuf), Git { command: String, stderr: String }, Io(String) }  // + Display, Error
  pub trait Workspace: Send + Sync {
      fn repos(&self) -> Vec<Repo>;
      fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError>;
      fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError>;           // unregister only
      fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError>;
      fn status(&self, worktree: &Path) -> Result<WorktreeStatus, WorkspaceError>;
      fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError>;     // local + remote-only short names
      fn create_worktree(&self, repo: &Path, source: &BranchSource) -> Result<Worktree, WorkspaceError>;
      fn delete_preview(&self, worktree: &Path) -> Result<DeletePreview, WorkspaceError>;
      fn delete_worktree(&self, repo: &Path, worktree: &Path) -> Result<(), WorkspaceError>;
  }
  pub struct MemoryWorkspace;   // in-memory fake; MemoryWorkspace::new(Vec<(Repo, Vec<Worktree>)>), MemoryWorkspace::demo() (2 repos, 3 worktrees, one dirty)
  ```
- `crates/agent/src/lib.rs`:
  ```rust
  pub mod probe; pub mod detector;
  pub trait StatusProbe: Send {
      fn on_output(&mut self, now: Instant);
      fn on_input(&mut self, now: Instant);
      fn on_event(&mut self, event: &TermEvent, now: Instant);
      fn poll(&mut self, foreground_pgid: Option<i32>, now: Instant) -> AgentStatus;
  }
  pub type ProbeFactory = Arc<dyn Fn() -> Box<dyn StatusProbe> + Send + Sync>;
  pub struct NullProbe;          // always AgentStatus::default()
  pub fn null_probe_factory() -> ProbeFactory;
  ```

- [ ] **Step 1: Write failing tests** in `crates/client/tests/in_process.rs`: `in_process_spawn_echo` (spawn `printf hello`, `screen(id)` row 0 starts `hello` within 3 s), `in_process_info_reports_exit_and_tag` (`exit 4`, tag `/w` → `info.exit == Some(Exit{code:Some(4)})`, `info.tag == "/w"`), `in_process_kill_removes` (after `kill`, `info(id) == None` and `sessions()` empty), `in_process_wakeup_fires` (counter > 0 after output), `memory_workspace_create_delete` (create `New{name:"x"}` adds a worktree; delete removes it; deleting main → `MainWorktree`).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-client`
- [ ] **Step 3: Implement** per Interfaces; skeleton crates compile empty.
- [ ] **Step 4: Run** `cargo build --workspace && cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: green; `target/debug/22nd-daemon` exists.
- [ ] **Step 5: Commit** `feat: client contracts, in-process backend, crate skeletons`, then merge to `m1-m2`. Parallel tracks start from this commit.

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

# Track B1: freeze/adopt and fd passing (parallel)

### Task B1.1: Poll-based PTY I/O, freeze and adopt

**Files:**
- Modify: `crates/term/src/session.rs`
- Create: `crates/term/tests/handoff.rs`

**Interfaces:**
- Consumes: Task 0.1 `Session` API (must stay source-compatible).
- Consumes: `Frozen` (declared in Task 0.1).
- Produces: `Session::freeze(self) -> anyhow::Result<Frozen>`; `Session::adopt(frozen: Frozen) -> anyhow::Result<Session>`.

Approach: replace `try_clone_reader` with a reader on a `dup` of the master fd using `poll(2)` on the fd plus a self-pipe, so `freeze` can stop it between reads. `freeze`: stop reader and writer threads, flush the parser, export state (Task B1.2; until then an empty `Vec`), `dup` the master, disarm `Drop` (no SIGHUP, no kill), forget the portable-pty child. Unread bytes stay in the kernel buffer for the adopter. An adopted session reads/writes the fd directly, resizes with `TIOCSWINSZ`, reports `exited() == Some(Exit { code: None })` once the fd returns EOF/EIO or `kill(pid, 0)` fails (it is not the parent, so no exit code).

- [ ] **Step 1: Write failing tests:** `freeze_adopt_keeps_child_alive` (`sh -c 'echo $$ > F; read x; printf "got:$x"; sleep 5'`; freeze, adopt, write `yo\r` → screen shows `got:yo`; pid from F alive throughout), `freeze_does_not_signal_child` (child `trap 'echo HUP > G' HUP TERM` → G absent 1 s after freeze+adopt), `bytes_written_while_frozen_arrive` (child prints `late` 200 ms after freeze; adopt after 500 ms → screen shows `late`), `adopted_exit_has_unknown_code` (adopted child exits → `exited() == Some(Exit{code:None})` within 3 s), `adopted_resize_reaches_child` (`stty size` shows new size).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-term --test handoff`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd-term`. Expected: all old tests and 5 new pass.
- [ ] **Step 5: Commit** `feat(term): freeze and adopt a live PTY session`

### Task B1.2: Terminal state export/import

**Files:**
- Modify: `crates/term/src/state.rs`, `crates/term/src/session.rs` (call export/import), `crates/term/tests/handoff.rs`

**Interfaces:**
- Produces: `pub const STATE_VERSION: u32 = 1;` `pub(crate) fn export<T>(term: &mut Term<T>, title: Option<&str>) -> anyhow::Result<Vec<u8>>`; `pub(crate) fn import<T: EventListener>(bytes: &[u8], listener: T) -> anyhow::Result<(Term<T>, Option<String>)>`. Payload (postcard): `{ version, cols, rows, primary: Grid<Cell>, alt: Option<Grid<Cell>>, cursor: (line, col), saved_cursor: (line, col), mode_bits: u32, title }`.

Algorithm (alacritty keeps the inactive grid private):
```
export: if ALT_SCREEN: alt = grid().clone(); swap_alt(); primary = grid().clone(); swap_alt(); *grid_mut() = alt.clone()
        else: primary = grid().clone(); alt = None
        cursors are #[serde(skip)] in Grid: store points separately
import: Term::new(size) → *grid_mut() = primary → if alt: swap_alt(); *grid_mut() = alt
        → feed replay sequences for set mode bits through a Processor → restore cursor points last
replay table: SHOW_CURSOR off → CSI ?25l; APP_CURSOR → CSI ?1h; APP_KEYPAD → ESC =;
  BRACKETED_PASTE → CSI ?2004h; FOCUS_IN_OUT → CSI ?1004h; MOUSE_REPORT_CLICK → CSI ?1000h;
  MOUSE_DRAG → CSI ?1002h; MOUSE_MOTION → CSI ?1003h; SGR_MOUSE → CSI ?1006h; UTF8_MOUSE → CSI ?1005h;
  ALTERNATE_SCROLL off → CSI ?1007l; LINE_WRAP off → CSI ?7l; INSERT → CSI 4h; ORIGIN → CSI ?6h
not carried (healed by the resize nudge in B2): scroll region, OSC colour overrides, kitty keyboard stack
```
If postcard cannot encode `Grid<Cell>`, use `serde_json` for this payload only (dev-dep already present; ask the coordinator to promote it to a dependency).

- [ ] **Step 1: Write failing tests:** `adopt_restores_screen_and_cursor` (`screen()` before freeze == after adopt), `adopt_restores_alt_and_primary` (child prints `base`, enters alt, prints `ALT`, sets `?1h` and `?2004h`, then waits on `read`; after adopt `alt_screen && app_cursor && bracketed_paste` and row 0 `ALT`; write `\r` → child leaves alt → row 0 `base`), `adopt_restores_scrollback` (`seq 1 200` at 24 rows; after adopt `scroll(1000)` → row 0 is `1`), `adopt_restores_title`, `state_rejects_unknown_version` (version 99 → `Err` mentioning `state version`).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 10 handoff tests PASS.**
- [ ] **Step 5: Commit** `feat(term): serialize grids, cursor and modes across handoff`

### Task B1.3: File descriptor passing

**Files:**
- Modify: `crates/daemon/src/fdpass.rs`
- Create: `crates/daemon/tests/fdpass.rs`

**Interfaces:**
- Produces: `pub fn send_with_fds(sock: &UnixStream, frame: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<()>` (frame from `encode_frame`; fds attached via `SCM_RIGHTS` to the first `sendmsg`); `pub fn recv_with_fds(sock: &UnixStream, max_len: u32) -> io::Result<(Vec<u8>, Vec<OwnedFd>)>` (returns the payload without the length prefix; received fds get `FD_CLOEXEC`).

- [ ] **Step 1: Write failing tests:** `fd_round_trip` (send a pipe write end + payload over `UnixStream::pair`; write through the received fd, read from the pipe), `frame_without_fd_returns_empty_vec`, `payload_larger_than_one_recvmsg` (4 MiB payload intact), `oversize_frame_is_error` (`max_len` exceeded → `InvalidData`).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-daemon --test fdpass`
- [ ] **Step 3: Implement** with `libc::sendmsg`/`recvmsg` and `CMSG_*`.
- [ ] **Step 4: Run, expect 4 PASS.**
- [ ] **Step 5: Commit** `feat(daemon): SCM_RIGHTS fd passing`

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

# Track D: app UI (parallel)

D codes only against `Backend` and `Workspace`. Until I, `wiring.rs` returns `InProcessBackend` and `MemoryWorkspace::demo()`. Tests use a test-only `FakeBackend` (records calls, serves canned screens) in `crates/app/src/fake_backend.rs` under `#[cfg(test)]`. Doto headings are M4; M2 uses Plex Mono only.

### Task D1: Pane tree (splits)

**Files:**
- Create: `crates/app/src/panes.rs` (tests inline)

**Interfaces:**
- Produces (serde-derived): `pub struct PaneId(pub u64)`; `pub enum Dir { Right, Down }` (Right = side by side); `pub enum Node { Leaf { pane: PaneId, session: SessionId }, Split { dir: Dir, ratio: f32, a: Box<Node>, b: Box<Node> } }`; `pub struct Tab { pub root: Node, pub focused: PaneId }` with `Tab::new(pane: PaneId, session: SessionId) -> Tab`, `split(&mut self, dir: Dir, pane: PaneId, session: SessionId, area: egui::Rect, min: egui::Vec2) -> bool` (splits the focused leaf, focuses the new one, refuses when either half would be smaller than `min`), `close(&mut self, pane: PaneId) -> Option<Closed>` with `pub struct Closed { pub session: SessionId, pub tab_now_empty: bool }`, `rects(&self, area: egui::Rect) -> Vec<(PaneId, egui::Rect)>`, `dividers(&self, area: egui::Rect) -> Vec<(Vec<bool>, egui::Rect, Dir)>`, `set_ratio(&mut self, path: &[bool], ratio: f32)` (clamped to 0.1..=0.9), `focus_next(&mut self)`, `focus_prev(&mut self)`, `leaves(&self) -> Vec<(PaneId, SessionId)>`. Divider thickness 1 px (hairline `SURFACE`), drag hit area 5 px.

- [ ] **Step 1: Write failing tests:** `split_creates_sibling_and_focuses_new`, `close_collapses_parent` (3 leaves, close middle → 2 leaves, focus moves to the sibling), `close_last_pane_empties_tab`, `rects_partition_area_with_divider` (800x600, Right at 0.5 → widths 399.5/399.5 with 1 px gap, union covers area), `focus_next_wraps_in_reading_order`, `ratio_clamped`, `min_pane_size_refuses_split`, `tab_serde_round_trip`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd panes`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 8 PASS.**
- [ ] **Step 5: Commit** `feat(app): pane split tree`

### Task D2: Layout persistence and reconcile

**Files:**
- Create: `crates/app/src/layout.rs` (tests inline)

**Interfaces:**
- Consumes: `Tab` (D1), `SessionInfo` (Task 0.2).
- Produces: `pub struct WorktreeTabs { pub active: usize, pub tabs: Vec<Tab> }`; `pub struct LayoutFile { pub version: u32, pub selected: Option<PathBuf>, pub collapsed: Vec<PathBuf>, pub worktrees: BTreeMap<PathBuf, WorktreeTabs>, pub next_pane: u64 }` (serde, `Default`); `pub fn load(path: &Path) -> LayoutFile`; `pub fn save(path: &Path, layout: &LayoutFile) -> io::Result<()>` (temp + rename); `pub fn reconcile(layout: &mut LayoutFile, sessions: &[SessionInfo])`.

Reconcile rules: (1) remove leaves whose session is not in `sessions` (collapse; drop empty tabs; clamp `active`); (2) each session not referenced by any leaf becomes a new single-pane tab under `PathBuf::from(tag)`; (3) worktrees with no tabs are removed. Worktree keys not in the sidebar's repos are shown under an `other` group by D5. Save is debounced 1 s after any change and on exit.

- [ ] **Step 1: Write failing tests:** `layout_round_trip`, `missing_layout_is_default`, `corrupt_layout_starts_fresh` (file renamed `layout.json.bad`), `reconcile_drops_dead_sessions`, `reconcile_adopts_orphan_sessions_as_tabs` (2 sessions tagged `/w` not in layout → 2 tabs under `/w`), `reconcile_keeps_live_layout_unchanged`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 6 PASS.**
- [ ] **Step 5: Commit** `feat(app): persisted tab/split layout with reconcile`

### Task D3: Terminal view on `Backend`

**Files:**
- Modify: `crates/app/src/terminal_view.rs`, `crates/app/src/selection.rs` (only if its API needs the screen source changed)
- Create: `crates/app/src/fake_backend.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `Backend`, `SessionId`.
- Produces: `TerminalView::new(backend: Arc<dyn Backend>, id: SessionId) -> TerminalView`; `TerminalView::ui(&mut self, ui: &mut egui::Ui, rect: egui::Rect, focused: bool) -> egui::Response` (only the focused view requests keyboard focus and IME; any view takes clicks to become focused); `TerminalView::session(&self) -> SessionId`. Screen comes from `backend.screen(id)` each frame (`None` → blank `BG` with `connecting…` in `FAINT`); resize only when the grid size changed; exit text uses `info(id).exit`.

- [ ] **Step 1: Write failing tests** (existing M0 tests keep passing): `focused_view_writes_keys_to_backend` (key `a` → `FakeBackend` recorded `write(id, b"a")`), `unfocused_view_sends_nothing`, `resize_sent_once_per_change`, `missing_screen_draws_placeholder` (no panic; no write).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd`. Expected: all pass.
- [ ] **Step 5: Commit** `refactor(app): terminal view renders from Backend`

### Task D4: Shortcuts

**Files:**
- Create: `crates/app/src/shortcuts.rs` (tests inline)

**Interfaces:**
- Produces: `pub enum Command { NewTab, CloseTab, ClosePane, SplitRight, SplitDown, FocusNextPane, FocusPrevPane, NextTab, PrevTab, SelectTab(usize), NextWorktree, PrevWorktree, AddRepo, NewWorktree }`; `pub fn command_for(key: egui::Key, m: egui::Modifiers) -> Option<Command>`.

Bindings (Cmd = `m.mac_cmd`): Cmd+T NewTab; Cmd+Shift+W CloseTab; Cmd+W ClosePane; Cmd+D SplitRight; Cmd+Shift+D SplitDown; Cmd+] / Cmd+[ next/prev pane; Cmd+Shift+] / Cmd+Shift+[ next/prev tab; Cmd+1…9 SelectTab(0…8); Cmd+Alt+Down / Cmd+Alt+Up next/prev worktree; Cmd+O AddRepo; Cmd+N NewWorktree. Anything without Cmd returns `None` (goes to the terminal).

- [ ] **Step 1: Write failing tests:** `cmd_t_new_tab`, `cmd_d_split_right`, `cmd_shift_d_split_down`, `cmd_w_close_pane_and_shift_closes_tab`, `cmd_digits_select_tab` (Cmd+1 → `SelectTab(0)`, Cmd+9 → `SelectTab(8)`), `cmd_brackets_focus_and_tabs`, `cmd_alt_arrows_worktree`, `ctrl_and_plain_keys_not_intercepted` (Ctrl+D, `d`, Alt+D → `None`).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 8 PASS.**
- [ ] **Step 5: Commit** `feat(app): workspace keyboard shortcuts`

### Task D5: Sidebar, tabs, workspace view, background jobs

**Files:**
- Create: `crates/app/src/{sidebar,tabs,workspace_view,jobs,wiring}.rs`
- Modify: `crates/app/src/main.rs`, `crates/app/src/theme.rs` (add `GREEN = #4ade80`, `YELLOW = #facc15`, `HAIRLINE = SURFACE`)

**Interfaces:**
- Consumes: D1–D4, `Backend`, `Workspace`, `AgentStatus`.
- Produces: `pub fn sidebar::status_text(s: &WorktreeStatus) -> String`; `pub fn sidebar::worktree_agent_state<'a>(it: impl Iterator<Item = &'a AgentStatus>) -> (AgentState, bool /*attention*/)` (priority Waiting > Running > NoAgent; attention if any); `pub fn sidebar::badge_color(state: AgentState, attention: bool) -> Option<egui::Color32>` (Running → `GREEN`, Waiting or attention → `YELLOW`, NoAgent → `None`); `pub struct Jobs` with `Jobs::new(ctx: egui::Context) -> Jobs`, `spawn<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> JobHandle<T>`, `JobHandle::<T>::try_take(&mut self) -> Option<T>` (one worker thread; repaint on completion); `pub fn jobs::refresh_due(last: Option<Instant>, now: Instant, focus_gained: bool) -> bool` (10 s interval); `pub struct Args { pub in_process: bool }`, `pub fn wiring::parse_args(args: impl Iterator<Item = String>) -> Args`, `pub fn wiring::make(args: &Args, paths: &Paths) -> (Arc<dyn Backend>, Arc<dyn Workspace>)`.

Layout: sidebar 240 px left, 1 px `HAIRLINE` right edge. Repo row: name in `FG`, collapse toggle, `+` (new worktree). Worktree row: branch (or dir name) in `FG` when selected else `DIM`; `status_text` in `FAINT`; a 6x6 px square in `badge_color` at the row's right. `other` group lists layout keys outside known repos. Tab bar 28 px: tab labels `DIM`, active `FG` with a 1 px `FG` underline, `+` adds a tab; right-click/middle-click closes. Panes: `Tab::rects` with hairline dividers; focused pane gets a 1 px `FAINT` top edge. Square corners everywhere (`Rounding::ZERO` in the style). Selecting a worktree with no tabs spawns one login shell (`cwd` = worktree, tag = worktree path). Switching worktree `detach`es the old worktree's sessions and `attach`es the new ones. Status refresh runs on `Jobs` when `refresh_due`, and right after create/delete. `wiring::make` returns `InProcessBackend` + `MemoryWorkspace::demo()` in this track.

- [ ] **Step 1: Write failing tests:** `status_text_formats` (clean → `""`; dirty 3, ahead 1, behind 2 → `"~3 ↑1 ↓2"`; dirty only → `"~3"`), `worktree_agent_state_prioritizes_waiting`, `badge_colors`, `job_result_arrives` (`try_take` returns the value within 1 s), `refresh_due_rules` (None → true; 9 s → false; 10 s → true; focus gained → true), `parse_args_in_process_flag`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement**, then run `cargo run -p twenty2nd` and check by eye: demo repos listed, Cmd+T/Cmd+D/Cmd+W work, typing reaches the focused pane only.
- [ ] **Step 4: Run** `cargo test -p twenty2nd && cargo clippy -p twenty2nd -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** `feat(app): sidebar, tabs, split panes and background jobs`

### Task D6: Dialogs and destructive flows

**Files:**
- Create: `crates/app/src/dialogs.rs` (tests inline)
- Modify: `crates/app/src/workspace_view.rs`

**Interfaces:**
- Consumes: `Workspace`, `Backend`, `LayoutFile`.
- Produces: `pub fn dialogs::expand_tilde(input: &str, home: &Path) -> PathBuf`; `pub fn dialogs::validate_branch_name(name: &str) -> Result<(), &'static str>` (non-empty, no whitespace, no `..`, not starting with `-`; git has the final say); `pub fn dialogs::delete_message(p: &DeletePreview, open_terminals: usize) -> Vec<String>`; `pub fn dialogs::close_needs_confirm(statuses: &[AgentStatus]) -> bool` (any agent present); `pub fn dialogs::delete_worktree_flow(backend: &dyn Backend, ws: &dyn Workspace, layout: &mut LayoutFile, repo: &Path, wt: &Path) -> Result<(), WorkspaceError>` (kill every session in `layout.worktrees[wt]` and every session tagged `wt`, remove the layout entry, then `ws.delete_worktree`).

Copy (exact): title `Delete worktree`; lines: `Removes {path}.`; `Branch {branch} will be deleted.` or `Detached HEAD: no branch to delete.`; dirty 0 → `No uncommitted files.`, 1 → `1 uncommitted file will be lost.`, n → `{n} uncommitted files will be lost.`; unpushed > 0 → `1 commit only on this branch will be lost.` / `{m} commits only on this branch will be lost.`; open terminals > 0 → `{k} open terminal(s) will be closed.`; buttons `Cancel` (default, Esc) and `Delete`. One confirmation, no second prompt. Add repo dialog: one path field, Enter submits, errors in `YELLOW` below the field. New worktree dialog: `New branch` / `Existing branch` toggle; name field (+ base field, default empty = HEAD) or a filterable list from `branches()`; on success select the new worktree and open one shell tab. Close-tab/close-pane confirm text: `{k} agent(s) running here will be stopped.`

- [ ] **Step 1: Write failing tests:** `delete_copy_plural` (dirty 3, unpushed 2, branch `feat/x`, 1 terminal → lines contain `3 uncommitted files will be lost.`, `2 commits only on this branch will be lost.`, `Branch feat/x will be deleted.`), `delete_copy_zero_and_one`, `delete_copy_detached`, `delete_kills_sessions_before_removal` (Review Focus 5: recording `FakeBackend` + a recording `Workspace` share one call log → every `kill` precedes `delete_worktree`; layout entry gone), `expand_tilde_cases`, `validate_branch_name_cases`, `close_needs_confirm_only_with_agent`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 7 PASS** plus all earlier app tests.
- [ ] **Step 5: Commit** `feat(app): add-repo, new-worktree and delete dialogs`

---

# Track E: agent detection (parallel)

### Task E1: Process probe and classification

**Files:**
- Modify: `crates/agent/src/probe.rs`
- Create: `crates/agent/tests/probe.rs`; table test inline

**Interfaces:**
- Produces: `pub struct ProcInfo { pub pid: i32, pub exe: PathBuf, pub argv: Vec<String> }` (never logged or sent: argv may hold secrets); `pub fn process_info(pid: i32) -> Option<ProcInfo>` (`proc_pidpath` + `sysctl KERN_PROCARGS2`); `pub fn classify(info: &ProcInfo) -> Option<AgentKind>`; `pub struct AgentProbe` with `AgentProbe::new()`, `probe(&mut self, fg_pgid: Option<i32>) -> Option<AgentKind>` (re-reads process info only when the pgid changes).

Classify: candidates = basename(exe), basename(argv[0]); plus basename and full path of argv[1] when basename(exe) is one of `node`, `bun`, `deno`, `sh`, `bash`, `zsh`, `python3`. Claude if a candidate equals `claude` or starts with `claude-`/`claude.`, or the argv[1] path contains `/@anthropic-ai/claude-code/`. Codex likewise with `codex` and `/@openai/codex/`. The process-group leader (pid = pgid) is the probed process.

- [ ] **Step 1: Write failing tests:** `classify_table` (exe `~/.local/bin/claude` → Claude; `node` + `…/@anthropic-ai/claude-code/cli.js` → Claude; exe `codex-aarch64-apple-darwin` argv `codex` → Codex; `/bin/zsh` argv `-zsh` → None; `vim claude.md` → None; `/bin/sh /tmp/t/claude` → Claude), `process_info_reads_child_name_and_argv` (spawned `sleep 5` → exe basename `sleep`, argv `["sleep","5"]`), `process_info_of_dead_pid_is_none`, `probe_caches_by_pgid` (same pgid twice → one lookup; count through a `#[cfg(test)]` counter).
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-agent`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 4 PASS.**
- [ ] **Step 5: Commit** `feat(agent): foreground process probe and agent classification`

### Task E2: Running/waiting detector

**Files:**
- Modify: `crates/agent/src/detector.rs` (tests inline)

**Interfaces:**
- Consumes: `StatusProbe` (Task 0.4), `AgentProbe` (E1).
- Produces: `pub const QUIET: Duration = Duration::from_secs(2); pub const ECHO_WINDOW: Duration = Duration::from_millis(300);` `pub struct Detector` with `new()`, `set_agent(&mut self, kind: Option<AgentKind>, now: Instant)`, `output(&mut self, now)`, `input(&mut self, now)`, `event(&mut self, e: &TermEvent, now)`, `status(&self, now: Instant) -> AgentStatus`; `pub struct AgentTracker` (`AgentProbe` + `Detector`), `impl StatusProbe for AgentTracker`, `pub fn tracker_factory() -> ProbeFactory`.

Rules, in order:

| # | Condition | Result |
|---|---|---|
| 1 | no agent in the foreground | `NoAgent`, attention false |
| 2 | agent changed (`set_agent` with a different kind) | reset activity and attention |
| 3 | output within `ECHO_WINDOW` after an input | ignored (typing echo) |
| 4 | title starts with a char in U+2800..=U+28FF (braille spinner) | `Running` |
| 5 | last counted output < `QUIET` ago | `Running` |
| 6 | otherwise | `Waiting` |
| 7 | `Bell` | attention = true; cleared by the next `input` |

Rule 4 is a hint from observed Claude Code titles; Task E3 checks it against a real `claude` and removes rule 4 and its test if the title does not behave that way.

- [ ] **Step 1: Write failing tests:** `no_agent_is_noagent`, `output_means_running`, `quiet_means_waiting` (2.1 s after output), `echo_after_input_is_not_activity`, `bell_sets_attention_until_input`, `spinner_title_means_running`, `agent_change_resets`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect 7 PASS.**
- [ ] **Step 5: Commit** `feat(agent): running/waiting detector from output, bell and title`

### Task E3: Live check with a fake agent

**Files:**
- Create: `crates/agent/tests/live.rs`

**Interfaces:**
- Consumes: `twenty2nd_term::Session`, `AgentTracker`.

- [ ] **Step 1: Write the test** `fake_claude_running_then_waiting`: write an executable script named `claude` in a temp dir (`#!/bin/sh` that prints a dot every 100 ms for 2 s, then `printf '\a'`, then `sleep 30`); spawn it directly as the `Session` program; wire `set_wakeup` → `on_output`, `set_event_hook` → `on_event`; poll `poll(session.foreground_pgid(), now)` every 100 ms. Assert: `agent == Some(Claude)` and `state == Running` within 1 s; then `state == Waiting && attention` within 5 s.
- [ ] **Step 2: Run, expect PASS** (E1 and E2 done; FAIL here means a wiring bug).
- [ ] **Step 3: Manual check (record in the commit message):** run real `claude` in a `Session`-backed shell, print `title()` while it works and while it waits. Keep or drop rule 4 accordingly.
- [ ] **Step 4: Run** `cargo test -p twenty2nd-agent && cargo clippy -p twenty2nd-agent -- -D warnings`.
- [ ] **Step 5: Commit** `test(agent): live fake-agent detection`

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
