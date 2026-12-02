# Track T0 report: shared contracts (Tasks 0.1-0.4)

Status: **DONE**. Branch `m1-m2`, not pushed.

| Commit | Subject |
|---|---|
| `e966c9d` | feat(term): serde snapshot types, exit info, bell/title events, pids |
| `cd6edde` | feat(proto): wire messages, frames, paths, build id |
| `31af2fd` | feat(proto): screen row diff and apply |
| `f5cc356` | feat: client contracts, in-process backend, crate skeletons |

Note: `1f3fff1 docs(spec): owner decisions for M3 accounts` (owner, spec-only) landed on `m1-m2` after `3d97747` and before my first commit; my commits sit on top of it.

Final state: `cargo fmt --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean (no cargo manifest warnings either), `cargo test --workspace` **88 passed** (app 30, term 12 unit + 22 session + 4 contract, proto 7 unit + 7 integration, client 6). `target/debug/22nd-daemon` builds; it prints `22nd-daemon: not yet implemented` and exits 2. No test processes left behind (`pgrep` checked).

## Task 0.1: term crate contract

Built:
- `Serialize, Deserialize` on `Size`, `Rgb`, `Cell`, `Screen` (`screen.rs`), `CommandSpec` (`session.rs`), all fields.
- `Exit { code: Option<i32> }`, `TermEvent { Bell, Title(String), ResetTitle }`, `Frozen { master: OwnedFd, pid: i32, state: Vec<u8>, exit: Option<Exit> }` (data only) in `session.rs`.
- `Session::exited() -> Option<Exit>`, `pid()` (from `Child::process_id` at spawn), `foreground_pgid()` (`MasterPty::process_group_leader`), `title()`, `set_event_hook(Box<dyn Fn(TermEvent) + Send + Sync>)`. `EventProxy` now carries `title` and `hook` slots; `Event::Bell/Title/ResetTitle` are recorded and forwarded to the hook (under the `Term` lock, as documented).
- `state.rs` (doc line only, owned by B1); `lib.rs`: `pub mod state;` + `pub use session::{CommandSpec, Exit, Frozen, Session, TermEvent};`.
- App call sites: `TerminalView::exited() -> Option<twenty2nd_term::Exit>`; `exit_message(code: Option<i32>)` returns `process exited (code N)` / `process exited`; its test covers `None`. The M0 test `exit_is_reported` assertion was updated to `Some(Exit { code: Some(3) })`.

TDD: `crates/term/tests/contract.rs` first failed to compile (9 errors: missing `Exit`, `TermEvent`, serde impls, `set_event_hook`, `title`, `pid`, `foreground_pgid`); after implementing, 4/4 passed (`screen_serde_round_trip`, `bell_and_title_events`, `pid_and_foreground_pgid`, `exit_has_code`). `bell_and_title_events` has the child `read` a line before printing, so the hook is installed before output is parsed (no race).

## Task 0.2: `twenty2nd-proto`

Built `crates/proto/{Cargo.toml, src/{lib,msg,frame,paths,build_id,diff}.rs, tests/proto.rs}` exactly per the Interfaces:
- `msg.rs`: `PROTOCOL_VERSION`, `HANDOFF_VERSION`, `SessionId`, `SpawnSpec`, `AgentKind`, `AgentState` (`#[default] NoAgent`), `AgentStatus` (Default), `SessionInfo`, `ClientMsg`, `DaemonMsg`, `HandoffMsg`.
- `frame.rs`: `MAX_FRAME`, `MAX_HANDOFF_FRAME`, `FrameError` (+ `Display`, `Error`, `From<io::Error>`), `write_frame` (writes + flushes), `read_frame` (EOF before any header byte → `Closed`; partial header/payload → `Io(UnexpectedEof)`; length > `max_len` → `TooLarge` before allocating), `encode_frame` (prefix included, built with `postcard::to_extend`), `decode_payload`.
- `paths.rs`: `Paths { root }`, `from_env()` (`TWENTY2ND_HOME` if non-empty, else `$HOME/Library/Application Support/22nd`), `socket/lock/daemon_log/repos/layout`, `ensure()` (create_dir_all + chmod 0700, also tightens an existing dir), `MAX_SOCKET_PATH = 103`.
- `build_id.rs`: `build_id(exe)` = `"{CARGO_PKG_VERSION}-{len}-{mtime_secs}"`.

