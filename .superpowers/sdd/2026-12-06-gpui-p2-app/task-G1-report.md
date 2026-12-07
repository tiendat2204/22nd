# Task G1 report: app-gpui workspace, window, theme, fonts, keymap, menu, instance lock, daemon gate, quit guard, Harness

**Status: DONE.** One commit `ac13b03` on branch `gp-g1` in `../22nd-gp-g1`. Its parent is `gpui-port` at `5732a78` (C3 and C10 merged). Nothing was pushed or merged.

Commit message: `app-gpui: workspace, window, theme, keymap, menu, instance lock, daemon gate`, followed by a blank line and the Co-Authored-By line.

## Harness backend: gpui `test-support` (the preferred choice)
- gpui `test-support` builds at pin `ce8287d` with Command Line Tools only. It is a dev-dependency (`gpui` with `font-kit` and `test-support`), so `tree -e normal` stays clean. No `dispatch_event` fallback was needed.
- `tests/support/mod.rs` runs on `TestAppContext` and `VisualTestContext`. It has the brief's API: `new`, `open`, `mount`, `keys`, `type_text`, `ime`, `click`, `drag`, `release_outside`, `run_until_idle`, `advance`, `render_count`, `read` and `backend`. Additions:
  - `open_in_process`, `open_gate(kind, ConnectFn)`, `open_with(Begin)`
  - `click_on(selector)`, `bounds_of`, `has_element`, which use gpui `debug_selector`s
  - `wait_until` (real time, for retry threads)
  - `update_root`, `read_entity`, `add_session`
  - `prompt`, `answer_prompt`, `quit_requested`, `refused`, `windows`, `has_main_window`
- Harnesses are serialized by a process-wide mutex, because `design::theme::t()` is a process global.
- Gaps in gpui's test API, and how G1 works around them:
  1. **IME.** No public path reaches the platform input handler from a test. New `src/ime_probe.rs`: a view that takes text calls `ime_probe::register(&entity, cx)` when it gains focus, and `Harness::ime` drives `replace_and_mark_text_in_range`, `replace_text_in_range` and `unmark_text` through it. **G1b and G3 must call `register` in their text field and terminal.** `type_text` uses the real input-handler path.
  2. **Appearance flip.** The test window's `simulate_appearance_change` is crate-private. `Root::set_system_dark` is the observer's own code path, and the test calls it directly. The production hookup is `cx.observe_window_appearance`.
  3. **Quitting.** `TestPlatform::quit` does nothing, so `app::quit_app` sets a `Quitting` global before `cx.quit()`.
  4. **Close button.** The window close button goes through `on_window_should_close` → `QuitGuard`. It cannot be triggered from tests (crate-private), so it is checked by hand.
- `tests/harness.rs` proves the Harness end to end on a mounted probe view: a `Terminal`-context binding, typing, Telex-style IME (`v` → `vi` → `việ`, then commit `việt`), click, drag, and release outside.

