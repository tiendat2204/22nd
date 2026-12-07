# Task GE8 report: handoff 4 (engine-tagged state); still serves and takes v3

**Status:** written and cross-checked on Windows. **NOT verified** until the Mac run below: the daemon and
its tests are Unix-only and Ghostty is macOS-only.
Branch `rx-ge8` (worktree `D:/bai tap/22nd-rx-ge8`), base `2f529ac`. Commit `1a0e8a6`
`daemon: handoff 4 (engine-tagged state); still serves and takes v3`. Not pushed.
`PROTOCOL_VERSION` is still 7. `HANDOFF_VERSION` is now 4.

## What I did
- **`proto/src/msg.rs`**: `HANDOFF_VERSION = 4`, plus the history line
  `4: frozen state is the engine-tagged envelope (state v2); a v4 daemon also serves and takes v3`.
- **`proto/tests/proto.rs`**: the asserts at 580 and 734 now expect 4.
  - `protocol_is_7_handoff_is_3` is renamed `protocol_is_7_handoff_is_4`, and its doc comment is updated.
  - The `Begin` golden bytes keep the literal `handoff_version: 3`, because the layout did not change.
- **`daemon/src/hook.rs:19`**: the comment now says no `HANDOFF_VERSION` carries the hook token, 4 included.
- **`daemon/src/handoff.rs`**:
  - New constants and helpers:
    - `pub const ACCEPTED_HANDOFF: [u32; 2] = [3, 4]`, with a compile-time assert that its last entry is `HANDOFF_VERSION`.
    - `ENVELOPE_HANDOFF = 4`.
    - `REFUSED_VERSION = "handoff version "`.
    - `pub const ADVERTISE_ENV = "TWENTY2ND_ADVERTISE_HANDOFF"`. It is read only when `cfg!(debug_assertions)`, the same as `TWENTY2ND_ADVERTISE_PROTOCOL`.
    - `spoken()` returns the versions this daemon speaks: `[3, 4]`, or `[3]` when the env var is `3`. Values outside `ACCEPTED_HANDOFF` are ignored.
  - **`serve_takeover`**:
    - It refuses any version it does not speak. The text is `handoff version N is not supported (this daemon speaks 3 and 4)`. With the env var at 3 it is exactly the v3 text, `... (this daemon speaks 3)`. I checked that string against `main` and the `v0.1.0` tag; both speak handoff 3 with this text.
    - `hand_over` takes the version and `Begin.handoff_version` echoes it.
    - `state_for_peer`: under 4 the frozen envelope goes out as it is. Under 3 the session gets `legacy_v1(&f.state)`.
    - Under 3, a session on any engine other than alacritty is logged (`... cannot carry; handing over a blank screen`) and goes out as empty bytes.
  - **Too-large fallback** (`blank_for_peer`):
    - Under 4 it sends `blank_state(engine_of(state))`, an envelope with the engine tag and no bytes, so the adopter keeps the engine.
    - Under 3 it sends empty bytes.
  - **`take_over`**:
    - Split into `open(paths, build, version) -> Opening { Nobody | Refused(reason) | Begun{..} }`.
    - It asks for the newest version it speaks (4). If the answer is `Refused` with a reason starting `"handoff version "`, it logs, reconnects once and asks for 3 (D5). This is safe because the old daemon refuses a version before it freezes anything.
    - A `Begin` that echoes a version other than the one asked for is an error.
  - **Test-only v3 behaviour on the take side**:
    - With the env var at 3, the daemon asks for 3 only.
    - Any state that is not a v1 payload is logged as `screen of id=N not restored: a handoff 3 daemon reads only version 1 states` and adopted blank, the way a real v3 daemon would fail to import it.
    - This makes `v3_new_daemon_takes_over_from_v4` actually prove that the v4 side unwrapped the state. Without it, the v3 stand-in's `import` would also accept an envelope.
  - **New log line** in `receive_sessions`: `takeover: received id=N engine=<tag>`, so the tests can see the engine of each adopted session.
    - It is in my own file, not GE9's `registry.rs`.
    - It deliberately does not contain `adopt id=`, which `slow_adopter_never_shares_ptys` greps for.
  - Unit tests in the module (Unix only): `envelope_helper_matches_the_term_crate`, `speaks_3_and_4_unless_told_to_stand_in_for_3`, `refusal_text_is_the_previous_releases`, `v3_peer_gets_version_1_states`, `v4_peer_gets_the_envelope`, `too_large_fallback_keeps_the_engine_under_4`.
