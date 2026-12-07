# Known gaps after Rex-adopt X1

This file lists the gaps we accepted in the Rex-adopt and Ghostty engine work after X1, and the hand
checks the owner still has to do. X1's shared term and core fixes (X1a–X1d) are merged. Its gpui
and Ghostty parts are written but still owe a run on the Mac: see "Left for the Mac". It was written
on 2026-12-07 for `gpui-port`, on `rx-x1e` (base 95ced4c, then gpui-port merged in at 6632a84), from
`.superpowers/sdd/2026-12-07-rex-adopt/x1-gaps-triage.md` (IDs G01–G30 and the Codex notes C1–C4),
the X1 brief, the X1a–X1h task reports and the session handoff
(`docs/handoff/2026-12-07-session-handoff.md`).

- `file:line` references point at the code at gpui-port 6632a84. Each one also names its function,
  so you can still find it when lines move.
- The gaps of the gpui frontend itself (accessibility, IME, gpui limits) are in
  `crates/app-gpui/KNOWN-GAPS.md`.
- The task reports cited here (`task-<ID>-report.md`) are in `.superpowers/sdd/2026-12-07-rex-adopt/`.
- "Unix-only" means the code is `#[cfg(unix)]` and does not exist on Windows. Every daemon module
  (`crates/daemon/src/lib.rs`) is Unix-only, and so are accounts' `hooks`, `link`, `runner`, `shim` and
  `zsh` modules (`crates/accounts/src/lib.rs`). On Windows the app runs sessions in-process, and
  `PortSession::foreground_pgid()` is always `None` (`crates/term/src/port.rs:344`).

## Fixed in X1

The core and term tests for X1a–X1d ran on Windows. The gpui side (how X1c's notice looks in the
status line) and X1g are checked on the Mac.

- **G02** (X1b, c300d61): a bare `OSC 9;4;4` now keeps the last percentage. The scanner remembers the
  last 9;4 percentage it emitted (`OscScanner::last_pr`, `crates/term/src/osc.rs:101`). A bare `9;4;4`
  gives `Paused(last)`, or `Paused(0)` when nothing came before (`parse_progress94`, `osc.rs:253`).
  `9;4;0` and RIS clear the remembered value. An explicit `9;4;4;N` is unchanged.
- **G03** (X1a, ca65339): a prompt hides a stale child Error. `on_prompt` (and so `on_exit`) remembers
  the `(seq, touched)` of the live root record it drops (`Records::dropped_root`,
  `crates/term/src/program.rs:144`, `177-183`). With no root, `view()` skips child Error records not
  newer than that mark (`program.rs:253-261`). The records are kept, only the fold changes. A child
  Error reported after the prompt still shows. `reset()` clears the mark.
- **G04** (X1d, 9ae8a62): test only. `new_epoch_with_reused_ids_and_no_gap_forgets_old_records`
  (`crates/core/src/workspace/tests/program.rs:415`) fails when the epoch reset in `ProgramTrack`
  (`crates/core/src/workspace/program.rs:112`) is turned off.
- **G14** (X1c, a3450d1): undo notices are `Notice::Info`, drawn as dim text with no icon
  (`crates/core/src/models/status.rs:29`, `251`). Undo Close writes its notices through `set_info`
  (`crates/core/src/workspace/undo_close.rs:676`), which also stores the text in `info_message`
  (`crates/core/src/workspace/core.rs:127`). The status model shows `message` as Info only while it
  equals `info_message` (`crates/core/src/workspace/models.rs:416`). Every other message stays a
  Warning, including "could not reopen …".
- **G15** (X1g, c6fdfa2, merged a6ce966; **not verified until the Mac run**): the Dock badge waits for
  its sink. `Badge::show` records the wanted count and tells the sink only once one is attached;
  `Badge::attach` replays a non-zero count (`crates/app-gpui/src/app_icon.rs:158-195`). `Shell::new`
  attaches the `Desktop` sink (`crates/app-gpui/src/shell/mod.rs:515`). The new test
  `badge_follows_error_and_done_rows` (`app_icon.rs:382`) covers the Error and Done rows.

## Open gaps

### Terminal and OSC

