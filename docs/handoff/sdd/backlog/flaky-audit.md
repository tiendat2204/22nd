# Flaky-under-load audit (read-only, by reading code; nothing was built or run)

Source tree read: /Users/admin/WebstormProjects/22nd-p3 (branch ui-refresh-p3). Confidence is marked per item:
CONFIRMED = mechanism is visible in code and matches the ledger; LIKELY = mechanism found, failing assertion not
captured; UNEXPLAINED = could not derive a cause from the code.

Reference fix (already merged, e79f237): `Harness::no_refresh_in_flight()` (workspace_view.rs ~4984) =
`until(|v| v.sessions_poll.is_none())`, called before a test edits `view.infos` + backend directly. Root cause there:
`poll_sessions` (workspace_view.rs ~1189) may have a job in flight that read the backend BEFORE the edit; its tag
(epoch, sessions_gen) still matches, so `apply_sessions` replaces `view.infos` with the stale answer later.
Poll cadence is wall-clock (`SESSIONS_POLL` 500 ms, real `Instant`), frames use virtual time (+0.1 s/frame), so
"how many frames until a job lands" is the nondeterministic part under load.

## Summary table

| Test | Class | Confidence | Smallest fix |
|---|---|---|---|
| visual_check::title_row_shows_tab_capsules | test-only | CONFIRMED (same pattern as launcher fix) | `no_refresh_in_flight()` in `main_state()` before the infos edit |
| group_tests (7 more unguarded infos edits) | test-only | CONFIRMED pattern | one `Harness::edit_info(id, f)` helper that does no_refresh + both edits; migrate call sites |
| group_tests::exited_zoomed_session_clears_zoom | test-only (+ minor product edge) | CONFIRMED mechanism | wait until the view has seen the session alive while zoomed, then inject exit |
| workspace_view::tests::delete_band_focuses_cancel | product race (UX bug) + test | LIKELY | stable id for the foot/Cancel (`ui.push_id`) or re-arm focus when the preview resolves |
| accounts_screen_tests::outside_click_closes_popover | test-only | LIKELY | wait for the AccountsPanel to be idle before opening the popover; keep find_text and click in one frame set |
| daemon tests/detail.rs detail_follows_foreground_change | test-only | CONFIRMED | stop relying on `sleep 1` timing; drive the change with ^C |
| diff_view list_shows_statuses_paths_and_counts | test-only/unknown | UNEXPLAINED | make failure self-describing; see below |
| term tests/session.rs dim_flag, combining_marks_kept, cursor_position_reply | unknown (env/PTY) | UNEXPLAINED | diagnostics first; not a slowness problem (TIMEOUT already 30 s) |
| term header_names_the_alacritty_version_in_cargo_lock | env (baked path) | CONFIRMED | read `CARGO_MANIFEST_DIR` at runtime, or just clean/touch |
| daemon suites "spawn daemon: NotFound" | env (baked path) | CONFIRMED | operational: do not copy/move target dirs; optional helper |

## 1. visual_check::title_row_shows_tab_capsules  (test-only, confirmed pattern)
`main_state()` (visual_check.rs:105) does `select`, `settle`, a split, then sets `status = Running` in
`backend.infos` and `view.infos` directly and returns. `settle()` only waits for `pending_spawns`, not for
`sessions_poll`. A poll started before the edit lands after it and overwrites `view.infos`; the tab's Running spinner
(asserted at the "the tab's Running mark" line) is then missing. Passes 3/3 in isolation, fails in a full parallel run.
Fix: add `h.no_refresh_in_flight();` right before the two edits in `main_state()`. It is the exact launcher pattern.
The other visual_check tests share `main_state()` and benefit.

## 2. group_tests infos edits without no_refresh_in_flight  (test-only, same pattern)
Only group_tests.rs:616 (set_agent) is guarded. Unguarded direct edits: lines ~137, 315-316, 432-435, 560-563,
707-710, 970-974, 1442 (view.infos and/or backend.infos), plus backend-only `remove`/exit edits at 526, 799, 811 and
fix_tests.rs 14/68/80 (those rely on the view picking the change up via a later poll, which is fine, but they race
with `settle`-style assumptions). Not all have flaked yet; they are the same time bomb. Fix: add
`Harness::edit_info(&mut self, id, f: impl Fn(&mut SessionInfo))` in workspace_view.rs tests that calls
`no_refresh_in_flight()` then applies `f` to both copies; replace the repeated 3-5 line blocks. (launcher_tests
set_agent/set_title at launcher_tests.rs:59-78 would use it too.)

