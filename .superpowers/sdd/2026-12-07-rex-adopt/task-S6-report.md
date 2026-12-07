# Task S6 report: Unix session wiring (records, cwd, query reply, notices, lifetime)

**Status:** DONE. Worktree `/Users/admin/WebstormProjects/22nd-rx-s6`, branch `rx-s6`. `gpui-port` (7e97cef, with A0b) was merged first as the coordinator asked; it fast-forwarded. Commit `7d111fc` (`term: Unix sessions scan OSC 7, 133, 7501, 9, 777`). Files changed: `crates/term/src/session/{mod.rs, unix.rs}`, plus `crates/term/src/port.rs` (3 lines, because the `parse_loop_with` callback signature changed).

## What was done

- **The parse loop (`session/mod.rs`).** `parse_loop_with` now takes a `Scan` trait instead of an `FnMut(&[u8])`. The trait has four methods:
  - `scan(chunk, &mut Vec<(offset, Event)>)` runs before the Term sees the chunk, outside the Term lock.
  - `apply(event, &Term, &scrolled)` runs under the Term lock. By then the Term has parsed exactly the bytes up to the event's offset and nothing after it. That is the hook P3 needs to read the cursor line on `PromptStart`.
  - `chunk_done()` runs after the whole chunk is parsed and before the wakeup.
  - `ended()` runs on EOF, before the last wakeup.

  The Term is locked once per chunk, as before. The Unix-only `parse_loop` is gone. Windows still uses the old closure through the `PreScan(F)` adapter (`cfg(any(windows, test))`), so Windows behaviour is unchanged.
- **`Tracked` (`cfg(unix)`, `mod.rs`)** holds the shell state, `Records`, the notice queue, a seq counter, the generation, the cached view, the reported cwd and an `exited` flag.
  - `apply` handles each event:
    - `Shell(m)`: updates the shell state. `PromptStart` also calls `Records::on_prompt`.
    - `Program(Query)`: returns `Some(QUERY_REPLY)`. This is the only path that writes anything back.
    - `Program(r)`: calls `Records::apply(r, seq)`.
    - `Progress`: calls `apply_progress94`.
    - `Notice`: pushes onto a queue capped at `MAX_SESSION_NOTICES = 8`, dropping the oldest.
    - `Reset`: calls `Records::reset`.
  - `settle()` runs once per chunk. It bumps `gen` when `view()` changes, and once when `cwd` changes. It also re-applies `on_exit` after exit, so a live report still in flight when the child exits ends immediately.
  - `on_exit()` sets the exited flag, drops the live records and settles.
  - `drop_live()` does the same as `on_exit()` but does not set the exited flag.
- **`OscTracking`** is the Unix `Scan`: an `OscScanner`, plus `Arc<Mutex<Tracked>>`, plus a clone of the writer `Sender`. The reply goes onto the writer channel, behind any replies the Term already queued for the bytes before the query.
- **`session/unix.rs`.**
  - `Session` has a new `tracked` field.
  - `shell_state`, `cwd`, `program`, `take_notices`, `report_gen` and `drop_live_records` are now real; `program` returns the view cached at the last settle. The doc for `shell_state` is updated.
  - Child exit triggers `on_exit` in two places: on parser EOF (`ended`), and in `exited()` when it first sees the exit, which covers a PTY kept open by background jobs.
  - Lock order is term → tracked and exit → tracked; nothing takes tracked first.
  - A frozen or adopted session gets a fresh `Tracked`: no records, no cwd, no notices, gen 0.

## Tests

All green with `cargo test -p twenty2nd-term session` (lib: 20 passed).

- **Brief tests, real PTY with `/bin/sh` and `printf` children, in `unix.rs`:**
  - `unix_shell_state_tracks_osc7_and_133` uses `133;A;aid=22nd`, as S3 emits.
  - `program_report_reaches_view`.
  - `only_the_feature_reply_is_written_back`: the child runs `stty raw -echo min 0 time 20`, sends the query (ST-terminated) and a report whose `msg` is base64 of `ESC[6n`, then reads with `dd` until 2 s of quiet. The bytes it read equal `QUERY_REPLY` exactly, and `program()` is `None`.
  - `prompt_start_drops_working_keeps_done`.
  - `exit_drops_blocked`.
  - `notice_queue_caps_at_8`: 10 OSC 9 plus one 777, and the last 8 are kept.
  - `marks_split_across_chunks_apply_in_order`: writes separated by sleeps split the OSCs mid-sequence.
  - `report_gen_bumps_only_on_change`.
- **Extra tests:**
  - `exit_keeps_done`.
  - `drop_live_records_is_exit_semantics`.
  - `adopted_session_starts_with_empty_records`: freeze, then adopt.
  - In `mod.rs`, without a PTY: `events_apply_after_the_bytes_before_them` (checks the cursor column at each event across 3 chunks, including RIS), `feature_query_queues_only_the_fixed_reply` (two queries give exactly two `QUERY_REPLY`s on the writer channel, and nothing for the report) and `tracked_gen_counts_changes_only`.
