# Task F1 review: program resume (rx-f1, 97d8815)

Reviewed: `git diff 978b175...rx-f1` (32 files, +1330/-54), against `f-batch.md` F1, `common.md`, the Rex rows of
`docs/research/2026-12-07-rex-adopt.md` and `task-F1-report.md`. The daemon and app-gpui were read, not run. I did
not run cargo; the author's gate lines are taken as reported.

## What was checked and holds

- **The id path is closed to injection.** `ResumeId` accepts only the canonical `8-4-4-4-12` hex form
  (`proto/src/resume.rs:27`). Every way in goes through that check: the hook before sending (`agent/src/hook.rs:118,124`),
  the daemon's `update_of`, postcard decode (`serde(try_from)`) and `layout.json` load (`lenient_pane_resume` drops a bad
  entry on its own). `update_of` is called only from the token-matched hook path (`daemon/src/hook.rs:122`); the
  PTY-scanned OSC 7501 path never reads `sid`, so a program cannot plant an id by printing. A program in the pane that
  holds the session's hook token can forge a report, but it can only choose a UUID, and it already runs as the user.
- **The rest of the typed line.** The command comes from `agent_command` (`tabs_ops.rs:409`), shared with the launcher:
  `/usr/bin/env`, the account id checked again with `AccountId::parse` and single-quoted, and the shim path from the
  accounts home (not from `layout.json`) with quotes, CR and LF refused. After it come only `--resume`/`resume` and the
  id. The record's `cwd` is never typed. It is only compared with the planned cwd and checked with `is_dir`, and the
  shell is told to start there.
- **One attempt.** `apply_rebuild` removes each planned, dropped and skipped pane's record before it spawns
  (`rebuild.rs:368,388`). The next restart's `due` is cloned from memory, so it holds no record. The second-restart test
  pins this. The crash window the author names exists and is about `SAVE_DEBOUNCE` (1 s) long (Minor 3).
- **Root, directory, flags.** `running_as_root()` uses `geteuid`. The directory is checked at plan time
  (`resume_for`: absolute, equal, `is_dir`). At spawn time, `started_in == cwd` (`rebuild.rs:426`) stops the typing when
  the shell fell back to the worktree root. No recorded argv exists, so no flag is carried over through the shim path.
  The bare-name path is the exception (Important 2).
- **Record lifecycle vs tools.** `tcgetpgrp` changes only when a job-control shell calls `tcsetpgrp`. Claude's Bash tool
  and Codex's exec runs are spawned without one, so a running tool does not drop the record. Quitting the agent clears
  it twice: through `SessionEnd`, and through the fg change back to the shell. Ctrl-Z drops it, and the next hook event
  sets it again. A child exit clears it.
- **Proto.** `DaemonMsg::Resume` is variant 15, after `Unparked` (14). The golden bytes are pinned and no existing pin
  changed. `HANDOFF_VERSION` stays 4, and `ResumeRef` is not reachable from `HandoffMsg`. A pre-F1 daemon never sends
  15, so the client's `resume()` stays `None` and keeps the saved records. A pre-F1 protocol-7 client cannot decode 15.
  That is accepted inside the unreleased 7 by the batch rule, and the app and daemon ship together.
- **egui unchanged.** Recording needs `program_status`, resuming needs `rebuild_layout`, and the palette rows need
  `full_palette`, all gpui-only. egui's `ReportCache` stores the `Resume` frames and never reads them. No file under
  `crates/app` changed.
- **Settings and fixtures.** `resume_agents` uses `default = true, skip_serializing_if = is_true`. The v1 settings
  fixture and `layout-v2.json` are untouched, and the new test reads the layout fixture and asserts that `pane_resume`
  is not written.
- **No writes** to `~/.claude`, `~/.codex` or `~/.claude.json`: the agent crate only changes the OSC body. Nothing
  logs the token. No new dependency was added (no `Cargo.toml` or lock change).