- **G01: emoji ZWJ sequences split in titles and messages.** `sanitize` strips U+200D (ZERO WIDTH
  JOINER) along with other invisible characters (`is_invisible`, `crates/term/src/program.rs:509`). This
  is by design: it keeps hidden text out of tab titles and notifications. As a result, a family emoji
  shows as its separate people. Fix: keep U+200D when it sits between two emoji.
- **G16: prompt marks after a resize.** Two cases.
  - Resizing on the alternate screen when the scrollback is full: the row count cannot be known, so
    the lost epoch is bumped on leaving the alternate screen (`ScrollCount::left_alt`,
    `crates/term/src/engine/alacritty.rs:362-366`) and every mark is dropped (`PromptMarks::trim`,
    `crates/term/src/session/mod.rs:497-503`).
  - A width change rewraps history, so marks well above the cursor can be off by the rewrap
    difference (`resize_counted`, `crates/term/src/engine/alacritty.rs:462-465`).

  Fix: the Ghostty engine (GE6) tracks rows natively. Under alacritty this needs engine support.
- **G26 (also C2): prompt marks inside synchronized updates (`?2026`).** alacritty holds the bytes of
  a `?2026` batch. A mark (OSC 133;A) inside the batch reads the cursor before the update is applied,
  and two marks in one batch read the same cursor (`apply`, `crates/term/src/session/mod.rs:669-677`).
  zsh does not wrap its prompt in `?2026`, so this does not happen in practice today. Fix: record the
  mark when the batch is applied. The hand check for no stall or tearing is below.
- **C4: replies past 64 KiB are dropped.** When more than `MAX_PENDING_REPLY_BYTES` (64 KiB) of terminal
  replies are waiting, new replies are dropped (`send`, `crates/term/src/session/mod.rs:227-231`). This
  is by design: a program that floods queries cannot make memory grow without limit. Nothing to fix.

### Programs and hooks

- **G05: messages can arrive out of order on unpark (Unix-only).** `Registry::unpark` puts the
  session back among the live ones (`crates/daemon/src/registry.rs:1111`), drops the lock, and only
  then broadcasts its `Info` and `Report` under a second lock (`registry.rs:1128`). In between, the
  ticker or a hook report can broadcast a `Report` or notice for the session, so another client can
  get it before the `Info`. Fix: broadcast under the first lock, or hold the session's events until
  its `Info` is sent.
- **G06: the hook token stays valid a little after a parked child exits (Unix-only).** The ticker
  skips parked sessions, so when a parked child exits, its token is cleared only at the first tick
  after unpark (`on_tick`, `crates/daemon/src/report.rs:158-168`). A late hook report is still accepted
  in that window (`apply_hook`, `report.rs:138`). Fix: check `session.exited()` when a hook report
  arrives, or tick parked sessions for exit.
- **G07: hook tokens and records are lost on a daemon takeover.** The handoff does not carry the hook
  token (`HandoffMsg::Session` built at `crates/daemon/src/handoff.rs:260`; `HANDOFF_VERSION` is 3 at
  `crates/proto/src/msg.rs:67`). The frozen terminal state does not carry program records or prompt
  marks either (`crates/term/src/state.rs`). After an upgrade, hooks of adopted sessions report
  nothing until a new spawn. OSC records come back with the program's next report. Fix: a secret
  file in the data root and a token derived as HMAC(secret, session id), or a new handoff field. Both
  need a protocol decision.
- **G08: a prompt mark or RIS does not clear a hook record.** Only the foreground-exit rule, the
  child's exit and the hook's own clear drop a hook record (`on_tick`, `crates/daemon/src/report.rs:151-168`).
  OSC 133 and RIS clear only the OSC 7501 records. Fix: drop the live hook records on a prompt mark too.
  Check first that Claude's own turn end still wins.
- **G09: the in-process backend has no hooks and no foreground-exit rule.** In-process sessions get
  no hook token, and an inherited one is removed (`strip_hook_env`, `crates/client/src/in_process.rs:194-197`).
  On Windows every session is in-process, so agent status there comes only from OSC 7501 and the
  detector. Fix: comes with a Windows daemon (named pipes).
- **G12: `looks_like_ours` is loose (Unix-only).** It accepts a settings file when every hook command
  ends with `" hook claude"` (`crates/accounts/src/hooks.rs:200-222`). A foreign file with the same
  suffix would count as ours and could be overwritten. Fix: also match the exe path we wrote.
