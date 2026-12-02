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