- **SharedCore.** The only gpui change is a settings row through `set(&store, …)`. It adds no new core access.
- **Seams with E2 (0d6e59a).** No semantic interaction. Mute lives in memory and is cleared by `on_new_epoch`, so a
  rebuilt (and resumed) pane comes back unmuted, as E2 documents. F1's typing reuses `poll_spawns`, where E2 moves a
  placeholder's mute to the real id, and F1 does not touch that block. `record_resume` runs at the end of
  `poll_program`, after E2's `ProgramTrack` reset. `git merge-tree gpui-port rx-f1` reports one textual conflict, in
  `crates/core/src/workspace/tests/program.rs`: both branches append tests at the end of the file. Keep both sides.

## Critical

None.

## Important

1. **The resume line can land in the wrong program and the wrong directory.** At `rebuild.rs:430` the line goes to the
   generic `type_when_ready` path (`spawn.rs:264-283`). That path types on the first non-blank cell, or after 3 s
   anyway. Nothing checks that the shell reached its prompt in the recorded directory.
   - Before F1 the rebuild typed nothing, and the launcher only types when the user asks. This line is typed with
     nobody watching, into up to 32 panes at once.
   - Scenario: `~/.zshrc` ends with `[ -z "$TMUX" ] && exec tmux new -A -s main`, a common setup. After a reboot each
     rebuilt pane's shell execs tmux, which attaches to the existing session and draws its screen. That output counts
     as "ready", so every recorded pane types
     `/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='…' '…/claude' --resume <uuid>\r` into tmux's active pane.
   - The result: Claude runs in that pane's directory, not the recorded one, which breaks the "cwd must be the recorded
     dir" rule. If that pane runs vim or another Claude, the bytes become input to that program.
   - Weaker variant: an rc prompt such as oh-my-zsh's update `[Y/n]` eats the first byte, and the rest of the line runs
     as `usr/bin/env …`.
   - Fix: give resume lines their own gate in `poll_typing`. Type only when `scoped.report(id).cwd` (the shell's own
     OSC 7, sent at its prompt) equals `rec.cwd`, and drop the line instead of typing it at the deadline. Every
     recorded pane had OSC 7, because the record requires it.

2. **The bare-name fallback lets the user's alias add `--dangerously-skip-permissions`.** When the record has no
   account and `accounts.selection_of(tool)` is `None`, `resume_typed` (`resume.rs:171`) falls back to `agent_command`'s
   bare `claude`/`codex` (`tabs_ops.rs:464`).
   - `selection_of` is `None` until the accounts list job finishes, and that job only starts after the install settles.
     The rebuild gate opens on the install alone, so at launch after a reboot this path is the likely one. The core
     test `rebuild_resumes_a_recorded_agent_once_in_its_directory` itself expects a bare `claude --resume <id>`.
   - Records without an account are common: every agent adopted at app start (Important 3).
   - Scenario: `alias claude='claude --dangerously-skip-permissions'` in `~/.zshrc`. After a reboot the interactive
     shell expands the alias, and the conversation resumes with permissions bypassed and nobody watching. The rule
     "drop `--dangerously-skip-permissions`" and the report's "can never appear" are then false. A shell function named
     `claude` can add any flag the same way.
   - Fix: in `resume_line`, prefix a bare name with `command ` (bash, zsh and fish skip aliases and functions with it),
     or refuse to resume unless the absolute-shim form was built.

