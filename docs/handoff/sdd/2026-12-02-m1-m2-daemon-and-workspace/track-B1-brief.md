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