## What was built
- `crates/app-gpui` is its own workspace: package `twenty2nd-gpui`, binary `22nd-gpui`, the `async-task` patch, `publish = false`. Its `Cargo.lock` was seeded from the chrome spike's, so nothing in gpui rebuilt.
- I added **`src/lib.rs`**, which was not in the file list. Integration tests need a library target; `main.rs` is a thin wrapper.
- Modules:
  - `color`: demultiplies to `gpui::Rgba` / `Hsla`.
  - `palette`: `Palette::of` (plate = fg at alpha 20 in Dark, 18 in Light) and `contrast_pairs`. The pairs are the title row, the main area, the wiring banner, and the gate headline, body, detail, button and busy button.
  - `fonts`: registers Doto, Plex Mono Regular, Bold and SemiBold, and Lucide. `MONO = "IBM Plex Mono"`, `ICON = "lucide"`, `DOTO = "Doto"`.
  - `waker`: `waker_for`, plus `waker_in`, a window-aware variant that the gate retry uses.
  - `keymap`: 44 actions, `command_of`, `action_for`, `view_key_of`, `keystroke`, `bindings`, `install`.
    - Every Mac command chord is bound in `Workspace`; `OpenSettings` and `Quit` are global.
    - Shifted aliases core also accepts: `cmd-}`, `cmd-{`, `cmd-|`, `cmd-+`, `cmd-shift-=`, and `cmd-k` for the launcher.
    - `Find` / `FindNext` / `FindPrev` are bound in `Terminal` and `Find`, `CopySelection` (`cmd-c`) in `Terminal`.
    - `Copy` and `Paste` are defined but not bound; G3 binds them.
  - `menu`: About 22nd, Settings… (⌘,), Quit 22nd (⌘Q, dispatches `Quit`).
  - `settings_store`: a `SettingsStore` entity plus the `GlobalSettings` global.
  - `title_drag`.
  - `running`: the placeholder (title row, empty main area, banner). Its terminal count is `backend.sessions().len()` until G5a.
  - `gate_view`: the band uses `design::band` colours; Retry / Retry upgrade / Connecting…; Run without daemon only when the daemon is unreachable.
  - `stage::Root`: `Stage<Running>`, `QuitGuard`, theme from `SettingsStore` plus window appearance, resolved before the first frame. It handles `Quit` on the root element, and the global `Quit` handler defers to the main window's guard. Startup takes `stage::Begin` (`Ready(Wiring)` | `Gate(DaemonGate)`).
  - `app`: `Boot` (with injectable process list and wiring), `start`, `main_window_options`, `quit_app`, `request_quit`, and the refusal window with its prompt.
- Startup order is as the brief says:
  1. `Paths::from_env` and `ensure` (in `main`).
  2. `instance::acquire`. If the lock is busy, or `legacy_running` is true, the app does not keep the lock and refuses: one stderr line, one `22nd.log` line, a small window with `prompt(Warning, "22nd is already running", detail, ["Quit"])`, then quit.
  3. `ThemeStore::load_all`, then `Settings::load`, then `startup_variant`. The variant is stored as the global `StartupIcon` for G10, which owns the Dock icon PNGs.
  4. `wiring::make`.
  5. Open the main window.
- `scripts/cargo.sh` applies the target-dir rule. `scripts/run.sh` builds the daemon in the main workspace (release), builds 22nd-gpui release, copies the daemon next to it, and runs under a temp `TWENTY2ND_HOME` unless `--real-home` is given. Env vars: `GPUI_TARGET_DIR`, `MAIN_TARGET_DIR`.

## C3 swap (controller-approved temporary bridge, now removed)
- I started before C3 merged, with a temporary read-only `prefs_bridge`.
- After C3 merged I rebased onto `gpui-port` and deleted the bridge and its `serde_json` dependency.
- `SettingsStore` now wraps `core::prefs::settings::{Settings, SharedSettings, Prefs}`. Startup uses `ThemeStore::load_all` and `app_icon::startup_variant`.
- The Harness uses `core::fake_backend::FakeBackend`.
- No `TODO(C3)` sites remain.

## Edits outside app-gpui (minimal and additive except where noted)
- `Cargo.toml`: `exclude = ["vendor", "crates/app-gpui"]`.
- `crates/core/src/instance.rs`, new, plus `pub mod instance`:
  - `Frontend`, `InstanceLock`, `Acquired`, `acquire`, `legacy_running`, `lock_path`.
  - Also **`busy_message(holder)`**, shared by both frontends. Example: "Another 22nd window is open: 22nd-gpui (pid 42). Quit it first."
  - The lock file is never truncated before the lock is ours.
- `crates/core/src/daemon/gate.rs`: `with_connect` and `ConnectFn` are now `pub`, so the Harness can inject the retry's connect function.
- `crates/core/src/prefs/settings.rs`: **moved** `scheme_override` / `scheme_override_from` and their test here from `crates/app/src/theme.rs` (move-never-copy). The egui side re-exports `scheme_override`.
- `crates/design/src/band.rs`, new: **moved** the error band colours here from `crates/app/src/daemon_gate.rs`, with the contrast test. egui's `daemon_gate.rs` now uses `c32(band::…)`.
- `crates/app/src/main.rs`: takes the lock after `paths.ensure()`. When busy: one `eprintln!` line, one `22nd.log` line, exit code 3. If the lock file cannot be opened, the app fails open with a stderr line. `fail_open_log` is no longer limited to `cfg(windows, test)`.
- Lucide: `scripts/patch-lucide-m.py` (idempotent fontTools script) mapped U+006D to glyph 1 in place in `crates/design/assets/fonts/lucide-22nd.ttf`. Doc lines were updated in `design/src/{fonts,icons}.rs`.
  - **`crates/ui/tests/icons.rs`**: the test that the egui font covers exactly the icon set now also expects `'m'`. egui never draws that glyph, because Lucide only ever comes after fonts that have their own `m`.
  - **Finding:** without the patch, gpui's `add_fonts` fails for the whole batch ("Could not load an embedded font"). So one bad font would drop Doto and Plex too. Checked by running `bundled_fonts_load` against the unpatched font.