3. **An app relaunch erases the recorded account, so multi-account users resume in the wrong account.** `record_resume`
   rebuilds the record on every tick, with `account: ResumeAccount::of(self.agent_accounts.get(id))`
   (`resume.rs:145`). At app start, `core.rs:375` `adopt`s every running agent as `Launched::Unknown`.
   - Scenario: Claude is launched with account `work` and the record says `{"account":"work"}`. The user quits and
     reopens 22nd, which is routine because the daemon outlives the app. On the first poll the record is rewritten
     with no account.
   - After a reboot, `resume_typed` uses the picker's current selection, say `personal`. Claude then runs
     `--resume <id>` in the other config dir, prints "No conversation found", and the conversation is not resumed. With
     the alias from Important 2, the bare path also adds skip-permissions.
   - This defeats the multi-account goal stated in the report ("so a multi-account user resumes in the config dir that
     holds the conversation").
   - Fix: in `record_resume`, when the saved record has the same agent and id and the new account is `None`, keep the
     saved `account`.

## Minor

1. **A daemon takeover wipes the saved records.** After a takeover, the new daemon's `ResumeSlot`s are empty, and the
   `List`/`Attach` replies send `Resume { resume: None }` with each `Report` (`conn.rs:562`). The client then stores
   `Some(None)`, and `record_resume` deletes every pane's record.
   - This contradicts the report's "a reconnect never wipes a saved record".
   - Scenario: an app update triggers a takeover while Claude sits idle at its prompt, and a reboot follows before the
     next prompt. Nothing is resumed. The failure is safe, but it is lost silently.
   - Fix: give the slot a "known since this daemon started" bit, and leave `Resume` out until a hook has spoken for the
     session.

2. **A nested agent takes over the record.** Agents started from Claude's Bash tool (`claude -p …`, `codex exec …`)
   inherit the pane's hook token, and their hooks are root reports with their own `sid`.
   - While the inner agent runs, the record names the inner, headless conversation. On its exit, the inner `SessionEnd`
     clears the record. The outer `PostToolUse` sets it again.
   - Scenario: the daemon restarts while Claude orchestrates a `codex exec` review. The rebuilt pane then types
     `codex resume <inner-thread>` instead of resuming the user's Claude conversation.
   - Fix: have the shim export a nesting marker when it starts an agent, and have the hook omit `sid` (and treat a
     clear as a child clear) when the marker was already set.

3. **The crash window can repeat.** After a rebuild, the consumed records reach disk only after the rebuilt shells
   resolve plus `SAVE_DEBOUNCE`, but the line is typed at the first output.
   - Scenario: the app crashes, or is force-quit, in that second. On relaunch the epoch on disk is still the old one,
     so `rebuild_on_bind` plans again from the file that still holds the records. A second `claude --resume <id>` then
     runs while the first is still alive in the adopted session.
   - Fix: queue the resume lines only after the post-rebuild `layout.json` save has been written.

4. **Test gap: "PTY-scanned OSC 7501 never sets the record" is not pinned.** This is the key trust property, and it is
   enforced only by `update_of` having a single caller.
   - Scenario: a later refactor routes scanned reports through the same helper. A
     `printf '\e]7501;state=working:app=claude:sid=<uuid>\a'` in any pane then plants a record, and every test stays
     green.
   - Fix: in `daemon/src/hook.rs` tests, write that sequence through the pty of a hooked session, `tick`, and assert
     `reg.resume(id) == None`.

5. **The tests miss the spawn-time fallback and the account path.** No test makes the saved cwd fail at spawn
   (`started_in != cwd`, `rebuild.rs:426`). No test checks the account that is recorded and then typed (the
   `TWENTY2ND_CLAUDE_ACCOUNT='<acct>'` form).
   - Fix: add an epoch test that removes the directory between plan and spawn and asserts nothing is typed. Add one
     that records `Launched::Account("work")` and asserts the typed shim line, and that keeps it after an `adopt`
     (pins Important 3).

## Verdict

**Needs fixes.** Important 1 to 3 block the merge. Each has a one-line fix: gate the typed line on the shell's OSC 7
cwd, prefix the bare name with `command `, and keep the saved account.

## Re-review (fix round 1 6df4c7c, merge fa06f5d)

Reviewed: `git diff 97d8815 6df4c7c` (the fixes), `git diff 0576e5f...rx-f1` (the whole delta against the current
gpui-port), and the report's "Fix round 1" and "Merge with F6". The daemon and gpui were read, not run. I did not run
cargo; the author's gate lines are taken as reported.

### What holds

- **I1, prompt gate: fixed, with tests.** Resume lines no longer use `typing`. `poll_spawns` sends a line with
  `resume_cwd` to `queue_resume` (`spawn.rs:242-248`). `poll_resume_typing` (`resume.rs:239-268`) types it only when
  `scoped.report(id).cwd` equals the recorded dir. It drops the line on deadline (10 s), when the pane closes, and on a
  new epoch (`core.rs` `resume_typing.clear()`). The launch account is recorded only when the line is typed.
  - **No stale report can satisfy the gate.** The new sessions are fresh, and the client clears `ReportCache` on an
    epoch change (`client/daemon.rs:585-590`).
  - **The tmux case is closed.** The wrapper emits OSC 7 only from `precmd` (`accounts/src/zsh.rs:69`). An rc that
    `exec`s tmux never reaches `precmd`. tmux does not forward an inner pane's OSC 7, and inner shells do not see
    `TWENTY2ND_SHELL_MARKS` (it is unset).
  - **An rc `[Y/n]` prompt is safe.** It runs before `precmd`, so nothing has been typed yet.
  - **The comparison is safe.** `Path ==` compares components, so a trailing `/`, `//` or `.` is normalised, and
    nothing else is. Both sides come from the same OSC 7 decode. A symlinked dir can only make the paths differ, which
    fails safe (Minor 3).
  - **Tests.** The epoch tests cover: output alone, a prompt in another dir, the right dir typing once, the deadline
    dropping the line, and the spawn-time fallback.
- **I2, account form: safe.** `/usr/bin/env NAME='acct' '<shim>' --resume <uuid>` puts an absolute path in command
  position and quotes the shim. No alias, function or abbreviation applies to it in zsh, bash or fish.
- **I2, bare form in zsh and bash: correct.** `command claude` skips aliases (only the first word is alias-expanded)
  and functions. fish is the exception (Important 1 below).
- **I3: fixed, with a test.** `record_resume` keeps the saved account when the agent and id match and the launch is
  `Unknown` (`ResumeAccount::of` → `None`, `resume.rs:74`). A different conversation drops it. Covered by
  `resume_record_keeps_its_account_across_an_unknown_launch`.
- **Old minors.**
  - Minor 1 (takeover wipe) is fixed: `ResumeSlot::known`, and `resume_msg` returns `None` until a hook has spoken or
    the session has exited.
  - Minors 4 and 5 now have tests: `pty_scanned_sid_never_sets_the_conversation`, the spawn-fallback epoch test and the
    account line in `typed_line_is_alias_proof_and_names_the_account`.
  - Minors 2 and 3 are deferred and documented.
- **Merge fa06f5d.**
  - **Proto.** `Ports` keeps index 15, and its pin `[15, 0xac, 0x02, 0]` is unchanged. `Resume` is 16 with its own
    pins and an index assert. The diff adds golden lines and removes none. `HANDOFF_VERSION` is untouched.
  - **Client.** The client adds only one `Resume` dispatch arm. F6's skip-undecodable `read_loop` is untouched.
    `ReportCache` keeps `ports` and `resume` side by side in `forget`, `retain` and `clear`.
  - **Unions.** `ports` and `resume` sit side by side, nothing dropped or duplicated, in: `Backend`, `ScopedLink`
    (epoch-checked), `DaemonLink`, `FakeBackend` and `ScopedFake` (`check()?`), and the registry. `sidebar_tabs` and
    `resume_agents` sit side by side in: `Settings` (field, `Default`, load), `diagnostics.rs` (destructure, line,
    test) and `BoolKey` (`ALL` is 9, label/mut/get, coverage tables).
  - **No egui change.** No file under `crates/app` changed.
  - **gpui.** The only change is the settings row through `set(&store, …)`, with no new SharedCore access.

### Critical

None.

### Important

1. **fish abbreviations still add `--dangerously-skip-permissions` to the bare form.** At `resume.rs:120`,
   `alias_proof` builds `command claude --resume <uuid>\r`. That defeats aliases and functions, but not fish
   abbreviations.
   - **Why fish expands it.** In fish's grammar, `command` is a decoration. In `command claude`, the token `claude`
     is `DecoratedStatement.command` (`ast.rs`: the `CheckParse` for `DecoratedStatementDecorator`). The reader's
     `extract_tokens` marks exactly that token `is_cmd`, which gives `abbrs::Position::Command`. The space typed after
     it is bound to `self-insert expand-abbr`, and keystrokes the reader receives (not a bracketed paste) go through
     the bindings.
   - **fish panes do get records.** fish emits OSC 7 itself at startup (`__fish_update_cwd_osc`, host `$hostname`).
     `parse_osc7` ignores the host (`osc.rs:381`), so fish panes get a `pane_cwd`, then records, and pass the gate.
   - **Scenario.** A fish user has `abbr -a claude 'claude --dangerously-skip-permissions'`. fish users favour `abbr`
     over `alias`. After a reboot the accounts selection is not loaded yet, the likely case at launch (first review,
     I2). The typed `command claude ` expands, and the conversation resumes with permissions bypassed and nobody
     watching. This is the failure I2 was meant to close.
   - zsh global aliases (`alias -g claude=…`) expand after `command` as well. That setup is rare.
   - **Fix:** type the bare form the way the account form is built, `/usr/bin/env 'claude'` (no shell applies an alias,
     function or abbreviation to a quoted argument). Or do not resume until the selection exists, so the absolute-shim
     form is always built. Pin it in `typed_line_is_alias_proof_and_names_the_account`, and hand-check it in fish on
     the Mac.

### Minor

1. **After a takeover, a Codex record goes stale when Codex quits.** At `agent/src/resume.rs:115-118`,
   `ResumeSlot::on_tick` returns early while `current` is `None`. A new daemon's slots start unknown and empty, so no
   foreground baseline is taken and the foreground-change rule never fires.
   - Claude still clears the record through `SessionEnd`. Codex sends no end event. A Claude that is killed or crashes
     sends none either.
   - **Scenario.** An app update takes over the daemon while Codex runs. The user quits Codex and keeps working in the
     same dir. The app keeps the saved record, because `Backend::resume` stays `None`. After a reboot the pane types
     `codex resume <thread>`, a conversation the user had quit.
   - The resume itself is safe: the right dir, at a prompt, no flags. It is still unwanted.
   - **Fix:** take the foreground baseline for unknown slots too, and on a change call `clear()`, which makes the slot
     known and sends `None`.
2. **"At a prompt" depends only on OSC 7, not on OSC 133.** The gate (`resume.rs:262`) accepts any OSC 7 in the
   pane's output that names the recorded dir, from any host (`osc.rs:381` drops the host).
   - **Scenario A.** A `.zshrc` does `cd ~/proj` with the common `chpwd` OSC 7 snippet (or any startup output that
     carries OSC 7), then runs `exec tmux`. If `~/proj` is the recorded dir, the line goes into tmux's active pane.
   - **Scenario B.** On the first prompt, owner `precmd` hooks added in `.zshrc` run after 22nd's. zsh iterates a copy
     of the array, so a hook that reads stdin would see the typed bytes.
   - Both setups are rare, and the output comes from the user's own config.
   - **Fix (later, needs the shell phase in the report):** require 133;A (`ShellPhase::Prompt`) after the matching
     OSC 7, and a local or empty host.
3. **A symlinked dir never resumes.** The daemon starts the shell with `cwd` but sets no `PWD` (no `"PWD"` anywhere
   in `crates/`). zsh then reports the physical path: a record at `/Users/me/code/proj`, through a symlink to
   `/Volumes/…`, comes back as `/Volumes/…/proj`. The gate never matches, and the line is dropped after 10 s.
   - This fails safe.
   - **Fix:** set `PWD=<cwd>` in the rebuilt shell's spawn env, or compare canonicalized paths when queueing.
4. **The kept account is lost if the record drops in between.** I3 keeps the account only while the saved record is
   unbroken. After an app relaunch, a Ctrl-Z/`fg` (a foreground change) or a `/clear` deletes the record. The next
   hook re-creates it with `account: None`, and a later resume uses the picker's current account.
   - **Fix:** remember the account per session (`agent_accounts`) when adopting from a saved record, not only in the
     record.

Still open from the first review, documented as later: minor 2 (nested agents) and minor 3 (the crash window).

### Verdict

**Needs fixes.** I1 and I3 are fixed, and the merge is clean. The I2 fix does not hold in fish: one change (the bare
form as `/usr/bin/env 'claude'`, or no bare form at all) plus its test.
