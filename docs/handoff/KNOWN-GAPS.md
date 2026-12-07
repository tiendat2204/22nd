# Known gaps after Rex-adopt X1

This file lists the gaps we accepted in the Rex-adopt and Ghostty engine work after the Windows part of
X1, and the hand checks the owner still has to do. X1 is not finished: see "Started, not finished" and
"Left for the Mac". It was written on 2026-12-07 for `gpui-port`, on `rx-x1e` at base 95ced4c,
from `.superpowers/sdd/2026-12-07-rex-adopt/x1-gaps-triage.md` (IDs G01–G29 and the Codex notes
C1–C4), the X1 brief and the session handoff (`docs/handoff/2026-12-07-session-handoff.md`).

- `file:line` references point at the code at 95ced4c. Each one also names its function, so you can
  still find it when lines move.
- The gaps of the gpui frontend itself (accessibility, IME, gpui limits) are in
  `crates/app-gpui/KNOWN-GAPS.md`.
- The task reports cited here (`task-<ID>-report.md`) are in `.superpowers/sdd/2026-12-07-rex-adopt/`.
- "Unix-only" means the code is `#[cfg(unix)]` and does not exist on Windows. Every daemon module
  (`crates/daemon/src/lib.rs`) is Unix-only, and so are accounts' `hooks`, `link`, `runner`, `shim` and
  `zsh` modules (`crates/accounts/src/lib.rs`). On Windows the app runs sessions in-process, and
  `PortSession::foreground_pgid()` is always `None` (`crates/term/src/port.rs:344`).

## Started, not finished

The owner stopped these four tasks partway through (macOS first). None of the four gaps is fixed yet.
Each task's worktree has uncommitted work on base 95ced4c. The briefs are
`.superpowers/sdd/2026-12-07-rex-adopt/task-X1<letter>-brief.md`.

- **G02, task X1b: a bare `OSC 9;4;4` gives `Paused(0)`.** ConEmu and Ghostty keep the previous
  percentage. Where: `progress94`'s `"4"` arm, `crates/term/src/osc.rs:238`, and the test
  `osc9_4_pause_without_pr_is_paused_0` (`osc.rs:917-929`). Approach (brief): the scanner remembers the
  last 9;4 percentage it emitted. A bare `9;4;4` gives `Paused(last)`, or `Paused(0)` when nothing came
  before. `9;4;0` and RIS clear the remembered value. The progress type in `program.rs` stays the same,
  because proto puts it on the wire. Status: stopped on Windows, uncommitted WIP in worktree
  `../22nd-rx-x1b`, finish and review on the Mac.
- **G03, task X1a: an old child Error shows after a prompt.** `on_prompt` drops the live root record but
  keeps the child Error records (`crates/term/src/program.rs:173-176`). With no root, `view()` shows the
  old child Error until the root reports again (`program.rs:242`). Approach (brief): after a prompt, a
  child Error that is not newer than the dropped root no longer shows; a child Error that arrives after
  the prompt still shows. Either drop such records in `on_prompt`, or ignore them in `view()`'s no-root
  branch. Status: stopped on Windows, uncommitted WIP in worktree `../22nd-rx-x1a`, finish and review on
  the Mac.
- **G04, task X1d: the epoch-reset test passes without the reset.** The test
  `done_first_seen_at_attach_or_new_epoch_counts_as_seen` (`crates/core/src/workspace/tests/program.rs:364`)
  still passes with the reset in `ProgramTrack` turned off (`crates/core/src/workspace/program.rs:112`),
  because the rig's gap tick hides it. Approach (brief): a test where session ids come back in the new
  epoch with no gap tick between, so the old epoch's program records must not show on the new
  sessions. Prove it by turning the reset off and seeing the test fail. No production change. Status:
  stopped on Windows, uncommitted WIP in worktree `../22nd-rx-x1d`, finish and review on the Mac.
- **G14, task X1c: undo notices look like warnings.** "Closed … — ⇧⌘T to undo", "Nothing to undo" and
  "… is gone" (`crates/core/src/workspace/undo_close.rs:672`, `788-791`) show in the warning colour with
  the triangle icon, because every core `message` becomes `Notice::Warning`
  (`crates/core/src/workspace/models.rs:415-423`). Approach (brief, owner OK): add a `Notice::Info`
  variant, appended last, drawn in the dim text colour with no icon. Carry the kind with the message, so
  only undo messages become Info. egui never sees Info, because undo is gated on
  `features.undo_close`. app-gpui needs the macOS gate. Status: stopped on Windows, uncommitted WIP in
  worktree `../22nd-rx-x1c`, finish and review on the Mac.

