# Task G12a report: gpui bundle option, README, KNOWN-GAPS, parity record

**Status: DONE (Steps 1–4 and the first commit only).** Commit `c2c191d`
`release: gpui bundle option and parity record` on `gp-g12a` (worktree
`/Users/admin/WebstormProjects/22nd-gp-g12a`), parent `e3754bf`. Not pushed or merged. Step 5
(owner hand check) and the default-flip commit were not done, as instructed.

## What changed (5 files, no Rust code)
- `scripts/bundle.sh`: `--frontend egui|gpui`, default `egui`; an unknown value dies before
  anything is written (`unknown frontend: X`).
  - `gpui` without `--bin-dir` builds the daemon in the main workspace (`cargo build --release -p
    twenty2nd-daemon --bin 22nd-daemon`) and the app through `crates/app-gpui/scripts/cargo.sh
    build --release --bin 22nd-gpui`, then takes it from `${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}/release`.
    Same convention as `crates/app-gpui/scripts/run.sh`. The `cargo.sh` wrapper already existed
    (G1), so it was not changed.
  - It installs `Contents/MacOS/22nd-gpui`, sets `CFBundleExecutable` to `22nd-gpui`, and keeps
    the bundle id, daemon, icon, licences, version (`twenty2nd` pkgid) and ad-hoc signing path
    unchanged. `--bin-dir DIR` takes `22nd-gpui` (or `22nd`) and `22nd-daemon` from DIR.
  - Small fix while there: the build path now reads the main target as `${CARGO_TARGET_DIR:-$ROOT/target}`.
    Before, a set `CARGO_TARGET_DIR` built there but bundled from `$ROOT/target`.
  - The `--install` "quit and reopen" hint also checks for a running `22nd-gpui`.
- `scripts/tests/bundle-test.sh`: new cases `gpui_bundle_runs_gpui_binary`,
  `frontend_picks_its_binary` and `unknown_frontend_fails`.
  - `gpui_bundle_runs_gpui_binary` checks: `CFBundleExecutable` == `22nd-gpui`; the bundle id,
    name and icon keys; `22nd-gpui` and `22nd-daemon` are present and executable, and there is no
    `22nd`; the icon and licences are there; `codesign --verify --strict` passes on the bundle and
    the daemon; the signing ids are right; and the signed `Executable` is `…/MacOS/22nd-gpui`.
- `README.md`:
  - A "The gpui frontend" subsection with build and run lines (`cargo.sh build --release`,
    `run.sh`, `run.sh --real-home`, `bundle.sh --frontend gpui`).
  - The `--frontend` option, and pointers to KNOWN-GAPS.md and the parity record.
  - The P30 correction in the feature list: ahead/behind is shown in the status line, not the
    sidebar.
- `crates/app-gpui/KNOWN-GAPS.md`, completed with:
  - The platform gaps: VoiceOver / AX, Option-as-Meta (spike 1 patch recipe kept), and Windows,
    including the CHANGES leading slot and the silent second launch of the egui app on Windows.
  - The `discardMarkedText` composition gap.
  - The gpui-internals mechanisms to re-check on every bump: held keys, hover-only bars during a
    drag, the window-wide drag-select, test-only hooks, and the spinner vs `.cached()`.
  - Every accepted difference from the ledger and the G1–G10 reports, grouped by area: hollow
    unfocused cursor (P9), italic and wide bold, CJK candidate offset, the calmer sidebar colours
    (grey Δ, monochrome logos, grey zero counts), no letter-spacing, the `+` width, hairline
    separators and the hatch, the chip menu staying open (P31), the empty-state `dim`, the
    undimmed drag capsule, the CHANGES colour ruling, the simplified CHANGES pieces, the ring not
    skipping disabled buttons, neutral Settings plates, the primary hover ink, no Tab in the
    Accounts bands, the scrim over the header, Settings refreshing on every pump turn, the
    "footer" reading, the Dock bundle icon during the gate, the Glass effect view lifetime, the
    test-support inert Desktop, `Strong(sz)` stepping, the non-blinking field caret, and the
    legacy check only on the default root.
- `docs/handoff/gpui-parity.md`: all 46 rows, with a Tests column and a Result column, a
  corrections section, H-P* hand-check steps gathered from the G1–G10 reports, cross-cutting
  checks H-X1 to H-X4 (Settings, workspace / find / launcher / bands / CHANGES, keys, a day of
  use), and a sign-off table.
  - **Corrections:**
    - P30: ahead/behind does not exist in the sidebar in core or egui. It is in the status line
      (`sync_badges`), so it moved to P31.
    - P9, P31, P34 and P38 deviations are noted.
    - P20, P23 and P28 became T + H. These parts have no gpui test: the tab status mark and
      hover ×, the eye's changes dot, and the empty-state card.

## Results
- **Bundle test:** red first (`FAIL gpui_bundle_runs_gpui_binary: last line was ''`, because
  `--frontend` was an unknown argument). After the change, `scripts/tests/bundle-test.sh` passes
  all **18** cases (15 old + 3 new).
