# Task E6: Copy Debug Info (survey item 23, section (b) item 6)

Branch `rx-e6` (worktree `D:/bai tap/22nd-rx-e6`). Base: gpui-port 9e9c6dd. Not rebased.

## Commits

- `49e9bfd` gpui: Copy Debug Info copies a report without paths (Rex client.debug.copy)
- `4eaadb8` Merge gpui-port into rx-e6 (E3, E4, E5, E7, F4). Conflicts were resolved as the
  controller asked:
  - order after `NavigateForward`: `BalanceSplits`, `SplitBestFit`, `ReloadKeybindings`,
    `CopyDebugInfo`;
  - `copy_debug_info` is appended to `IDS` and to the golden list;
  - `CopyDebugInfo` is added to `PALETTE_ONLY` and to the explicit chordless `matches!` in
    `flows.rs`;
  - every `features.rs` arm is kept;
  - `Effects` keeps both `keybindings` and `copy_text`.
  - Post-merge gate: fmt OK; workspace clippy OK; core 801 passed with the 8 known G30
    failures; gpui cross-clippy OK.

## What and why

- **`crates/core/src/diagnostics.rs` (new).**
  - `report(&Facts) -> String` is a pure function over versions, states, counts and setting
    values. `WorkspaceCore::debug_info()` collects the `Facts` for it.
  - The report contains:
    - `update_check::RUNNING`, `PROTOCOL_VERSION`, `HANDOFF_VERSION`;
    - `term::engine_for_new_sessions()`. It is labelled "this process; the daemon picks its
      own" when a daemon runs the sessions, because the app is not built with the `ghostty`
      feature, so its answer can differ from the daemon's;
    - the daemon state and link, the epoch and the session count (from `daemon_row()`);
    - repo and worktree counts;
    - `std::env::consts::{OS, ARCH}`;
    - `Features` printed with `{:?}`, so a flag added later shows up without a change here;
    - each `Settings` field, listed by hand;
    - the `NotifyConfig` switches, `osc_notify` and the phase matrix.
- **Privacy.** No paths, worktree, repo or branch names, accounts or env values are read.
  - The reason in `ConnectionState::Lost(reason)` can contain a socket path, so the report
    only says "lost".
  - Unknown `settings.json` keys (`extra`) are counted, never shown.
  - As a last guard, the home dir (`core.home`) is replaced with `~` everywhere in the text.
    A root or blank home is skipped.
  - Theme ids are the only free text shown. If one is a path, the guard redacts it.
- **`Command::CopyDebugInfo`.**
  - Appended at the end of the enum, `GPUI_ONLY` and `PALETTE` (label "Copy debug info").
  - It has no chord and no hint on either platform.
  - Its `Features` switch is `full_palette`: it is palette-only, so it is reachable only from
    the full palette. This also keeps `gpui_only_commands_each_have_a_flag` (exactly one flag
    per command) true without a new flag.
  - It does not close an open CHANGES view.
- **`Effects.copy_text: Option<String>`.** `merge` lets the later value win.
  - Every `Effects` construction in the repo uses `..Default::default()`. egui (`crates/app`)
    compiles unchanged: workspace clippy is clean.
- **gpui.**
  - `keymap.rs` has a `CopyDebugInfo` action and table row. It gets no binding, because
    `chord_for` is `None`.
  - `shell/effects.rs` handles `copy_text` with `cx.write_to_clipboard(...)` and then
    `core.set_info("Debug info copied")`, which shows a `Notice::Info`.
  - `WorkspaceCore::set_info` (`undo_close.rs`) is now `pub`. It was private to Undo Close.
- **Tests changed for palette-only GPUI commands.**
  - `commands::gpui_only_commands_have_mac_chords` now takes a `palette_only` list. For it,
    the test asserts no chord and an empty hint on Mac and Windows.
  - `app-gpui/tests/flows.rs::no_keys_reach_ptys_from_new_chords` now skips commands that
    have no Mac chord. It used `expect`, which would panic on this one.

## F4 `keybindings.rs` (done in the merge `4eaadb8`)

`IDS` must cover every Command. At merge, append the entry below after `BalanceSplits` (or
wherever the merged `IDS` ends):

```rust
(Command::CopyDebugInfo, "copy_debug_info"),
```

Also add `"copy_debug_info"` to the expected id list in its test (near the
`"balance_splits"` entry).

## Tests red → green

- `diagnostics::tests::report_has_versions_state_and_platform` and
  `report_has_no_home_token_email_or_path` were run red against a stub (`report` returning `""`)
  and pass with the real body.
  - The leak test uses a fake home `/Users/fake-owner`, a fake token `sk-ant-oat01-FAKE…` and
    the email `owner@example.com`.
  - Those values sit in unknown settings keys, a theme id under the home dir, and a `Lost`
    reason that names a socket path and the token.
  - The test asserts that none of them, nor `secret-repo` or `api_token`, appears in the text,
    and that the theme id shows as `~/themes/mine`.
- `diagnostics::tests::redaction_skips_a_root_home` passes.
- `workspace::tests::commands::copy_debug_info_copies_a_report_without_paths` failed to
  compile before the command existed and passes now. It uses the rig with only `full_palette`
  on and CHANGES open, and checks:
  - the only effect is `copy_text`;
  - the text holds the protocol and handoff versions, `epoch: 1`, `repos: 1, worktrees: 2` and
    `full_palette: true`;
  - the text holds no `/r/app`, `app-x`, `main` or the rig's temp dir;
  - CHANGES is untouched.
