# GE11 review: flip the macOS default; bundle and notices

Reviewed: `git diff gpui-port...rx-ge11` (commit `2249345`). Read-only review. Nothing was edited or committed.

## Verdict: **Ready**

No Critical findings, so nothing blocks the merge. Four findings are Important. They should be fixed before the owner's
RSS and upgrade hand checks, or recorded as follow-ups. None of them breaks anything that CI or a user runs today.
Everything on the macOS side is still unverified until the Mac run (bundle-test, the four Ghostty Gate lines and the
hand checks).

## What I ran here (Windows)

- `bash -n` on the committed blobs of `scripts/bundle.sh` and `scripts/tests/bundle-test.sh`: ok.
- `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/mac-check" GHOSTTY_VT_PREFIX="D:/bai tap/22nd-targets/ghostty-prefix"`,
  run from the rx-ge11 worktree:
  - `cargo clippy -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-daemon/ghostty --target aarch64-apple-darwin --all-targets -- -D warnings`:
    `Finished`, exit 0. This used the new daemon feature itself.
  - `cargo clippy -p twenty2nd-term --all-targets --features ghostty --target aarch64-apple-darwin -- -D warnings`:
    exit 0.
- `CARGO_TARGET_DIR=.../ge11 cargo test -p twenty2nd-term --lib -- default_engine engine_env`: `ok. 2 passed`
  (`default_engine_is_alacritty_without_feature`, `engine_env_parsing`).

## Checks requested

**`platform_engine`: correct, and evaluated once.**
- `platform_engine()` = `default_engine(EngineKind::available)`. `available(Ghostty)` is
  `cfg!(all(feature = "ghostty", target_os = "macos"))`, so the result is a compile-time constant per build.
- Its only non-test caller is the `OnceLock` init in `engine_for_new_sessions` (`crates/term/src/lib.rs:60`), so it
  runs once per process.
- Windows: `port.rs` always uses Alacritty, and `available(Ghostty)` is false there.
- Linux, or macOS without the feature: Alacritty.
- macOS with the feature: Ghostty, unless `TWENTY2ND_ENGINE=alacritty`. `parse_engine` finds Alacritty, which is
  available, so the fallback works.
- Adopted sessions never call this function. `Session::adopt` still falls back to Alacritty explicitly.

**Tests that silently assumed alacritty.**
- I grepped `crates/term` and `crates/daemon` for `TWENTY2ND_ENGINE`, `env_clear`, `env_remove`,
  `EngineKind::Alacritty` and `engine_for_new_sessions`. I agree with the implementer: no Rust test breaks.
  - Daemon test harnesses (`Home::start_with`, `search.rs`, `detail.rs`, `daemon.rs`) inherit the environment. They
    remove only the idle, step and grace variables, never `TWENTY2ND_ENGINE`.
  - The only `env_clear` is in `bundle_upgrade.rs`, which is ignored and uses an alacritty-built bundle.
  - The two v3 tests at `daemon/tests/handoff.rs:1766-1807` pin the old daemon to alacritty and assert the engine of
    the received session, not the new daemon's default. They still hold with a Ghostty default.
- The scripts are where the alacritty assumption remains: see I1 and I2.
- `bundle.sh` is the only script whose daemon gets the feature. These build the daemon without it, so they run or
  measure alacritty:
  - `measure-rss.sh`
  - `crates/app-gpui/scripts/run.sh`
  - `probe-lib.sh`, and with it `idle.sh` and `shots.sh`
  - `bundle-upgrade.sh`

**`bundle.sh`**
- **Missing prefix:** it fails cleanly. The check (`scripts/bundle.sh:51-55`) runs before any build and before
  `mkdir -p "$OUT"`, and the message names the prefix and the script. The test covers both points, including that
  `o7` is never written.