- **`daemon/tests/handoff.rs`**:
  - New helpers:
    - Constants `ADVERTISE_HANDOFF_ENV` and `ENGINE_ENV`. `Home::cmd` removes `TWENTY2ND_ADVERTISE_HANDOFF`.
    - `Home::takeover_with(env)` and `take_over_with`.
    - `pid_echo` (answers `<line> from <its pid>`, which proves the same child is still behind the PTY), `echo_session`, `received_engine` (reads the log) and `assert_kept`.
  - `takeover_refused_on_unknown_version` now sends `HANDOFF_VERSION + 1` (= 5) and checks the reason starts with `handoff version 5 `.
  - **`takeover_from_v3_daemon_keeps_screens`** (Review Focus 1):
    - Old daemon: `TWENTY2ND_ADVERTISE_HANDOFF=3` and `TWENTY2ND_ENGINE=alacritty`. The new daemon is a normal `--takeover`.
    - Checks: the log has the v3 refusal text and no `not restored`; the session is received on alacritty; the marker is on screen before anything is typed; the same child pid answers.
  - **`v3_new_daemon_takes_over_from_v4`**: the reverse direction. Same checks, with the alacritty screen kept.
  - **`#[cfg(target_os = "macos")] mod ghostty`**: each test returns early (with a message on stderr) unless `EngineKind::Ghostty.available()`.
    - `mixed_engine_sessions_survive_takeover` uses three daemons. The first runs alacritty and spawns A. The second (`TWENTY2ND_ENGINE=ghostty`) takes over and spawns B. The third (`TWENTY2ND_ENGINE=alacritty`) takes over. A must be received on alacritty and B on ghostty; both screens and children are kept.
    - `ghostty_session_to_v3_daemon_comes_back_blank_and_alive`: the old daemon runs ghostty and the new one has `ADVERTISE=3`. The session is received on alacritty with no `not restored`; the marker is gone; the same child answers.

## Deviations and decisions
- **The daemon has no `ghostty` cargo feature yet** (GE11 adds it to `crates/daemon/Cargo.toml`, which is not my file). So the Ghostty daemon tests are gated at compile time by `cfg(target_os = "macos")` and at run time by `EngineKind::Ghostty.available()`. In a build without the feature they pass as skips.
- **The Ghostty daemon tests depend on GE9.** They choose the engine of new sessions with `TWENTY2ND_ENGINE`, which GE9 implements; this branch does not have it yet. Before GE9 merges, `mixed_engine_sessions_survive_takeover` fails at the `received_engine(b) == ghostty` assert, and `ghostty_session_to_v3_...` sees an alacritty session. Run them after GE8 and GE9 are both merged.
- **Gate line 3** (`TWENTY2ND_ENGINE=ghostty` on the whole daemon suite): the two v3 tests set `TWENTY2ND_ENGINE=alacritty` explicitly on the daemon that spawns, because a v3 release runs alacritty only. Without that, under line 3 a ghostty session would correctly come back blank and the marker assert would fail.
- **Refusal text with both versions**: `(this daemon speaks 3 and 4)`. The `"handoff version "` prefix is unchanged, so a future v5 daemon can use the same fallback.

## Commands run here (Windows) and results
- `cargo test -p twenty2nd-proto` (target dir `D:/bai tap/22nd-targets/ge8`):
  - Before the bump (red): `protocol_is_7_handoff_is_4` and `wire_layout_is_pinned` FAILED (2 failed, 13 passed).
  - After the bump: lib 22 passed; `tests/proto.rs` 15 passed, 0 failed.
- Step 2's red run of `cargo test -p twenty2nd-daemon --test handoff` cannot run here (Unix only).
- `cargo fmt --all -- --check`: OK.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-daemon -p twenty2nd-proto -p twenty2nd-term --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
  - I checked that this run really type-checks the daemon tests: a deliberate type error appended under `cfg(target_os = "macos")` in `tests/handoff.rs` was reported. I then reverted it.
- `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon -p twenty2nd-proto --features twenty2nd-term/ghostty --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge8" cargo clippy --workspace --all-targets -- -D warnings` (host): clean.

## Run on the Mac (owed)
Nothing below has run.
- New or changed daemon tests (default features):
  - `cargo test -p twenty2nd-daemon --test handoff`, in full. It covers `takeover_from_v3_daemon_keeps_screens`, `v3_new_daemon_takes_over_from_v4`, the changed `takeover_refused_on_unknown_version`, and `upgrade_across_protocol_versions_keeps_sessions`, which must still be green.
  - The other handoff tests now run at handoff 4.
  - `cargo test -p twenty2nd-daemon --lib handoff::tests`: the 6 new unit tests.
- Ghostty daemon tests, after GE9 is merged:
  - `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-daemon --features twenty2nd-term/ghostty --test handoff ghostty::`
  - This runs `mixed_engine_sessions_survive_takeover` and `ghostty_session_to_v3_daemon_comes_back_blank_and_alive`. They must report as passed, not skipped (check the stderr "skipped" line is absent).
- Main Gate (dispatch rules, default features).
- Ghostty Gate lines 1–2 (and line 3 once GE9 is in):
  `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
  `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`
- Optional hand check against the real previous release: start a `v0.1.0` `22nd-daemon`, open a session, then run this build's `22nd-daemon --takeover`. Expected log: `refused handoff 4 (...speaks 3); asking for 3`; the session keeps its screen and child.

## Risks not verified
- None of the daemon code has run: the retry, the v3 serve path, the envelope-tagged blank and the new log line are type-checked only.
- `received_engine` relies on daemon stderr landing in `daemon.log` (`redirect_stderr`, appending). All daemons in a test share that file, so the helper takes the *last* line for the id.
- The too-large fallback under 4 (a blank envelope that keeps a Ghostty engine) is unit-tested only. No integration test builds a state larger than `MAX_FRAME`.
- No FFI was touched in this task.
