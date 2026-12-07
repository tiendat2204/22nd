# Task G11 report: cross-flow tests, shot and idle probes, budget measurement

**Status:** DONE. Branch `gp-g11` in `/Users/admin/WebstormProjects/22nd-gp-g11`, base `e3754bf`. Not pushed or merged.

**Commit:** `32e97f6` app-gpui: cross-flow tests, shot and idle scripts, gpui budgets (with the Co-Authored-By trailer).

## Budgets (decision 9): all pass

Setup: `scripts/measure-rss.sh --no-build --idle 60`, release builds, 9 temp repos, 3 terminals. Runs were back to back, alternating egui and gpui. The machine was not fully quiet: other agents were building, with load average 1.6 to 3.6 during the final runs.

| run | app | app RSS | daemon RSS | sum (≤ 150 MB) | idle CPU app | idle CPU daemon |
|---|---|---|---|---|---|---|
| 1 | egui `22nd` | 115.0 MB | 7.5 MB | 122.5 MB | 0.56 % | 0.08 % |
| 1 | gpui `22nd-gpui` | 111.1 MB | 7.6 MB | **118.7 MB** | **0.20 %** | 0.10 % |
| 2 | egui (2 terminals: one ⌘T was lost) | 119.1 MB | 7.0 MB | 126.1 MB | 3.10 % | 0.10 % |
| 2 | gpui | 111.2 MB | 7.6 MB | **118.8 MB** | **0.50 %** | 0.10 % |

- **RSS:** gpui app + daemon is 118.7 MB, under the 150 MB budget. It is also below egui.
- **CPU:** gpui idle CPU is at or below egui's in every pair, so it is within egui + 0.5 pp.
- **Discarded first pair:** egui showed 17.0 % and gpui 1.18 % with load average 6.5 while builds ran. I report it but did not count it.
- **`idle.sh`** (3 repos, 3 shells, 60 s wait, 20–30 s sample): gpui 0.10–0.13 % CPU, daemon 0.13–0.20 %, RSS 118.7–125.4 MB.
- **Render counters:** flat except for the status line's minute clock. That clock draws one frame per minute boundary while the window is active, which matches egui's minute repaint. Recorded lines:
  - Over t=42–84 s: 0 frames.
  - At t=94 s: 1 frame (a minute boundary).
  - `idle.sh` therefore allows one frame per minute boundary in the sample. More than that fails the script.
- **Spike reference** (0.15 % idle, terminal p95 1.33 ms per frame): idle matches.

### G5a #8: the whole shell re-renders on every terminal output frame

I measured this with `idle.sh --output`: 3 shells each print a line every 20 ms, with the release build and `TWENTY2ND_GPUI_STATS=1`.
- **Frames:** about 52 per second. Root, shell and terminal each render once per frame; only the visible tab's terminal draws.
- **`Shell::render` time** (layout pass plus element tree), per 10 s window: p50 108–265 µs, p95 286–419 µs, max about 575 µs. The first window includes startup, with one 6.7 ms outlier.
- **CPU under load** (ad hoc copy of measure-rss with the same output loop, 20 s):

  | | egui `22nd` | gpui `22nd-gpui` |
  |---|---|---|
  | app CPU, run 1 | 32.0 % | 17.4 % |
  | app CPU, run 2 (window apparently not drawing) | 3.95 % | 3.40 % |
  | daemon CPU | about 4 % | about 4 % |

- **Verdict: within budget, no split needed.** The sidebar and status line were not split into cached views. That would also be unsafe: the FrameCache is written in render (G5a), and the spinner stops inside `.cached()` (G1b/G4).
- **Daemon RSS under output load** grew to 18–37 MB (scrollback). That is load, not idle.

### G10: Settings icon previews kept in memory (RSS)
From `shots.sh`:

| scheme | before Settings | Settings on Interface | after ⌘W |
|---|---|---|---|
| Dark | 112.4 MB | 114.6 MB | 114.7 MB |
| Light | 111.5 MB | 114.3 MB | 114.3 MB |

About 2–3 MB is retained after Settings closes. The total stays far below the budget, so I made no change.

