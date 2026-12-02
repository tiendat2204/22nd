# Task 2 report: PTY session and screen snapshot (`twenty2nd-term`)

Status: DONE_WITH_CONCERNS (one test assertion adjusted, see Concerns 1)
Commit: `dab7e5e feat(term): PTY session with alacritty_terminal screen snapshot` on `m0-terminal` (not pushed)

## Implemented

- `crates/term/src/screen.rs`
  - `Size`, `Rgb`, `Cell`, `Screen` exactly per Interfaces. `Screen.cursor` is `(col, row)` in viewport coordinates (documented on the field).
  - `pub mod palette`: `DEFAULT_FG #fafafa`, `DEFAULT_BG #09090b`, `ANSI[16]` (zinc/tailwind-400-ish set, readable on `#09090b`; black is `#3f3f46` so it stays visible), `indexed(u8)` for xterm 256 colours (cube + greys).
  - `snapshot(&Term)` copies the visible viewport honouring `display_offset`, resolves Named/Indexed/Spec colours (respecting OSC 4/10/11 overrides in `term.colors()`), maps flags (bold, italic, any underline, inverse, WIDE_CHAR, WIDE_CHAR_SPACER), and reads `SHOW_CURSOR`, `APP_CURSOR`, `ALT_SCREEN` from `TermMode`. `cursor_visible` is false when the cursor is scrolled out of view.
