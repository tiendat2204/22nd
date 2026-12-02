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

