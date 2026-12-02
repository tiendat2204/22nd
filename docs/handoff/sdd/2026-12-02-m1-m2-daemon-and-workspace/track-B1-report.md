# Track B1 report: freeze/adopt, terminal state, fd passing (Tasks B1.1-B1.3)

Status: **DONE**. Worktree `/Users/admin/WebstormProjects/22nd-b1`, branch `m1m2/b1`, not pushed.

| Commit | Subject |
|---|---|
| `a675f52` | feat(term): freeze and adopt a live PTY session |
| `1c6940d` | feat(term): serialize grids, cursor and modes across handoff |
| `075f1d9` | feat(daemon): SCM_RIGHTS fd passing |

Final state: `cargo fmt --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` all green (term: 15 unit + 4 contract + 10 handoff + 22 session; daemon: 5 fdpass; the rest unchanged). I ran `cargo test -p twenty2nd-term -p twenty2nd-daemon` 3 times in a row at the end: all green each time. No `sh`/`sleep` test processes were left over (`ps` checked). Files touched: only `crates/term/src/{session,state}.rs`, `crates/term/tests/handoff.rs`, `crates/daemon/src/fdpass.rs`, `crates/daemon/tests/fdpass.rs`. No manifest changes.

## B1.1: poll-based PTY I/O, freeze, adopt (`session.rs`)

- The session now owns one `OwnedFd` dup of the PTY master (taken from `MasterPty::as_raw_fd`). portable-pty's `MasterPty` is dropped right after spawn, and `take_writer`/`try_clone_reader` are no longer used. Important: portable-pty's `UnixMasterWriter::drop` writes `\n` + VEOF to the PTY, which would send EOF to the child on freeze.
- The master's open file description is set to `O_NONBLOCK`. The reader, writer and adopter all use `poll(2)`, so it is safe that this flag is shared with the adopting process.
- Reader thread: `poll` on its master dup plus a stop pipe. The stop pipe wins ties, so a stopped reader leaves unread bytes in the kernel. EOF/EIO/POLLHUP sets a `hung_up` flag.
- Writer thread: takes `WriterMsg::{Bytes, Stop}` from the channel. On EAGAIN it polls `POLLOUT` plus its own stop pipe. The parser is unchanged.
- `freeze(self)`: stop the reader and join it, join the parser (it drains everything already read and flushes any pending sync update), send `Stop` to the writer, let it drain for up to 500 ms, signal its stop pipe, join it, export the state, `dup` the master, `mem::forget` the portable-pty child, and disarm `Drop`. No signal is sent and the child is not waited on.
- `adopt(Frozen)`: imports the state (an empty state gives a blank term sized by `TIOCGWINSZ`) and starts the same three threads on the fd. Resize uses `TIOCSWINSZ`, and `foreground_pgid` uses `tcgetpgrp` on the master (also for spawned sessions now). `exited()` returns `Some(Exit { code: None })` once the reader saw hang-up or `kill(pid, 0)` returns ESRCH.
- `Drop` of an adopted session (not frozen) mirrors portable-pty: SIGHUP the pid, wait up to 200 ms, then SIGKILL. All of this runs on a thread, and there is no reap because the session is not the parent. `Drop` of a spawned session is unchanged, except that it now also stops the I/O threads.
- The public API is source-compatible. Only additions: `freeze` and `adopt`.
- Tests (`tests/handoff.rs`): `freeze_adopt_keeps_child_alive`, `freeze_does_not_signal_child` (HUP/TERM trap writes G; G is absent 1 s after the handoff and the child is alive), `bytes_written_while_frozen_arrive`, `adopted_exit_has_unknown_code`, `adopted_resize_reaches_child`. The tests run in `/tmp` temp dirs. A `Reap` guard SIGKILLs the child's process group (`-pid`, a group we spawned) and `waitpid`s it, because a frozen child is forgotten and the test process is still its parent.
- RED: did not compile (`freeze`/`adopt` missing). GREEN: 5/5, and the 22 old session tests passed.

## B1.2: state export/import (`state.rs`)

- `pub const STATE_VERSION: u32 = 1`, `pub(crate) fn export<T>(&mut Term<T>, Option<&str>)`, `pub(crate) fn import<T: EventListener>(&[u8], T) -> Result<(Term<T>, Option<String>)>`. postcard handles `Grid<Cell>` without problems, so serde_json is not needed.
- The algorithm follows the plan: swap_alt dance on export, and on import `Term::new` → primary → `swap_alt` + alt → mode replay through a `Processor` (the exact table from the plan) → cursors last.
- `import` reads the version first with `take_from_bytes::<u32>`. An unknown version returns an error containing `unsupported terminal state version N`. It also checks that both grids match the payload's cols×rows, because a mismatched grid would make alacritty panic. Cursor positions are clamped to the grid.
- Session: `freeze` exports with the session's title, and `adopt` imports it and restores the title slot.
- Tests: `adopt_restores_screen_and_cursor` (full `Screen` equality, including colours, bold, wide char and cursor), `adopt_restores_alt_and_primary`, `adopt_restores_scrollback`, `adopt_restores_title` (Vietnamese text and `;` in the title), `state_rejects_unknown_version`. 3 extra unit tests in `state.rs`: mode bits and cursor pen round-trip, export leaves an alt-screen term unchanged, and a mismatched grid size is rejected.
- RED: the 5 new tests failed against the B1.1 empty state. GREEN: 10/10 handoff tests.

