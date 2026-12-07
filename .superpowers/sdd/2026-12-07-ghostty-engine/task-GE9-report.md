# Task GE9 report: A/B engine selection per new session

**Status:** WRITTEN, CROSS-CHECKED, PARTLY VERIFIED. This was written on the Windows machine, per
`.superpowers/sdd/mac-from-windows.md`. The platform-neutral part (`parse_engine`, `engine_for_new_sessions`,
a spawned session's engine) ran on the host. Unix sessions, the daemon and every ghostty-cfg line were only
type-checked for `aarch64-apple-darwin`. The task stays unverified until the Mac run below passes.

**Branch:** `rx-ge9`, in worktree `D:/bai tap/22nd-rx-ge9`, based on `2f529ac` (gpui-port, with GE5 to GE7 merged).
**Commit:** `260fd03` `term: TWENTY2ND_ENGINE picks the engine of new sessions`. Not pushed or merged.

## What I did
- **`crates/term/src/lib.rs`**
  - `pub fn engine_for_new_sessions() -> EngineKind` (Shared name). It reads `TWENTY2ND_ENGINE` once per process (`OnceLock`).
  - It is built on the pure `fn parse_engine(var: Option<&str>, available: impl Fn(EngineKind) -> bool, default: EngineKind) -> EngineKind`:
    - The value is trimmed and matched case-insensitively against `alacritty` / `ghostty`.
    - An unset or blank value gives `default`.
    - An unknown value, or an engine that is not `available`, also gives `default`.
  - When a non-blank value did not pick the engine it names, one line goes to stderr: `22nd: engine {v} unavailable, using {default}`.
    - `{v}` is the trimmed value, `escape_debug`ged so a control character cannot forge log lines.
    - `{default}` is the env name (`alacritty`).
    - It is written with `let _ = writeln!(stderr)`, not `eprintln!`, so a closed stderr cannot panic a spawn. This is the same reason `daemon::server::log` gives.
  - `platform_engine()` returns `Alacritty`. GE11 flips it there.
- **`session/unix.rs`:** `Session::spawn` calls `spawn_on(cmd, size, crate::engine_for_new_sessions())`. Adopt paths are unchanged, so an adopted session takes its engine from the state and never consults the env.
- **`port.rs`:** a doc note only. `PortSession::start` (Windows) stays on alacritty and never asks.
- **`daemon/src/registry.rs`:** I extended the one existing spawn log line instead of adding a second one. It is now `spawn id={id} program={program} engine={session.engine().tag()}`.
- **`.github/workflows/ci.yml`:** the `ghostty` job gains Ghostty Gate line 3. It is the same `cargo test` line with `env: TWENTY2ND_ENGINE: ghostty`. The YAML parses (checked with PyYAML), but the job itself could not be run.

## Tests
- Host (Windows, default features), in `lib.rs`:
  - `engine_env_parsing` covers `None`, blank, `"ghostty"`, `"GHOSTTY\n"`, `" Alacritty "` (with default Ghostty), `"foo"` under both defaults, `"ghostty"` when unavailable, the platform default, and this build's real `available`. It failed against a stub that always returns the default, then passed.
  - `spawned_session_reports_engine`: a real spawn reports `engine_for_new_sessions()`. That is `/bin/sh` on Unix and `cmd.exe` on Windows. It is Alacritty on Windows or without the feature.
- `tests/api_parity.rs`: adds `fn() -> EngineKind = engine_for_new_sessions`.
- Ghostty cfg only, cross-checked: `session::unix::tests::ghostty_session_screen_history_and_export_work`. This is the controller's end-to-end test. A Ghostty session runs `seq 1 200` and then a red `END`, on an 80x24 screen. It checks:
  - **Screen:** rows `178` to `200` and `END`, with `END` in red (`ANSI[1]`).
  - **History:** `history_size`, `scrolled_rows` and `screen_counted` are all 177. `scroll(1000)` gives offset 177 with `1` on top. `search("42")` gives `[-136 0..2, -36 1..3]`. `scroll_to(-136)` moves into history.
  - **Export:** `freeze` gives a Ghostty envelope with no `state_error`. `adopt` gives Ghostty with no restore error. The screen is identical, history and count are still 177, search hits are the same, and `scroll_to` lands on the same offset. The child still answers input.

## Gate line 3: test construction that assumed alacritty
I read `tests/session.rs`, `tests/contract.rs`, `tests/api_parity.rs`, `tests/handoff.rs` (term), the term lib tests that spawn sessions, and every daemon test.
- Most are engine-neutral by construction.
- What assumed alacritty was mainly **an exact history cap**. Ghostty trims history in whole pages: spike section 2 says "a 5000-line limit kept 4813 lines", and GE6's report agrees.
- Fixes:
  - `term/tests/handoff.rs`:
    - `frozen_state_is_an_engine_tagged_envelope` expected `Alacritty`. It now expects the spawned session's engine, which must equal `engine_for_new_sessions()`, and checks that the adopter runs it again.
    - New helper `full_history(&Session)`: `scrollback_lines()` on alacritty, `* 4 / 5` on Ghostty. `local_readopt_keeps_history_the_wire_state_trimmed` and `rollback_copy_of_a_huge_linked_scrollback_is_bounded` used `>= scrollback_lines()` and now use it.
  - `term/tests/session.rs` `scrollback_keeps_five_thousand_lines`:
    - Both engines: `display_offset == history_size()`.
    - Alacritty: still exactly 5000.
    - Ghostty: `4000..=5000`.
  - `term/src/search.rs` `anchors_are_stable_once_scrollback_is_full`: "history is full" is now `scrolled_rows > history_size` on both engines. The exact `== scrollback_lines()` check is kept for alacritty only.
  - `term/src/session/unix.rs` `with_scrollback_64`: its child test process is pinned to `TWENTY2ND_ENGINE=alacritty`. Its three tests need exactly 64 rows of history, and one needs alacritty's uncounted resize on the alternate screen (the scroll epoch).
  - `daemon/tests/client.rs` `mirror_follows_the_scrolled_count_while_the_cells_stay` and `daemon/tests/search.rs` `a_screen_update_carries_a_scrolled_count_that_moved_alone`: the daemon they start is pinned to `TWENTY2ND_ENGINE=alacritty`. Both need a history trimmed to exactly 100 rows (`display_offset == 100`, and cells that never change). They test the protocol's count, not the engine. GE6's `rows_scrolled_counts_past_full_history` covers Ghostty's count past a full history.
- Not touched (GE8 owns it): `daemon/tests/handoff.rs`. Reading it, I saw no alacritty assumption: it freezes real sessions and forwards their state as is.
- `daemon/tests/bundle_upgrade.rs` `launchd_env_shell_is_utf8_login` (ignored, needs bundles) uses `env_clear`, so its daemon runs the platform default even under line 3. That is correct for a launchd-like environment, and it is left alone.
- No engine bugs were found by reading. Anything line 3 shows on the Mac belongs to the owning GE task (GE5 render, GE6 history, GE7 state).

## Deviations
- **Spawn log format:** the brief says `spawn: id={id} engine={tag}`. I appended `engine={tag}` to the existing `spawn id={id} program={program}` line instead. `scripts/measure-rss.sh` and `crates/app-gpui/scripts/probe-lib.sh` count spawns with `grep 'spawn id='`, and one line per spawn keeps that count right. The tag has spaces (`alacritty_terminal 0.26.0`), which nothing parses.
- I edited tests outside the brief's file list: `term/tests/{handoff,session,api_parity}.rs`, `term/src/search.rs` tests, and `daemon/tests/{client,search}.rs`. This is the "fix test construction" step.
- The Ghostty tolerances (`4000..=5000`, and `4/5` of the limit) are estimates from the spike's 4813/5000 at about 100 columns. Narrower columns mean more rows per page, so coarser trimming. If the Mac shows Ghostty keeping fewer rows, widen the band. Do not change the alacritty checks.

## Commands run here (all pass)
- `cargo fmt --all -- --check`: clean.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge9" cargo clippy --workspace --all-targets -- -D warnings`: clean. The host is `x86_64-pc-windows-msvc`, so this is also the Windows clippy line.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/ge9" cargo test -p twenty2nd-term`: lib **189 passed, 1 ignored, 0 failed**, including `engine_env_parsing` and `spawned_session_reports_engine`. api_parity 1, contract 6. `session.rs` and `handoff.rs` are Unix-only and not built here.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term -p twenty2nd-daemon --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
- `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix" CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" cargo clippy -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets --target aarch64-apple-darwin -- -D warnings`: clean.
  - Sanity check: a type error put into the new ghostty test was reported, then reverted.

## Run on the Mac (owed)
Use `P=${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`.
1. Main Gate (dispatch rules), default features. The Unix tests changed here must stay green on alacritty:
   - `session::unix::tests::prompt::{marks_trimmed_with_scrollback, alt_screen_resize_with_full_scrollback_clears_marks, alt_screen_without_resize_keeps_marks}` (now pinned).
   - `search::tests::anchors_are_stable_once_scrollback_is_full`.
   - `tests/session.rs::scrollback_keeps_five_thousand_lines`.
   - `tests/handoff.rs::{frozen_state_is_an_engine_tagged_envelope, local_readopt_keeps_history_the_wire_state_trimmed, rollback_copy_of_a_huge_linked_scrollback_is_bounded}`.
   - Daemon: `client.rs::mirror_follows_the_scrolled_count_while_the_cells_stay`, `search.rs::a_screen_update_carries_a_scrolled_count_that_moved_alone`.
   - `lib.rs::tests::spawned_session_reports_engine` on Unix.
2. Ghostty Gate line 1: `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
3. Ghostty Gate line 2: `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`. This line includes the new `session::unix::tests::ghostty_session_screen_history_and_export_work` (never run anywhere yet).
4. **Ghostty Gate line 3 (new):** `TWENTY2ND_ENGINE=ghostty GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`. These are the tests most likely to show engine differences:
   - `tests/session.rs`: `alt_screen_round_trip` (whether `?1049h` keeps the column), `sync_update_times_out` and `sync_update_flushed_at_exit` (the hold), `combining_marks_kept`, `cursor_position_reply` (replies; GE10 is in flight), `scrollback_keeps_five_thousand_lines` (the Ghostty band).
   - `tests/contract.rs`: `bell_and_title_events` (event order), `wrapped_flag_set_for_soft_wrap`.
   - `tests/handoff.rs`: every test (Ghostty export and import through freeze and adopt), in particular `local_readopt_keeps_history_the_wire_state_trimmed` (`back.history_size() == history` after a trimmed Ghostty export) and the two `full_history` floors.
   - Term lib `session::unix::tests::prompt::*` exact line numbers (resize reflow on the alternate screen), `only_the_feature_reply_is_written_back`, and the `search::tests` that spawn.
   - All daemon tests (the daemon binary is built with the feature and inherits the env).
   - Check that `lib.rs::tests::spawned_session_reports_engine` really sees `Ghostty` here.
5. By hand: `TWENTY2ND_ENGINE=foo` and `TWENTY2ND_ENGINE=ghostty` on a build without the feature. Each should print `22nd: engine foo unavailable, using alacritty` (or `ghostty`) exactly once in `daemon.log`, and each `spawn id=` line should name the engine tag.
6. The CI `ghostty` job (line 3 step) on the next push.

## Risks not verified
- None of the ghostty engine behaviour under line 3 has run. Failures there are GE5, GE6 or GE7 engine issues, or a Ghostty band that is too tight; triage them per test.
- The exact numbers in the end-to-end test (177 rows of history, the `42` hits at -136 and -36) assume `seq` lines are `\n`-terminated through the tty's `onlcr`, and that the count starts at 0 on a fresh Ghostty engine and equals the history after import (GE7's seed). Alacritty gives the same numbers.
- The engine is read once per process. A test binary that sets `TWENTY2ND_ENGINE` after a spawn has no effect, which is by design. Pinned children use a fresh process.
- If `GhosttyEngine::new` fails at spawn time, the spawn fails as before. There is no fallback to alacritty for new sessions, unlike adopt. The brief did not ask for one.
