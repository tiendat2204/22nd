# Task X1b report: bare OSC 9;4;4 keeps the previous percentage (G02)

Worktree `D:/bai tap/22nd-rx-x1b`, branch `rx-x1b`, base `95ced4c` (gpui-port). One commit: `c300d61`
(`term: bare OSC 9;4;4 keeps the last percentage (X1b)`). Only `crates/term/src/osc.rs` changed. `program.rs`, the
`Progress94` type and proto are untouched.

## What changed and why

- `OscScanner` has a new private field, `last_pr: u8`. It holds the last 9;4 percentage the scanner emitted, or 0.
- `finish` updates it after each progress event:
  - `Set(p)`, `Paused(p)` and `Error(Some(p))` store `p` (already clamped).
  - `Remove` (`9;4;0`) sets it to 0.
  - `Error(None)` and `Indeterminate` leave it as it is.
- The RIS arm clears it. That arm also covers RIS that aborts an OSC (normal or overflowed).
- `last_pr` is passed down through `parse_payload` → `parse_osc9` → `parse_progress94`. A `9;4;4` whose pr is
  missing or not a number now gives `Paused(last_pr)` instead of `Paused(0)`. This matches how a missing pr was
  already handled. An explicit `9;4;4;N` is unchanged. A bare `9;4;1` is still `Set(0)`.
- `feed` (Windows port, shell marks only) gives the same output as before.

## Tests (`osc.rs`)

The red run had the tests in place and the old code: 3 failed, and `osc9_4_states_and_clamp` passed. All pass after
the change.
- `osc9_4_bare_pause_keeps_last_pr` replaces `osc9_4_pause_without_pr_is_paused_0`, flipped to the new behaviour. It
  covers:
  - Set → bare pause;
  - no history → `Paused(0)`;
  - an empty or non-numeric pr;
  - Paused and Error as the source;
  - Error(None) and Indeterminate keep the value;
  - an explicit `9;4;4;0`;
  - a bare Set;
  - clamping.
- `osc9_4_remove_and_ris_clear_last_pr` covers `9;4;0`, RIS in ground, RIS that aborts an OSC, and remembering again
  after a clear.
- `osc9_4_last_pr_survives_chunk_splits` covers every chunk size from 1 to len, plus a pr split across chunks.

## Gate

- `cargo fmt --all -- --check`: ok
- `cargo clippy -p twenty2nd-term --all-targets -- -D warnings`: ok
- `cargo test -p twenty2nd-term`:
  - `test result: ok. 160 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out` (lib)
  - `test result: ok. 1 passed; ...` (api_parity)
  - `test result: ok. 0 passed; ...` (contract, handoff, session, doc-tests)
  - `test result: ok. 6 passed; ...` (windows_session)

No flakes.

## Left over

- app-gpui does not use the scanner's private API. The public API did not change, so no macOS gate is needed for this
  task.
- The work was paused once by the owner and then resumed. The test literals had to be fixed once, because of a shell
  escaping slip while writing them. This did not affect the result.
