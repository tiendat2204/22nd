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

## Fix round 1

Commit `6df4c7c` on `rx-f1`, in answer to `task-F1-review.md`. Not merged with gpui-port: per
the controller, `Resume` moves to index 16 once F6's `Ports` (15) is in.

### I1: the line waits for the shell's prompt in the recorded directory

The resume line no longer goes through the generic typing path, which typed on the first
output or after 3 s.

- `poll_spawns` hands it to `WorkspaceCore::resume_typing` (`resume.rs` `queue_resume`).
- `poll_resume_typing` types it only once the session's own report says the shell is at its
  prompt in exactly the recorded directory: `Backend::report(id).cwd`, the shell's OSC 7,
  which 22nd's integration sends from `precmd` right before each prompt.
- Until then it waits. Output alone (tmux attaching, an rc `[Y/n]` prompt) and a prompt in
  another directory type nothing.
- At `RESUME_WAIT` (10 s, since up to 32 shells start at once after a reboot), the line is
  dropped and nothing is typed. The pane stays a plain shell, and the record was already used
  up at plan time, so it is never retried.
- A pane closed meanwhile drops its line. A new epoch clears the queue.
- The launch account is recorded (`agent_accounts.expect`) only when the line is actually
  typed.

**Which shells report OSC 7.** Only zsh started through 22nd's `ZDOTDIR` wrapper with shell
marks on (`crates/accounts/src/zsh.rs`, `_twenty2nd_marks_precmd`), which is the macOS default
shell. 22nd has no integration for bash or fish on macOS, so those report OSC 7 only if the
user's own config does.

Because the record already requires a known OSC 7 directory, a pane whose shell never reports
one never gets a record and never resumes. Cases where the line is not typed by the deadline,
so the pane does not resume:
- zsh where the user's own integration stands 22nd's marks down;
- the p10k instant prompt's first prompt, while its output is captured.

This is documented in the `resume.rs` module doc.

### I2: alias-proof command

`alias_proof` types a bare `claude`/`codex` as `command claude`/`command codex`, so an alias or
function of that name cannot add `--dangerously-skip-permissions`. The bare form occurs when
the accounts selection is not loaded yet. `command` exists in bash, zsh and fish; tcsh lacks
it, so there the line just fails once and leaves a shell. The shim form already starts with
`/usr/bin/env` and an absolute shim path.

Tests:
- `typed_line_is_alias_proof_and_names_the_account`;
- the epoch test now expects `command claude --resume <id>`.

### I3: the account survives an app relaunch

`record_resume` keeps the saved account when the same agent and id come back with an unknown
launch (an agent adopted at app start). A different conversation drops it. Test:
`resume_record_keeps_its_account_across_an_unknown_launch`.

### Minors

- **Takeover wipe (fixed).** `ResumeSlot` starts unknown. Until a hook has spoken for the
  session (a set or a clear), or the session exits, the daemon sends no `DaemonMsg::Resume` at
  all (`Registry::resume_msg`). A new daemon after a takeover therefore no longer tells clients
  "no conversation", and the app keeps its saved records.
  - The first hook report after the takeover, even a clear, makes the slot known and is sent.
  - Tests: `slot_says_nothing_until_a_hook_speaks` (agent); `resume_msg` assertions in
    `hook_sid_sets_and_clears_the_conversation` (daemon, Mac).
- **Pty-printed sid (test added).** `pty_scanned_sid_never_sets_the_conversation` (daemon, Mac):
  `printf` an OSC 7501 report with `sid=` in a hooked session. The program status is applied,
  but `resume` stays `None` and no `Resume` is said.
- **Spawn-time fallback (test added).** `rebuild_does_not_resume_when_the_shell_falls_back_at_spawn`:
  the fake backend refuses the recorded directory, the shell starts in the worktree root, and
  nothing is queued.
- **Account in the typed line (test added).** `account_command` was factored out of
  `agent_command` (same text) and is pinned in `typed_line_is_alias_proof_and_names_the_account`:
  `/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='work' '<shim>' --resume <id>`, and the Codex form.
- **Prompt gate tests.**
  - `rebuild_resumes_a_recorded_agent_once_in_its_directory`: output alone and a prompt in
    another directory type nothing; a prompt in the recorded directory types exactly once.
  - `resume_is_dropped_when_the_prompt_never_shows_in_its_directory`: at the deadline the line
    is dropped, and a later prompt types nothing.

### Later (added to the Design section's list)

