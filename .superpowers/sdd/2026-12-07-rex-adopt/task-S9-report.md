# Task S9 report: hook install through the shim, status, spawn env

Worktree `/Users/admin/WebstormProjects/22nd-rx-s9`, branch `rx-s9` (base `7e97cef`). Commit: see the end of this report. Not pushed.

This follows the plan's "Ruling 2026-12-07: hook transport" and the A0b amendments, not the brief's `/dev/tty` assumptions. The shim never exports a tty path. The token is never put on argv and never printed.

## What was done

### `crates/accounts/src/hooks.rs` (was an A0 stub)

- Constants:
  - `HOOKS_DIR = "agent-hooks"`
  - `CLAUDE_SETTINGS = "claude-settings.json"`
  - `CODEX_NOTIFY = "codex-notify"`
  - `CLAUDE_SKIP`: the spike's skip list. These are first-argument exact matches: `mcp auth doctor update upgrade install plugin plugins setup-token agents attach logs rm stop kill respawn purge import gateway auto-mode ultrareview -v --version -h --help`.
  - `CLAUDE_SKIP_ANY = ["--bg", "--background"]`
- Path helpers: `hooks_dir`, `claude_settings_path`, `codex_notify_path`.
- `claude_settings_json(hook_exe) -> String`. The JSON holds only `hooks`, with one command hook per event: UserPromptSubmit, PreToolUse, PermissionRequest, PostToolUse, PostToolUseFailure, Notification, Elicitation, Stop, StopFailure and SessionEnd (S5's table).
  - The four tool events carry `matcher: "*"`.
  - The command is `'<hook_exe>' hook claude`, single-quoted for sh.
  - `timeout` is 5 s.
  - The file holds no secret.
- `codex_notify_line(hook_exe)`: one line, `["<exe>", "hook", "codex"]`, as a TOML array with escaping done in Rust.
- `install_hooks(layout, hook_exe) -> Result<(), AccountError>`:
  - Creates `<root>/agent-hooks` with mode 0755.
  - Refuses a symlinked or non-directory dir, and a symlinked or non-file target.
  - Writes both files at 0644 through the existing `write_if_changed`, so an unchanged file keeps its mtime.
  - Writes nothing else.
- `hook_status(layout, hook_exe) -> HookStatus { Current, Outdated, Missing, Foreign }`. It only reads.
  - Missing: no dir, or no settings file.
  - Foreign: a symlink, a non-regular file, or content that is not ours. "Ours" means `{"hooks":…}` only, with every command ending in ` hook claude`.
  - Outdated: ours, but for another exe, with another mode, or with a stale or missing codex file.
  - Current: an exact match.
- The module docs record two consequences:
  - A user's own `--settings` comes later on the command line and replaces ours for that run. There is no status, and their hooks still work.
  - `-c notify=` replaces the owner's Codex `notify`, which is why the Codex hook is opt-in.

### `crates/accounts/src/shim.rs` (shim v2; `SHIM_MARKER` stays `22nd-shim v1`)

A block runs after `real` is found and before the system/account branch. It uses `set --` to prepend the flags, so both `exec "$real" "$@"` lines get the same treatment.

The block applies only when both `TWENTY2ND_HOOK_SOCKET` and `TWENTY2ND_HOOK_TOKEN` are non-empty, and `$root/agent-hooks` is a directory and not a symlink. With those met:
- **claude**: requires `TWENTY2ND_AGENT_HOOKS` to be **exactly** `$root/agent-hooks/claude-settings.json`, a regular file and not a symlink. The first argument must not be in `CLAUDE_SKIP`, and no argument may be `--bg` or `--background`. The shim then runs `--settings <file> "$@"`.
- **codex**: requires `TWENTY2ND_CODEX_HOOK = 1` and a regular, non-symlink `codex-notify` file with a non-empty first line. The shim then runs `-c "notify=<line>" "$@"`. `TWENTY2ND_CODEX_HOOK` is not added anywhere new; A0b's `codex_hook_env` sets it.
- **Socket and token**: when flags were added, the shim runs `export TWENTY2ND_HOOK_SOCKET TWENTY2ND_HOOK_TOKEN`. Otherwise it **unsets** them, so the session token reaches only an agent whose hooks are 22nd's. With neither variable set, argv is byte-identical to the old shim.

### Core

- `WorkspaceCore::feature_env` (`workspace/core.rs`) pushes `TWENTY2ND_AGENT_HOOKS=<accounts root>/agent-hooks/claude-settings.json`, under these conditions:
  - only when `features.agent_hooks` is on
  - only when an accounts home exists, because the shims live there
  - only when the path is UTF-8, because the shim compares it byte for byte
  - not on Windows, which has no shims until W3

  The core never sets the socket or the token.
- `WorkspaceCore::start_agent_hooks` (pub(crate)) is called from `set_features` and `set_accounts`, so the order of the two calls does not matter. With `agent_hooks` on, it resolves `core::daemon::wiring::daemon_exe()`, which is `bundle_paths::daemon_exe(current_exe)`. If that is an existing file, it calls the new `AccountsPanel::install_agent_hooks(exe)`.
- `AccountsPanel::install_agent_hooks` (`accounts/panel.rs`):
  - Runs once per run, on the accounts job thread, ordered after install. It never runs on the UI thread.
  - Does nothing without accounts.
  - Polled in `poll`. An error becomes a single status-line message.
- egui never calls `set_features`, so it never writes hook files or sets the variable.

## Tests (TDD note: tests were written alongside the code, not run red first)

- accounts `tests/hooks.rs` (8 tests, all with a temp root, a temp HOME and fake tools that print each argv item and whether the token is present, never its value):
  - `install_writes_only_under_data_root`. Canaries are `~/.claude/settings.json`, `~/.codex/config.toml`, `~/.claude.json` and an account dir's `settings.json`; their bytes, modes and ns mtimes are unchanged.
    - New entries appear only under `<root>/agent-hooks`, with modes 0755/0644.
    - A second install rewrites nothing.
    - A symlinked file or dir is refused, and its target is untouched.
  - `settings_json_names_the_hook_exe_and_events`: checks the exact event set and the matchers. A path with a quote and a space survives `sh` and splits into `<exe> hook claude`. The Codex TOML escaping is checked.
  - `hook_status_current_outdated_missing_foreign`
  - `shim_without_env_execs_unchanged`: no env, the file only, and the token only. For both tools the argv is identical and the token is not passed on.
  - `shim_adds_settings_for_claude_with_env`: covers the system and account exec lines, and shows that a user `--settings` stays after ours.
  - `shim_ignores_hooks_path_outside_root`: an outside file, another root's `agent-hooks`, an in-dir symlink, a `..` path, the dir itself, an empty value and a relative path. A symlinked file and a symlinked dir are also checked.
  - `shim_skips_listed_subcommands`: every `CLAUDE_SKIP` entry, `--bg` and `--background` anywhere, and exact-match-only.
  - `codex_hook_needs_opt_in`: values `0`, `""`, `true` and `yes` do not opt in, and `1` does. The opt-in leaves Claude's argv alone. With no socket or token nothing changes, and a symlinked notify file is ignored.
- accounts unit tests: `toml_string_escapes_quotes_backslashes_and_controls` and `ours_needs_only_hook_commands`.
- core:
  - `feature_env_names_hook_file_only_when_on`: covers off by default, GPUI without `agent_hooks`, and `agent_hooks` alone. It checks the spawn spec of a NewTab, that there are no accounts, and that the socket and token are never set by the core.
  - `install_agent_hooks_writes_under_the_root_once`: files under the temp root are `Current`. A second call is a no-op, the temp home stays empty, and a disabled panel does nothing.
- **Main Gate**:
  - `cargo fmt --check`: ok.
  - clippy ×3 (`--workspace --all-targets`, `--workspace`, Windows `--all-targets`; all `-D warnings`): clean. The first Windows run flagged a dead field and a needless return; both are fixed.
  - `cargo test --workspace --no-fail-fast`: 2025 passed, 2 failed. The failures were the egui `delete_band_focuses_cancel` and `exited_zoomed_session_clears_zoom`, plus a `twenty2nd-ui --doc` "extern location does not exist" error, which is a shared-target artefact. After a touch and rerun: `-p twenty2nd` 423/423 and the ui doctests are ok. These are known flakes or artefacts in code S9 did not touch.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
  - proto: 23 + 16 passed.
  - daemon `--test handoff --test client --test daemon`: 12 + 31 + 23 passed.
  - `git diff 7e97cef -- crates/app crates/ui`: empty.
- app-gpui (because core gained a method and `set_features` now installs hooks): fmt ok and clippy `--all-targets -D warnings` clean. For `cargo test`, see the addendum at the end.

## Deviations

1. **Second file `codex-notify`.** The brief's shim line puts `$hook_exe` into the shim. The shims are generated by `install_shims(layout)`, which has no exe, and changing its signature would touch `home.rs` and Track W tests. Instead, `install_hooks` writes the TOML array line (quoted in Rust) and the shim reads it. As a result, `HookStatus::Current` requires both files.
2. **Exact path instead of prefix.** The shim accepts `TWENTY2ND_AGENT_HOOKS` only when it equals `$root/agent-hooks/claude-settings.json`. That is stricter than "starts with `$root/agent-hooks/`" and needs no `..` handling.
3. **"Exports the socket and token" is implemented as pass-through or unset.** The daemon (S7) puts them in the session env. The shim exports them only to an agent it adds hooks to, and unsets them otherwise. Hooks are also added only when both are present, so in-process sessions, old daemons and sessions without a token keep the old argv.
4. **Install trigger in core.** `start_agent_hooks` is called from `set_features` and `set_accounts`, and the work goes through a new `AccountsPanel::install_agent_hooks`. The plan allowed "session_accounts.rs or the accounts start path"; this is the start path. The `Startup` fn-pointer struct is unchanged.
5. A foreign *regular* file at our path is overwritten by `install_hooks`, because the path is 22nd-owned. Symlinks and non-files are refused.

## Concerns

- **S7 interface, unverified end to end.** S7 was not merged into my base. Its worktree shows `crate::hook::prepare_spawn(&mut spec.command, hook_socket)` in `Registry::spawn`. Per the hook-transport research, this is expected to add `TWENTY2ND_HOOK_SOCKET` and `TWENTY2ND_HOOK_TOKEN` (`twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV}`, with the token from `HookToken::to_hex`) **when the spawn env carries `TWENTY2ND_AGENT_HOOKS`**. S9 relies on exactly those names and on that trigger.
  - The end-to-end test (a real daemon spawns a shell, the shim adds `--settings`, a fake claude runs the hook, and the client sees the report) still needs to be written after S7 merges. It is not in this commit.
- If S7 keys token issue off something else, `feature_env` would need that too. The core side is one line.
- `start_agent_hooks` uses `daemon_exe()` of the running binary. In a dev run that is `target/debug/22nd-daemon`, so the settings file names the dev daemon until the next run from the bundle rewrites it (`write_if_changed`).
- `TWENTY2ND_AGENT_HOOKS` is set even before the file is written, for the first shells of a run. The shim then sees no file and changes nothing, so the first shell of the very first run can start without hooks.
- Nested agents: an agent started from inside Claude's Bash tool goes through the shim again with the same token, so it reports to the same pane. This is the same stance as the research (the token routes reports; it is not a security boundary).

## Owner hand checks

- After S7 merges, open a gpui tab and check `claude` with `ps -o args`. Expected:
  - `--settings …/agent-hooks/claude-settings.json` comes first
  - no token appears on argv
  - a permission prompt shows "Allow Bash?" on the tab
  - your own `~/.claude/settings.json` hooks still run
- `claude --settings mine.json`: no 22nd status for that run, and your file works.
- `claude mcp list`, `claude --version` and `claude --bg …` run unchanged.
- Codex: with the opt-in off, `codex` argv is unchanged and your `notify` runs. With it on, `-c notify=[…22nd-daemon…]` is used, a turn completes as done, and your own `notify` does **not** run for that session (documented trade-off).
- `~/.claude`, `~/.codex` and `~/.claude.json` are unchanged after launching the gpui app. Check mtimes.

## Commit
- `d288b35 accounts: agent status hooks through the shim` (rx-s9, not pushed).

Addendum: app-gpui `cargo test`: 365 passed, 0 failed. The `crates/app-gpui/Cargo.lock` change from the build was reverted, as a path artefact.

## Follow-up: S7 token interface (rx-s7 b6b8f97)

Commit `d45d0b9 accounts: shim inherits the daemon's hook socket and token untouched`.

- The shim no longer exports or unsets `TWENTY2ND_HOOK_SOCKET` / `TWENTY2ND_HOOK_TOKEN`. It only **reads** them: flags are added only when both are present. The agent and its hooks inherit them untouched. Deviation 3 above is withdrawn.
- The core never sets them (S7 strips any client value anyway). `feature_env` supplies `TWENTY2ND_AGENT_HOOKS`, and A0b's `codex_hook_env` supplies `TWENTY2ND_CODEX_HOOK`. Either one makes the daemon issue the token. The doc comment is updated.
- Tests:
  - The fake tool now reports `TOKEN=same` only when the token arrives byte-identical.
  - Every case with a token (hooks applied, skipped, outside root, Codex without opt-in, socket and token alone) asserts `same`.
  - A new static check verifies the shim text has no `VAR=`, `export VAR` or `unset VAR` for either variable.
- Gate: fmt ok, clippy ×3 clean, `cargo test --workspace --no-fail-fast` 2035 passed and 0 failed, light 423, standalone ok.
- Still open: the end-to-end test (real daemon from rx-s7, then shim, `--settings`, hook, client report) waits for S7 to merge into gpui-port.

## E2E (after S7 merged; rx-s9 fast-forwarded to gpui-port a0b42a5)

Commit `3e30a28 accounts: S9 E2E through the daemon; _22_ shim vars, no-follow temp file, hooks only after shim install`.

- **`shim_hooks_reach_the_client_working_blocked_done`** (`crates/daemon/tests/daemon.rs`; `twenty2nd-accounts` is now a daemon dev-dependency):
  1. A real `22nd-daemon` runs on a temp `TWENTY2ND_HOME`, with a temp session `HOME`.
  2. `install_shims` and `install_hooks` write to that root, with the hook exe set to the built `22nd-daemon`.
  3. A session `sh -c claude` is spawned with `TWENTY2ND_AGENT_HOOKS`, and `PATH` = shims, then a fake agent.
  4. The fake agent checks that `$1 = --settings <file>`. It extracts the settings file's own `command` and `eval`s it with each event on stdin: UserPromptSubmit, then PermissionRequest(Bash), then Stop. Each event is gated on the test having seen the previous report.
  5. The client sees Working (app=claude), then Blocked (Permission, "Allow Bash?"), then Done.
  6. The screen shows only the agent's own lines, so the hook printed nothing. The temp `HOME` stays empty.
  7. Nothing goes to the network. The test passed 4 of 4 runs, in about 1 s each.
- **Review low 1:** every shell variable in the shim now has a `_22_` prefix (`_22_root`, `_22_id`, `_22_real`, `_22_d`, `_22_p`, `_22_dir`, `_22_hooks`, `_22_on`, `_22_f`, `_22_a`, `_22_notify`). An exported `f`, `id` or similar in the owner's env is no longer changed.
- **Review low 2:** `write_if_changed` first removes any stale temp file at the temp path; `remove_file` deletes a symlink without following it. It then opens the temp file with `create_new` (`O_EXCL`), `O_NOFOLLOW` and mode 0600 before the chmod. `libc` is a new unix dependency of accounts, and both lockfiles gain that one edge.
  - Test: `write_if_changed_never_follows_a_planted_temp_symlink`.
- **Review low 3:** `install_agent_hooks` now waits for the shim install.
  - If the install is still running, the request waits until it finishes.
  - If the install succeeded, the hook files are written then.
  - If the install failed, was deferred or panicked, the request is dropped, and a request made after that does nothing.
  - Test: `install_agent_hooks_skipped_when_the_shim_install_failed`, covering a request before and after the failure.
- **Gate:**
  - fmt ok. clippy ×3 clean.
  - `cargo test --workspace --no-fail-fast`: 2108 passed, 2 failed. The failures were term `dim_flag` and usage codex `timeout_kills_the_group…`, both timeouts under load, plus a `ui --doc` shared-target artefact. After a touch and rerun: session 23/23, codex 7/7, ui doc ok.
  - light 423. standalone ok. proto 23+16. daemon handoff/client/daemon 12+38+24. app-gpui fmt, clippy and test 365/365.