- **Red first:** with a no-op scan, 10 of the 11 PTY tests failed.
- **Main Gate, after merging gpui-port:**
  - fmt passed.
  - All three clippy runs passed with `-D warnings`, including Windows msvc all-targets.
  - `cargo test --workspace --no-fail-fast`: 85 result lines, 2026 passed, 1 failed. The failure was `daemon --test daemon park_and_jump_answer_unsupported_until_implemented` ("parked before parking is implemented"). That is a shared-target artefact: R4's parking `22nd-daemon` binary had been built into the shared target. After the touch from the rules and a rerun, `-p twenty2nd-daemon` was fully green (31/31 in `tests/daemon.rs`).
  - `-p twenty2nd-proto` passed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone` passed.
  - `git diff gpui-port -- crates/app crates/ui` is empty.
- The app-gpui gate was not run: app-gpui is not touched and no core API changed.

## Deviations

- `port.rs` was edited, which the brief allows when the callback signature changes. The Windows port does not track records; its stubs stay as they are, which matches the brief's "on Unix" scope.
- `report_gen` is checked once per chunk, not once per event. A change that is undone within the same chunk does not bump it, which I think is the right behaviour for a poller.
- `program()` returns the view cached at the last chunk end. `cwd()` and `shell_state()` are live, so a reader can see a new cwd slightly before `report_gen` bumps.
- The extra tests listed above are additions.

## Concerns

- **Reply flood:** every `7501;?` queues one 82-byte reply on the unbounded writer channel. A child that floods queries and never reads its input grows that queue. This is the same exposure as alacritty's own DSR and DA replies, which use the same channel, and it is not new to this task. A fix would need writer-side accounting, for example a pending-reply counter. Flagging it for Review Focus 5.
- **Synchronized updates (CSI ?2026):** while one is open, vte buffers the bytes, so "the Term parsed up to the offset" holds for the bytes but the grid is not updated yet. This only matters for P3's cursor line when a prompt mark arrives inside a sync update.
- **Takeover:** cwd and shell state are not handed over either. After a takeover they stay empty until the next prompt sends OSC 7 or 133, as the plan says ("rebuilt after a takeover").
- `ended()` also runs when `freeze` stops the reader. That is harmless, because `freeze` consumes the session and the adopter starts with a fresh `Tracked`.

## Owner hand checks

- In a gpui build with S7/S8 merged, using the owner's zsh with marks on (S3):
  - `cd` updates the pane cwd.
  - `printf '\e]7501;state=working:progress=40\a'` shows working, and the next prompt clears it.
  - `printf '\e]9;hello\a'` raises a notice.
  - `printf '\ec'` clears the records.
  - `printf '\e]7501;?\a'` in `cat -v` shows exactly the feature reply.

## Fix round 1

Commit `a3d3b6e` on `rx-s6`: `term: bound self-generated replies; OSC 7 host via gethostname, OSC 9;9 cwd on Windows only`.

1. **Important: the reply queue is now bounded.**
   - New `WriterMsg::Reply(Reply)` and `ReplyQueue { input, pending: Arc<AtomicUsize> }` in `session/mod.rs`.
   - `ReplyQueue::send` drops a reply when `pending + len > MAX_PENDING_REPLY_BYTES` (64 KiB). Otherwise it adds `len` to `pending` and sends.
   - `Reply` subtracts its length in `Drop`. A reply therefore stays counted until the writer has written it (the message drops at the end of the loop iteration), or until the writer's queue is dropped, or when a send fails.
   - Both alacritty's replies (the `EventProxy`: DSR, DA, colour) and the 7501 feature reply (`OscTracking`) go through the same queue, shared via `Parts::replies` (`cfg(unix)`).
   - `Session::write` still sends `WriterMsg::Bytes`, which is never counted or dropped.
   - Both write loops (Unix and port) now use `msg.bytes()`.
   - Test `replies_are_bounded_while_the_writer_is_stuck` feeds 100k `7501;?` and 100k `ESC[6n` into a writer channel that nothing drains:
     - the feature replies stay ≤ cap / 82;
     - the DSR reply bytes stay ≤ cap;
     - once the queued replies are dropped, the queue accepts new replies again.
2. **Minor: the `drop_live` doc.** The fn doc now says the call is not sticky: a live report still in flight from the ended program brings its record back. S7 should call it after a quiet moment, or accept that.
3. **Minor: `report_gen` test race.** The script now starts with `read -r x`. The test asserts gen 0 before it writes the first newline.
4. **Minor: reply test timing.** It now uses `stty … time 50`, i.e. 5 s of quiet.
5. **Minor: event buffer.** After each chunk, `events` is shrunk to a capacity of 1024 if it grew past that.
6. **Minor: `osc.rs`.**
   - OSC 7 hosts are now also accepted when they equal `gethostname(3)` (read once, Unix). The comparison ignores ASCII case and a `.local` suffix on either side, through the new helper `same_host`. The `COMPUTERNAME` / `HOSTNAME` variables go through the same comparison.
   - OSC 9;9 becomes a cwd only when `cfg!(windows)`. On Unix it falls through to the existing "all-digit first field" rule and gives nothing, so it is neither a cwd nor a notice.
   - Tests updated:
     - `osc9_9_quoted_and_unquoted`, the fuzz valid list and `osc9_text_is_notice` now expect a cwd on Windows only.
     - `shell.rs` `unc_cwd_uses_osc_9_9_…` checks the scanner result only on Windows. The pwsh script itself is unchanged and still checked everywhere.
   - New test `osc7_host_is_the_machine_hostname`.
7. **Optional `memchr` fast path: not done.** The scanner state machine is S2's code, and I did not want to restructure it in a fix round.

### Gate

- fmt passed.
- All three clippy runs passed with `-D warnings`, including Windows msvc all-targets.
- `cargo test --workspace --no-fail-fast`: 85 result lines, 2005 passed, 0 failed.
  - Round 0 reported 2026. The extra 14 came from a core test binary another worktree had built in the shared target (693 tests then, against this tree's 679, recounted after a touch). The other 7 were the daemon `tests/daemon.rs` binary, which failed partway through in round 0 and so did not count all its passes.
- `-p twenty2nd-term`: lib 157 passed, `session.rs` 23, `handoff.rs` 18, `contract.rs` 5, `api_parity` 1.
- Light scheme: 423 passed.
- check-standalone passed.
- `git diff gpui-port -- crates/app crates/ui` is empty.