## Open gaps

### Terminal and OSC

- **G01: emoji ZWJ sequences split in titles and messages.** `sanitize` strips U+200D (ZERO WIDTH
  JOINER) along with other invisible characters (`is_invisible`, `crates/term/src/program.rs:490`). This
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
- **G15** (Dock badge) is left for the Mac. See below.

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

## Left for the Mac

These need `crates/app-gpui` or the `ghostty` feature, which do not build on Windows.

- **G15: Dock badge.** The G2 review noted that `Badge` counts a value as shown before its sink is
  attached (`Badge::show`, `crates/app-gpui/src/app_icon.rs:174-179`). The test `badge_follows_matrix`
  covers the Blocked and Working rows only. A test for the Error and Done rows is missing.
- **G29: the app-gpui part of X1.**
  - Six flow tests in `crates/app-gpui/tests/flows.rs`: `blocked_report_reaches_tab_badge_and_notification`,
    `undo_close_round_trip_keeps_session`, `rebuild_after_epoch_change_keeps_splits`,
    `palette_toggle_setting_then_activity_then_back`, `no_keys_reach_ptys_from_new_chords`,
    `idle_renders_stay_flat` (with a Working record and a progress pie visible).
  - Parity rows P47–P58 in `docs/handoff/gpui-parity.md` (T = test, H = hand check): OSC 7501 states and
    messages, hooks (H: a live Claude permission prompt shows "Allow …?" on the tab), Error mark,
    progress pie, Dock badge, notification click (H, bundled), notify matrix, sounds (H), Undo Close,
    rebuild after `pkill 22nd-daemon` (H) and after a reboot (H), palette, prompt jumps (H, in zsh),
    back and forward, Activity, title tools.
  - RSS and CPU budgets: `scripts/measure-rss.sh --idle 60 --app gpui`.
  - Screenshots: `crates/app-gpui/scripts/shots.sh`.
  - The README features list (named in the X1 brief).
- **Ghostty engine GE5–GE11** (`docs/superpowers/plans/2026-12-07-ghostty-engine.md`). Ghostty runs on
  macOS only. Windows keeps alacritty.
  - GE5: `snapshot()` through the render state. The brief has controller amendments: kitty graphics
    off, cache the held screen, fix the CELL_PX comment.
  - GE6: history and the rows-scrolled pin. It must bump `scroll_epoch` when the pin is lost. It also
    fixes G16 under Ghostty.
  - GE7: state v2, an engine-tagged envelope.
  - GE8: handoff 4, which still serves and takes v3.
  - GE9: `TWENTY2ND_ENGINE` picks the engine of new sessions. It must not merge until GE5–GE7 have
    removed every `todo!()` in `GhosttyEngine`.
  - GE10: replies and OSC conformance on Ghostty.
  - GE11: macOS defaults to Ghostty. Bundle and notices.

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
- [ ] `osc_notify`: `printf '\e]9;hello\a'` in a plain shell posts nothing by default and posts with
      "all"; OSC 777 gives "Build: done"; `printf '\e]9;   \a'` posts nothing (task-N3-report,
      task-FU1-report).
- [ ] Codex asking for approval in a background worktree gives exactly one banner (task-FU1-report).
- [ ] Settings → Notifications grid: columns line up; Blocked with Notify off and Sound on gives a Ping
      and no banner (task-G4-report).
- [ ] Dock badge: one blocked pane shows "1", two show "2", seeing a Done pane lowers it, no "0" badge,
      and the Blocked badge switch removes blocked panes (task-G2-report).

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

## For the owner to decide

- **C3: may a stale notification click open a shell?** When a click falls back to selecting the
  worktree (another epoch, or the pane is gone), `route` calls `select`
  (`crates/app-gpui/src/notify_mac.rs:383`). `select` opens a shell when the worktree has no tabs
  (`crates/core/src/workspace/sessions.rs:209-211`), as a sidebar click does. Keep it, or select
  without opening a shell.
- **`osc_notify` default.** Today it is `Agents`: only tabs running an agent turn OSC 9 / 777 into
  system notifications (`OscNotify`, `#[default]` at `crates/notify/src/config.rs:98`). Rex notifies
  for any program. To match Rex, move `#[default]` to `All`.
- The handoff lists other decisions taken while the owner was away (Undo Close keeps a parked agent
  running, Activity hands the keys to the session, and others). See "Decisions taken while the owner
  was away" in `docs/handoff/2026-12-07-session-handoff.md`.
