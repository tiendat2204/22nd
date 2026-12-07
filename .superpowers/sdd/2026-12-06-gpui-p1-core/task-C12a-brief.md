### Task C12a: `WorkspaceCore` part 1: sessions, epoch, spawn, typing, closing, details, `tick` (L)

**Files:**
- Create: `crates/core/src/workspace/{snapshot.rs, core.rs, sessions.rs, spawn.rs, closing.rs}`
- Modify: `crates/app/src/workspace_view.rs` (gains `core: WorkspaceCore`; the moved fields and methods go; the moved methods' callers delegate as `self.core.x(...)`; the tests keep the method names through thin `#[cfg(test)]` forwarders where the tests call them)
- Test: `crates/core/src/workspace/tests/sessions.rs` (new pure tests); all 59 `workspace_view.rs` tests and `group_tests`/`fix_tests` keep passing

**Interfaces:**
- Consumes: C1 `Jobs`, `Waker`; C3 `layout`, `groups`, `panes`, `pane_status`, `fake_backend`; C4 `daemon::scope::{EpochFn, ScopeFn, identity_scope}`; C6 `TerminalState`; C10 `AccountsPanel`, `AgentAccounts`, `NotifyGlue`.
- Produces `twenty2nd_core::workspace::snapshot`: `Snapshot`, `RepoSnap`, `WorktreeSnap`, `load_snapshot`, `tag_of`, `tilde`, `common_parent`, moved from `workspace_view.rs:233-330` with their tests.
- Produces `twenty2nd_core::workspace::core::WorkspaceCore`:
  - Fields moved from `WorkspaceView`: `backend`, `ws`, `jobs`, `layout`, `layout_path`, `changed_at`, `snapshot`, `refreshing`, `last_refresh`, `infos`, `infos_at`, `terminals: HashMap<SessionId, TerminalState>` (from `views`), `attached`, `pane_tracker`, `pane_statuses`, `run_since`, `zoomed_alive`, `epoch_fn`, `scope_fn`, `scoped`, `epoch`, `bound`, `epoch_pending`, `session_jobs`, `sessions_poll`, `sessions_gen`, `details`, `details_poll`, `details_at`, `detail_every`, `banner`, `pending_spawns`, `fresh_spawns`, `next_placeholder`, `typing`, `kill_jobs`, `closing`, `type_wait`, `agent_accounts`, `shell`, `home`, `message`, `waker: Waker`.
  - The consts move with them: `SESSIONS_POLL = 500 ms`, `AGENT_POLL = 1 s`, `DETAIL_POLL = 1 s`, `SAVE_DEBOUNCE = 1 s`, `SPAWN_SIZE = 80×24`, `EPOCH_RETRY = 250 ms`, `PROVISIONAL_BASE = 1 << 62`, `TYPE_WAIT = 3 s`, `STARTING_NOTE`. So do `is_provisional`, `Spawned`, `login_in_new_tab`, `has_output`.
  - Methods moved (same names, `ctx` parameters dropped): `new(backend, ws, layout_path, waker, …)` (with today's `new`'s other arguments), `terminal_count`, `set_epoch_source`, `bind_layout`, `set_epoch`, `set_banner`, `check_epoch`, `on_new_epoch`, `start_refresh`, `mark_changed`, `clear_exited_zooms`, `maybe_save`, `save_now`, `poll_jobs`, `poll_sessions`, `session_detail`, `poll_details`, `apply_sessions`, `sessions_of`, `attach`, `spawn_shell`, `spawn_shell_typing`, `spawn_session`, `start_job`, `poll_spawns`, `poll_typing`, `forget_pane`, `kill`, `stop_session`, `poll_closing`, `agents_in`, `update_pane_statuses`, `status_of`, `run_age`, `terminal(&self, id) -> Option<&TerminalState>`, `terminal_mut`.
  - `pub fn tick(&mut self, now: Instant, focused: Option<SessionId>, window_focused: bool) -> Tick`. `pub struct Tick { pub repaint_after: Option<Duration>, pub removed: Vec<SessionId>, pub messages: Vec<String> }`. `tick` runs, in today's order inside `WorkspaceView::ui`: `check_epoch`, `poll_jobs`, `poll_sessions`, `poll_details`, `poll_spawns`, `poll_typing`, `poll_closing`, `update_pane_statuses`, `maybe_save`.
  - `WorkspaceView` drops its `TerminalView`s for `tick.removed` and creates views lazily for `core.terminal_ids()`.
- `WorkspaceView` keeps `ctx`, `views: HashMap<SessionId, TerminalView>` (rendering only), the frame caches (until C12b), `dialog`, `launcher`, `popover`, `settings_window`, `changes`, `diff`.

- [ ] **Step 1: Write the failing tests** (pure, `FakeBackend`, `Waker::noop()`):
  - `epoch_change_reattaches_and_keeps_layout`, `provisional_spawn_is_replaced_by_real_id`.
  - `typing_waits_for_output_then_types` (`TYPE_WAIT` 3 s), `closing_kills_and_forgets_after_stop`.
  - `details_poll_every_second`, `save_debounces_one_second`, `tick_reports_removed_sessions`.
  - Each test is a core twin of an existing `workspace_view.rs` test where one exists (same name), asserting the same state.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core workspace::`. Expected: FAIL.
- [ ] **Step 3: Implement.** Move the fields and methods in one go, then fix the callers in `workspace_view.rs`. Do not change any `ui`/drawing function except the field paths.
- [ ] **Step 4: Run** `cargo test -p twenty2nd` (all frame tests pass unchanged, apart from mechanical `view.core.x` paths inside the test harness) and the Gate.
- [ ] **Step 5: Commit** `core: WorkspaceCore owns sessions, epoch, spawns and closing`.