- **Daemon-only feature:** only the daemon gets the feature.
  - `-p twenty2nd-daemon --bin 22nd-daemon --features ghostty` is its own invocation.
  - The egui app builds separately with `-p twenty2nd`. The gpui app builds through `cargo.sh`.
  - The workspace uses `resolver = "2"`, so `--features` together with `-p` is valid.
  - The egui app does not depend on the daemon crate, so its build never overwrites `target/release/22nd-daemon`.
- **Licence path:** `$C/Resources/licenses/` is `22nd.app/Contents/Resources/licenses/`.
  - Only `LICENSE-*` is copied, so 22nd's own `LICENSE` and the `OFL-*` files are untouched.
  - The prefix's copies win over the sys crate's.
  - `LICENSE-ghostty.txt` is renamed to `LICENSE-libghostty-vt.txt`.
  - The file has the Ghostty notice: line 3 is "Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors".
  - Paths are quoted everywhere, which is safe for spaces.
- **Existing callers:**
  - Plain `scripts/bundle.sh` and `--install` now need the prefix. This is intended (D4). README:105-123 does not
    say so (M5).
  - `--bin-dir` callers (bundle-test and `bundle-upgrade.sh`) also need it now (I2).
  - The egui path's two builds replace one build, with the same outputs.
  - The argument parsing, the `--frontend` error, stdout and the last line are unchanged.
- **bash 3.2 and BSD:**
  - No arrays.
  - `local` inside a function is fine.
  - `sed -n 's/…//p'`, `cmp -s`, `grep -qxF`/`-qF`, plain `cp`, `nm` and `otool -L` are portable.
  - `grep -c` inside `[ "$(…)" = N ]` does not trip `set -e`.
  - The stub cargo's `set -u` is safe, because `STUB_LOG`, `REAL_CARGO` and `CARGO_TARGET_DIR` are always set:
    `cargo.sh` exports the last one for gpui.

**CI move.**
- The `ghostty` job has no `if:` and no path filter, so it runs on exactly the triggers `check` ran on
  (`push` to main and every `pull_request`).
- `scripts/tests/bundle-test.sh` runs from the workspace root.
- The default prefix (`~/.cache/22nd-ghostty/vt-<version>`) matches the cache path and build.rs's default.
- `sips`, `codesign`, `plutil`, `nm` and `otool` are on `macos-latest`.
- Coupling: the step now runs only if every Ghostty step before it passed (M1).

**CI gate line 3 is now `TWENTY2ND_ENGINE=alacritty`. My view: agree.**
- After the flip, the old line 3 (`=ghostty`) and line 2 (unset) are equivalent:
  - every child daemon inherits the variable;
  - no test removes it;
  - the daemon test binary is built with `term/ghostty`, so unset and `ghostty` both give Ghostty.
  - The only difference is the guarded `if var_os(...).is_none()` branch in the new test.
- The new line 3 restores exactly what the old line 2 covered: alacritty in a build where Ghostty is available
  (mixed handoff, the fallback path). It does this at no extra cost.
- Leftover: the plan's Global Constraints still say line 3 is `ghostty`, and the report's Mac list now has four
  lines (M3).

