# GE11 report: flip the macOS default; bundle and notices

Status: **written and cross-checked on Windows, NOT verified.** Nothing ghostty, bundle or macOS ran here. The
Mac run below is still owed.

- Owner decision: GE11 was done now, without the planned A/B. `TWENTY2ND_ENGINE=alacritty` stays the fallback.
- Branch: `rx-ge11`. Worktree: `D:/bai tap/22nd-rx-ge11`. Base: gpui-port `769ca4d`. Not pushed or merged.
- Commits:
  - `2249345 macOS: new sessions default to libghostty-vt; alacritty stays the fallback; notices bundled`.
  - `adc1d65 macOS: dev and RSS scripts build the ghostty daemon; upgrade test runs it; docs (fix round 1)`.
    See "Fix round 1" at the end. It supersedes the measure-rss and bundle-upgrade notes below.

## What changed

- **`crates/term/src/lib.rs`**
  - `platform_engine()` is now `default_engine(EngineKind::available)`.
  - The new pure helper `default_engine(available)` returns Ghostty when Ghostty is available, else alacritty.
  - Ghostty is available only under `cfg(all(feature = "ghostty", target_os = "macos"))`. Windows, Linux and
    default macOS builds therefore stay on alacritty.
  - `TWENTY2ND_ENGINE=alacritty` still goes through `parse_engine` and picks the fallback.
  - The old assert in `engine_env_parsing` ("platform default until GE11") is removed.
- **`crates/daemon/Cargo.toml`**: `[features] ghostty = ["twenty2nd-term/ghostty"]`. It is not a default
  feature.
- **`scripts/bundle.sh`**
  - Before any build, it reads `GHOSTTY_VT_VERSION` from `versions.env` and resolves
    `GHOSTTY_VT_PREFIX` (default `~/.cache/22nd-ghostty/vt-<version>`).
  - It requires `lib/libghostty-vt.a` and `share/licenses/LICENSE-ghostty.txt` in that prefix. If either is
    missing, it stops with `libghostty-vt not found at $P: run scripts/ghostty/build-libghostty-vt.sh`.
  - This check applies with `--bin-dir` too, because every bundle ships the licence texts.
  - Without `--bin-dir`, it builds only the daemon with the feature:
    `GHOSTTY_VT_PREFIX=$P cargo build --release -p twenty2nd-daemon --bin 22nd-daemon --features ghostty`.
    The app is built in a separate command (egui: `-p twenty2nd`; gpui: unchanged), so the app never links
    libghostty-vt.
  - Licences: it copies `crates/ghostty-vt-sys/licenses/LICENSE-*` first, then
    `$P/share/licenses/LICENSE-*`, into `Resources/licenses/`. Where both have a file, the prefix's copy wins,
    because it comes from the tarballs the archive was built from.
  - `LICENSE-ghostty.txt` is renamed to `LICENSE-libghostty-vt.txt`, and each dependency keeps its
    `LICENSE-<dep>*.txt` name.
  - 22nd's own `LICENSE` is never overwritten, because only the `LICENSE-*` pattern is copied.
- **`scripts/tests/bundle-test.sh`**
  - Setup: it resolves and exports the prefix the same way, and fails fast if the prefix is missing.
  - New cases:
    - `ghostty_licences_bundled`: `LICENSE-libghostty-vt.txt` is byte-equal to the prefix's
      `LICENSE-ghostty.txt` and has the Ghostty notice. There is no file left under the old name, our
      `LICENSE` is intact, every dependency licence from the prefix and the sys crate is present, and the
      prefix's copies are byte-equal.
    - `missing_ghostty_prefix_fails`: it exits non-zero, the message names the prefix and the script, and no
      output is written.
    - `daemon_built_with_ghostty_feature`: for both gpui and egui, a stub `cargo` on PATH logs each build and
      drops fake binaries (`pkgid` runs the real cargo). The test checks that exactly two builds run, that only
      the daemon build has `--features ghostty`, and that this build gets the prefix.
    - `daemon_links_libghostty_statically`: a real **debug** build of
      `-p twenty2nd-daemon --bin 22nd-daemon --features ghostty` is bundled and signed. `nm` must show
      `ghostty_terminal_new`, so the check is not vacuous. `otool -L` must show no `libghostty`.
  - The gpui bundle case also requires `LICENSE-libghostty-vt.txt`.
