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