## Tests
- Core: `lock_refuses_second_holder`, `legacy_running_matches_exact_name`, `busy_message_names_the_other_app`, `scheme_override_value` (moved).
- Design: `band_text_is_dark_themes_and_reads`.
- app-gpui unit tests (9):
  - `hsla_demultiplies`, `opaque_and_transparent`
  - `palette_plate_is_fg_at_20_and_18`, `contrast_pairs_meet_4_5`
  - `keystroke_names`, `every_listed_command_has_a_binding`, `actions_round_trip_and_view_keys`
  - `waker_coalesces_bursts`: 3 turns of 100 wakes from a thread give exactly one `on_wake` per turn.
  - `bundled_fonts_load`: a unit test over the real CoreText `gpui_apple::AppleTextSystem` (a dev-dependency), so no `--self-check` was needed. It checks the families are listed and that each one resolves to a font other than the fallback.
- Smoke tests (9):
  - `main_window_options`, `gate_retry_hands_over_wiring`, `gate_in_process_is_explicit` (Unreachable offers the opt-in; Refused does not)
  - `quit_in_process_asks_and_daemon_never_asks` (asks / cancel / asks again / quit; no terminals quits at once; with the daemon it never asks)
  - `auto_scheme_follows_window_appearance`, `legacy_egui_process_blocks_start`
  - `a_held_lock_blocks_start_and_names_the_holder`, `idle_renders_stay_flat`, `a_settings_change_applies_live`
- Harness test: 1 (`harness_drives_a_mounted_view`).
- GPUI Gate, all clean: fmt, clippy `--all-targets -D warnings`, test (19 passed), `build --release` (13.3 MB binary), and both `tree` greps empty.
- Main Gate, all clean:
  - fmt
  - all three clippy lines (including `x86_64-pc-windows-msvc`)
  - `cargo test --workspace --no-fail-fast`: **1626 passed, 0 failed**
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 543 passed
  - core/design `cargo tree` checks empty
  - `check-standalone.sh` ok
- Launch check (temp `TWENTY2ND_HOME`, everything I started was quit afterwards; I deleted `22nd/target/release` and the copied daemon):
  - `scripts/run.sh`: the window opens, traffic lights sit in the title row, the daemon is spawned.
  - With no daemon next to the binary, the gate band shows Retry and "Run without daemon".
  - A second instance on the same root shows the "22nd is already running" prompt naming `22nd-gpui (pid …)`, writes the log line and the stderr line, and does not open a main window.

## Concerns
1. **Shared main target dir is racy across worktrees.** Cargo hashes path dependencies by their workspace-relative path, so `crates/design` in different worktrees writes the same artifact files in `/Users/admin/WebstormProjects/22nd/target`. Another agent's build gave me spurious "no `band` in `twenty2nd_design`" errors with the unit reported as Fresh. I worked around it by touching `core`/`design` before each gate run. Expect parallel tasks to see phantom errors (or phantom passes).
2. The Harness `ime` needs views to call `ime_probe::register` (G1b/G3). The appearance flip uses the `Root::set_system_dark` hook, not a simulated platform appearance change.
3. The window close button → guard path, title drag and double-click zoom are checked by hand only (P1 "H drag").
4. `running::start`'s terminal count calls `backend.sessions()` on the UI thread at quit time. That is placeholder behaviour until G5a.
5. `StartupIcon` is set but not used yet (G10).
6. `cmd-c` is bound to `CopySelection` in `Terminal`; the terminal clipboard `Copy` / `Paste` bindings are G3's decision.

---

## Fix round 1 (commit `324a3b7`, on top of `ac13b03`)