### G9b: Settings redraws on every pump turn on the Accounts page (fixed)
- **Test result:** the new flow test `idle_with_settings_on_accounts_stays_flat` failed. Settings rendered 2 times in 10 s of idle Harness time, once per session-poll pump turn.
- **Fix** (`shell/pump.rs`): the pump keeps a fingerprint of what the Accounts page reads from the panel. It is the Debug text of `states`, `usage_model`, `busy`, `screen_notice`, `problem`, `has_dialog`, `can_pick` and `quota_updated`. The page refreshes only when that fingerprint changes, so a job, quota report or band still redraws it.
- **Result:** the test passes. No other Settings test regressed.

## Flow tests (`crates/app-gpui/tests/flows.rs`, 5 tests, all pass)
- **`launcher_then_find_then_settings_keep_keys_apart`:** three shells; ⌘T, type, Esc; ⌘F, type, Esc; ⌘,, type, ⌘W.
  - Each overlay keeps its own text, and no byte reaches any PTY.
  - ⌘W closes only Settings; all three panes stay.
  - Then "x" reaches only the focused pane.
- **`drag_tab_then_close_confirm_targets_the_moved_tab`:** three agent tabs; the first is dragged past the third and becomes active at index 2.
  - ⌘⇧W opens the Close band with agents 1, and nothing is killed before the answer.
  - Enter kills exactly the moved tab's session.
- **`telex_in_launcher_find_and_terminal`:** Telex compositions give "tiếng" in the launcher field, "Việt" in the find field and "việt" in the terminal.
  - The terminal's word is written once, to the focused pane only.
  - The fields' words never reach a PTY.
- **`idle_renders_stay_flat`:** launcher, find and Settings are opened and closed first, over three shells. Then 10 s of Harness time pass in 100 ms steps.
  - Root, shell and every view in every window (process-wide probe counters) stay flat.
- **`idle_with_settings_on_accounts_stays_flat`** (added): see G9b above.

### A flow failure, fixed in its module: find debounce busy loop (`crates/core/src/terminal/find.rs`)
- **Symptom:** `launcher_then_find…` hung at 100 % CPU in about 2 of 3 runs, in `advance(300 ms)` after typing in the find field.
- **Cause:** the find clock is `f64` seconds. A frame a rounding error before the 0.15 s debounce computed `wait ≈ 1e-12 s`, which became `Duration` 0. The view's timer fired at once and the debounce was still not due, so the same frame repeated without end on the test's fake clock.
  - In the real app this is only a brief spin until real time passes, but it is a real busy loop.
- **Fix:** `MIN_WAIT` = 1 ms. Every `repaint_after` the find bar asks for is at least 1 ms.
- **Test:** core test `a_frame_just_short_of_the_debounce_never_asks_for_a_zero_wait`.
- **Check:** after the fix, 5 of 5 full `flows` runs passed (about 20 s each).
- egui uses the same core type and benefits; its code is unchanged.

## What was added
- **`src/probe.rs`:**
  - Render counters: Root, Shell, Terminal and Settings. Each counts with one relaxed atomic add per render; there are 4 one-line call sites.
  - `TWENTY2ND_GPUI_STATS=1`: one stderr line `stats t=… root=… shell=… terminal=… settings=… shell_frames=… shell_us_p50/p95/max=…` every 10 s, with `Shell::render` timed.
  - `TWENTY2ND_GPUI_PRINT_WINDOW=1`: a stdout line `window main|settings <CGWindowID>` from AppKit's `windowNumber`.
  - Both are off by default and change no behaviour. Two unit tests.
  - `Shell::render` became a thin wrapper around `render_frame`, so the probe can time it.
- **`scripts/shots.sh`** (`--no-build`, `--out`, `--scheme`):
  - Dark and Light: workspace, launcher, find, CHANGES, Settings → Interface, and Glass (a second launch with `interface_style: glass`).
  - Keys go through System Events. Settings → Interface is reached by typing "interface" in the search, then Esc. gpui exposes no AX controls and System Events `click at` does not produce a mouse click, so the page list cannot be clicked.
  - Prints the app's RSS around Settings. Uses a temp home and HOME.
- **`scripts/idle.sh`** (`--wait 60`, `--sample 20`, `--output`):
  - `ps -o %cpu,rss` each second plus cumulative CPU, and the stats report lines.
  - Fails if the counters move more than the minute clock allows.