- **`.github/workflows/ci.yml`**
  - `scripts/tests/bundle-test.sh` moved from `check` to the end of the `ghostty` job.
  - Ghostty Gate line 3 in CI now runs with `TWENTY2ND_ENGINE=alacritty` instead of `ghostty`.
- **`docs/research/2026-12-07-ghostty-vt-spike.md`**: a one-paragraph "Shipped as" note under the verdict. It
  names D1–D5, the bundled notice, and what did not ship (#10, #13, and #14's removal half).
- The Ghostty MIT notice is kept. The committed `crates/ghostty-vt-sys/licenses/` is untouched, and the notice
  ships in the bundle.

## CI choice: move the bundle test into the `ghostty` job

That is the cheaper option, for these reasons:

- The `ghostty` job already restores (or builds) the prefix. It also already builds the daemon with the
  feature in debug for its tests, so the static-link check costs about one incremental link.
- Restoring the cache in `check` would add a second cache step there, and `check` would still need the Zig
  build on a cache miss. Both jobs run in parallel, so on a pin change both would build Zig (124 s and
  1.4 GB of scratch) or `check` would fail.
- It also keeps D4's promise that the `check` job never needs Zig or the prefix.

Deviation, same file: after the flip, line 2 (no env) already runs the suite on Ghostty, so a `ghostty`
line 3 would repeat it. CI's line 3 now sets `TWENTY2ND_ENGINE=alacritty`. This runs the whole term and
daemon suite on the fallback in a build with the feature, at no extra CI cost. Fix round 1 amended the plan's
gate line 3 to match (M3), so the plan and CI now agree.

## Tests that assume the alacritty default

I grepped `TWENTY2ND_ENGINE`, `EngineKind::Alacritty`, `engine_for_new_sessions`, exact `history_size` asserts
and `engine=` across `crates/term` and `crates/daemon`. None of these tests breaks on a Ghostty default:

- **Pinned to alacritty already:**
  - `daemon/tests/client.rs` `mirror_follows_the_scrolled_count_while_the_cells_stay`.
  - `daemon/tests/search.rs` `a_screen_update_carries_a_scrolled_count_that_moved_alone`. These are the two
    that GE9 pinned.
  - `term/src/session/unix.rs` `with_scrollback_64` (child process).
  - `daemon/tests/handoff.rs` `takeover_from_v3_daemon_keeps_screens` and `v3_new_daemon_takes_over_from_v4`.
  - The mixed-engine handoff tests set each daemon's engine explicitly.
- **Adopt fallbacks:** `term/tests/handoff.rs` `state_rejects_unknown_version`,
  `adopt_with_bad_state_keeps_child` and `other_ghostty_version_starts_blank_on_alacritty` assert Alacritty.
  They still hold, because `Session::adopt` falls back to `EngineKind::Alacritty` directly (`unix.rs:505`). It
  does not use `engine_for_new_sessions`.
- **Branch on `s.engine()` or `engine_for_new_sessions()`:** `session.rs`
  `scrollback_keeps_five_thousand_lines`, `search.rs` `anchors_are_stable_once_scrollback_is_full`,
  `term/tests/handoff.rs` `frozen_state_is_an_engine_tagged_envelope`, and `lib.rs`
  `spawned_session_reports_engine`.
- **Explicit engine:** the conformance suites, `replies_tests`, `state.rs` unit tests, and
  `ghostty_session_screen_history_and_export_work` (`spawn_on(Ghostty)`).
- `bundle_upgrade.rs` (ignored, `env_clear`) uses bundles from `bundle-upgrade.sh`. Since fix round 1, A's
  daemon is built without the feature (alacritty) and B's with it (Ghostty default), so it tests the upgrade
  path.

## Tests: red, then green (TDD)

- **`default_engine_is_alacritty_without_feature`** (default features, ran here)
  - First I factored the default into `default_engine(available)` with the old body (always Alacritty), then
    wrote the test.
  - Red: `cargo test -p twenty2nd-term --lib -- default_engine` gave `FAILED ... assertion left == right
    failed, left: Alacritty, right: Ghostty` at `lib.rs:156` (`default_engine(|_| true)`).
    `test result: FAILED. 0 passed; 1 failed`.
  - Green after the change: `test result: ok. 3 passed` (with `engine_env_parsing` and
    `spawned_session_reports_engine`).
- **`default_engine_is_ghostty_when_built_with_it`** (cfg ghostty): type-checked only, by the ghostty
  cross-clippy.
  - I proved that it is really compiled there: a temporary `let _probe: u8 = "x";` in its body gave
    `error[E0308]` at `lib.rs:174`. I reverted it, and the clippy run was clean again.
  - It has **not run**.
- **The four new bundle-test cases** have **not run**. Both scripts passed `bash -n` on the committed LF blobs.
  `shellcheck` is not installed on this machine, so it did not run.

## Gate output (Windows)

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings` (host, target dir ge11):
  `Finished dev profile`, exit 0.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: exit 0.
- `cargo test -p twenty2nd-term -p twenty2nd-daemon`, all `test result:` lines ok:
  - term lib: `ok. 193 passed; 0 failed; 1 ignored`.
  - `api_parity`: `ok. 1 passed`.
  - `windows_session`: `ok. 6 passed`.
  - `contract`, `handoff` and `session`: 0 tests on Windows.
  - **daemon: every binary reports `0 passed`**. The daemon is Unix-only, so on Windows it compiles to empty
    test binaries.
- Cross-clippy, `GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix"`, target dir
  `D:/bai tap/22nd-targets/mac-check`:
  - `cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
    exit 0.
  - `cargo clippy -p twenty2nd-daemon --features twenty2nd-term/ghostty --target aarch64-apple-darwin --all-targets -- -D warnings`:
    exit 0.
  - The same with the new `--features ghostty` on the daemon: exit 0.
  - `cargo clippy -p twenty2nd-term -p twenty2nd-daemon --all-targets --target aarch64-apple-darwin -- -D warnings`
    (macOS without the feature): exit 0.

## Concerns and leftovers

- **There was no owner A/B before the flip** (owner's call). The first real Ghostty-default runs are the Mac
  gates and hand checks below.
- Fix round 1 resolved the earlier `bundle-upgrade.sh` and `measure-rss.sh` leftovers.
- In `daemon_links_libghostty_statically`, the debug daemon build uses `-p twenty2nd-daemon --features
  ghostty`. The CI test step uses `-p sys -p term -p daemon --features twenty2nd-term/ghostty`. The different
  feature unification may rebuild a few crates. It is not a full cold build.

## Run on the Mac

Use `P=${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-1.0.2}`. If the prefix is missing, build it first with
`bash scripts/ghostty/build-libghostty-vt.sh`.

1. **Main Gate** (dispatch rules, default features). It includes `cargo test --workspace --no-fail-fast`, where
   `tests::default_engine_is_alacritty_without_feature` must pass on macOS without the feature.
2. **Ghostty Gate:**
   1. `GHOSTTY_VT_PREFIX=$P cargo clippy -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --all-targets -- -D warnings`
   2. `GHOSTTY_VT_PREFIX=$P cargo test -p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty --no-fail-fast`.
      This is now the Ghostty default. `tests::default_engine_is_ghostty_when_built_with_it` must pass here.
   3. The same test line with `TWENTY2ND_ENGINE=alacritty` in front. This is the plan's line 3 since GE11 (fix
      round 1 amended the plan), and CI runs the same. It is the fallback in a build with the feature.
3. `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`.
4. `GHOSTTY_VT_PREFIX=$P scripts/tests/bundle-test.sh`. Expect every old PASS line plus
   `ghostty_licences_bundled`, `missing_ghostty_prefix_fails`, `daemon_built_with_ghostty_feature` and
   `daemon_links_libghostty_statically`. If `shellcheck` is installed, also run it:
   `shellcheck -x scripts/bundle.sh scripts/tests/bundle-test.sh scripts/measure-rss.sh scripts/tests/bundle-upgrade.sh scripts/ghostty/daemon-build.sh crates/app-gpui/scripts/run.sh crates/app-gpui/scripts/probe-lib.sh`.
   The `# shellcheck source=` paths were written for `-x` from the repo root, and may need `-P SCRIPTDIR`.
5. `scripts/tests/bundle-upgrade.sh` (manual): A (alacritty) to B (Ghostty daemon), and both ignored tests pass.
6. `crates/app-gpui/scripts/run.sh` once, plus `TWENTY2ND_ENGINE=alacritty crates/app-gpui/scripts/run.sh` once.
   Each builds and starts without error, and the second prints the "without the ghostty feature" line.
7. Owner hand checks (brief):
   - Run the real bundle: `scripts/bundle.sh` (gpui, release; add `--install` if wanted). Open vim, htop,
     `claude`, a CJK and emoji file, and `ls --color`. Confirm that `daemon.log` shows
     `spawn id=… engine=libghostty-vt 1.0.2 snapshot v1`.
   - Take over the daemon from the previous release. Install the new bundle while the old release's daemon has
     sessions, then reopen. Sessions must survive: alacritty ones with their screens. `daemon.log` shows the
     v3 retry if the old daemon speaks 3.
   - Check RSS per terminal with `scripts/measure-rss.sh --app gpui --idle 60`. Since fix round 1 it builds the
     Ghostty daemon. Its `engine:` line must read `libghostty-vt 1.0.2 snapshot v1` with no WARNING.
     - Compare with `TWENTY2ND_ENGINE=alacritty scripts/measure-rss.sh --app gpui --idle 60`, whose `engine:`
       line must read `alacritty_terminal 0.26.0`.
     - `crates/app-gpui/scripts/idle.sh` now prints an `engine:` line too.
   - Check that `22nd.app/Contents/Resources/licenses/` has `LICENSE-libghostty-vt.txt` and the dependency
     licences.

## Fix round 1

Review: `task-GE11-review.md` (verdict Ready). Fixed I1, I2, M2, M3, M4, M5 and M6. M1 (the bundle test is
coupled to the Ghostty steps in CI) was not in the requested list, so it is left as is.

- **New `scripts/ghostty/daemon-build.sh`** (sourced; one place for the rule). It defines three functions:
  - `ghostty_prefix CALLER`: resolves `GHOSTTY_VT_PREFIX` or the default prefix and returns it **absolute**. A
    relative path is taken from the current directory. If `lib/libghostty-vt.a` or
    `share/licenses/LICENSE-ghostty.txt` is missing, it fails with
    `CALLER: libghostty-vt not found at <p>: run scripts/ghostty/build-libghostty-vt.sh`.
  - `daemon_engine`: returns `alacritty` when `TWENTY2ND_ENGINE=alacritty` (any case, trimmed), else `ghostty`.
  - `build_daemon CALLER ENGINE [args]`: runs `cargo build --release -p twenty2nd-daemon --bin 22nd-daemon`,
    plus `--features ghostty` with the absolute prefix for the `ghostty` engine. It runs in the repo root with
    the caller's environment.
- **I1, opt-out choice: `TWENTY2ND_ENGINE=alacritty`.** It is the simplest, and it agrees with run time: the same
  variable makes the launched app's daemon pick alacritty anyway. No new flag was added.
  - `measure-rss.sh` builds the daemon through `build_daemon`. The egui app is built alone with `-p twenty2nd`.
  - It prints `engine: <tag>` from the daemon's `spawn id=… engine=…` lines, next to the figures. It adds
    `(WARNING: …)` in three cases: the engine is not the expected one (for example a stale `--no-build`
    daemon), there is a mix of engines, or there are no engine lines.
  - `-h` now prints the whole header.
  - `run.sh` and `probe-lib.sh` (used by `idle.sh` and `shots.sh`) build the daemon the same way.
    `probe-lib.sh` gains `spawn_engines`, and `idle.sh` prints `engine:`.
  - In all of them, a missing prefix stops with the message above.
- **I2, `bundle-upgrade.sh`.** A is built without the feature (the previous release's stand-in, alacritty). B's
  daemon is built by `build_daemon … ghostty` (the Ghostty default) before B is bundled.
  - The header now says the script needs the prefix and what it exercises. It also notes that the v3 handoff is
    covered by `takeover_from_v3_daemon_keeps_screens`, because A speaks this build's handoff.
  - The prefix is checked before any build.
  - The bin dir now honours `CARGO_TARGET_DIR`. It was hard-coded to `target/release` while cargo built into
    `CARGO_TARGET_DIR`.
- **M2.** The second licence loop has `[ -f "$f" ] || continue`. The setup check now requires
  `LICENSE-ghostty.txt`, not just the directory.
  - `daemon_built_with_ghostty_feature` is no longer vacuous. It runs `bundle.sh` from the prefix's parent with
    a **relative** `GHOSTTY_VT_PREFIX` (and `TWENTY2ND_ENGINE=alacritty`, which a bundle must ignore). It then
    asserts three things:
    - the daemon build line carries the absolute prefix;
    - only that build line does;
    - the bundled notice is the prefix's.
  - If `bundle.sh` stopped handing the resolved prefix to the daemon build, the line would carry the relative
    value and the test would fail. The old commit's `bundle.sh` would also fail it.
- **M3.** The plan's Ghostty Gate line 3 now reads `TWENTY2ND_ENGINE=alacritty` from GE11 on. It explains why
  (line 2 already runs the Ghostty default) and says it was `ghostty` for GE9 and GE10.
- **M4.** I reworded the spike doc's "Shipped as" note:
  - It is the default since GE11, pending the Mac gate run.
  - Only a daemon built with the feature runs Ghostty: the bundled one and the dev scripts.
  - In-process sessions, Windows and default builds stay on alacritty.
  - The prefix script downloads and checks the tarballs, then builds offline.
- **M5.** README:
  - The bundle section says bundling needs the prefix, gives the script, the location, about 18 MB, the 2 GiB
    needed while building, and `GHOSTTY_VT_PREFIX`.
  - The Options list gets a "Terminal engine" entry: `launchctl setenv TWENTY2ND_ENGINE alacritty`, quit 22nd,
    `pkill -x 22nd-daemon` (its terminals end, and the layout comes back with fresh shells), reopen. It also
    covers `launchctl unsetenv` to switch back, that the setting does not survive a reboot, that running
    terminals keep their engine, and that Windows always uses alacritty.
- **M6.** `bundle.sh` gets the prefix from `ghostty_prefix`, so a relative path is made absolute before both the
  build and the licence copy. The bundle-test case above covers it.

### Fix round 1 gate (Windows)

- `bash -n` passes on the committed blobs of all eight touched scripts: `bundle.sh`, `bundle-test.sh`,
  `measure-rss.sh`, `bundle-upgrade.sh`, `ghostty/daemon-build.sh`, `run.sh`, `probe-lib.sh` and `idle.sh`.
  The blobs are LF. `shellcheck` is not installed.
- I smoke-tested the helper in Git Bash with a fake prefix and a stub `cargo`. All of these behaved correctly:
  - `daemon_engine` with unset, `" AlaCritty "` and `ghostty`;
  - a relative prefix, made absolute;
  - a missing prefix: rc 1 and the message;
  - `build_daemon` for ghostty (the feature, the absolute prefix, cwd = repo root, `CARGO_INCREMENTAL`
    passed through);
  - `build_daemon` for alacritty (no feature, the note) and for an unknown engine (rc 1);
  - the caller's cwd is unchanged afterwards.
- I tested measure-rss's engine-line parsing on fake `daemon.log`s (one engine, mixed, empty, both expected
  engines). The output and warnings were as intended.
- `cargo fmt --all -- --check`: exit 0. Host `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- Cross-clippy, aarch64-apple-darwin, `mac-check`, stub prefix: term with `--features ghostty`, daemon with
  `--features twenty2nd-term/ghostty`, and daemon with `--features ghostty`. All exit 0.
- No Rust code changed in this round, so the host test results above still stand.
- Still unverified (Mac): `bundle-test.sh`, `bundle-upgrade.sh`, `measure-rss.sh`, `run.sh` and
  `idle.sh`/`shots.sh` through the new helper. See "Run on the Mac", items 4–7.