### Changes
- **Important: the legacy-process check now runs only on the default data root.**
  - New `core::instance::is_default_root(root, platform, env)` is pure. It is true when `root == data_root_for(platform, env without TWENTY2ND_HOME)`.
  - `Boot` has a new field `default_root: bool`. `Boot::production` computes it from the process environment.
  - `app::start` runs `legacy_running` only when `default_root` is true, and runs it **before** `acquire`, so a refusing gpui never touches `app.lock` (minor 2).
  - A lock-aware egui on the same root is still caught by `Busy`.
- **Minor 1, `ime_probe`.**
  - It holds a `WeakEntity`; `drive` returns `false` once the view is gone.
  - The global and its behaviour sit behind a new cargo feature `test-support`. Without the feature, `register` is a no-op and `drive` returns `false`.
  - The tests turn the feature on through a self dev-dependency: `twenty2nd-gpui = { path = ".", features = ["test-support"] }`. Normal and release builds don't have it, and `clippy --lib --bins` without the feature is clean.
- **Minors 4 and 5, `scripts/run.sh`.**
  - Both binaries are copied into a per-run directory, made canonical with `pwd -P`, instead of the shared `$GPUI_TARGET_DIR/release`.
  - The canonical path matters because the daemon sees its own path resolved (`/private/var/…`). With the uncanonicalized path, a first try leaked the daemon; I caught that and killed it by hand.
  - The EXIT trap stops the daemon by its unique path (`pkill -f "^$run_dir/22nd-daemon"`, waits up to 2 s, then `-9`), then removes the temp home and the run directory.
  - `--real-home` keeps the run directory, because the daemon outlives the app as in the bundle.
- **Minor 6, a new test `keymap::every_binding_parses_back_to_core`.** Every binding, including the hand-typed view keys and the alternatives, parses back through `Key::ALL` and `key_name` to `command_for_on(Mac, …)` / `view_key_on(Mac, …)` with the same command or view key.
  - It caught a real bug: `cmd-}`, `cmd-{` and `cmd-|` had no Shift, so core maps them to nothing.
  - They are now `cmd-shift-}`, `cmd-shift-{` and `cmd-shift-|`.
- **Optional items, both done.**
  - The moved `scheme_override_value` test now sits below `use super::*;` in `core/src/prefs/settings.rs`.
  - `BUTTON_BG` moved to `design::band::BAND_BUTTON`. `band_text_is_dark_themes_and_reads` also checks text and detail on the button, both ≥ 4.5.

### Tests covering the fixes
I wrote these first and watched them fail: core did not compile without `is_default_root`, the smoke tests did not compile without `Boot::default_root`, and the keymap test failed on `cmd-}`.
- `core::instance::tests::only_the_default_root_is_default`
- `smoke::a_legacy_process_does_not_block_another_data_root`: process list `["22nd"]` on a non-default root → the main window opens, no prompt.
- `smoke::legacy_egui_process_blocks_start`: now sets `default_root = true`, and also asserts that `app.lock` was never created.
- `keymap::tests::every_binding_parses_back_to_core`

### Commands and output
- app-gpui, through `scripts/cargo.sh` with `GPUI_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target`:
  - `fmt --all -- --check`: ok
  - `clippy --all-targets -- -D warnings`: clean
  - `clippy --lib --bins -- -D warnings` (without `test-support`): clean
  - `test`: unit 10, harness 1, smoke 10 — all pass
  - `build --release`: ok
  - both `tree` greps: empty
- Main workspace, with `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target` and `core`/`design` touched before each run (the shared-target race):
  - fmt ok; all three clippy lines clean (including `x86_64-pc-windows-msvc`)
  - `cargo test --workspace --no-fail-fast`: **1627 passed, 0 failed** (+1 from `only_the_default_root_is_default`)
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 543 passed
  - core/design `cargo tree` checks: empty
  - `scripts/check-standalone.sh`: ok
- `scripts/run.sh` launch check (temp home): the app and the daemon ran from `/private/var/…/22nd-gpui-run.XXXX/`. After `kill -TERM` of the app, the trap stopped the daemon and removed both temp directories; afterwards `pgrep` found nothing and no directory was left. I deleted `22nd/target/release` afterwards.
