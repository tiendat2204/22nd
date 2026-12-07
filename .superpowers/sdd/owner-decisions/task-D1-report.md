# Task D1 report: `osc_notify` defaults to All (Rex parity)

- Branch `rx-d1`, base gpui-port 4ecc7bb, worktree `D:/bai tap/22nd-rx-d1`.
- Commit `b82ad44` notify: terminal notifications default to all tabs (Rex parity). Not pushed.

## Change

`crates/notify/src/config.rs`: `#[default]` moves from `OscNotify::Agents` to `OscNotify::All`, and the
doc comments say so. No new setting, field, variant or message. Protocol and `HANDOFF_VERSION` are unchanged.

## Tests

Red → green:
- `config::tests::osc_notify_defaults_to_all` (notify, new). It checks three things: `NotifyConfig::default().osc_notify == All`;
  a `notify.json` without the key loads as `All`; a file with `"osc_notify":"agents"` still loads `Agents`.
  Before the fix it failed with `left: Agents, right: All`. After the fix it passes.

Changed (each still tests what it meant to test):
- `config::tests::notify_matrix_defaults` (notify): asserts the default is `All`. It pins the defaults.
- `config::tests::notify_matrix_loads_per_field` (notify): an unknown value (`"sometimes"`) falls back to the
  default, which is now `All`. The assert message says so.
- `config::tests::old_notify_json_round_trips` (notify): an old file without the key loads `All`, and saving it
  writes `"osc_notify": "all"`.
- `policy::tests::notice_agents_only_drops_shell_sessions` (notify): sets `Agents` explicitly. It relied on the
  default to drop a shell's notice.
- `workspace::tests::program::notices::notice_from_shell_dropped_under_agents_only` (core): sets `Agents`
  explicitly through `notify.update_config`. It relied on the default to stay quiet for the shell pane.
- `osc_dropdown_writes_notify_json` (app-gpui, `crates/app-gpui/tests/settings_window.rs`): the starting value is now `All`.
  The click sequence gets one more step and ends on `Agents`, then waits for the saved file to say `Agents`. Before this change it
  ended on `All`. With `All` as the default, a missing `notify.json` also loads as `All`, so that final check could
  pass even when nothing was written. **Not run here (needs the Mac).**

Unchanged, checked:
- The other policy and core notice tests either set `All` explicitly or use agent sessions. They pass unchanged.
- Nothing else in app-gpui depends on the default. The settings page labels ("Off / Agent tabs / All tabs") do not mention a default.

## egui unaffected

Terminal notices are gated by `Features::osc_notices` in two places:
- `WorkspaceCore::poll_program` (`crates/core/src/workspace/program.rs:159`) returns early unless the flag is on.
- `NotifyGlue::notices` (`crates/core/src/notify.rs:672`) returns early unless `self.osc` is set (`self.osc = f.osc_notices` in `set_features`). `osc` starts `false`.

`WorkspaceCore` starts with `Features::NONE` (`osc_notices: false`, `crates/core/src/workspace/core.rs:348`). Only app-gpui calls
`set_features(Features::GPUI)`. egui never calls it, so egui posts no OSC notices whatever `osc_notify` says.
egui's settings do not show `osc_notify`.

## Persistence

`osc_notify` is written to `notify.json` even when it is at the default. `NotifyConfig::save` serializes the whole struct
(no `skip_serializing_if`), and `old_notify_json_round_trips` asserts that the key is present. Saves happen only through
`NotifyGlue::update_config`, that is, on a user edit:
- gpui: Settings → Notifications (matrix or dropdown).
- egui: Settings → Notifications and General → keep awake.

Nothing writes the file at startup. So:
- **No `notify.json`, or a file written before A0** (no `osc_notify` key): the user gets **All**.
- **Any notify setting changed in either app since A0 landed on gpui-port**: the file holds `"osc_notify": "agents"`,
  even if the user never touched the dropdown. That user **keeps Agents**. Per the brief, there is no migration.
- From now on, a save at the default writes `"all"`.

## Docs

- `README.md`: OSC 9 / 777 pass through from all tabs by default, like Rex; they can be limited to agent tabs or turned off.
- `docs/handoff/gpui-parity.md`: P52 says "default All tabs like Rex" and lists `osc_notify_defaults_to_all`.
- Not edited: `docs/handoff/KNOWN-GAPS.md` (the controller's). `docs/handoff/2026-12-07-session-handoff.md:190` is a dated handoff
  that still says "defaults to agents only"; I left it as history.

## Gate (Windows, worktree `D:/bai tap/22nd-rx-d1`)

- `cargo fmt --all -- --check` (root): clean.
- `cargo fmt --all -- --check` (`crates/app-gpui`): clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, exit 0.
- `cargo test --no-fail-fast -p twenty2nd-notify -p twenty2nd-core`:
  - notify: `test result: ok. 59 passed; 0 failed`.
  - core lib: `test result: FAILED. 752 passed; 8 failed`. The 8 are exactly the known G30 tests:
    - `settings_fixture_round_trips_bytes`
    - `layout_fixture_round_trips_bytes`
    - `layout_pane_cwd_is_optional`
    - `daemon_exe_is_sibling`
    - `shell_spec_adds_shim_env`
    - `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`
    - `plan_covers_every_leaf_in_order`
    - `lock_refuses_second_holder`

    `notice_from_shell_dropped_under_agents_only` passes. No flakes.
- gpui cross-clippy, run in `crates/app-gpui`:
  `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`.
  Result: `Finished`, exit 0.

## Run on the Mac

- `crates/app-gpui/tests/settings_window.rs::osc_dropdown_writes_notify_json` (changed, not run here).
- GPUI gate from the handoff: in `crates/app-gpui`, run `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Manual: with gpui, the window unfocused or another pane focused, run `printf '\e]9;hello\a'` in a plain shell. With no `notify.json`
  (or one without the key) it now posts. With `"osc_notify": "agents"` in the file it posts nothing.