- **Layout check:** `scripts/bundle.sh --frontend gpui --no-sign` (real release build, with
  `CARGO_INCREMENTAL=0` and the shared targets) gave:
  - `Contents/{Info.plist, PkgInfo, MacOS/22nd-gpui (22 MB, arm64), MacOS/22nd-daemon, Resources/22nd.icns, Resources/licenses/{LICENSE, OFL-IBMPlexMono.txt, OFL-Doto.txt}}`
  - `CFBundleExecutable=22nd-gpui`, `CFBundleIdentifier=io.github.tiendat2204.22nd`, version 0.1.0.
  - A signed copy built from the same binaries passes `codesign --verify --strict --deep` (adhoc,
    `Identifier=io.github.tiendat2204.22nd`, `Executable=…/MacOS/22nd-gpui`).
  - A 5 s launch of that bundle's `22nd-gpui` under a temp `TWENTY2ND_HOME` spawned
    `Contents/MacOS/22nd-daemon` and wrote `layout.json` / `settings.json`. Both were then
    stopped and the home was removed.
  - Afterwards I deleted `/Users/admin/WebstormProjects/22nd-gpui-target/release` and every
    bundle output (scratch dirs).
- **T rows:**
  - `crates/app-gpui/scripts/cargo.sh test --no-fail-fast` gave **341 passed, 0 failed** (22
    binaries).
  - `cargo test -p twenty2nd-core --features test-util` gave **595 passed, 0 failed**.
  - Every test name cited in the parity doc was checked by a script against the two passing
    logs: none is missing.
  - **46 / 46 rows have their T part passing.** P46's budget measurement is G11's.
- **H rows pending (owner): 13.** They are P1, P8, P14, P20, P23, P28, P29, P30 (colour
  sign-off), P31 (look), P40, P41, P43 and P44, plus the cross-cutting checks H-X1 to H-X4 and
  the sign-off.
- **Gates:**
  - Main: `cargo fmt --all -- --check` ok; `clippy --workspace --all-targets -D warnings` clean;
    `check-standalone.sh` ok.
  - app-gpui: `fmt --all -- --check` ok; `clippy --all-targets -D warnings` clean.
  - `bash -n` on both scripts ok. shellcheck is not installed.

## Concerns
1. **Deleting the shared gpui `release` dir.** I deleted it as instructed. It held a 21 MB
   `22nd-gpui` from before my build, possibly G11's (`measure-rss.sh --app gpui`). No process was
   using it at the time, but G11 may need to rebuild it.
2. **`cargo.sh`'s default target.** It uses `~/.cache/22nd-gpui-target` unless `GPUI_TARGET_DIR`
   is set; the ledger's convention is `/Users/admin/WebstormProjects/22nd-gpui-target`. I kept
   the plan's default in `bundle.sh` (same as `run.sh`), so set `GPUI_TARGET_DIR` when bundling
   on this machine.
3. **Debug test binaries.** The app-gpui test run added debug test binaries to the shared gpui
   target (`debug/` was 4.7 GB before). Pruning `debug/build/twenty2nd-gpui` is the controller's
   rule.
4. **Wording in KNOWN-GAPS.** The "`+` width reservation" (G4 review minor #3) is described
   generically: the review text was not in the ledger.
5. **The plan's P20 / P23 / P28 claims.** Its "T" for the tab status mark and hover ×, the eye's
   changes dot and the empty-state card has no gpui test behind it. These are now owner checks,
   or G11 / FW3 could add tests.

## Fix round 1

Commits on `gp-g12a`: `2d8fa72` merges `gpui-port` at `df13d73` (includes FW3; no conflicts), then the docs-only fix commit "release: parity record and known gaps after FW3 (fix round 1)". `bundle.sh` was not changed.

1. **FW3 made three KNOWN-GAPS entries stale.**
   - Removed:
     - the band ring not skipping disabled buttons;
     - the Glass effect view not being removed on close (now: released on close, FW3);
     - the Dock showing the bundle icon during the gate (now: set at launch from `startup_variant`).
   - Parity H-P41 step 3 dropped.
   - FW3 carries added:
     - `StartupIcon` is unused and `IconSync` starts unseeded, so: seed it, or drop the global.
     - The misplaced comment in `fit_width_tiny_rooms` (`core/models/measure.rs` ~171).
2. **Carried items from progress.md added to KNOWN-GAPS:**
   - `run.sh`'s pkill relies on the daemon's argv path, and `--real-home` leaves `run_dir` in `$TMPDIR`.
   - A busy lock reader can see an empty holder.
   - Quota popover `Act` / `Refresh` are lost without a subscriber, and the picker fold still mutates the panel in render.
   - Icon previews are kept in memory (RSS).
   - There is no glass contrast pair for the plate glyph.
   - `fit_width_by`'s unified semantics: one extra char when the last char is wider than "…"; empty when even "…" does not fit.
3. **Parity preamble path:** `scripts/run.sh --real-home` is now `crates/app-gpui/scripts/run.sh --real-home`.
4. **Parity hand-check preamble:** it now tells the reader to export `GPUI_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target` before bundling or running, to avoid a cold rebuild into `~/.cache`.

**Gates:** main `cargo fmt --all -- --check` ok; `check-standalone.sh` ok. The bundle test was not rerun, because `bundle.sh` is unchanged.
