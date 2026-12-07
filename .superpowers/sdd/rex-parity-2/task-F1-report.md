# Task F1: program resume (report)

Branch `rx-f1`, worktree `D:/bai tap/22nd-rx-f1`, base gpui-port 978b175. Commit `97d8815`.

## Design

**Built (MVP).** After a daemon restart or a reboot, the existing layout rebuild now restarts
Claude Code and Codex panes with their conversation, the Rex way. The flow:

1. **Hook to daemon.** `22nd-daemon hook` (`crates/agent/src/hook.rs`) appends `sid=<uuid>` to
   the OSC 7501 body it already sends. For Claude the id is `session_id` (present on every hook
   event). For Codex it is `thread-id` from the `notify` payload (`agent-turn-complete` only).
   An id that is not a canonical UUID is never sent. `SessionEnd` still sends `state=clear` with
   no id.
2. **Daemon.** Only on the hook path (token-matched, `daemon/src/hook.rs`) does
   `twenty2nd_agent::resume::update_of` read `sid`. It never reads `sid` from OSC 7501 scanned
   from pty output, so a program cannot plant an id. Each session keeps a `ResumeSlot` in
   `ReportState`. The record is cleared by:
   - a root `state=clear` (Claude's `SessionEnd`: exit, `/clear`, `/resume`);
   - the child's exit;
   - the terminal's foreground process group changing after the record was set. This covers
     the agent quitting, crashing or being suspended, and is what clears Codex, which sends no
     end event.
3. **Proto.** I appended `DaemonMsg::Resume { session, resume: Option<ResumeRef> }`. The
   daemon sends it right after every `Report` (attach, list, change, unpark reply).
4. **Client and core.** `ReportCache` keeps the daemon's last word per session.
   `Backend::resume` returns `None` until the daemon has spoken, so a reconnect never wipes a
   saved record. With `Features::program_status` (gpui) and the setting on, `poll_program`
   keeps `LayoutFile::pane_resume` (pane id to `{agent, id, cwd, account?}`):
   - `cwd` is the pane's OSC 7 directory. A conversation with no known directory is not kept.
   - `account` is the launch account from `AgentAccounts`, so a multi-account user resumes in
     the config dir that holds the conversation.
   - The field is optional and never written empty. A bad entry is dropped on its own when the
     file is read. Entries are pruned to live panes.
5. **Rebuild** (`rebuild.rs`). `rebuild_plan` attaches a pane's record only when the record's
   directory is absolute, exists and is exactly the directory the shell will start in. On a
   match, the shell is spawned as today and the launcher's own command is typed into it once
   the prompt shows (the existing `type_when_ready` path), with the resume arguments added:
   - Claude: `/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='<acct>' '<shim>' --resume <uuid>`
   - Codex: `… resume <uuid>`

   This reuses `agent_command`, which I factored out of `launch_agent` unchanged. When the
   agent exits, the pane is left at the user's shell in that directory. The status line says
   "(resuming N agents)" instead of "(agents need restarting)".

**Rex safety rules, where each is enforced:**
- **One attempt:** `apply_rebuild` removes every planned, dropped or skipped pane's record
  before spawning. Only a new hook report from the resumed agent records it again. Covered by
  the test `rebuild_resumes_a_recorded_agent_once_in_its_directory`: after a second restart,
  nothing is typed.
- **Never as root:** `resume_typed` checks `twenty2nd_agent::resume::running_as_root()`
  (`geteuid() == 0`).
- **Directory:** two checks.
  - At plan time, the record's directory must equal the planned cwd and pass `is_dir`.
  - At spawn time, if the saved cwd failed and the shell fell back to the worktree root,
    nothing is typed.
- **Flags:** 22nd never reads argv, so no flag of the original launch is known or carried.
  The typed line is the launcher command plus the fixed allowlist `--resume`/`resume` and the
  id (`resume_args`). `--dangerously-skip-permissions` can never appear.
- **Ids:** `twenty2nd_proto::ResumeId` accepts only canonical `8-4-4-4-12` hex. The check is
  enforced at every entry point:
  - the hook, before sending;
  - the daemon, before storing;
  - postcard decode (`serde(try_from)`);
  - `layout.json` load.

  No shell metacharacter can reach the typed line. The account id is `AccountId`-validated
  and quoted, as for the launcher.

**Setting.** `resume_agents` defaults to on (Rex's default) and is not written while on, so
the settings-v1 fixture is unchanged. It is a `BoolKey`: the palette shows "Toggle resume
agents", so no new `Command` was needed. It has a gpui-only Interface-page row,
"Resume agents" (`INTERFACE_EXTRA_LABELS`), and is listed in `diagnostics.rs`. When off,
nothing is recorded and nothing is resumed.

**egui** is unchanged. Recording needs `Features::program_status` and resuming needs
`Features::rebuild_layout`, both gpui-only. Windows has no hooks, so it never gets records.

**Left for later:**
- OSC 7577 (the generic resume protocol).
- Resume rules for other programs.
- Carrying allowlisted flags of the original launch (would need argv, which 22nd avoids).
- Recording at `SessionStart`: today the first record arrives with the first prompt. So a
  freshly resumed Claude that receives no prompt before another restart is not resumed again.
  This is by design (one attempt), and an empty conversation could not be resumed anyway.
- Records do not cross a daemon takeover; the next hook event restores them.
- A tiny window remains: if the app crashes between typing the resume line and the next
  `layout.json` save, a second attempt can happen.

## Proto (exact append)

- `DaemonMsg::Resume { session: SessionId, resume: Option<ResumeRef> }` is variant **15**,
  appended after `Unparked`. `PROTOCOL_VERSION` stays 7.
- New types in `proto/src/resume.rs`:
  - `ResumeRef { agent: AgentKind, id: ResumeId }`;
  - `ResumeId`, a newtype string that validates on deserialize.
- The golden bytes of existing variants are unchanged. New pins in `wire_layout_is_pinned`:
  `[15, 0xac, 0x02, 1, 1, 36, <36 id bytes>]` and `[15, 0xac, 0x02, 0]`.
- Nothing reachable from `HandoffMsg` changed; `HANDOFF_VERSION` stays 4.
- If F6's `Ports` merges first, the controller should reorder so that `Resume` follows it
  (the only fix is the golden index).

## Files

| Crate | Files and changes |
|---|---|
| proto | `src/resume.rs` (new); `msg.rs` (variant, version doc); `lib.rs`; `tests/proto.rs` |
| agent | `src/resume.rs` (new: `update_of`, `ResumeSlot`, `running_as_root`); `hook.rs` (`sid`) |
| daemon | `hook.rs`, `report.rs` (slot, clearing, announce), `conn.rs` and `park.rs` (send `Resume` after `Report`), `registry.rs` (`resume`) |
| client | `backend.rs` (`Backend::resume`, default `None`); `reports.rs` (cache); `daemon.rs` (dispatch) |
| core | `workspace/resume.rs` (new: record type, command building, `record_resume`, `resume_typed`); `layout.rs` (`pane_resume`); `program.rs` (record each tick); `rebuild.rs` (plan, consume, type, message); `tabs_ops.rs` (`agent_command` factored out of `launch_agent`); `daemon/link.rs`, `fake_backend.rs` (forwarding); `prefs/settings.rs`, `prefs/actions.rs`, `settings_nav.rs`, `diagnostics.rs` (setting) |
| app-gpui | `settings_window/pages/interface.rs` (toggle row); `tests/settings_window.rs` |
| docs | `docs/handoff/gpui-parity.md` row P54a |

## Tests (red → green)

Honest note: the tests were written alongside the code, not strictly before it, so none was
seen failing for the right reason before its code existed. These went red during the work
and green after a fix:
- `only_the_recorded_existing_directory_resumes` (Windows paths are not absolute);
- `layout_pane_resume_round_trips_and_drops_bad_entries` (CRLF fixture bytes);
- `rebuild_resumes_a_recorded_agent_once_in_its_directory` (the second restart needed a new
  epoch).

`message_names_rebuilt_dropped_and_skipped` was only updated for the new message argument.

- **proto:**
  - `resume::tests::only_canonical_uuids_parse` (injection-like and flag-like strings
    rejected);
  - `deserializing_checks_the_id`;
  - `wire_layout_is_pinned` (new variant pinned).
- **agent:**
  - `hook::tests::conversation_id_is_reported_only_as_a_uuid`;
  - `resume::tests::hook_bodies_set_clear_or_keep`;
  - `resume::tests::slot_follows_the_agent_in_the_foreground`.
- **client:** `reports::tests::resume_is_unknown_until_said`.
- **core, command construction, allowlist and validation (`workspace::resume::tests`):**
  - `command_is_the_launcher_command_and_the_allowlisted_args_only`;
  - `only_the_recorded_existing_directory_resumes`;
  - `records_check_the_id_and_account_when_read`;
  - `account_of_a_launch`.
- **core, layout round-trip:** `layout::tests::layout_pane_resume_round_trips_and_drops_bad_entries`.
- **core, one attempt, directory, setting (`tests::epoch`):**
  - `rebuild_resumes_a_recorded_agent_once_in_its_directory`;
  - `rebuild_does_not_resume_with_the_setting_off`;
  - `rebuild_does_not_resume_when_the_directory_is_gone`.
- **core, recording:** `tests::program::resume_records_follow_the_daemon`.
- **core, setting:**
  - `prefs::settings::tests::resume_agents_defaults_on_and_is_not_written_on`;
  - `actions` palette and coverage tables;
  - `settings_nav` label and search tests;
  - the `diagnostics` report test.
- **daemon** (written, runs on the Mac): `hook::tests::hook_sid_sets_and_clears_the_conversation`.
- **gpui** (written, runs on the Mac): `settings_window::resume_agents_toggle_writes_settings`.

## Gate

- `cargo fmt --all -- --check`: OK at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings` (host, target `f1`): OK, exit 0.
- `cargo clippy -p twenty2nd-daemon --all-targets --target aarch64-apple-darwin -- -D warnings`
  (target `mac-check`): OK.
- gpui cross-clippy (`crates/app-gpui`, `aarch64-apple-darwin`, target `gpui-mac-check`): OK.
- `cargo test -p twenty2nd-core -p twenty2nd-agent -p twenty2nd-proto -p twenty2nd-client`:
  - agent 23/23, proto 24 + 15, client OK;
  - core 819 passed, 8 failed. The 8 are exactly the known G30 Windows set:
    `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`,
    `layout_pane_cwd_is_optional`, `daemon_exe_is_sibling`, `shell_spec_adds_shim_env`,
    `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
    `plan_covers_every_leaf_in_order`, `lock_refuses_second_holder`.

## Run on the Mac

**Tests:**
- `cargo test -p twenty2nd-daemon hook_sid_sets_and_clears_the_conversation`
- `cargo test -p twenty2nd-daemon` (report/hook/conn suites, for the extra `Resume` frame after
  `Report`)
- `cargo test -p twenty2nd-core -p twenty2nd-agent -p twenty2nd-proto -p twenty2nd-client`
  (the 8 G30 tests should pass there)
- in `crates/app-gpui`: `cargo test --test settings_window resume_agents_toggle_writes_settings`
  and the `flows` suite

**Hand check:**
1. With agent hooks on, start Claude in a pane (and Codex, with the Codex hook opted in), `cd`
   to a subdirectory first, and send one prompt.
2. Run `pkill 22nd-daemon`.
3. Expected: the pane comes back in that directory, types
   `/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='…' '…/claude' --resume <uuid>`, and continues the
   conversation. Quitting the agent leaves a shell. A second `pkill` without a new prompt gives
   a plain shell (one attempt).

**Verify on the Mac (unverified here):**
- that `codex resume <thread-id>` accepts the notify payload's `thread-id`;
- that the foreground-group clearing does not fire while Claude runs tools.