- **G19: Codex blocked state comes only from the detector.** The Codex `notify` hook maps only
  `agent-turn-complete` to Done (`codex`, `crates/agent/src/hook.rs:115-120`). Codex sends no blocked
  event, so its approval prompts show through the screen detector (and through OSC 9 when
  `tui.notifications` is on). Fix: map a Codex blocked event if Codex adds one (spike H6).
- **G11 and G13** need live agents. They are in the owner hand checks below.

### Notifications

- **G10: a deferred phase notification is dropped, not retried.** A phase change (Blocked, Error,
  Done) inside the 10 s debounce gets `Verdict::Defer` (`crates/notify/src/policy.rs:445`), and the
  `Event::Phase` path returns nothing for it (`policy.rs:328-347`; called from `tick_phases`,
  `crates/core/src/notify.rs:559`). Only a Blocked or Error that focus held back is announced later.
  Fix: keep the last deferred phase per session and fire it when the debounce ends, as WAIT does.
- **G21: notification click edge cases (macOS-only).**
  - A click that launches a quit app arrives before any shell is attached. It is cleared, so the app
    just opens (task-G3-report, "Click on a cold app").
  - A click from an older daemon epoch, or for a closed pane, only selects the worktree
    (`route`, `crates/app-gpui/src/notify_mac.rs:375-383`).

  Both are safe. Session ids from an old epoch may name other sessions. See C3 below for the owner's
  decision.

### Rebuild and handoff

- **G20: no program resume.** After a daemon restart or a reboot, the layout and shells come back
  (R6), but agents and other programs do not: the status line says "agents need restarting". Prompt
  marks are not handed over on a takeover (task-P3-report). They come back with the next prompts.
  Fix: per-agent resume (for example `claude --resume`), which is out of scope.
- **C1: the first tab is taken whole past the 32-pane cap.** The rebuild always takes the active tab
  whole, even if it has more panes than the cap (`crates/core/src/workspace/rebuild.rs:108`). This is
  by design: the active tab is never half restored. Nothing to fix.
- **G07** (lost hook tokens on a takeover) is under Programs and hooks.

### Shells

- **G17: login tabs get no shell marks and no hooks.** `login_in_new_tab` builds its spawn spec
  without `feature_env` or `codex_hook_env` (`crates/core/src/workspace/spawn.rs:78-98`). While an
  account logs in, that tab shows no prompt marks and no agent status. Fix: add both env sets, as
  `spawn_shell_typing` does (`spawn.rs:123-129`).
- **G18: only zsh emits shell marks.** OSC 133 comes from the zsh integration (`crates/accounts/src/zsh.rs`,
  Unix-only). bash and fish get no prompt marks, so prompt jumps and the prompt-mark rules do nothing
  there. On Windows no shell gets marks. Fix: bash (`PROMPT_COMMAND` / `PS0`) and fish
  (`fish_prompt` events) integrations.

### Minors left by the X1 reviews

- **A bare `OSC 9;4;2` gives `Error(None)`** (`parse_progress94`, `crates/term/src/osc.rs:251`). ConEmu
  keeps the previous percentage for the error state. Today nothing reads the percentage of an Error,
  so nothing shows. Fix if a consumer ever does: `Error(Some(last_pr))`, as X1b did for Paused.
- **No test that "could not reopen …" stays a Warning** (`crates/core/src/workspace/undo_close.rs:710`).
  The X1c test checks a non-undo message ("attach failed") but not this undo-path failure. Fix: one
  assertion in `undo_notices_are_info_and_other_messages_stay_warnings`
  (`crates/core/src/workspace/tests/undo_close.rs:217`).

### Branch review (gpui-port vs main): fixed

From `.superpowers/sdd/branch-review/` (review-{term,core,gpui,daemon}.md, task-BR1/BR2a–c reports and reviews).
All four area reviews said "Ready to merge"; these minors were fixed anyway. Core and term (alacritty) fixes ran
on Windows; the gpui and Ghostty halves are written and cross-checked, and run on the Mac.

- **Term M1** (BR1, 5b0246a): on Ghostty, `rows_scrolled()` stays live during a `?2026` hold;
  `shown_rows_scrolled()` pairs with the kept held screen (`ScreenUpdate`, the find bar).
- **Term M3** (BR1, 5a17cca): chunked search survives a taller resize between chunks (signed count deltas,
  `rows_between` in `crates/term/src/search.rs`).