- These existing tests still pass with the new command:
  - `gpui_commands_do_nothing_without_features`;
  - `default_features_are_none`;
  - `gpui_only_commands_each_have_a_flag`;
  - `palette_is_listed_plus_gpui_only`;
  - `launcher::palette_lists_gpui_only_commands`.

## Gate (Windows, `CARGO_BUILD_JOBS=4`, target `22nd-targets/e6`)

- `cargo fmt --all -- --check` (root and `crates/app-gpui`): OK.
- `cargo clippy --workspace --all-targets -- -D warnings`: OK.
- `cargo test -p twenty2nd-core --no-fail-fast`: 756 passed, 8 failed. The 8 are the known G30
  Windows failures: settings/layout fixtures ×3, `daemon_exe_is_sibling`,
  `shell_spec_adds_shim_env`, the login-path test, `lock_refuses_second_holder` and
  `plan_covers_every_leaf_in_order`.
- gpui cross-clippy (`crates/app-gpui`, `--target aarch64-apple-darwin`, `gpui-mac-check`): OK.

## Sample report (fake values, from the leak test)

```
22nd debug info
app: 9.8.7
protocol: 7
handoff: 4
engine: ghostty (this process; the daemon picks its own)
os: macos aarch64
daemon: running, lost
epoch: 42
sessions: 5
repos: 2, worktrees: 3
features: Features { program_status: true, agent_hooks: true, shell_marks: true, osc_notices: true, undo_close: true, rebuild_layout: true, full_palette: true, prompt_jumps: true, focus_history: true, activity: true }
settings:
  version: 1
  scheme: Auto
  ui_text_size: Medium
  interface_style: Classic
  dark_theme: ~/themes/mine
  light_theme: 22nd-light
  tint_with_theme: on
  tab_bar: Above, Always
  status_on_tabs: on
  coloured_tab_icons: Always
  pane_style: Comfortable
  pane_header: Always
  active_outline: Accent
  inactive_dimming: None
  font_size: 14
  improve_contrast: on
  cursor: Block, blink off
  reopen_on_launch: on
  quota: status bar on, warn at 80%
  updates: Stable, auto check on
  app_icon: Auto
  undo_close_secs: 30
  codex_hook: off
  unreadable: false
  unknown keys: 3
notify:
  notifications: on, claude on, codex on
  keep_awake: on
  osc_notify: All
  working: tab
  blocked: tab, notify, badge
  error: tab, notify, badge
  done: tab, notify, badge
```

(The settings held 3 unknown keys with a token, an email and a path. Only the count shows.)

## Run on the Mac

- `cargo test -p twenty2nd-gpui --test flows copy_debug_info_fills_the_clipboard no_keys_reach_ptys_from_new_chords`
- `cargo test -p twenty2nd-gpui --lib keymap` (`every_palette_command_has_an_action`,
  `every_binding_parses_back_to_core`)
- Hand check: open the palette (⌘K), type "debug", pick "Copy debug info". The status line
  should show "Debug info copied" as Info, not as a warning. Paste the clipboard into a text
  editor and check that it shows the versions and `daemon: running, connected`, with no
  `/Users/…` path and no repo or worktree name.

## Fix round 1 (`0b65d11`, after task-E6-review.md)

- **M1.**
  - `theme_id()` shows a theme id only if it is a built-in id
    (`twenty2nd_design::themes::builtins()`) or `imported-` followed by a non-empty run of
    `[a-z0-9-]`. Any other id shows as `custom`, so a path or a line break in a hand-edited id
    can no longer reach the report.
  - `redact_home` replaces the home only as a whole path: when it is followed by `/`, `\`, a
    line end or the end of the text. `/Users/al` now leaves `/Users/alice` alone.
  - Line end counts too, because the report has several lines, so a home at the end of a line
    is still redacted.
- **M2.**
  - `copy_on_select: on/off` is reported.
  - `report` destructures `Settings` with every field named and no `..`, so a new field breaks
    the build in `diagnostics.rs`.
  - `last_update_check: _` is the one field left out on purpose.
- **M3.** `run_shortcut` treats `CopyDebugInfo` as sessionless, so a rebound chord copies the
  report while reconnecting. The report then says `daemon: reconnecting`.
- **M4.** The core test sets `dark_theme` to `<core.home>/themes/x` through
  `r.core.settings`.
  - It asserts `dark_theme: custom` and that the rig's temp dir is absent.
  - It then sets `epoch_pending` and checks that `run_shortcut(CopyDebugInfo)` still returns
    the report, with `daemon: reconnecting` in it.
  - With theme ids filtered, nothing the core feeds `report` can hold the home any more. The
    `~` wiring through `debug_info()` stays as a guard, and the unit tests cover it directly.
- **Tests, red → green** (red was run against a pass-through `theme_id` stub):
  - new: `theme_ids_are_builtin_imported_or_custom` (it also checks the `copy_on_select` line);
  - new: `redaction_respects_segment_boundaries`;
  - updated: `report_has_no_home_token_email_or_path` now expects `dark_theme: custom`;
  - updated: `copy_debug_info_copies_a_report_without_paths`.
- **Sample report.** In the earlier sample, `dark_theme: ~/themes/mine` now reads
  `dark_theme: custom`, and a line `copy_on_select: off` follows `cursor:`.
- **Gate.** No gpui files changed in this round; I ran the cross-clippy anyway.
  - fmt: OK.
  - Workspace clippy: OK.
  - `cargo test -p twenty2nd-core`: 803 passed, 8 failed, all of them the known G30 set.
  - gpui cross-clippy (`aarch64-apple-darwin`): OK.