- `crates/term/src/session.rs`
  - `CommandSpec` + `CommandSpec::login_shell()` (`$SHELL`, fallback `/bin/zsh`, arg `-l`).
  - `Session::spawn`: portable-pty `openpty`, sets `TERM=xterm-256color`, `COLORTERM=truecolor`, `LANG` inherited (fallback `en_US.UTF-8`), then user env; drops the slave so EOF is seen on exit. A reader thread (`22nd-pty-reader`) reads 64 KiB chunks, feeds `vte::ansi::Processor` into `Term<EventProxy>` behind `Arc<Mutex<_>>`, then calls the wakeup callback (also once more on EOF).
  - `EventProxy` buffers `PtyWrite` and `ColorRequest` replies; the reader thread writes them to the PTY after releasing the `Term` lock (the lock is never held across a PTY write).
  - `write`, `resize` (Term grid + PTY/SIGWINCH), `screen`, `scroll` (`Scroll::Delta`, positive = older), `exited` (cached `try_wait`), `set_wakeup`.
  - `Drop`: if the child is still running, kill + reap on a detached `22nd-pty-reaper` thread (portable-pty's `kill` sends SIGHUP and may block about 200 ms before SIGKILL), so dropping never blocks the UI.
  - Mutex poisoning is ignored (`into_inner`) so a reader panic cannot crash the UI.
- `crates/term/src/lib.rs`: re-exports `palette, Cell, Rgb, Screen, Size, CommandSpec, Session`.
- `crates/term/tests/session.rs`: the 9 tests, with `wait_for(&s, pred, 3s)` polling `screen()`.

alacritty_terminal 0.26 API used (checked in `~/.cargo/registry/src`): `Term::new(Config, &impl Dimensions, listener)`, `Term::resize(impl Dimensions)`, `Term::scroll_display(Scroll)`, `Term::grid()`, `Term::mode()`, `Term::colors()`, `event::{Event, EventListener}`, `vte::ansi::Processor::advance(&mut term, bytes)`.

## TDD evidence

RED: `cargo test -p twenty2nd-term`
```
error[E0432]: unresolved imports `twenty2nd_term::palette`, `twenty2nd_term::CommandSpec`, `twenty2nd_term::Rgb`, `twenty2nd_term::Screen`, `twenty2nd_term::Session`, `twenty2nd_term::Size`
 --> crates/term/tests/session.rs:3:22
```

First GREEN attempt: 8 passed, 1 failed (`alt_screen_round_trip`, first wait timed out). Debug probe showed that in the alt screen row 0 is `"    ALT"` with cursor `(7, 0)`: `?1049h` saves the cursor but does not home it (correct xterm behaviour), so `ALT` starts at column 4. The assertion was changed to `row_text(scr, 0).trim_start().starts_with("ALT")`. The emulator was not changed.

GREEN: `cargo test -p twenty2nd-term` gives `test result: ok. 9 passed; 0 failed`.

## Three runs (`cargo test -p twenty2nd-term`)

- Run 1: `ok. 9 passed; 0 failed ... finished in 1.04s`
- Run 2: `ok. 9 passed; 0 failed ... finished in 1.02s`
- Run 3: `ok. 9 passed; 0 failed ... finished in 1.03s`

`cargo fmt`: applied. `cargo clippy --workspace --all-targets -- -D warnings`: clean. The only warning is the pre-existing Task 1 manifest note "unused dependency `twenty2nd-term`" in `crates/app`, which Task 4 resolves. After the runs, no leftover `sleep 5` processes.

## Files changed

- `crates/term/src/lib.rs` (modified)
- `crates/term/src/screen.rs` (new)
- `crates/term/src/session.rs` (new)
- `crates/term/tests/session.rs` (new)

## Self-review

- Interfaces match the brief exactly. The extra public items are `palette` (needed for "equals palette red" and for Task 4) and the derives.
- Spawn commands in the tests are verbatim from the brief. `resize_changes_size` follows ruling R2: no login shell; the size is asserted right after the resize, then the test waits for `30 100`.
- No credentials or env values are logged. The library prints nothing.
- The `flood_does_not_block` result holds because the reader releases the lock between 64 KiB chunks. `screen()` copies only about 2k cells.

## Concerns

1. **Test deviation:** in `alt_screen_round_trip`, the brief's "row 0 starting `ALT`" is not achievable with a correct emulator, because `?1049h` does not home the cursor. I relaxed it to `trim_start()`, with a comment in the test. The controller may want to update the plan text.
2. `ColorRequest` replies (OSC 10/11/4 queries) use the default palette, not OSC overrides, because the reply is built while the `Term` lock is held. This is minor.
3. `TextAreaSizeRequest` (CSI 14 t) is not answered because pixel cell size is unknown here. Task 4 could add it.
4. Synchronized updates (`?2026`): the `Processor` sync timeout is only checked when the next read arrives. A program that opens a sync block and then stalls would freeze the display until its next output. Alacritty's own event loop polls this timeout, which this crate does not. Probably fine for M0. Worth revisiting if Claude Code output appears to stall.
5. `Session::write` is a blocking write on the caller's thread. If the child stops reading stdin and a large paste fills the PTY input buffer, the UI thread would block. This is acceptable for M0. The daemon (M1) may want a writer thread.

---

# Fix round 1

Commit: `557749e fix(term): non-blocking writes, sync-update timeout, 2-col min, combining marks` on `m0-terminal` (not pushed). Files: `crates/term/src/session.rs`, `crates/term/src/screen.rs`, `crates/term/tests/session.rs`.

## Fixes

- **F1, non-blocking writes.** A single `22nd-pty-writer` thread owns the PTY writer and drains an unbounded `mpsc::channel<Vec<u8>>`. `Session::write` and the `EventProxy` replies (PtyWrite / ColorRequest) both enqueue on that channel. One channel means bytes reach the PTY in the order they were queued. `write()` never touches the PTY; it returns `Err("pty writer closed")` only after the writer thread has exited because a write failed. The `Term` lock is never held across a PTY write, and the old shared writer mutex is gone.
- **F2, synchronized-update timeout.** Reading is now split in two. `22nd-pty-reader` does blocking reads into a bounded `sync_channel` of 4 chunks. `22nd-pty-parser` waits for the next chunk with `recv_timeout(deadline - now)` while `parser.sync_timeout().sync_timeout()` is `Some`, and with plain `recv()` otherwise. It calls `Processor::stop_sync` on timeout, and also as soon as the deadline has already passed. The second check keeps continuous output from holding a sync block open forever. On EOF it calls `stop_sync` if a sync block is pending, then notifies. The wakeup callback runs after every chunk, after every timeout, and at EOF. vte's SYNC_UPDATE_TIMEOUT is 150 ms.
- **F3, minimum grid.** `normalize(Size)` clamps to at least 2 cols x 1 row. `spawn` and `resize` normalize once and pass the same size to both `openpty`/`MasterPty::resize` and `Term::new`/`Term::resize`. Before the fix, the reader panicked at `alacritty_terminal grid/mod.rs:439`.
- **F4, combining marks.** `Cell` gains `pub zerowidth: Vec<char>`, filled from `cell.zerowidth()` and empty otherwise. Because of the `Vec`, `Cell` is now `Clone` but no longer `Copy`.

## Covering tests (new)

`write_does_not_block_when_child_not_reading`, `sync_update_times_out`, `sync_update_flushed_at_exit`, `one_column_is_clamped`, `combining_marks_kept`.

**Deviation in the F1 test:** the spawn is `stty raw -echo; echo ready; sleep 5`, and the test waits for `ready` before writing 1 MiB, instead of using plain `sleep 5`. With plain `sleep 5`, the test passed against the old blocking code: in canonical mode macOS discards input past the line limit rather than blocking, so the test could never go RED. In raw mode the input queue fills, and the old code blocked for 5 s, until the child died.

## RED (before the implementation)

`cargo test -p twenty2nd-term`: compile failure first, `error[E0609]: no field 'zerowidth' on type 'twenty2nd_term::Cell'`. I then temporarily stubbed that one assertion to get behavioural RED:
```
test one_column_is_clamped ... FAILED
test sync_update_times_out ... FAILED
test sync_update_flushed_at_exit ... FAILED
thread '22nd-pty-reader' panicked at .../alacritty_terminal-0.26.0/src/grid/mod.rs:439:30:
test result: FAILED. 11 passed; 3 failed
```
With the raw-mode test, `cargo test -p twenty2nd-term write_does`:
```
test write_does_not_block_when_child_not_reading ... FAILED
panicked at crates/term/tests/session.rs:163:20   (write() blocked ~5 s, then errored when the child died)
test result: FAILED. 0 passed; 1 failed; ... finished in 5.02s
```

## GREEN: three runs of `cargo test -p twenty2nd-term`

- Run 1: `ok. 14 passed; 0 failed ... finished in 1.08s`
- Run 2: `ok. 14 passed; 0 failed ... finished in 1.15s`
- Run 3: `ok. 14 passed; 0 failed ... finished in 1.08s`

`cargo fmt`: applied. `cargo clippy --workspace --all-targets -- -D warnings`: clean. The only remaining warning is the pre-existing Task 1 manifest note about the unused `twenty2nd-term` dependency in `crates/app`.

## Remaining concerns

- The write queue is unbounded. A child that never reads stdin while the user keeps pasting grows memory until the session is dropped; dropping kills the child, the writer thread's write errors, and the thread exits. That is acceptable for M0.
- Earlier concerns 2 and 3 (colour-query replies use the default palette; no CSI 14 t reply) are unchanged. Concerns 4 and 5 are resolved by F2 and F1.

## Fix round 1 amendment: F1 test

The test is now verbatim per the coordinator: it spawns `/bin/sh -c "stty raw -echo; printf READY; sleep 5"`, waits for `READY` on row 0, writes 1 MiB, and asserts that `write()` returns in under 50 ms. Committed in a separate commit (see the git log entry after `557749e`).

RED confirmed against the old blocking write. The command was `cargo test -p twenty2nd-term write_does`, run with `session.rs` and `screen.rs` restored from `dab7e5e` and the `zerowidth` assertion stubbed so the old code compiles:
```
test write_does_not_block_when_child_not_reading ... FAILED
panicked at crates/term/tests/session.rs:163:20   (write blocked until the child died, then errored)
test result: FAILED. 0 passed; 1 failed; ... finished in 5.04s
```
GREEN with the fix, `cargo test -p twenty2nd-term`, three runs: 14 passed / 0 failed each time (1.10s, 1.07s, 1.16s). `cargo fmt --check` is ok and clippy with `-D warnings` is clean.