- **G31** (BR2c, 52f9a63 + 15f6578): a prompt mark inside a `?2026` hold lands on the prompt's row on
  alacritty. The mark waits while the engine `holds_unparsed()` and is recorded where the hold ends: the write
  is split just after `ESC[?2026l`. Ghostty records at once (exact since BR1). The mark is the cursor where
  the hold ends, so anything drawn after the prompt inside the same hold moves it. Limits left, alacritty only:
  two prompts in one hold mark only the last; a multi-line prompt is marked on its last line; a prompt followed
  by `?1049h` in the same hold is dropped; when the end marker is cut across two reads (or the 2 MiB buffer
  fills) the mark settles at the next event, so output after the real end moves it, and if the next read
  opens a new hold with a prompt the first mark is lost (`prompt_start`, `crates/term/src/session/mod.rs`).
- **G32** (BR2c, 7536c9b): an alacritty adopt on the alternate screen seeds the count from the primary
  history (`import_v1` returns it).
- **G33** (BR2a, 1aa4260 + 4078bc7): the "⇧⌘T to undo" hint goes when its item does: on expiry, on a daemon
  restart and on deleting that worktree. Other messages are never cleared.
- **G34** (BR2a): ⇧⌘T pressed while parks are pending is aimed at the newest close; if that park is refused
  it says "{label} is gone" and older closes stay.
- **G35** (BR2b, c3e945c): the notify hook wakes the pump, so the Dock badge follows a matrix change at once.
- **G36** (BR2b): ⌘. leaves Activity mode while CHANGES, the ⚙ popover or a menu holds the keys
  (`Shell::keys_unclaimed`).
- **G37** (BR2b): Activity rows show the progress pie (`ActivityItem.progress`, same rule as `tab_status`).
- Daemon review: the shim's unused `_22_on=1` is gone (BR1). The stale "Scaffold (A0)" doc line in
  `undo_close.rs` is gone (BR1).

### Minors left by the branch review and GE11

- **G38: back/forward repeats `focus_session`** (`TODO(N2)`, `crates/core/src/workspace/focus_history.rs:191`).
  Not a drop-in: `navigate` has a pane id (not a session id), does not close CHANGES, handles placeholder
  sessions and a worktree whose pane is gone. Fix: delete the TODO, or decide whether back/forward should
  close CHANGES and then share the code with a test.
- **G39: two panes of one tab closed within one park round trip reopen in separate tabs** (pre-existing,
  f222130a). Each pane's place is taken from the tab before either close, so a reopened pane's neighbour
  is the other closed pane. Fix: re-anchor the second item's place when the first one parks.
- **G40: undo-close edge cases after BR2a** (`crates/core/src/workspace/undo_close.rs`): in a tab close
  whose last pane's park is refused, the first ⇧⌘T says "… is gone" and a second one reopens the other
  pane; a park slower than the undo window expires first; the logic relies on parks answering in order
  (one in-order worker today). A dead line at `tests/undo_close.rs:782`.
- **G41: GE11 script and CI minors.**
  - In CI, the bundle test runs only if every Ghostty step before it passed (it moved into the `ghostty` job).
  - The README's fallback recipe uses `pkill -x 22nd-daemon`, which stops every 22nd daemon (dev and test too).
  - Without the prefix, the dev scripts stop with an error that does not mention the
    `TWENTY2ND_ENGINE=alacritty` opt-out; the `idle.sh` and `shots.sh` headers don't either.
  - `launchd_env_shell_is_utf8_login` (`bundle_upgrade.rs`) still starts only bundle A, so the shipped
    Ghostty daemon is never started under launchd's minimal environment from a real bundle.
- **G42: test coverage minors.** G36 is tested only with CHANGES holding the keys (not the ⚙ popover);
  G37's view test does not cover the watched row (`still_mark`); the `sync_focus` doc
  (`crates/app-gpui/src/shell/mod.rs`) does not mention CHANGES. `FailingExport`-style engine wrappers must
  forward `shown_rows_scrolled` (it has a default).

- **G43: the per-agent switch is checked against the pane's current kind** (`crates/notify/src/policy.rs`,
  `notice`). With `osc_notify = all`, a Claude pane not recognised at that moment gets past
  `notify_claude = false`. Fix (trade-off in `owner-decisions/task-D1-review.md`): also check the kind the
  session was last known as.

