# Task P4 report: prompt-jump transport

Worktree `/Users/admin/WebstormProjects/22nd-rx-p4`, branch `rx-p4`, base `a86a29d`. Commit: `91f8bb3 daemon: prompt jump`. Not pushed.

## What was done

- **daemon/report.rs** (the body lives here, next to S7's report code, as the plan's file list says): `pub fn jump_prompt(registry, session, dir) -> bool`.
  - It looks up the live entry with `Registry::get`, so parked sessions are skipped like unknown ids.
  - It calls `Session::jump_prompt(dir)`.
  - When the viewport moved, it broadcasts `RegistryEvent::Dirty(session)` through `broadcast_if_live`, so nothing follows a `Removed` if the session was parked or killed meanwhile.
  - It returns `true` when the viewport moved. The scaffold's `anyhow::Result` / "not supported" refusal is gone.
- **daemon/conn.rs**: the `JumpPrompt` arm calls `report::jump_prompt` and sends nothing back.
  - This matches the proto doc ("No answer; the new screen follows as usual").
  - An unknown, parked or mark-less session is therefore silent. Before, it got an unscoped `Error`.
- **client/in_process.rs**: `InProcessBackend::jump_prompt` calls `Session::jump_prompt` on the caller's thread and returns whether the viewport moved.
  - A move fires the backend's wakeup. This is the in-process twin of the daemon's `Dirty`.
  - The call takes only the session lock and does no I/O, so it is safe on the UI thread, as R7 expects.
- **client/daemon.rs**: no change. A1 already implements `DaemonClient::jump_prompt` as fire-and-forget through `send_session`. It returns `true` when sent and `false` for an unknown session, another epoch or a disconnected client. P4 adds an integration test for it.

Proto is untouched: protocol 7, `HANDOFF_VERSION` 3, no new variants.

## Tests

- New, green:
  - `daemon report::tests::jump_prompt_that_goes_nowhere_broadcasts_nothing`: with no marks, an unknown id or a parked id, `jump_prompt` returns `false` and no registry event is broadcast. Directions covered: -1, 1, 0, `i8::MIN`, `i8::MAX`.
  - `daemon tests/daemon.rs::jump_prompt_unknown_session_is_ignored` (the brief's test): `JumpPrompt` for an unknown id and for a mark-less live session yields no `Error`, `Screen` or `Removed` before the next `List` reply or within 300 ms after it. The session stays listed.
    - It replaces A1/R4's `jump_answers_unsupported_until_implemented`, which asserted the old refusal. On merge, keep the new test and drop the old one.
    - It was red before the change: it got four "prompt jumps are not supported" errors.
  - `daemon tests/client.rs::daemon_client_jump_prompt_is_sent_for_known_sessions`: `DaemonClient::jump_prompt` is `true` for a known session and `false` for an unknown one. The connection stays `Connected` and the session is untouched.
  - `client in_process::tests::in_process_jump_prompt_without_marks_is_false`.
- Written last, `#[ignore = "needs P3"]`. `Session::jump_prompt` is still the scaffold stub, and P3 had no commit in `../22nd-rx-p3` when I finished.
  - `daemon tests/daemon.rs::jump_prompt_moves_viewport_end_to_end` (the brief's test): `sh` prints `OSC 133;A` + `MARK-ONE`, 100 lines, `OSC 133;A` + `MARK-TWO`, 100 more lines. Two attached clients. The test checks:
    - -1 puts `MARK-TWO` on row 0 with `display_offset > 0` on both clients;
    - another -1 puts `MARK-ONE` on row 0;
    - a third -1 is silent (no `Error`, top row unchanged);
    - +1 goes back to `MARK-TWO`.
  - `client in_process::tests::in_process_jump_prompt_moves_to_the_prompt_above`: the same through the in-process backend.

Gate (shared target, `CARGO_INCREMENTAL=0`):
- `cargo fmt --all -- --check`: ok.
- clippy `--workspace --all-targets`, `--workspace` and `--workspace --target x86_64-pc-windows-msvc --all-targets`, all `-D warnings`: clean.
- `cargo test --workspace --no-fail-fast`: 88 result lines, 2220 passed, 8 ignored, 2 failed. Both failures were egui timing tests (`slow_daemon_never_blocks_a_frame_on_delete` and `slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed`, "UI frame blocked" over 300 ms under load). Both passed on rerun (`cargo test -p twenty2nd slow_`: 4 passed). Neither touches P4 code.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed, 3 ignored.
- `scripts/check-standalone.sh`: ok.
- `git diff a86a29d -- crates/app crates/ui`: empty.
- The app-gpui gate was not run: app-gpui is untouched and the core API did not change.

## Deviations

- **An unknown session is ignored, not refused with `Error`.** The brief's test name and the proto doc ("No answer") both say this. `Scroll` / `ScrollTo` still answer an unknown id with an unscoped `Error`. `JumpPrompt` now differs from them on purpose.
- `report::jump_prompt` returns `bool` instead of `anyhow::Result<()>`. The signature is internal to the daemon, and only `conn.rs` calls it.
- The in-process backend fires its wakeup on a move. The plan does not say so explicitly. It mirrors the daemon's `Dirty` broadcast and costs nothing when nothing moved.

## Concerns

- The two P3-dependent tests encode my reading of P3's interface: "-1 from the live screen goes to the latest prompt above the cursor; the mark sits at the top". In particular, the mark is the line where `OSC 133;A` is printed. After P3 merges, un-ignore both tests and run:
  - `cargo test -p twenty2nd-daemon --test daemon jump_prompt`
  - `cargo test -p twenty2nd-client jump_prompt`

  If P3 places the mark row differently (for example one row of context above), adjust the `row_text(s, 0)` / `starts_with` assertions, not the transport.
- Shared-target relinks of `target/debug/22nd-daemon` by other worktrees can make the wire tests fail spuriously, as S7 and R4 saw.

## Owner hand checks

- After P3 + R7 + G6: in zsh in the gpui app, run a few commands, then press the prompt-jump keys. The viewport should go to the previous / next prompt. At the oldest prompt nothing should happen: no error toast, no flicker. Check with the daemon backend and, if available, the in-process one.