- **`scripts/probe-lib.sh`:** the shared launch code. It builds the daemon and the gpui app, copies both binaries into a per-run temp directory, creates 3 git repos (alpha has a dirty file for CHANGES), opens shells with ⌘T Enter, and stops only its own app and daemon.
- **`scripts/measure-rss.sh --app egui|gpui`** (default egui):
  - gpui builds through `crates/app-gpui/scripts/cargo.sh build --release`, copies the daemon next to `22nd-gpui` in the temp work directory, and starts it there.
  - It also honours `CARGO_TARGET_DIR` for the main release dir (needed with shared targets) and labels its output with the app name.
  - Everything else is unchanged.

## Screenshots (captured; the screen was unlocked)
- **Location:** `/Users/admin/WebstormProjects/22nd-gp/.superpowers/sdd/gpui/shots/`, 12 files: `p2-{dark,light}-{workspace,launcher,find,changes,settings-interface,glass}.png`.
- **Dark retake:** in the first full run the Dark launcher shot missed, because the window lost key status (traffic lights grey) and the launcher closed as designed. I re-ran `--scheme dark` and all six are good.
- **Not captured:** a Settings Interface shot without the search's page jump. The shot shows the full Interface page after Esc cleared the search.

## Gates
- **GPUI Gate** (shared target `22nd-gpui-target`):
  - fmt: clean; `clippy --all-targets -D warnings`: clean.
  - `test`: **348 passed, 0 failed** (was 341).
  - `build --release`: OK; both `tree` greps print nothing.
- **Main Gate:**
  - fmt: clean; clippy ×3 (all-targets, plain, Windows all-targets): clean.
  - `cargo test --workspace --no-fail-fast`: **1815 passed, 0 failed, 8 ignored** (was 1814).
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
  - No flakes in the final runs.
  - The main diff outside app-gpui is `crates/core/src/terminal/find.rs` and `scripts/measure-rss.sh`.
- **Cleanup:** `/Users/admin/WebstormProjects/22nd-gpui-target/release` deleted after the measurements. The main target's `release/22nd` (egui, needed for `--app egui`) was left in place.

## Concerns / notes for the controller
1. **The machine was not quiet:** load 1.6 to 6.5 from other worktrees' builds. The egui idle CPU varied widely (0.56 %, 3.10 %, and 17 % under heavy load). gpui never exceeded egui; the owner may re-run both commands on a quiet machine.
2. **First keystroke lost in Settings:** typing "interface" through System Events right after `set frontmost` gave "nterface" in the search. This is probably the activation race of osascript rather than an app bug, but the owner should check typing straight after ⌘, by hand.
3. **Colour scheme row ignores `TWENTY2ND_SCHEME`:** with `TWENTY2ND_SCHEME=light`, Settings → Interface shows "Colour scheme: Auto" (the saved value), not the override. This is cosmetic and probably the same in egui; G12 parity can note it.
4. **The minute clock draws once a minute while the window is active.** This is by design (egui parity), and `idle.sh` allows it.
5. **New script helper:** `probe-lib.sh` is an extra file beside the two scripts the brief named, to share the launch code.

## Owner hand checks
- Look at the 12 shots: decision 11 colours, the Glass tint in both schemes, and CHANGES colours.
- Run on a quiet machine: `scripts/measure-rss.sh --idle 60 --app egui` then `--app gpui` (export `CARGO_TARGET_DIR` and `GPUI_TARGET_DIR` when using the shared targets).
- Run `crates/app-gpui/scripts/idle.sh`; expect "ok: render counters flat".
- Run `idle.sh --output` to see the load numbers.
- Type straight into Settings right after ⌘, (concern 2).

## Fix round 1

**Commits** on `gp-g11`: `cd447bf` merges `gpui-port` (827b00c: FW3 + G12a); it merged cleanly with no conflicts. Then `483cc4f` app-gpui: G11 fix round 1 (accounts fingerprint by value plus minute, wall clock, frontmost-checked keys).

**After the merge:** `flows` passes, including `drag_tab_then_close_confirm_targets_the_moved_tab` (⌘⇧W, then Enter) with FW3's band ring.