## B1.3: fd passing (`daemon/src/fdpass.rs`)

- `send_with_fds(&UnixStream, frame, &[BorrowedFd])`: fds go on the first `sendmsg`, and the function loops until the whole frame is sent (handles EINTR and EAGAIN via poll). It allows at most `MAX_FDS = 253` fds per frame, and fds with an empty frame are rejected.
- `recv_with_fds(&UnixStream, max_len)`: reads the 4-byte LE header, then exactly `len` bytes (never past the frame), using `recvmsg` with a control buffer each time. Every received fd becomes an `OwnedFd` right away (so none leak on error) and gets `FD_CLOEXEC`. Errors: `MSG_CTRUNC` and `len > max_len` give `InvalidData` (the payload is not read); EOF gives `UnexpectedEof`.
- Tests: `fd_round_trip`, `frame_without_fd_returns_empty_vec`, `payload_larger_than_one_recvmsg` (4 MiB with 2 fds, followed by a second frame that must not be swallowed), `oversize_frame_is_error`, plus extra `eof_is_unexpected_eof`. RED: unresolved imports. GREEN: 5/5.

## Deviations

1. **Payload layout (B1.2).** The payload has more than `cursor: (line, col), saved_cursor: (line, col)`. Each cursor is stored as `{ line, col, template: Cell, input_needs_wrap }`, so the current SGR pen survives the handoff. While the alternate screen is active, the primary grid's cursor is also stored (`primary_cursor`), so leaving the alt screen after adopt puts the cursor back where it was. Size is stored as `cols: u32, rows: u32`. The payload is opaque to the other tracks.
2. **`freeze` never fails after the threads are stopped.** If `export` ever fails (it cannot realistically), `freeze` hands over an empty state (blank screen) rather than return an error, because an error would drop the session and kill the child. `freeze` can fail only before anything is stopped: no pid, or `dup` failed.
3. **`adopt` with an empty `state`** starts a blank terminal sized from `TIOCGWINSZ` (used by B1.1, kept as a fallback).
4. **Extra tests:** 3 unit tests in `state.rs`, plus `eof_is_unexpected_eof` in `fdpass.rs`.

## Concerns / notes for B2 and A

- **Input queued but not written within 500 ms of `freeze` is dropped** (for example, the child is not reading and the PTY input queue is full). `Frozen` has no field to carry it.
- **A partial escape sequence or UTF-8 sequence** that sits in the parser at freeze time is lost: the vte `Processor` state is not serialized. A split CSI could show up as stray characters after a takeover.
- **Not carried across a handoff:** scroll region, OSC colour overrides, kitty keyboard stack, tab stops, charsets, title stack, cursor style. B2's resize nudge heals most of these.
- **Zombies:** if the old daemon outlives an adopted child, the dead child stays a zombie of the old daemon until that process exits. `exited()` still reports the exit, because hang-up (EIO) on the PTY is detected. In production the old daemon exits after the handoff.
- **Dropping an adopted, still-running session** sends SIGHUP and then SIGKILL to the pid only, not to its process group. This matches portable-pty's own `kill`.
- **`fdpass` oversize error:** the stream is out of sync afterwards, and the caller must drop the connection.
- **Flaky test seen once:** `flood_does_not_block` (an existing M0 test with a 50 ms budget) failed once at 125 ms during a `cargo test --workspace` run while other worktrees were compiling. I could not reproduce it: 6 runs alone, and 5 runs each under a 10-core `yes` load on the old and the new code, all passed with the same timings. I believe this is CPU starvation, not a regression, but the 50 ms budget is tight on a busy machine.

## Addendum: grid cap (coordinator request)

Commit `191ab60 feat(term): cap grid at 1000 columns and 500k cells`.