TDD: `tests/proto.rs` failed to compile (5 unresolved imports); then 7/7 passed. `frame_round_trip` covers every variant of all three enums (incl. Vietnamese tag, `Exit{code:None}`, cells with zerowidth/dim) and checks `write_frame == encode_frame` and `decode_payload`. `paths_respect_env` holds a static mutex and restores the variable. Temp dirs are under `/tmp`.

## Task 0.3: screen row diff

`diff.rs`: `ScreenUpdate` (all non-cell `Screen` fields: size, cursor, cursor_visible, app_cursor, alt_screen, bracketed_paste, display_offset; plus `full`, `rows`), `diff(prev, next)` (full when no prev or size differs, else only changed rows; non-cell fields always carried), `apply(base, update)` (validates first; on error `base` is untouched; a full update replaces the base, rows it omits are blank), `DiffError { NoBase, SizeMismatch, RowOutOfRange(u16) }` (+ `Display`, `Error`; a row whose cell count ≠ cols is also `SizeMismatch`).

TDD: 7 inline tests failed to compile (`diff`, `apply`, `DiffError` missing: 16 errors); then 7/7 passed (`diff_full_when_no_prev`, `diff_only_changed_rows`, `diff_no_change_is_empty`, `diff_full_on_resize`, `apply_reconstructs` (deterministic LCG, 3 rounds of 5 edits + mode flips), `apply_partial_without_base_errors`, `apply_partial_size_mismatch_errors` (also checks `RowOutOfRange(9)`)).

## Task 0.4: client contracts, in-process backend, skeletons

- `crates/agent`: `lib.rs` per plan (`StatusProbe`, `ProbeFactory`, `NullProbe`, `null_probe_factory`); stubs `probe.rs`, `detector.rs` (Track E).
- `crates/client`: `backend.rs` (`Wakeup`, `ConnectionState`, `Backend`), `in_process.rs` (`InProcessBackend::new/with_probe`, ids from 1, sessions in a `BTreeMap` so `sessions()` is ordered by id; probe fed by session wakeup → `on_output`, event hook → `on_event`, `write` → `on_input`; `info()` polls with `foreground_pgid()` read before taking the probe lock; `kill` SIGHUPs `-pid` and `-fg_pgid` then drops the `Session`, whose Drop kills/reaps off-thread; `attach` errors on an unknown id, else no-op), `workspace.rs` (all types, `WorkspaceError` + `Display`/`Error`, `Workspace` trait, `MemoryWorkspace`), `daemon.rs` (doc line, Track A).
- `crates/daemon`: lib `twenty2nd_daemon` + `[[bin]] 22nd-daemon`; `lib.rs` declares the 8 modules; each a one-line `//!` stub naming its owner; `main.rs` prints and exits 2.
- `crates/git`: `lib.rs` declares `cmd, git_workspace, registry, status, worktree`; stubs (Track C).
- Root `Cargo.toml` members: term, proto, agent, client, daemon, git, app.

TDD: `crates/client/tests/in_process.rs` failed to compile (unresolved `Backend`, `InProcessBackend`, `MemoryWorkspace`, …); then 6/6 passed: the 5 planned tests plus `memory_workspace_demo_shape` (2 repos, 3 worktrees, exactly 1 dirty).

### Dependencies declared (parallel tracks must not edit manifests)

| Crate | deps | dev-deps |
|---|---|---|
| term | alacritty_terminal 0.26, portable-pty 0.9, anyhow 1, serde 1.0 (derive), **postcard 1.2 (use-std)**, libc 0.2 | serde_json 1.0, **tempfile 3.27** |
| proto | twenty2nd-term, serde, postcard | **tempfile** |
| agent | twenty2nd-term, twenty2nd-proto, libc | **tempfile** |
| client | twenty2nd-term, twenty2nd-proto, twenty2nd-agent, anyhow, libc | |
| daemon | twenty2nd-term, twenty2nd-proto, twenty2nd-agent, anyhow, libc | twenty2nd-client, tempfile |
| git | twenty2nd-client, serde, serde_json | tempfile |
| app | twenty2nd-term, eframe 0.38, anyhow, unicode-normalization, twenty2nd-proto, twenty2nd-client, twenty2nd-git, **twenty2nd-agent**, serde, serde_json | egui_system_font_provider, **tempfile** |