**Spike doc "Shipped as": mostly accurate.**
- These claims match the code:
  - D2: the OSC callbacks are unset. `ghostty/mod.rs` sets only bell, title, write_pty, render_hold, reset, DA and
    XTVERSION.
  - D3: there is one `rows_scrolled` per engine.
  - D4: `ghostty` is not a default feature anywhere.
  - D5: state v2 and handoff 4 with the fallback to 3.
  - The not-shipped list (#10, #13, #14's removal half) is right.
- Two wording issues remain (M4).

## Findings

### Critical

None.

### Important

**I1. `scripts/measure-rss.sh:54` and `:57` (and `crates/app-gpui/scripts/run.sh:29`, `probe-lib.sh:21`) build the daemon without `--features ghostty`.**
- Failure scenario:
  - The owner's GE11 hand check, "RSS per terminal against `measure-rss.sh`", and the KNOWN-GAPS budget
    (`measure-rss.sh --idle 60 --app gpui`, `idle.sh`) all measure alacritty. Their results are then recorded as
    if they were the shipping engine.
  - `--no-build` is worse. It measures whichever daemon was built into `target/release` last:
    - Ghostty if `bundle.sh` ran last;
    - alacritty if `measure-rss.sh` or `bundle-upgrade.sh` ran last.
  - So two runs of the same command can measure different engines, and nothing in the output says which.
  - Dev runs through `run.sh`, `shots.sh` and `idle.sh` also never exercise the engine users get.
- Not blocking: the report flags it and gives correct manual steps, and nothing fails.
- Fix (follow-up, before the RSS hand check):
  - Make `measure-rss.sh` and `probe-lib.sh`/`run.sh` build the daemon the way `bundle.sh` does, with
    `--features ghostty` and the prefix when the prefix exists. Add `--engine alacritty` to opt out.
  - Have `measure-rss.sh` print the engine from the `spawn id=… engine=` line in `daemon.log` next to the RSS
    figures.

**I2. `scripts/tests/bundle-upgrade.sh:13,19,21`: the real-bundle takeover test exercises a daemon that does not ship.**
- Failure scenario:
  - The script builds `-p twenty2nd -p twenty2nd-daemon` without the feature, then bundles with `--bin-dir`.
  - Both bundles A and B therefore run an alacritty daemon, and `bundle_upgrade.rs` uses `env_clear`.
  - The release path that matters (previous release, alacritty and v3, to the new bundle with a Ghostty default)
    is never tested end to end with real bundles. It is covered only by the daemon-level
    `takeover_from_v3_daemon_keeps_screens`.
  - Also, since GE11 the script dies with "libghostty-vt not found" on a Mac without the prefix.
  - The script is manual and Mac-only, so CI is not broken.
- Fix:
  - Build B's daemon with `GHOSTTY_VT_PREFIX=… cargo build --release -p twenty2nd-daemon --bin 22nd-daemon --features ghostty`,
    or let `bundle.sh` build B without `--bin-dir`.
  - Keep A on the feature-less build, so that A stands in for the previous release.
  - Add a header comment saying that the prefix is required.

### Minor

**M1. `.github/workflows/ci.yml:53`: bundle-test is coupled to the Ghostty test steps.**
- Failure scenario: a flaky Ghostty test, or a Zig build failure on a cache miss, skips `bundle-test.sh`. A bundle
  regression in the same PR then goes unreported until the Ghostty failure is fixed. Before this change, `check`
  always ran it.
- Fix: give the step an id-based condition, for example
  `if: ${{ !cancelled() && steps.vt-cache.outcome == 'success' }}` plus an id on the Zig build step. Another option
  is to move it right after `ghostty-build-test.sh`, since it builds its own debug daemon anyway.

**M2. `scripts/tests/bundle-test.sh:14` and `:126`: the "this build gets the prefix" assertion is vacuous.**
- Failure scenario: line 14 exports `GHOSTTY_VT_PREFIX=$VT`, so every stubbed build sees it, the app build
  included. If `bundle.sh` stopped passing `GHOSTTY_VT_PREFIX="$VT_PREFIX"` on the daemon build (line 63-64), the
  test would still pass.
- Fix: in the stub loop, run `bundle.sh` with `GHOSTTY_VT_PREFIX` pointing at a symlink to `$VT` (or with
  `HOME` arranged for the default). Then assert that the daemon line carries the resolved value and the app line
  does not.
- Related nit at line 94: the second loop lacks `[ -f "$f" ] || continue`. A prefix with no `LICENSE-*` would fail
  with the confusing message "LICENSE-* differs", although setup checks only `-d share/licenses`.

**M3. The plan's Global Constraints are stale.**
- Where: `docs/superpowers/plans/2026-12-07-ghostty-engine.md:70`, which still says line 3 runs
  `TWENTY2ND_ENGINE=ghostty`.
- Failure scenario: later tasks, or the Mac run, follow the plan text and run a redundant Ghostty line 3 instead
  of the alacritty fallback CI now runs, or they flag CI as deviating.
- Fix: amend line 70: "From GE11 on, line 3 runs `TWENTY2ND_ENGINE=alacritty` (line 2 already runs the Ghostty
  default)." The Mac run can then drop the fourth line.