## 3. group_tests::exited_zoomed_session_clears_zoom  (15 s timeout; test-only, small product edge)
Test: split, settle, ZoomPane, set `exit` in backend only, `until(zoom cleared)` (15 s).
Product: `clear_exited_zooms` (workspace_view.rs ~795) clears a zoom only if `zoomed_alive` already holds the session,
i.e. a frame ran with `infos[session].exit == None` while that pane was zoomed (deliberate: an already-exited pane can
be zoomed to read its output). `alive` is recorded only when `infos` contains the session. After a split the new
session may not be in `view.infos` until the next 500 ms poll lands, and the test injects the exit right after
ZoomPane. If the first poll that includes the session already says exited, `was_alive` is never set and the zoom is
never cleared, so `until` burns 15 s. Under load the poll/zoom ordering shifts, hence "only under load".
Fix (test): before injecting the exit, `h.until(|v| v.zoomed_alive.contains(&session))` (or until `infos` has the id
and one more frame ran). Product edge (low priority): a session that exits before its first observed-alive poll
while zoomed keeps its zoom; could seed `zoomed_alive` at zoom time instead of from polling.
The second half of the test (remove from infos, until one leaf) has no such dependency.

## 4. workspace_view::tests::delete_band_focuses_cancel  (assertion "nothing focused"; LIKELY real UX race)
`buttons()` (workspace_view.rs ~3921) requests focus on Cancel only while `band_opened_now()` is true: the first 3
egui passes after the foot first appears. The delete band draws its foot immediately, in the "checking..." state
(one `band::line`), BEFORE the preview job returns; when the preview arrives it draws N lines. Cancel (and the foot
`horizontal`) has an auto-generated id; egui auto ids depend on how many widgets/uis were allocated before it in the
parent, so the id plausibly changes when the line count changes. egui drops focus from a widget id that is not shown in
a frame. So: preview lands within the 3-pass window (fast machine) -> focus requested after the final layout, test
passes. Preview lands later (loaded machine, or in real use a slow `git status` preview) -> the focus request
was made on the old id, window expired, final-layout Cancel never gets it, `memory.focused()` is None.
That means the product behaviour "focus starts on Cancel" also fails whenever the preview is slow; the test just
exposes it. Not reproduced in 60 loaded isolated runs (ui-p2 flake report), consistent with a narrow window.
Fix: give the foot's Cancel a stable id independent of preceding lines (`ui.push_id("band-cancel", |ui| plate.show(ui))`,
or a fixed `Id` via the plate/`interact`), and/or keep `band_opened_now` open until focus has landed once
(`ui.memory(|m| m.focused()).is_none()` while band age < N s). Verify by a test that holds the preview job (a gated
fake workspace) for 20 frames then releases; it should fail before the fix deterministically.
Not the launcher pattern (no infos edit). Before fixing, confirm the id-shift theory with a quick debug print of
`cancel.id` across the preview transition.

## 5. accounts_screen_tests::outside_click_closes_popover  (LIKELY test-only; failing line not captured)
The test uses the shared Harness (`with_accounts` -> `seeded` waits for `started` + pending_spawns only), then opens
the popover, clicks the title ("inside keeps it"), clicks (800,400) ("outside closes"), re-opens and clicks the gear.
No step waits for the AccountsPanel's background jobs (shim install, path probe, status/quota jobs;
`AccountsPanel::idle()` exists, #[cfg(test)] accounts_panel.rs:382, but this test does not use it). When one lands
mid-test: (a) the popover's content/height changes (picker appears after install, busy row `BUSY_H`, states list) and
the Area is pivoted LEFT_BOTTOM, so the title moves up/down between the `find_text` frame and the click frames; a
click meant as "inside" can land outside the rect and close it (first assert); (b) `accounts.has_dialog()` becoming true
makes `outside` ignored (second assert). Both depend on thread timing, not on frames.
Fix (test): after `Harness::with_accounts`, `h.until(|v| v.accounts.idle())` (add a thin accessor if needed) before
`open_accounts`; also look up the title and click it from the same frame's output. When it next fails, the message
tells which assert (1st/2nd/3rd) is hit; add that to this note.

## 6. daemon tests/detail.rs detail_follows_foreground_change  (test-only, confirmed)
Input `sleep 1; exec sleep 30`, `wait_detail("first sleep")` (polls every 100 ms, daemon answers from the process
table), sleep 2 s, then wait for a sleep with a different pid than `first`. If the first successful poll lands after
the 1 s sleep ended (loaded machine: daemon spawn, shell start and poll latency add up) then `first` is already the
final `sleep 30` and the pid can never differ; the second wait times out after 6 s. Pure test timing assumption.
Fix: remove the dependence on `sleep 1`: type `sleep 30\r`, wait for fg sleep (`first`), send `^C` (0x03 via
`ClientMsg::Input`, the pty line discipline signals the foreground job) followed by `exec sleep 31\r`, then wait for
`fg_name == "sleep" && fg_pid != first.fg_pid`. No sleeps. (`wait_detail`'s 6 s bound is also tight for a loaded
box; 30 s costs nothing when it passes.)