## Left for the Mac

These need `crates/app-gpui`, the `ghostty` feature or the Unix-only daemon, which do not build or run on
Windows. The macOS-from-Windows rules are in `.superpowers/sdd/mac-from-windows.md`.

- **X1g: GPUI gate and 9 tests** (task-X1g-report, "Run on the Mac"). In `crates/app-gpui`:
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`. The new or changed
  tests:
  - `app_icon::tests::badge_waits_for_its_sink`, `badge_reaches_a_shared_sink`,
    `badge_follows_error_and_done_rows`;
  - in `tests/flows.rs`: `blocked_report_reaches_tab_badge_and_notification`,
    `undo_close_round_trip_keeps_session`, `rebuild_after_epoch_change_keeps_splits`,
    `palette_toggle_setting_then_activity_then_back`, `no_keys_reach_ptys_from_new_chords`, and
    `idle_renders_stay_flat` (changed: a Working record and a progress pie are visible).

  The `glass` test binary changed too (its `Desktop` literal) and should still pass.
- **X1c: look of the undo notice.** Close a pane in the gpui app: "Closed … — ⇧⌘T to undo" shows in
  dim text with no triangle. app-gpui only had a cross-target clippy on Windows.
- **Main gate on macOS.** The daemon also calls `Records::on_exit` on its hook records, so X1a's rule
  reaches them. The daemon and the Unix-only term tests did not run on Windows.
- **Parity rows P47–P58** (X1h, `docs/handoff/gpui-parity.md`). Their Result column says "Mac run".
  Set each to pass or fail after the run above.
- **RSS and CPU budgets:** `scripts/measure-rss.sh --idle 60 --app gpui`.
- **Screenshots:** `crates/app-gpui/scripts/shots.sh`.
- **Ghostty engine** (`docs/superpowers/plans/2026-12-07-ghostty-engine.md`). GE1–GE11 are all merged
  (GE11 without the planned A/B, owner override) and none of the Ghostty half has run: the Ghostty gate
  lines 1–3, `scripts/tests/bundle-test.sh` and `bundle-upgrade.sh` with the prefix, and the flip hand
  checks are owed. The ordered list is in `docs/handoff/2026-12-07-session-handoff.md` ("Later the same
  evening" and "Run on the Mac"); each task report names its tests.
- **Branch-review fixes** (BR1, BR2a–c, `.superpowers/sdd/branch-review/`): the Ghostty hold and prompt-mark
  tests and the four BR2b gpui tests run on the Mac.

## Windows (later, owner: macOS first)

- **G30: tests that fail on Windows** (x1-gaps-triage.md, G30). They fail at base 95ced4c too, and none
  is a flake.

  | Test | Cause |
  |---|---|
  | core `prefs::settings::tests::settings_fixture_round_trips_bytes` | CRLF fixture (see below) |
  | core `workspace::layout::tests::layout_fixture_round_trips_bytes` | CRLF fixture |
  | core `workspace::layout::tests::layout_pane_cwd_is_optional` | CRLF fixture |
  | core `daemon::bundle_paths::tests::daemon_exe_is_sibling` | the daemon file has an `.exe` name |
  | core `daemon::wiring::tests::shell_spec_adds_shim_env` | Unix-only zsh `ZDOTDIR` path |
  | core `accounts::panel::tests::a_tool_on_the_login_path_counts_as_installed_without_its_config_dir` | Unix-only login-path lookup |
  | core `workspace::rebuild::tests::plan_covers_every_leaf_in_order` | `/a` paths are not absolute on Windows |
  | core `instance::tests::lock_refuses_second_holder` | the Windows lock blocks reads from other handles (always fails here) |
  | `twenty2nd` (egui) `visual_check::whole_app_audit_at_scales` | `Unsupported("accounts on Windows arrive in W3")` from `home.install()` (`crates/app/src/visual_check.rs:138`) |
  | `twenty2nd` `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees` | launcher filter count 2 vs 1 (`crates/app/src/launcher_tests.rs:230`), cause unknown |
  | `twenty2nd-ui` `tests/fonts.rs` `fallback_covers_vietnamese` | font fallback on this Windows host |

- **CRLF checkouts.** The Windows machine has `core.autocrlf=true`, and the repo has no `.gitattributes`.
  Text files check out with CRLF, so byte-exact fixture tests fail (the three above). Commits are
  normalised to LF, so nothing wrong is committed. Fix: a `.gitattributes` with `eol=lf`, at least for
  the fixtures.

## Owner hand checks

Most need a bundled gpui build on macOS. The task reports have the exact steps.

Shell and terminal
- [ ] Real p10k and oh-my-zsh with instant prompt: the prompt looks normal, no stray text, and cwd and
      last exit update (G22, task-S3-report).
- [ ] venv activate keeps the prompt and the marks working (G22).
- [ ] A TUI that uses synchronized updates (`?2026`): no stall and no tearing (G26).
- [ ] Prompt jumps in zsh with marks on: ⌘↑ walks back and stops at the oldest prompt in the
      scrollback, ⌘↓ walks forward back to the live screen, and nothing happens after `printf '\ec'` or
      inside vim (task-P3-report, task-P4-report).
- [ ] `printf '\e]7501;state=working:progress=40\a'` shows working and the next prompt clears it;
      `printf '\ec'` clears the records; `printf '\e]7501;?\a'` under `cat -v` shows exactly the feature
      reply (task-S6-report). Confirm the reply bytes against Rex's program-status docs (task-A1-report).

Agent hooks (need a signed-in agent)
- [ ] Claude accepts `PostToolUseFailure`, `StopFailure` and `Elicitation` in `--settings` (G13).
- [ ] Spike hook events H1–H6: interactive trust with `--settings`, `StopFailure` in interactive mode,
      real-turn event order, Codex notify argv, Codex OSC 9 through `-c tui.*`, Codex `-c hooks.*`
      (task-S4-report).
- [ ] A live Claude permission prompt shows "Allow Bash?" on the tab at once; approving returns it to
      working; `Stop` shows done; `/clear` clears it (task-S5-report, task-S7-report).
- [ ] Quitting Claude with `^C` while it works clears the working state within about 0.25 s
      (foreground rule, task-S7-report).
- [ ] `env | grep TWENTY2ND_HOOK` in a 22nd terminal with Features on shows the socket and a 32-hex
      token; a plain shell (egui or Features off) shows nothing (task-S7-report).
- [ ] `ps -o args` for `claude`: `--settings …/agent-hooks/claude-settings.json` comes first, no token on
      argv, and the owner's own `~/.claude/settings.json` hooks still run. `claude --settings mine.json`,
      `claude mcp list`, `claude --version` and `claude --bg …` run unchanged (task-S9-report).
- [ ] Codex with the opt-in off: argv unchanged and the owner's `notify` runs. With it on: a turn
      completes as done (task-S9-report, task-G9-report).
- [ ] Settings → Accounts shows "Status hooks · Installed"; a changed byte in the settings file shows
      Outdated or "Not 22nd's"; Repair brings back Installed (task-G9-report).
- [ ] The mtimes of `~/.claude`, `~/.codex` and `~/.claude.json` are unchanged after launching the app
      and after Install or Repair (task-S9-report, task-G9-report).
- [ ] From a translocated app (run from Downloads or a disk image), check which `22nd-daemon` path the
      hook settings file names (G11).

Notifications
- [ ] The permission prompt appears once after install, and notifications show as 22nd with its icon
      (G25, task-G3-report).
- [ ] Click routing: a banner for a blocked Claude in a background worktree brings 22nd to the front
      with that worktree, tab and pane focused, and types nothing; also with the window minimised or
      behind another app; after `pkill 22nd-daemon`, an older banner only selects its worktree and
      closes CHANGES (G21, task-G3-report, task-FU1-report).
- [ ] Sounds: none with the default matrix; Blocked plays Ping, Error plays Basso, Done plays Glass;
      several events at once play one sound (G25, task-G3-report).
- [ ] An unbundled run (`crates/app-gpui/scripts/run.sh`) still notifies through osascript
      (G25, task-G3-report).
- [ ] `osc_notify` (default `all` since D1): first check `notify.json` in the 22nd home; a file that
      already says `"agents"` keeps Agents (no migration). With `all`, `printf '\e]9;hello\a'` in a plain
      shell (window unfocused or another pane focused) posts; with `agents` it posts nothing; OSC 777 gives
      "Build: done"; `printf '\e]9;   \a'` posts nothing (task-N3-report, task-FU1-report,
      owner-decisions/task-D1-report).
- [ ] Codex asking for approval in a background worktree gives exactly one banner (task-FU1-report).
- [ ] Settings → Notifications grid: columns line up; Blocked with Notify off and Sound on gives a Ping
      and no banner (task-G4-report).
- [ ] Dock badge: one blocked pane shows "1", two show "2", seeing a Done pane lowers it, no "0" badge,
      and the Blocked badge switch removes blocked panes (task-G2-report). Relaunch with a blocked pane
      already there: the badge appears once the shell starts (G15, task-X1g-report).

Undo close and rebuild
- [ ] Close a split pane, then ⇧⌘T: the pane comes back with its screen, and the status line shows
      "Closed zsh — ⇧⌘T to undo" in between. A closed tab comes back at the same index. Past the undo
      time the line says "zsh is gone"; with nothing closed it says "Nothing to undo" (task-G5-report,
      task-R5-report).
- [ ] A closed pane running `top` comes back still updating. After quitting and waiting past 30 s, the
      parked child is gone and the daemon exits idle (task-R4-report).
- [ ] `pkill 22nd-daemon` with two worktrees, splits and groups: the same layout comes back in the
      same directories with "rebuilt N terminals (agents need restarting)". The same after quit, kill and
      relaunch, and after a reboot (task-R6-report).
- [ ] Upgrade from a `main` build: the new app takes the daemon over and keeps every pane
      (task-A1-report).

gpui window and input (macOS)
- [ ] Glass over a white desktop and over a black desktop (G23).
- [ ] Traffic lights on macOS 15 and on macOS 26 (G23).
- [ ] Held ⌘T, a physical tab drag, and Telex input (G24).
- [ ] Hovering the worktree trash shows only "Delete worktree…" (G27).
- [ ] Tab capsules show a blocked prompt's message; an Error shows a red dot with a ring; OSC 9;4
      shows a still pie; with only the focused pane working the app stays idle (task-G1-report).
- [ ] Palette (⌘K): settings rows with "current", applying a value at once, the TABS list with WAIT
      rows, and ⌃J / ⌃N / ⌃K / ⌃P (task-G6-report, task-P1-report, task-P2-report).
- [ ] Activity (⌘.): a blocked agent in another worktree is on top with "Allow …?"; Enter opens its
      pane; Esc returns keys to the pane (task-G7-report).
- [ ] Title tools: the eye, ⌘ and `+` sit in the title cell with the sidebar shown and come back to the
      bar when it is hidden (task-G8-report).
- [ ] egui: no visible change anywhere.

Ghostty
- [ ] Confirm the libghostty minisign key once against ghostty.org (the key is pinned in a comment in
      `scripts/ghostty/versions.env`) (G28).

## Owner decisions (2026-12-07)

Analysis and reviews: `.superpowers/sdd/owner-decisions/`.

- **C3: kept.** A stale notification click (another epoch, or the pane is gone) acts like a sidebar click
  on that worktree: `select` runs, so a worktree with no tabs left gets one new shell; none opens when it
  is already selected. Doc on `route` (`crates/app-gpui/src/notify_mac.rs`); pinned by
  `stale_click_for_a_worktree_with_no_tabs_opens_one_shell` (`crates/app-gpui/tests/notify.rs`, D2).
- **`osc_notify` default: `All`** (Rex parity, D1 b82ad44). OSC 9 / 777 from any tab become system
  notifications; egui is unaffected (`Features::osc_notices`). The master switch, focused-pane
  suppression, rate limits and the blank-text drop still apply. `notify.json` always stores the value, so
  anyone who saved a notify setting before keeps `agents` (no migration): switch it in Settings →
  Notifications.
- **Kitty keyboard: not now.** It stays unannounced on both engines (GE10), so programs use legacy keys.
  Real support needs the flag stack on both engines, a `CSI ? u` reply, the flags reaching the key
  encoder (a protocol change, or encoding on the daemon side with libghostty's key encoder), egui kept
  off, and every key path re-tested in Claude Code, neovim and fish 4. Revisit after the Mac run as its own
  design and plan.

## For the owner to decide

- The handoff lists other decisions taken while the owner was away (Undo Close keeps a parked agent
  running, Activity hands the keys to the session, and others). See "Decisions taken while the owner
  was away" in `docs/handoff/2026-12-07-session-handoff.md`.