**M4. `docs/research/2026-12-07-ghostty-vt-spike.md:44-59` wording.**
- (a) It says "Shipped as … GE1–GE11" and "On macOS, new sessions run on libghostty-vt", as fact. GE5–GE11 have
  not run on a Mac yet. Also, only the bundled daemon has Ghostty: in-process sessions
  (`crates/client/src/in_process.rs:260`, the no-daemon fallback) and dev runs via `run.sh` stay on alacritty.
- (b) Line 49 says the prefix is built "offline". The script downloads the pinned tarballs, and only the Zig build
  itself is offline (`--system`).
- Fix: say "new sessions in the bundled daemon" and "downloads the pinned tarballs, then builds offline". Add
  "(pending the Mac gate run)", or commit the note after the Mac run.

**M5. User-facing docs do not say how to use the new prerequisite or the fallback.**
- Where: README.md:105-123, and no doc covers `TWENTY2ND_ENGINE` for the bundle.
- Failure scenario 1: the README's `scripts/bundle.sh` now fails on a clean Mac until
  `scripts/ghostty/build-libghostty-vt.sh` has run. The failure is clean and names the script, but it is
  undocumented.
- Failure scenario 2: a user who wants the alacritty fallback in the Finder-launched bundle has no way to know
  how to get it.
  - The daemon inherits the app's environment (`crates/client/src/daemon.rs:171-173` adds only `TWENTY2ND_HOME`).
    So the variable must come from `launchctl setenv TWENTY2ND_ENGINE alacritty`, or from launching from a
    shell.
  - It applies only once a new daemon starts.
  - Existing Ghostty sessions keep their engine.
- Fix:
  - Add one line under the README's bundle section: build the prefix first.
  - Add a short "Engine fallback" note to the README or KNOWN-GAPS covering `launchctl setenv`, the daemon restart,
    and that the fallback affects only new sessions.

**M6. `scripts/bundle.sh:53`: a relative `GHOSTTY_VT_PREFIX` passes the check but fails in `build.rs`.**
- Failure scenario: the check resolves the path against the caller's cwd. The cargo build runs in `$ROOT`, and
  build scripts run with cwd = `crates/ghostty-vt-sys`, so build.rs panics with "libghostty-vt not found at
  ./prefix". The licence copy also uses the caller-relative path.
- Fix: after the check, make the path absolute: `VT_PREFIX="$(cd "$VT_PREFIX" && pwd)"`.

## Blocking findings

None. I1 and I2 are Important but not blocking. Do them before the owner's RSS and real-bundle upgrade hand checks
are recorded, or file them as tracked follow-ups.

---

## Re-review round 1 (commit `adc1d65`, `git diff 2249345..adc1d65`)

### Verdict: **Ready**. Nothing blocks the merge.

I1, I2, M2, M3, M4, M5 and M6 are resolved. M1 is still open, as the implementer said; it stays Minor and does not
block. Three new Minor nits are listed below. Nothing here runs on Windows, so every script remains unverified
until the Mac run (report items 4–7).

### What I checked

**Sourcing and paths (bash 3.2, BSD tools).**
- `scripts/ghostty/daemon-build.sh` computes `_ghostty_root` from `${BASH_SOURCE[0]}` when it is sourced.
  `BASH_SOURCE` works in bash 3.2.
- Every caller sources it by an absolute path built from its own root (`$ROOT`/`$repo`). The exception is
  `bundle-upgrade.sh`, which sources `scripts/ghostty/daemon-build.sh` after `cd "$ROOT"`, so the relative path
  still resolves.
- `probe-lib.sh` is itself sourced by `idle.sh`/`shots.sh` through a path relative to the cwd. Its `here`/`repo`
  are computed before any `cd`, and it then sources the helper by `$repo/...` (absolute). That is correct.