- `pub const MAX_CELLS: usize = 500_000` and `pub const MAX_COLS: usize = 1000` live in `twenty2nd_term::state`. That module is public and B1 owns it; `lib.rs` is frozen and the `session` module is private, so this is the only path other crates can reach. The doc comment says it mirrors `twenty2nd_proto::MAX_CELLS`. Proto can `assert_eq!(twenty2nd_term::state::MAX_CELLS, MAX_CELLS)` in a test later.
- `normalize` (used by `spawn`, `resize` and `adopt`) now limits cols to 2..=1000 and rows to 1..=max(1, MAX_CELLS / cols). The PTY and the `Term` always get the same normalized size. `state::import` also rejects a payload over these limits.
- Test `huge_resize_is_capped` in `tests/handoff.rs` checks three cases: a resize to 1001×500 gives 1000 cols and at most 500k cells; 999×65535 gives exactly 999×500; a spawn at 65535×65535 stays within the cap. RED (unresolved consts), then GREEN. I put it in handoff.rs because `tests/session.rs` is not a B1 file.
- Full checks passed again: fmt, clippy, workspace tests, and the term+daemon tests 3 times. There are now 11 handoff tests.

## Fix round 1

Commit `b490486 fix(term): bounded handoff state; freeze and adopt never drop the child`. All tests failed first, then passed. fmt and clippy (`-D warnings`) are clean, `cargo test --workspace` passes, and `cargo test -p twenty2nd-term -p twenty2nd-daemon` passed 3 runs in a row (term: 20 unit + 4 contract + 13 handoff + 22 session; daemon: 5 fdpass). No leftover test processes.

**I1: state size budget (`state.rs`).**
- New `pub const MAX_STATE_BYTES: usize = 8 * 1024 * 1024`.
- `export` encodes the state. While the result is over budget and history remains, it shrinks the primary grid's history (scaled to the budget with 10% slack, and at least halved each round), dropping the oldest lines first via `Grid::update_history`, then encodes again.
- Export never fails for size. With no history left the result is returned as is: two screens of 1000×500 can still exceed 8 MiB, so the budget is soft.
- `import` calls `update_history(Config::default().scrolling_history)` on the primary grid and `update_history(0)` on the alternate grid, so a payload cannot set the scroll limit or memory use.
- I did not trim trailing default cells per row: alacritty expects each row to hold exactly `columns` cells.
- Tests:
  - `wide_full_history_state_fits_budget`: 250 columns, 10k lines of truecolour text. The result is ≤ 8 MiB, import succeeds, the newest line `09999…` is intact, and some history is kept.
  - `small_state_keeps_full_history`: a small state is not trimmed.

**I2: a failed freeze never harms the child (`session.rs`).**
- The pid check runs before anything is stopped. The master is now `Option<OwnedFd>` and is moved into `Frozen` instead of being dup'ed, so `freeze` makes no fd calls that could fail.
- On any error path, `abandon()` runs. It marks the session disarmed, signals the I/O threads to stop, and leaks (`mem::forget`) the master and the portable-pty child. No signal is sent and the PTY is not closed.
- After the threads are stopped, no step can return an error.
- Unit test `failed_freeze_never_signals_child` (in `session.rs`, because it forces `pid = None`): the HUP/TERM trap does not fire within 1 s and the child stays alive. The test then kills and reaps the child itself.

**I3: adopt keeps the child when the state is bad.**
- If `state::import` fails, `adopt` falls back to a blank terminal sized from the PTY (`TIOCGWINSZ`) and still returns `Ok`.
- The reason is available from the new `Session::state_restore_error() -> Option<String>`. This is an addition; nothing existing changed.
- The payload header now has a second field, `alacritty: "alacritty_terminal 0.26.0"`, checked before the body is decoded. A dependency bump therefore reads as a mismatch instead of decoding garbage.
- Unit test `header_names_the_alacritty_version_in_cargo_lock` reads `Cargo.lock` and fails if that constant is not updated after a bump.
- Tests:
  - `adopt_with_bad_state_keeps_child`: valid version followed by garbage. Adopt succeeds, an error is reported, input reaches the child, and the child is alive and was not signalled.
  - `state_rejects_unknown_version`, rewritten in the same form: adopt now succeeds and the reported error mentions `state version`.
  - `good_state_reports_no_restore_error`.
  - Unit test `rejects_other_alacritty_layout`.
- Documented on `Frozen` and `adopt`: the old side must keep its `Frozen` until the new side acks. If `adopt` itself fails (fd or thread errors), it closes its copy of the master.

**Smaller changes.**
- `freeze` docs: the caller must not hold any lock that the wakeup or event hooks take, because the parser thread can run them during the join.
- `start`: if the reader or parser thread fails to spawn, the threads already running are stopped before the error is returned (`Stop` sent to the writer plus its stop pipe, and the reader's stop pipe).

**Not done (it was optional).** I did not carry the incomplete escape or UTF-8 tail across a handoff. The vte `Processor` does not expose its partial state, and detecting an incomplete tail from raw chunks would need a small escape-sequence scanner of our own. This is still listed as a known gap.