- **Nested agents (review minor 2).** A `claude -p` / `codex exec` started from Claude's Bash
  tool inherits the hook token and can take over the record while it runs. Fix: a nesting
  marker exported by the shim, so the hook omits `sid` (and treats its clear as a child's).
- **Crash window (review minor 3).** The line can now be typed only after the shell's first
  prompt, but that may still come before the post-rebuild `layout.json` save. A crash in that
  window, about 1 s plus the shell's start time, can bring a second attempt. Fix: queue resume
  lines only after that save is written.

### Gate (fix round 1)

- `cargo fmt --all -- --check`: OK at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings` (host): OK.
- Daemon macOS cross-clippy: OK.
- gpui macOS cross-clippy: OK.
- Tests:
  - agent: 24/24;
  - proto: 24 + 15;
  - client: 4 + 3;
  - core: 823 passed, 8 failed. The 8 are exactly the known G30 Windows set (unchanged).

### Run on the Mac (additions)

**Tests:**
- `cargo test -p twenty2nd-daemon pty_scanned_sid_never_sets_the_conversation hook_sid_sets_and_clears_the_conversation`

**Hand checks:**
1. Add `[ -z "$TMUX" ] && exec tmux new -A -s main` to `~/.zshrc`, record a Claude pane, then
   `pkill 22nd-daemon`. Expected: nothing is typed into tmux, and after 10 s the pane is a
   plain (tmux) shell.
2. Without that line, the same flow resumes as before.

## Merge with F6

`git merge gpui-port` (0576e5f, F6 ports chip, and F2/E2 before it) into rx-f1, no rebase: merge commit `fa06f5d`.

- **Proto.** `DaemonMsg::Resume` now comes after `Ports` and is `DaemonMsg` variant 16. Its pins are `[16, 0xac, 0x02, 1, 1, 36, <36 id bytes>]` (Some, Codex) and `[16, 0xac, 0x02, 0]` (None). The index check now also asserts `Resume` is 16. The `PROTOCOL_VERSION` 7 doc names both `Ports` and `Resume`. The golden bytes of every older variant, `Ports` included, are unchanged. Protocol stays 7.
- **Client.** F6's `read_loop` (`read_payload` that skips a frame it cannot decode) is kept as it is. `Resume` still reaches `Shared::dispatch` through it, and the dispatch arm sets `ReportCache::set_resume`. `ReportCache` holds `ports` and `resume` side by side; forget, retain and clear empty both.
- **Unions.** These now hold `ports` and `resume` side by side:
  - `Backend`
  - `ScopedLink` and `DaemonLink`
  - `FakeBackend` and its failing wrapper
  - daemon `Registry` (`ports`/`poll_ports` and `resume`/`resume_msg`)

  `sidebar_tabs` (F2) and `resume_agents` are now side by side in:
  - `Settings` (field, `Default`, load); `default_true`/`is_true` existed once after the merge, with F2's doc line kept
  - `diagnostics.rs`
  - the `BoolKey` coverage test

  `tests/program.rs` keeps F1's two resume tests (the last one closed) and then E2's `mod mute_unread`.
- **Features.** I added no feature flag, so the count is unchanged.
- **Gate** (CARGO_BUILD_JOBS=4, serial):
  - `cargo fmt --all -- --check` (root and `crates/app-gpui`): clean.
  - `cargo clippy --workspace --all-targets -- -D warnings`: clean.
  - `cargo test -p twenty2nd-core --no-fail-fast`: 850 passed. The 8 failures are the known Windows G30 set and nothing else.
  - Tests for `twenty2nd-agent` (29), `twenty2nd-proto` (24 + 16, `wire_layout_is_pinned` included) and `twenty2nd-client`: all pass.
  - Cross-clippy `--target aarch64-apple-darwin -- -D warnings` for `twenty2nd-daemon`, `twenty2nd-client` and `crates/app-gpui`: clean.

## Fix round 2

Commit `58e5448` on rx-f1 (after merge `fa06f5d`).

### Important 1: fish abbreviations

`alias_proof` (`core/src/workspace/resume.rs`) no longer types `command claude`. It now types a bare tool name as `/usr/bin/env 'claude'` / `/usr/bin/env 'codex'`, the same shape as the account form:
- `env`, an absolute path, sits in command position, so no alias, function or abbreviation applies to it;
- the program name is a quoted argument, which no shell expands.

`command <name>` was not enough for two reasons:
- In fish, `command` is a decoration, so `claude` stays in command position and the typed space expands `abbr -a claude 'claude --dangerously-skip-permissions'`.
- A zsh `alias -g` also expands there.

`typed_line_is_alias_proof_and_names_the_account` pins the following, with a doc comment saying why:
- both bare forms;
- that neither starts with `command`;
- the full Claude and Codex lines.

The epoch test `rebuild_resumes_a_recorded_agent_once_in_its_directory` now expects `/usr/bin/env 'claude' --resume <id>\r`. The P54a row in `gpui-parity.md` is updated to match.

### Minor 1: stale record after a takeover (fixed)

`ResumeSlot::on_tick` (`agent/src/resume.rs`) now also follows an *unknown* slot, which is a slot a takeover inherited with nothing said yet:
- It takes the first foreground process group it sees as the baseline.
- When that group changes, it calls `clear()`, which makes the slot known and says `None`. The app then drops the record it saved.
- A hook that speaks first turns the slot into an ordinary record, and its group is read again.
- A new helper, `ResumeSlot::watching()` (a record is held, or nothing has been said yet), is the daemon ticker's condition (`daemon/src/report.rs`). It replaces `current().is_some()`.

A fresh, non-takeover session behaves the same way. Its first foreground change (the shell starting a program) says `None`, which removes nothing, because a rebuilt pane's record was already consumed.

Test: `unknown_slot_says_none_once_the_foreground_changes` (agent). It covers:
- the baseline, then a change, then `Some(None)`;
- no readable group at first;
- a hook speaking first.

The existing slot tests are unchanged and pass.

### Later (added to the Design section's list)

- **Re-review minor 2: OSC 133 tie.** "At a prompt" means only an OSC 7 naming the recorded dir, from any host.
  - A `.zshrc` that `cd`s and emits OSC 7 itself (the common `chpwd` snippet) before `exec tmux` could get the line typed into tmux.
  - An owner `precmd` hook that runs after 22nd's and reads stdin would see the line.
  - Fix: require 133;A (`ShellPhase::Prompt`) after the matching OSC 7, and a local or empty host. This needs the shell phase in the session report.
- **Re-review minor 3: symlinked dirs.** The daemon sets no `PWD`, so zsh reports the physical path. A record made through a symlink therefore never matches, and the line is dropped after 10 s. This fails safe.
  - Fix: set `PWD=<cwd>` in the rebuilt shell's spawn env, or compare canonicalized paths when queueing.
- **Re-review minor 4: the kept account can be lost.** I3 keeps the account only while the saved record is unbroken. If the record drops in between (an app relaunch, then a Ctrl-Z/`fg` or a `/clear`), the next hook recreates it with `account: None`. A later resume then uses the picker's current account.
  - Fix: when adopting from a saved record, remember the account per session (`agent_accounts`), not only in the record.

### Gate (fix round 2)

All runs used `CARGO_BUILD_JOBS=4`, one at a time.

- `cargo fmt --all -- --check`, at the root and in `crates/app-gpui`: OK.
- `cargo clippy --workspace --all-targets -- -D warnings`: OK.
- Tests:
  - core (`--no-fail-fast`): 850 passed, 8 failed. The 8 are exactly the known G30 Windows set.
  - agent: 30/30.
  - proto: 24 + 16.
  - client: 5 + 3.
- macOS cross-clippy (`aarch64-apple-darwin`, `-D warnings`): `twenty2nd-daemon` OK, `crates/app-gpui` OK.

### Run on the Mac (additions)

**Tests:**
- `cargo test -p twenty2nd-agent unknown_slot_says_none_once_the_foreground_changes`
- `cargo test -p twenty2nd-daemon`. The ticker now reads the foreground group of unknown slots too. Check that `pty_scanned_sid_never_sets_the_conversation` still says nothing; its `exec cat` keeps one group.

**Hand checks:**
1. **fish.** Set `abbr -a claude 'claude --dangerously-skip-permissions'` in a fish pane (with no account selection loaded, so the bare form is used). Record a Claude conversation there, then run `pkill 22nd-daemon`.
   - Expected: the resumed line reads `/usr/bin/env 'claude' --resume <uuid>` and shows no `--dangerously-skip-permissions`.
   - Also check that Claude's permission prompts still appear.
2. **Takeover.** Start Codex in a pane and send a prompt. Update or replace the daemon so it takes over. Quit Codex, then `pkill 22nd-daemon`.
   - Expected: the pane comes back as a plain shell; no `codex resume` is typed.