### Important
1. **The Accounts fingerprint now compares values, not Debug text.**
   - **Problem:** the fingerprint was the Debug text of the panel's state. `states()` builds fresh `HashMap`s each call, so their iteration order changed between turns.
   - **Fix:** `shell/pump.rs` `AccountsSeen` is a struct compared with `PartialEq`, where `HashMap` equality ignores order. It holds `states`, `usage_model`, `busy`, `screen_notice`, `problem`, `has_dialog`, `can_pick`, `quota_updated` and the minute.
   - **Core change:** core's `ToolState` and `UsageModel` gained `PartialEq`. This is additive; every field already had it.
   - **Test:** `accounts_screen::an_idle_page_with_several_accounts_draws_only_when_the_minute_moves` uses 4 Claude accounts with statuses.
   - **Red check:** with the Debug-text fingerprint put back, it failed 3 of 3 runs ("an idle page draws nothing…"). With the fix it passed 3 of 3. With only 2 accounts the old fingerprint failed about 1 run in 3, which is why the test uses 4.
2. **The Accounts page's reset texts now age.**
   - **Wall clock:** new `src/wall_clock.rs` gives `wall_clock::now(cx)`, which is `SystemTime::now()` unless a `WallClock` global is set (tests set one).
   - **Redraw:** while the Accounts page is shown, the pump adds `wall_clock::minute(cx)` to `AccountsSeen`. That is one redraw per minute, like the status-line clock.
   - **Same clock for the text:** the page's `ScreenModel.now` reads the same clock, so "resets in …" and "resetting" follow it.
   - **Test:** same test as item 1. It moves the injected wall clock 10 minutes forward. Settings renders again on the next pump turn, and the 5h bar goes from "resets in 2h…" to "resets in 1h…".
4. **Keys go only to a frontmost app.**
   - **Scripts:** `probe-lib.sh` `keys()` and `measure-rss.sh`'s new `keys()`.
   - **AppleScript:** it brings the process forward, polls `frontmost of p` (40 × 50 ms), and raises an error, sending nothing, if the app never comes to the front.
   - **Split calls:** ⌘T and Enter are now two separate calls, each checked.
   - **Documented risk:** a RISK paragraph in both script headers says another app can still take the front between the check and the key, so do not use the machine while a script runs.

### Minors
5. **DAEMON read early:** `launch_app` and `measure-rss.sh` read `DAEMON` from `daemon.lock` right after the socket appears (waiting up to 5 s for the lock file), before the shell or window waits can fail. The cleanup therefore always stops the daemon.
7. **Idle tests isolated from the clock:**
   - `idle_renders_stay_flat` deactivates the main window before measuring. The status clock moves only while the window is active.
   - `idle_with_settings_on_accounts_stays_flat` sets a fixed `WallClock`.
8. **`idle.sh` checks for report lines:**
   - It prints FAIL and exits 1 when START or END is empty (no stats line).
   - `last_stats` tolerates no matches, so `set -e` no longer exits silently.
9. **Repo count vs decision 9:** decision 9 says "22nd repo, 3 terminals". `measure-rss.sh` registers 9 temp git repos by default (`--owner-repos FILE` registers real ones instead), and `idle.sh` / `shots.sh` register 3 temp repos. Every number in this report comes from temp repos, not from the 22nd repo itself.

### Gates
- **GPUI:**
  - fmt and `clippy --all-targets -D warnings`: clean.
  - `test`: **350 passed, 0 failed**.
  - The release build was used for a script smoke run, then `/Users/admin/WebstormProjects/22nd-gpui-target/release` was deleted again.
- **Main:**
  - fmt and clippy ×3: clean.
  - `cargo test --workspace --no-fail-fast`: 1817 passed, 1 failed, 8 ignored. The failure was `instance::tests::lock_refuses_second_holder`. It is untouched by this round, it passed on rerun (`-p twenty2nd-core --lib instance`: 4/4), and it ran while the app-gpui suite was running in parallel. I count it as a flake.
  - Light-scheme tests: 423 passed. `check-standalone`: ok.
- **Script smoke (release):**
  - `measure-rss.sh --no-build --idle 10 --app gpui`: 116.8 MB, 0.70 % (10 s only).
  - `idle.sh --wait 20 --sample 10`: flat, 118.0 MB, 0.10 %. One of its two ⌘T/Enter steps was not delivered (2 shells): the new frontmost check sent nothing rather than typing into another app.
  - No processes were left behind.

### Later (controller)
3. Re-run the budgets on a quiet machine, egui then gpui, two pairs. This is not done in this round.