## 7. diff_view::tests::list_shows_statuses_paths_and_counts  (UNEXPLAINED; "git timing")
Read: the list arrives atomically from `changed_files` (git status, rev-parse, diff --numstat, per-untracked stat) via
one job, `until_text` already allows 30 s, and content is deterministic, so a failure must be either a timeout or
`Files::Failed` (never retried; e.g. git `GIT_TIMEOUT` 10 s in git/src/diff.rs:275 per command, or an index.lock
collision between the test's own `git add`/`status` refresh and the job). No assertion text from the failing run is
recorded in any ledger. Suggestions: (1) make `until_text` panic early with the error when the view shows a Failed
state, and print it; (2) in `git()` fixture use `-c core.fsmonitor=false -c gc.auto=0 -c core.untrackedCache=false`
(and consider `GIT_OPTIONAL_LOCKS=0` for the job's `git status` so its opportunistic index refresh takes no index.lock; unverified that this is the cause);
(3) note `test_env::isolate_git()` calls `std::env::set_var` once in a multi-threaded test process: threads that spawn
git without having passed through it can see a half-applied environment; call it from the test-binary's first
fixture only (already the pattern) or via a ctor. Re-triage when a failure message is captured.

## 8. term tests/session.rs: dim_flag, combining_marks_kept, cursor_position_reply  (UNEXPLAINED)
These are not "too slow": `TIMEOUT` is already 30 s (set in b9af246, before the ledger entries), and the panic shows an
EMPTY screen, i.e. no byte ever reached the parser. Looking at session/unix.rs: spawn -> `start` (reader polls with
`poll(2)`, nonblocking dup of master, stop pipe) -> chunks -> parse_loop. The read loop is careful (data first, then
EOF/HUP; WouldBlock+HUP only breaks when there is nothing to read). Things I could not rule out by reading:
- (a) macOS PTY behaviour for children that print and exit immediately (dim_flag, combining_marks_kept are
  `printf` + exit; sgr_red/hidden_flag are identical but never flaked, so it is probabilistic): output lost or
  EOF delivered before data if the slave closes before the reader drains. Does not explain cursor_position_reply,
  which stays alive (`sleep 5`).
- (b) cursor_position_reply depends on the DSR reply round trip (parser -> `EventProxy::send_event(PtyWrite)` ->
  writer thread -> master) while the shell is in `stty raw -echo`, then `dd bs=1 count=6`. Anything that delays or drops
  the reply makes `dd` wait forever, leaving row 1 empty.
- (c) many parallel `Session::spawn` (fork + `pre_exec` in a multithreaded test binary) under CPU pressure.
Next step (diagnostic, then fix): on timeout, panic with `s.exited()`, `s.pid()`, whether the pid is alive, and
`hung_up`; run the term tests under N CPU burners with `--test-threads 16` to reproduce; if (a), the fix is in product
code (drain until EIO/EOF before treating hang-up as end). Until then a nextest retry (`retries = 2`) for
`crates/term/tests/session.rs` is an honest stop-gap, flagged as such. Not covered by the launcher pattern.

## 9. "Cargo.lock: NotFound" and "spawn daemon: NotFound"  (env: baked absolute paths)
Mechanism: `env!("CARGO_MANIFEST_DIR")` (term/src/state.rs:336, app/src/test_env.rs:55) and
`env!("CARGO_BIN_EXE_22nd-daemon")` (daemon/tests/{detail,handoff,client,daemon,search}.rs) are expanded at COMPILE
time into the test binary as absolute paths of the worktree/target dir that was current when it was compiled. Cargo's
freshness check does not see "the checkout moved" (sources unchanged, mtimes unchanged), so a copied or moved
`target/` (or a worktree created by copying one) reuses the stale test binaries, which then point at the old
worktree. Once that worktree is removed (the ledger removed ../22nd-p4-t8 with --force) the paths do not exist:
`Cargo.lock` NotFound for the state.rs test and daemon spawn NotFound for all daemon suites.
Test-side fix worth doing for the Cargo.lock test only: `std::env::var("CARGO_MANIFEST_DIR")` (cargo also sets it in
the environment of the test process at run time, pointing at the CURRENT manifest) instead of `env!`, one line, no
downside. For the daemon: optional helper that resolves the binary from `std::env::current_exe()`
(`target/<profile>/deps/x` -> `../22nd-daemon`) with `CARGO_BIN_EXE_*` as fallback; low value because the real remedy is
operational: do not copy `target/` between worktrees; after a move run `cargo clean -p twenty2nd-daemon -p twenty2nd-term`
or touch the test sources. A shared `CARGO_TARGET_DIR` across worktrees is also fine (package paths differ, cargo rebuilds).

## Suggested order for a fixing agent
1. visual_check main_state + `Harness::edit_info` (items 1-2): small, test-only, confirmed.
2. detail.rs ^C rewrite (6). 3. exited_zoomed wait-for-alive (3). 4. Cargo.lock runtime path (9).
5. accounts popover idle wait (5). 6. delete band stable id with a gated-preview regression test (4, product).
7. Add diagnostics for term session (8) and diff_view (7), then re-measure under burners; treat 7 and 8 as open.