- I smoke-tested in Git Bash with this worktree, whose path contains a space:
  - The helper sourced from another cwd, and through a relative path after `cd`, gave
    `root=/d/bai tap/22nd-rx-ge11` both times.
  - `ghostty_prefix` with a relative prefix that contains spaces (`"vt x"`) returned it absolute.
  - A missing prefix gave rc 1 and the message.
  - `daemon_engine` gave `ghostty` when unset and `alacritty` for `" AlaCritty\n"`.
- `VAR=x build_daemon …` puts `CARGO_TARGET_DIR` and `CARGO_INCREMENTAL` into cargo's environment for that one
  call and leaves the caller's values unchanged afterwards. I checked this in normal and `--posix` mode.
- `local a="$1" b="$2" c`, `tr '[:space:]'`/`'[:upper:]'`, `sed -n 's/…//p'`, `sort -u`, `paste -s -d '|' -`
  (BSD needs the `-`, and it is given) and `sed '$d; s/^# \{0,1\}//'` are all fine on BSD.

**`set -euo pipefail`.**
- Every call is `build_daemon … || exit 1`, which turns errexit off inside the function. Every failure path in the
  helper returns its status explicitly:
  - `prefix="$(ghostty_prefix …)" || return 1`;
  - the cargo subshell is the last command of its `case` arm;
  - an unknown engine gives `return 1`.
- So a failure cannot be swallowed.
- `set -u` is safe: the only optional variables are `${TWENTY2ND_ENGINE:-}` and `${GHOSTTY_VT_PREFIX:-…}`, and
  every caller passes both positional arguments.
- The engine parse in `measure-rss` and `spawn_engines` is `sed … | sort -u | paste … || true`. The `||` covers
  the whole pipeline, so a missing `daemon.log` does not trip pipefail.
- `bundle.sh` captures `ghostty_prefix`'s stdout through `$(…)`, and `build_daemon … >&2` sends cargo's output
  to stderr. So the contract that the last line is the bundle path still holds.

**Existing callers.**
- CI `ghostty` job → `bundle-test.sh` → `bundle.sh`: the helper is sourced (mode 644 is fine). Every
  `--bin-dir` case resolves the exported absolute `GHOSTTY_VT_PREFIX`.
- `missing_ghostty_prefix_fails` still matches. The helper prints the given path (`$TMP/no-prefix`) before any
  `cd`, with the `bundle.sh:` caller.
- The `check` and `gpui` jobs and `windows.yml` call none of these scripts.
- `idle.sh` and `shots.sh` call `[ "$BUILD" = 1 ] && build_release`, which is unchanged. Inside, `|| exit 1`
  exits the script as before.
- `run.sh` builds into `$main_target` (absolute by default) as before.
- `measure-rss --no-build` sources the helper but never checks the prefix, so it does not need one.

### Status of each earlier finding