Verified latest on crates.io: postcard 1.2.0, serde 1.0.229, serde_json 1.0.154, libc 0.2.191, tempfile 3.27.0. alacritty_terminal 0.26's `serde` feature is in its `default` set (confirmed in its Cargo.toml).

## Deviations from the plan (each with why)

1. **Extra deps (bold above).** term `postcard`: B1.2 encodes the handoff state with postcard and B1 may not edit manifests. term/proto/agent/app `tempfile` (dev): B1 handoff tests, proto tests, E3's temp `claude` script and D2's corrupt-layout test all need temp dirs. app `twenty2nd-agent`: I2's `wiring::make` calls `tracker_factory()`.
2. **`[workspace.lints.cargo] unused_dependencies = "allow"`** in the root manifest and `[lints] workspace = true` in every crate. Cargo 1.100 warns on deps that are declared but not yet used, which is the whole point of T0. Track I (or the coordinator) can delete those three lines once every dep is used.
3. **`ScreenUpdate` struct was created in Task 0.2** (in `diff.rs`) because `DaemonMsg::Screen` needs it; `diff`/`apply`/`DiffError` came in 0.3 as planned.
4. **Extra derives and impls (additive):** `Eq` on every msg type, `SessionInfo`, `SpawnSpec`, `ScreenUpdate`; `Copy, Eq, Hash` on `AgentKind`/`AgentState`, `Copy, Eq` on `AgentStatus`; `Copy, Eq` + `Display`/`Error` on `DiffError`; `From<io::Error>` on `FrameError` and `WorkspaceError`; `Copy` on `RepoKind`; `Default` on `WorktreeStatus`, `InProcessBackend`, `NullProbe`; `Debug` on `Frozen`; `Debug, Clone, PartialEq, Eq` on `ConnectionState` and `Paths`.
5. **Re-exports:** `twenty2nd_proto` re-exports `msg::*` and `diff::{apply, diff, DiffError, ScreenUpdate}` at the crate root; `twenty2nd_client` re-exports the backend and workspace types and `InProcessBackend` at the root. The full module paths (`twenty2nd_proto::msg::…`, `twenty2nd_client::workspace::…`) also work.
6. **`TerminalView::exited()` returns `Option<Exit>`** (was `Option<i32>`). This is the smallest change that keeps `exit_message(code: Option<i32>)` as specified. D3 replaces it with `info(id).exit` anyway.
7. **`FrameError::Decode(String)` also carries postcard encode errors**, since the plan's enum has no `Encode` variant. Its message reads `frame encode/decode: …`. `write_frame` flushes after writing.
8. **`MemoryWorkspace` extras:** `set_status(&Path, WorktreeStatus)` and `set_unpushed(&Path, u32)` for tests and fakes. `demo()` builds `app` (main + `feat/sidebar`: dirty 3, ↑1 ↓2, 1 unpushed) and `notes` (main) under `$TMPDIR/22nd-demo` and creates those empty dirs so D's shells can start in them. The fake's `add_repo` returns the existing repo for a known root or worktree path; any other path becomes a `Git` repo with one `main` worktree. `create_worktree` uses the plan's sibling naming (`<parent>/<name>-<sanitized>`, then `-2`, …) and returns a `Git` error when the branch is already checked out.
9. **`InProcessBackend` `SessionInfo.size`** is the last size requested through spawn/resize (not clamped to the term crate's 2x1 minimum, which is private).

No plan signature had to change to compile against the real crate APIs.

## Contract summary (what other tracks use)

**`twenty2nd_term`** (`crates/term/src/{lib,screen,session}.rs`)
- `Size`, `Rgb`, `Cell`, `Screen`, `CommandSpec`: all serde.
- `Exit { code: Option<i32> }`, `TermEvent { Bell, Title(String), ResetTitle }`, `Frozen { master: OwnedFd, pid: i32, state: Vec<u8>, exit: Option<Exit> }`.
- `Session::spawn(CommandSpec, Size) -> anyhow::Result<Session>`, `write(&[u8])`, `resize(Size)`, `screen() -> Screen`, `scroll(i32)`, `exited() -> Option<Exit>`, `pid() -> Option<i32>`, `foreground_pgid() -> Option<i32>`, `title() -> Option<String>`, `set_wakeup(Box<dyn Fn() + Send + Sync>)`, `set_event_hook(Box<dyn Fn(TermEvent) + Send + Sync>)` (runs under the Term lock; must not block).
- `pub mod state` (stub, B1). B1 adds `Session::freeze/adopt` in `session.rs`.

**`twenty2nd_proto`** (`crates/proto/src/`)
- `msg.rs`: `PROTOCOL_VERSION = 1`, `HANDOFF_VERSION = 1`, `SessionId = u64`, `SpawnSpec { command, tag }`, `AgentKind { Claude, Codex }`, `AgentState { NoAgent (default), Running, Waiting }`, `AgentStatus { agent, state, attention }`, `SessionInfo { id, tag, title, size, exit, status }`, `ClientMsg`, `DaemonMsg`, `HandoffMsg` (variants exactly as in the plan).
- `frame.rs`: `MAX_FRAME = 16 MiB`, `MAX_HANDOFF_FRAME = 512 MiB`, `FrameError { Io, Closed, TooLarge(u32), Decode(String) }`, `write_frame`, `read_frame(r, max_len)`, `encode_frame` (with prefix), `decode_payload` (without prefix).
- `diff.rs`: `ScreenUpdate`, `diff(Option<&Screen>, &Screen) -> ScreenUpdate`, `apply(&mut Option<Screen>, ScreenUpdate) -> Result<(), DiffError>`, `DiffError { NoBase, SizeMismatch, RowOutOfRange(u16) }`.
- `paths.rs`: `Paths { root }`, `Paths::from_env()`, `socket()`, `lock()`, `daemon_log()`, `repos()`, `layout()`, `ensure()`, `MAX_SOCKET_PATH = 103`.
- `build_id.rs`: `build_id(&Path) -> io::Result<String>`.

**`twenty2nd_agent`** (`crates/agent/src/lib.rs`)
- `trait StatusProbe: Send { on_output(now), on_input(now), on_event(&TermEvent, now), poll(Option<i32>, now) -> AgentStatus }`, `ProbeFactory = Arc<dyn Fn() -> Box<dyn StatusProbe> + Send + Sync>`, `NullProbe`, `null_probe_factory()`. Stubs: `probe.rs`, `detector.rs` (E).

**`twenty2nd_client`** (`crates/client/src/`)
- `backend.rs`: `Wakeup = Arc<dyn Fn() + Send + Sync>`, `ConnectionState { Connected, Reconnecting, Lost(String) }`, `trait Backend` (spawn, sessions, attach, detach, write, resize, scroll, kill, screen, info, connection, set_wakeup).
- `in_process.rs`: `InProcessBackend::new()`, `InProcessBackend::with_probe(ProbeFactory)`.
- `workspace.rs`: `RepoKind { Git, Folder }`, `Repo { name, root, kind }`, `Worktree { path, branch, head, is_main, locked, prunable }`, `WorktreeStatus { branch, dirty_files, ahead, behind, has_upstream }`, `BranchSource { New { name, base }, Existing { name } }`, `DeletePreview { path, branch, dirty_files, unpushed_commits }`, `WorkspaceError { NotFound, BareRepo, MainWorktree, FolderRepo, Git { command, stderr }, Io(String) }`, `trait Workspace` (repos, add_repo, remove_repo, worktrees, status, branches, create_worktree, delete_preview, delete_worktree), `MemoryWorkspace::new(Vec<(Repo, Vec<Worktree>)>)`, `MemoryWorkspace::demo()`, `set_status`, `set_unpushed`.
- `daemon.rs`: stub (A adds `DaemonClient`; reach it as `twenty2nd_client::daemon::DaemonClient`, since `lib.rs` is frozen).

**`twenty2nd_daemon`** (`crates/daemon/src/`): modules `agent_probe` (I), `conn`, `kill`, `lockfile`, `registry`, `server` (A), `fdpass` (B1), `handoff` (B2); `main.rs` (A) placeholder exits 2. Binary `22nd-daemon`, so tests can use `env!("CARGO_BIN_EXE_22nd-daemon")`.

**`twenty2nd_git`** (`crates/git/src/`): modules `cmd`, `registry`, `worktree`, `status`, `git_workspace` (all C).

---

# Fix round 1

Commit `550e40e fix(contracts): pin wire layout, redact Debug, status ticker, strict frames, soft-wrap flag` on `m1-m2`, on top of the owner's docs commits (`2af6429`). Not pushed. No public signature changed or was removed; every change adds something or keeps the same behaviour. The one exception is the new `wrapped` field (W below), which the coordinator asked for.

## Items

- **I1 wire rules** (`crates/proto/src/msg.rs`): module docs spell out the postcard rules.
  - `ClientMsg::Hello`/`Takeover` must stay variants 0/1 with the same fields.
  - `DaemonMsg::Welcome` (0) and `Error` (6) keep their index and layout.
  - Any other `ClientMsg`/`DaemonMsg` change bumps `PROTOCOL_VERSION`, and new variants are appended at the end.
  - Any change to a type reachable from `HandoffMsg` (`SessionInfo`, `Size`, `Exit`, `AgentStatus`, `AgentKind`, `AgentState`), or to the frozen state bytes, bumps `HANDOFF_VERSION`.
  - The same rules are repeated on the variants.
  - Test `wire_layout_is_pinned` pins these postcard payloads: Hello `[0,1,1,'b']`, Takeover `[1,1,1,'b']`, Welcome `[0,1,1,'b',0xac,0x02]`, Error `[6,0,1,'x']` / `[6,1,2,1,'x']`, Refused `[4,1,'x']`.
- **I2 Debug redaction**:
  - `CommandSpec` now has a manual `Debug` in `crates/term/src/session.rs`. It prints the program basename, the arg count, the env keys and `env_remove`; it never prints args, env values or cwd.
  - `SpawnSpec` delegates to it and adds the tag.
  - `ClientMsg` has a manual `Debug` in which `Input` prints `N bytes`.
  - Also done, same rule: `HandoffMsg::Session.state` prints `N bytes`, since it is terminal content.
  - Tests: `debug_never_shows_input_bytes` and `debug_never_shows_env_values_or_args`. Both cover `{:?}` and `{:#?}`, and the second goes through `CommandSpec`, `SpawnSpec` and `ClientMsg::Spawn`.
- **I3 status ticker** (`crates/client/src/in_process.rs`):
  - The backend state moved into `Arc<Shared>`. The public API is unchanged.
  - `spawn` starts one `22nd-status-ticker` thread if none is running. Each `TICK` (250 ms) it polls every live session's probe and compares the result with `Entry.last_status`, which is seeded with one poll at spawn. It fires the wakeup only if something changed.
  - The thread holds only a `Weak`, so it exits on the first tick after the backend is dropped. It also exits, setting `ticker = false` under the sessions lock, when no live (non-exited) session remains, so an idle backend uses no CPU. The next `spawn` restarts it.
  - Tests: `status_change_without_output_wakes`, an integration test with a silent `sleep 5` child and a probe that goes Running → Waiting at 300 ms. The wakeup fires, `info` shows Waiting, and there are no further wakeups over the next 700 ms. Also `ticker_runs_only_with_live_sessions`, an inline test: no ticker before the first spawn, it stops after kill, it restarts on spawn, and it does not keep the backend alive after drop.
- **M4 strict frames** (`crates/proto/src/frame.rs`): `decode_payload` uses `postcard::take_from_bytes` and returns `Decode("N trailing bytes after message")` when anything is left over, so `read_frame` behaves the same way. `FrameError` is documented: callers must close the connection on any error. Test: `trailing_bytes_rejected` covers both `decode_payload` and `read_frame`.
- **W soft-wrap flag** (added by the coordinator):
  - `Screen.wrapped: Vec<bool>` has one entry per visible row. It is true when the row's last cell has `Flags::WRAPLINE`, is filled in `snapshot`, and is serde.
  - `ScreenUpdate.wrapped: Vec<bool>` (new last field) always carries the complete vector, even in a partial update. That way a change to the flag alone (no cell change) still arrives.
  - `apply` copies it and returns `SizeMismatch` if its length ≠ rows.
  - Tests: `wrapped_flag_set_for_soft_wrap` (`printf '%0120d' 0` at 80 cols: row 0 true, row 1 false) and `diff_round_trip_keeps_wrapped` (a partial update that changes only the flag, a full update, and a length mismatch).
  - **Forced edit outside my files:** adding a field breaks every `Screen { .. }` literal. I added one line to each of two test fixtures: `wrapped: vec![false; rows.len()]` in `crates/app/src/selection.rs` (test helper only, no logic touched) and `wrapped: Vec::new()` in `crates/app/src/terminal_view.rs` tests. Track D must add `wrapped` to any `Screen`/`ScreenUpdate` literal it writes (e.g. `FakeBackend`), and may see a one-line rebase conflict in those fixtures.

## TDD evidence

- RED (proto): `cargo test -p twenty2nd-proto --test proto` gave 8 passed, 3 FAILED (`debug_never_shows_env_values_or_args`, `trailing_bytes_rejected`, `debug_never_shows_input_bytes`). `wire_layout_is_pinned` passed at once because it pins the current layout (a characterization test).
- RED (client): `status_change_without_output_wakes` FAILED (timed out waiting for the wakeup).
- RED (wrapped): `contract` failed to compile (`no field wrapped on type Screen`); the proto lib test failed to compile (`no field wrapped` on `Screen`/`ScreenUpdate`).
- GREEN: proto 11/11 + 8/8 lib, client 7/7 + 1/1 lib, term contract 5/5.

## Final gate (commands and output)

- `cargo fmt --check`: OK.
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no warnings.
- `cargo test --workspace`: **96 passed, 0 failed**. By suite: app 30, client lib 1 + in_process 7, proto lib 8 + proto 11, term lib 12 + contract 5 + session 22.
- No leftover `sleep` children (`pgrep` empty).

## Flaky pre-existing test (not changed)

`term/tests/session.rs::flood_does_not_block` (M0) asserts that every `screen()` call takes under 50 ms. With load average ~40 from the five parallel tracks it failed twice in full runs. Run alone it passed 4/4 both with this round's changes and with them stashed (HEAD), and the final full run passed. Its code path (`snapshot` under the Term lock) only gained one `Vec<bool>` push per row. Suggestion for the coordinator: relax the bound or mark it `#[ignore]` under CI load. Not changed here, since it isn't part of this round.

## Fix round 1, item 6: bounded `apply` (commit `589b5d9`)

- **Problem** (`crates/proto/src/diff.rs`): a full `ScreenUpdate` that declares a huge size and carries few or no rows made `apply` allocate `cols*rows` blank cells. The frame limit bounds bytes, not expanded cells, so 65535×65535 would mean several GB.
- **Fix:**
  - New documented constant `pub const MAX_CELLS: usize = 1000 * 500;` in `diff.rs`, re-exported from the crate root as `twenty2nd_proto::MAX_CELLS`.
  - `apply` now validates first, before allocating or touching `base`. It returns the existing `DiffError::SizeMismatch` when cols or rows is 0, when `cols*rows > MAX_CELLS`, or when `wrapped.len() != rows`. The wrapped check moved ahead of the base checks.
  - I added no new `DiffError` variant, so exhaustive matches in other tracks keep compiling. The `SizeMismatch` doc now lists these cases.
  - On error `base` is unchanged.
- **Daemon follow-up (not done, no edits):** 1000×500 is well above a real window (a 5K display at a 7 px cell width is about 730×205). Track A may want the daemon to clamp `Spawn`/`Resize` sizes to `MAX_CELLS` too, so a client can never be sent a grid it would refuse.
- **Test:** `apply_rejects_oversized_grid`.
  - Rejected: 65535×65535, 1001×500, 0×24 and 80×0, each leaving `base` unchanged; a full update with the wrong `wrapped` length leaves `base` `None`.
  - Accepted: exactly 1000×500, giving `cells.len() == MAX_CELLS`.
  - RED: it failed to compile (`cannot find value MAX_CELLS`). GREEN: proto lib tests 9/9.
- **Gate:**
  - `cargo fmt --check` OK.
  - `cargo clippy --workspace --all-targets -- -D warnings`: Finished with no warnings.
  - `cargo test --workspace`: **97 passed, 0 failed**. By suite: app 30, client 1 + 7, proto 9 + 11, term 12 + 5 + 22.
  - `flood_does_not_block` passed this run.
  - No leftover processes.
