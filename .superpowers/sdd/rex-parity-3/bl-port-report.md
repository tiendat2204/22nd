# bl-port: backlog-hardening WIP (bl-t1 737c525) brought onto gpui-port efe65cd

Plan: `docs/superpowers/plans/2026-12-06-backlog-hardening.md` (450d6ce), Task 1 (flaky tests); audit
`docs/handoff/sdd/backlog/flaky-audit.md`. Tasks 2 (daemon) and 3 (Find) were already merged before
efe65cd; 737c525 is only Task 1's unreviewed WIP. Searched 450d6ce..efe65cd: none of it had landed
(no `edit_info`, no `zoomed_alive` wait, no OPENPTY lock, notify gate unchanged).

Since 450d6ce the egui app's state moved into `twenty2nd-core` (`view.core.*`, `WorkspaceCore`,
`models::diff::DiffState`, `core::notify`); term runs behind `TermEngine`. Hunks were re-applied
to where the code now lives, with the same semantics.

## Decision table

| # | WIP hunk (737c525) | Audit item | Decision | Where it landed |
|---|---|---|---|---|
| 1 | workspace_view: `Harness::edit_info` (no_refresh_in_flight + both copies) | §2 | (b) port | crates/app/src/workspace_view.rs (`view.core.infos`) |
| 2 | workspace_view: tab_info test uses `edit_info` | §2 | (b) port | same |
| 3 | visual_check `main_state` uses `edit_info` | §1 | (b) port | crates/app/src/visual_check.rs |
| 4 | group_tests: 7 infos edits -> `edit_info`; `no_refresh_in_flight` before removals in split_group_on_a_worktree_without_tabs | §2 | (b) port | crates/app/src/group_tests.rs |
| 5 | group_tests exited_zoomed_session_clears_zoom: wait `zoomed_alive` before injecting exit | §3 | (b) port | crates/app/src/group_tests.rs (`v.core.zoomed_alive`) |
| 6 | launcher_tests set_agent/set_title -> `edit_info` | §2 | (b) port | crates/app/src/launcher_tests.rs |
| 7 | fix_tests close_band_*: `no_refresh_in_flight` before backend removals | §2 | (b) port | crates/app/src/fix_tests.rs |
| 8 | workspace_view band foot: Cancel under a fixed scope id (product fix, egui) | §4 | (b) port | crates/app/src/workspace_view.rs `buttons` |
| 9 | workspace_view: new test delete_band_focuses_cancel_after_a_slow_preview | §4 | (b) port | same; verified it FAILS with the old Cancel (focus moves off) and passes with the fix |
| 10 | accounts_screen_tests outside_click_closes_popover: wait `accounts.idle()` | §5 | (b) port | crates/app/src/accounts_screen_tests.rs (`v.core.accounts.idle()`) |
| 11 | accounts_screen_tests popover_keeps_keys: repaint assert names pending layout/settings saves | diag | (b) port | same (`view.core.changed_at`, `core.settings_changed_at`) |
| 12 | diff_view: split poll into poll_files/poll_doc; after keys only poll_doc (a list landing after the header was drawn showed without its counts) | §7 | (b) port | crates/core/src/models/diff.rs (`DiffState::poll` = files + doc, `poll_doc` pub); crates/app/src/diff_view.rs calls `state.poll_doc()` after keys. gpui keeps `poll()`; unchanged |
| 13 | diff_view tests `until_text`: fail fast on `Files::Failed`, say list/doc state on timeout | §7 diag | (b) port | crates/app/src/diff_view.rs (`view.state.files()/doc()`) |
| 14 | notify_glue: Gate sets `inside`; `wait_taken` also waits for it (worker re-checks config after dequeue, before the gate) | race | (b) port | crates/core/src/notify.rs tests (Delivery moved to core; worker re-check confirmed at `allowed(...)` in the worker) |
| 15 | daemon detail_follows_foreground_change: ^C + `sleep 31` instead of `sleep 1; exec` + 2 s sleep | §6 | (b) port | crates/daemon/tests/detail.rs (unchanged since 450d6ce; applied as is) |
| 16 | term session/unix.rs: serialize `openpty` (macOS openpty not thread-safe) | §8 | (b) port | crates/term/src/session/unix.rs `spawn_on` (engine-independent, before the engine is chosen) |
| 17 | term state.rs: Cargo.lock path from runtime CARGO_MANIFEST_DIR | §9 | (b) port | crates/term/src/state.rs test |
| 18 | term tests/session.rs: `child_state` diagnostics on wait timeout | §8 diag | (b) port | crates/term/tests/session.rs (`pid/exited/foreground_pgid` still on `Session`) |

No (a) or (c) rows: nothing of Task 1 had landed, and every touched test/function still exists
(the egui crate `twenty2nd` is still a workspace member and tested).

## Not ported / follow-ups (outside the WIP)
- Core twins of the egui tests (`crates/core/src/workspace/tests/{commands,dialogs}.rs`) were left
  alone: core `Rig::settle` already waits for infos, so the zoom race of §3 does not apply as written.
- app-gpui twins (`crates/app-gpui/tests/*`) are outside the workspace and not part of the WIP.
- Audit §8 (term session empty-screen timeouts) and §7 remain "diagnostics in, cause open"; the
  8-runs-under-CPU-burner verification of the plan was not run here.
- Audit §3 product edge (a session that exits before its first observed-alive poll keeps its zoom)
  untouched, as the plan only asks for the test fix.

## Gates (CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target)
- `cargo fmt --all -- --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean
- `cargo test --workspace --no-fail-fast`: 2692 passed, 0 failed, 9 ignored
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 passed, 0 failed
- `scripts/check-standalone.sh`: ok
- `cargo test -p twenty2nd-term --features ghostty`: 400 passed, 0 failed (x3)
- Touched tests x3 (app filters 122, core notify+diff 57, daemon detail 5, term session 23,
  term header 1): all passed each run.