| Finding | Status | Evidence |
|---|---|---|
| I1 dev/RSS scripts measure alacritty | **Resolved** | `measure-rss.sh`, `run.sh` and `probe-lib.sh` (so `idle.sh`/`shots.sh` too) build the daemon through `build_daemon` with the feature. `TWENTY2ND_ENGINE=alacritty` opts out, and agrees with what the daemon picks at run time. measure-rss prints `engine:` from the `spawn … engine=` lines, with a WARNING for a mismatch (a stale `--no-build` daemon), a mix of engines, or no engine lines; `idle.sh` prints `engine:`. The egui branch no longer builds the whole workspace (`-p twenty2nd`), so it cannot overwrite the daemon with one built without the feature. |
| I2 upgrade test runs the wrong daemon | **Resolved** | A is `cargo build -p twenty2nd -p twenty2nd-daemon` (alacritty), and bundle.sh copies it into A. Then `build_daemon … ghostty` replaces `$REL/22nd-daemon`, and B gets the Ghostty daemon. `bundle_upgrade.rs` spawns every session under A, and B (Ghostty default) adopts it as an alacritty session; B→A→B alternation keeps it alacritty. The prefix is checked before any build, and `$REL` now honours `CARGO_TARGET_DIR`. |
| M1 CI coupling | Open (Minor) | Unchanged at `ci.yml:53`. |
| M2 vacuous prefix assertion | **Resolved** | The stub case runs bundle.sh from the prefix's parent with a relative `GHOSTTY_VT_PREFIX` and `TWENTY2ND_ENGINE=alacritty`. Then: <ul><li>the daemon line must equal `--features ghostty GHOSTTY_VT_PREFIX=$VT_ABS`;</li><li>`GHOSTTY_VT_PREFIX=$VT_ABS` appears exactly once, because the app build only inherits the relative value;</li><li>the notice is byte-equal to the prefix's.</li></ul>The `bundle.sh` from 2249345 would fail this, because it passed the relative path through. `VT_ABS` (`cd "$VT" && pwd`) and the helper's result are both logical `pwd` from the same parent, so they match on `/var`→`/private/var`. The second licence loop has `[ -f ] \|\| continue`, and setup checks `LICENSE-ghostty.txt`. |
| M3 plan line 3 | **Resolved** | Plan :70-72 says `TWENTY2ND_ENGINE=alacritty` from GE11 on, with the reason, and that it was `ghostty` for GE9/GE10. |
| M4 spike wording | **Resolved** | "Pending the Mac gate run". Only a daemon built with the feature runs Ghostty. In-process, Windows and default builds stay on alacritty. D1 now says it downloads and checks the tarballs, then builds offline. |
| M5 README | **Resolved** | The bundle section names the prefix script, its size, the disk it needs and `GHOSTTY_VT_PREFIX`. The "Terminal engine" entry covers `launchctl setenv`, quit, `pkill -x 22nd-daemon`, reopen, `unsetenv`, no persistence across reboot, and that running terminals keep their engine. Its claim that the layout comes back with fresh shells matches README:39. |
| M6 relative prefix | **Resolved** | `ghostty_prefix` returns `(cd "$prefix" && pwd)`, and both the build and the licence copy use it. bundle.sh does not change cwd between its two calls. |

### New findings (all Minor, not blocking)

**N1. `README.md:144`: `pkill -x 22nd-daemon` stops every 22nd daemon of the user.**
- Failure scenario: it also stops daemons under other `TWENTY2ND_HOME` roots, for example a `run.sh` or
  `measure-rss --keep` session, or another worktree's dev daemon.
- This is harmless for most users, but surprising for the owner.
- Fix: add "(this stops every 22nd daemon, dev ones included)", or give the `daemon.lock` pid form:
  `kill "$(head -n1 ~/Library/Application\ Support/22nd/daemon.lock)"`.

**N2. Dev scripts now need the prefix by default (`run.sh`, `idle.sh` and `shots.sh` through `probe-lib.sh`).**
- Failure scenario: on a Mac without the prefix, these scripts stop with
  "libghostty-vt not found … run scripts/ghostty/build-libghostty-vt.sh". The message does not mention the
  `TWENTY2ND_ENGINE=alacritty` opt-out.
- The opt-out is documented only in the headers of `run.sh` and `probe-lib.sh`, not in those of `idle.sh` or
  `shots.sh`.
- Fix: in `build_daemon`'s ghostty arm, append "(or set TWENTY2ND_ENGINE=alacritty)" to the error when the caller
  is not bundle.sh, or always.

**N3. `crates/daemon/tests/bundle_upgrade.rs` `launchd_env_shell_is_utf8_login` still starts only bundle A (alacritty).**
- Failure scenario: the shipped Ghostty daemon is never started under launchd's minimal environment (`env_clear`,
  cwd `/`) with a real bundle. The daemon tests do cover a Ghostty login shell in other ways.
- Fix (optional): loop that test over `BUNDLE_A` and `BUNDLE_B`.

### Blocking findings

None.
