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
- The Rex parity batch (E1–E7, F1–F7, 2026-12-07 night) added G44–G85. Its references point at gpui-port f3cf7b6
  and its sources are in `.superpowers/sdd/rex-parity-2/`.
- F3 and F5 (merged later that night) added G86–G97, and Rex parity batch G (2026-12-08 night) added G98–G129. Their
  references point at gpui-port 7516397, except tasks G3 and G8 (G118–G129), which point at df7f802. Batch G's
  sources are in `.superpowers/sdd/rex-parity-3/`. Task names G1–G8 there are not gap ids G01–G08 here.
- The Mac run of 2026-12-08 added G130–G137. Their references point at gpui-port 186fe3f, and their sources are the
  `mac-*.md` files and `task-parked-delete-report.md` in `.superpowers/sdd/rex-parity-3/`.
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

- **G01 (fixed in E7 05b371c for titles; banners still split, G61): emoji ZWJ sequences split in titles and
  messages.** `sanitize` strips U+200D (ZERO WIDTH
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

- **G10 (fixed in E7 05b371c and E7b fccf7dc; left: G56, G57): a deferred phase notification is dropped, not
  retried.** A phase change (Blocked, Error,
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

- **G20 (MVP in F1 f3cf7b6: Claude Code and Codex resume; left: G62–G68): no program resume.** After a daemon restart or a reboot, the layout and shells come back
  (R6), but agents and other programs do not: the status line says "agents need restarting". Prompt
  marks are not handed over on a takeover (task-P3-report). They come back with the next prompts.
  Fix: per-agent resume (for example `claude --resume`), which is out of scope.
- **C1: the first tab is taken whole past the 32-pane cap.** The rebuild always takes the active tab
  whole, even if it has more panes than the cap (`crates/core/src/workspace/rebuild.rs:108`). This is
  by design: the active tab is never half restored. Nothing to fix.
- **G07** (lost hook tokens on a takeover) is under Programs and hooks.

### Shells

- **G17 (fixed in E7 05b371c): login tabs get no shell marks and no hooks.** `login_in_new_tab` builds its spawn spec
  without `feature_env` or `codex_hook_env` (`crates/core/src/workspace/spawn.rs:78-98`). While an
  account logs in, that tab shows no prompt marks and no agent status. Fix: add both env sets, as
  `spawn_shell_typing` does (`spawn.rs:123-129`).
- **G18: only zsh emits shell marks.** OSC 133 comes from the zsh integration (`crates/accounts/src/zsh.rs`,
  Unix-only). bash and fish get no prompt marks, so prompt jumps and the prompt-mark rules do nothing
  there. On Windows no shell gets marks. Fix: bash (`PROMPT_COMMAND` / `PS0`) and fish
  (`fish_prompt` events) integrations. F1's resume needs OSC 7 from the shell as well: see G67.

### Minors left by the X1 reviews

- **A bare `OSC 9;4;2` gives `Error(None)`** (`parse_progress94`, `crates/term/src/osc.rs:251`). ConEmu
  keeps the previous percentage for the error state. Today nothing reads the percentage of an Error,
  so nothing shows. Fix if a consumer ever does: `Error(Some(last_pr))`, as X1b did for Paused.
- **(Fixed in E7 b56958a.) No test that "could not reopen …" stays a Warning** (`crates/core/src/workspace/undo_close.rs:710`).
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

- **G38 (closed in E7 3cd62e2: the TODO is now a comment saying why): back/forward repeats `focus_session`** (`TODO(N2)`, `crates/core/src/workspace/focus_history.rs:191`).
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

- **G43 (fixed in E7 05b371c; the stricter rule chosen is owner call G58): the per-agent switch is checked against
  the pane's current kind** (`crates/notify/src/policy.rs`,
  `notice`). With `osc_notify = all`, a Claude pane not recognised at that moment gets past
  `notify_claude = false`. Fix (trade-off in `owner-decisions/task-D1-review.md`): also check the kind the
  session was last known as.

### Rex parity batch (E1–E7, F1–F7): gaps left

Built on Windows on 2026-12-07, merged into `gpui-port` (E1–E7, F1–F7; F3 and F5 last, with their Codex rounds), not
yet run on the Mac. Sources
are in `.superpowers/sdd/rex-parity-2/` (`task-<ID>-report.md`, `task-<ID>-review.md`, `progress.md`); "E4 review N1"
means `rex-parity-2/task-E4-review.md`, finding N1. The ordered Mac run list and every hand check for the batch are in
`docs/handoff/2026-12-07-session-handoff.md`, "Night of 2026-12-07: Rex parity batch".

Closed by the batch: G01 (titles only, see G61), G10, G17, G38, G43 and the X1 "could not reopen" test minor (E7
05b371c, E7b fccf7dc); G20 for Claude Code and Codex (F1 f3cf7b6). Their entries above are marked.

E1, agent-named tabs
- **G44: a live child's title can name the tab after the root is gone.** `Records::view`
  (`crates/term/src/program.rs`) read by `program_title` (`crates/core/src/workspace/program.rs`).
  Scenario: an orchestrator's root is dropped by ⌃C and a prompt; a working or blocked child with its own title then
  names the tab and the header. Fix: use only the root's title, which needs the root title on the wire (a proto
  change). Source: E1 review M2.
- **G45: ⌘K, Activity and phase banners show the session name, not the program title.** `launcher_input`
  (`crates/core/src/workspace/models.rs`), `crates/core/src/models/activity.rs`, `name_of`
  (`crates/core/src/workspace/program.rs`). Scenario: two Claude tabs titled "Fix login bug" and "Refactor tabs" both
  read "claude" in ⌘K and Activity, and typing "login" finds neither. Fix: show `pane_title` there, behind
  `full_palette`. Source: E1 review M4.

E2, Mute Tab / Mark Tab Unread
- **G46: the mute mark may read as "waiting".** `mute_mark` (`crates/app-gpui/src/shell/tab_bar.rs`). Scenario:
  the struck `BellDot` at 9 pt is the WAIT and Notifications glyph; if the 1 px strike does not cross the bell, a muted
  tab looks like it wants you. Fix: add Lucide `bell-off` to the icon subset and draw it without the strike (four
  steps in `task-E2-report.md`, "Run on the Mac (addition)"). Source: E2 review M4; decided by the Mac hand check.
- **G47: mute does not survive a daemon restart.** `ProgramTrack::muted` (`crates/core/src/workspace/program.rs`),
  cleared in `on_new_epoch`. Scenario: after a reboot or `pkill 22nd-daemon` the rebuilt tabs come back unmuted, and
  so does a whole tab reopened with ⇧⌘T. Fix: if wanted, keep the muted tabs in `layout.json`. Source:
  `task-E2-report.md` ("Epoch: I chose clearing").

E3, Balance Splits / Split Best Fit (its owner questions are under "For the owner to decide")
- **G48: Balance can set a ratio below the 0.1 drag clamp.** `Tab::balance` (`crates/core/src/workspace/panes.rs`).
  Scenario: a run of 11 or more panes in one direction gets an outer ratio of 1/11, and the first drag of that
  divider jumps to 0.1. Fix: none planned (clamping breaks the equal shares); documented on `balance`. Source: E3
  review M1.

E4, file drops type escaped paths
- **G49: fish's internal marker code points pass through.** `dropped_paths_text`
  (`crates/core/src/terminal/input.rs`). Scenario: a name holding U+FDD1 (fish's `ANY_CHAR` marker) might glob inside
  its own word, so `rm <drop>` could match siblings; it cannot start a command. Fix: refuse U+FDD0–U+FDEF, U+FFFE and
  U+FFFF as control characters are refused, with a test. Source: E4 review N1. Since batch G task G2, pasted file
  names go through the same function (G104).
- **G50: bidi format characters pass through.** Same function. Scenario: U+202E in a name makes the typed path
  look like another path; parsing is unchanged. Fix: optionally refuse U+202A–U+202E and U+2066–U+2069 with G49.
  Source: E4 review N2.
- **G51: shells in a legacy multibyte locale.** Same function. Scenario: under SJIS, GBK or Big5 a lead byte can
  swallow the `\` placed after it; 22nd starts shells with a UTF-8 `LANG`, so only an rc override is affected. Fix:
  none planned. Source: E4 review N3.
- **G52: untested drop paths.** `crates/app-gpui/tests/dnd.rs`, `tests/terminal_input.rs`. Scenario: a drop that
  should close the ⚙ popover or a menu, or land on a scrolled-back pane, a pane with its find bar open, or a pane
  with an IME composition, has no test; only the launcher close is tested. Fix: tests like
  `a_drop_closes_the_launcher_as_an_outside_press`. Source: E4 review N4 and round-1 M4.

E5, copy on selection
- **G53: no test drives the setting into a real pane.** `sync_views` (`crates/app-gpui/src/shell/mod.rs`,
  `state.copy_on_select = prefs.copy_on_select`). Scenario: a refactor drops that line; the toggles still write
  `settings.json`, every test stays green, and drags in the app stop copying. Fix: a `flows.rs` test that toggles
  `BoolKey::CopyOnSelect` from the palette, drags and checks the clipboard. Source: E5 review M1.
- **G54: releasing the drag outside the pane is untested.** `on_mouse_up_out` (`crates/app-gpui/src/terminal/view.rs`).
  Scenario: the report says a release outside copies once; nothing checks it. Fix: copy
  `drag_outside_the_pane_selects_to_the_clamped_edge` with copy on and assert the clipboard. Source: E5 review M2.
- **G55 (closed for gpui by batch G task G4, c16c138, once its Mac tests pass; egui still has none): no double-click
  word or triple-click line select.** `crates/app-gpui/src/terminal/view.rs` (gpui and egui
  have neither). Scenario: a Rex user double-clicks a path and expects it on the clipboard. Fix: when word and line
  select land, create the selection on press and set `press`, so the same mouse-up path copies it. Source: E5 review
  M3 (Rex parity).

E6, Copy Debug Info
- Nothing open.

E7 and E7b, cheap gap fixes
- **G56: a released "needs input" can repeat a banner.** `Policy::poll` (`crates/notify/src/policy.rs`),
  `same_event` (`crates/core/src/notify.rs`). Scenario: a detector WAIT posts and the report's Blocked lands within
  10 s, so the held Blocked posts again at the debounce end; or an OSC 9 posted between the hold and the release is
  more than 5 s from the release. Fix: drop a held group-0 phase when a WAIT or Bell of the session fires, and pass the
  hold time to `same_event`. Source: E7 review M1.
- **G57: a released phase shows the message from when it was held.** `pending_phase` in `policy.rs`, `tick_phases`
  in `crates/core/src/notify.rs`. Scenario: a second permission prompt replaces the first with no Working between, and
  the banner names the first tool. Fix: refresh the stored `msg` when the fact's `msg` changes, or read it at release.
  Source: E7 review M2.
- **G58: an earlier, switched-off agent mutes a later one (owner call).** `notice` (`policy.rs`). Scenario: a pane ran
  Claude with `notify_claude` off, then runs Codex with `notify_codex` on; Codex's OSC 9 notices are dropped until the
  pane closes, and a plain shell after an agent stays under that agent's switch. Fix: gate on `off(kind.or(last))` so a
  recognised agent's own switch wins. Source: E7 review M4.
- **G59: variation selectors are an invisible channel in titles.** `is_invisible` (`crates/term/src/program.rs`).
  Scenario: a run of VS17–VS256 (U+E0100–U+E01EF) after an emoji is invisible and can carry hidden bytes ("emoji
  smuggling"); pre-existing, not widened by E7. Fix: strip U+FE00–U+FE0E and U+E0100–U+E01EF, and keep U+FE0F only after
  a pictograph or keycap base. Source: E7 review M6.
- **G60: subdivision flags split.** Same file. Scenario: 🏴󠁧󠁢󠁳󠁣󠁴󠁿 uses tag characters U+E0020–U+E007F, which are
  stripped, so it shows as a black flag. Fix: none now; could go with G61. Source: E7 review M7.
- **G61: macOS banners still split ZWJ emoji.** `sanitize` / `is_format_char` (`crates/notify/src/notifier.rs`).
  Scenario: 👩‍💻 in a 7501 `msg` shows as 👩💻 in the OS notification, though tab titles keep it. Fix: give the
  notifier E7's `joins_emoji` rule. Source: `task-E7-report.md` ("Not done").

F1, program resume
- **G62: "at a prompt" means only an OSC 7 naming the dir.** `poll_resume_typing`
  (`crates/core/src/workspace/resume.rs`). Scenario: a `.zshrc` that `cd`s with a `chpwd` OSC 7 snippet and then runs
  `exec tmux` can get the resume line typed into tmux; an owner `precmd` hook that reads stdin would see the line.
  Fix: also require OSC 133;A (`ShellPhase::Prompt`) after the matching OSC 7 and a local or empty host; needs the
  shell phase in the session report. Source: F1 re-review minor 2.
- **G63: a directory reached through a symlink never resumes.** `resume.rs`; the daemon sets no `PWD` on spawn.
  Scenario: a record at `~/code/proj` (a symlink to `/Volumes/…`) comes back as the physical path, never matches, and
  the line is dropped after 10 s (safe). Fix: set `PWD=<cwd>` in the rebuilt shell's env, or compare canonical paths.
  Source: F1 re-review minor 3.
- **G64: the kept account is lost after the record drops.** `record_resume` (`resume.rs`). Scenario: after an app
  relaunch, a Ctrl-Z/`fg` or `/clear` deletes the record, the next hook recreates it with no account, and the resume
  uses the picker's current account (wrong config dir for a multi-account user). Fix: remember the account per session
  in `agent_accounts` when adopting from a saved record. Source: F1 re-review minor 4.
- **G65: a nested agent takes over the record.** `crates/agent/src/hook.rs` and the shim. Scenario: Claude runs
  `codex exec …` (or `claude -p`) through its Bash tool; the inner agent inherits the hook token, and a restart while it
  runs resumes `codex resume <inner thread>` instead of the user's Claude. Fix: the shim exports a nesting marker,
  and the hook then omits `sid` and treats its clear as a child's. Source: F1 review minor 2.
- **G66: a crash right after a rebuild can resume twice.** `apply_rebuild` (`crates/core/src/workspace/rebuild.rs`)
  and the `layout.json` save. Scenario: the app crashes in the ~1 s between typing the line and saving the consumed
  records; the next launch plans again and runs a second `--resume` beside the first. Fix: queue resume lines only after
  the post-rebuild save is written. Source: F1 review minor 3.
- **G67: only zsh through 22nd's wrapper reports OSC 7 from 22nd's integration.** `crates/accounts/src/zsh.rs`
  (`_twenty2nd_marks_precmd`); see the `resume.rs` module doc. Scenario: bash panes report no OSC 7 unless the user's
  config sends it, so they never get a record (fish 4 sends its own); zsh whose own integration stands 22nd's marks
  down, and the p10k instant prompt's first prompt, can miss the 10 s gate. Fix: bash and fish integrations (G18).
  Source: `task-F1-report.md` fix round 1, "Which shells report OSC 7".
- **G68: later.** OSC 7577 (the generic resume protocol); resume rules for other programs; carrying allowlisted
  flags of the original launch (needs argv); recording at `SessionStart` (today the first prompt records it). Source:
  `task-F1-report.md` "Left for later", `f-batch.md` F1.

F2, tabs in the sidebar
- **G69: `sidebar_tabs` has no Settings window row.** `crates/app-gpui/src/settings_window/pages/interface.rs`;
  `LEFT_OUT` in `settings_fields_are_covered` (`crates/core/src/prefs/actions.rs`). Scenario: the only switch is ⌘K
  "Show or hide tabs in sidebar". Fix: an Interface-page row, then make it a `BoolKey` and drop it from `LEFT_OUT`.
  Source: `task-F2-report.md` "Left for later", `progress.md`.
- **G70: later.** Tab rows for worktrees that are not selected (Rex's full tree); close on hover, right-click menu,
  drag to reorder, unread dots per tab; keyboard navigation in the rows; with several groups only the focused group's
  active tab is highlighted. Source: `task-F2-report.md` "Left for later".

F4, rebindable shortcuts
- **G71: the rebind that keeps the other bindings has no direct test.** `keymap::apply`
  (`crates/app-gpui/src/keymap.rs`). Scenario: a change drops or reorders the non-command bindings (terminal ⌘C after
  `CopySelection`, launcher ⌃J/⌃K, kit, band) and every test stays green. Fix: snapshot `(action, keystroke, context)`
  of non-command bindings before and after the reload in `rebound_close_pane_fires_once_held`; note in
  `crates/app-gpui/KNOWN-GAPS.md` that `apply` relies on later bindings winning and `bindings()` keeping insertion
  order. Source: F4 review M4.
- **G72: `once_chords` does more work per key than needed.** `crates/app-gpui/src/shell/mod.rs`. Scenario: each key
  walks ~120 bindings and clones every fire-once keystroke (microseconds; fine at key repeat). Fix: match the typed
  keystroke first, or cache by `Keymap::version()`. Source: F4 review M5.
- **G73: a user chord can take a key the terminal needs (owner call).** `parse_chord` / `reserved`
  (`crates/core/src/keybindings.rs`). Scenario: binding a command to `ctrl-c`, `ctrl-d`, `ctrl-z` or `alt-b` wins over
  the terminal, so ^C stops reaching the shell. Fix: refuse ctrl-only and alt-only letter chords, or warn "the shell no
  longer sees it". Source: F4 review M6.
- **G74: file handling minors.** `warning` and `from_json` (`keybindings.rs`). Scenarios: user strings go into the
  status line verbatim and unbounded; a UTF-8 BOM makes the whole file invalid; a broken file on Reload drops every
  custom binding; a shifted-symbol user chord (`cmd-shift-]`) leaves the loser's twin (`cmd-shift-}`) bound. Fix: cap
  each item (~40 chars, "… and N more"), strip a leading BOM, optionally keep the last good keymap. Source: F4 review
  M7.
- **G75: review notes.** The `PALETTE_ONLY` doc comment (`crates/core/src/commands.rs`) omits Reload Keybindings; a
  promoted twin can show as "⇧⌘}"; `no_warning_carries_a_path` would misfire on a chord such as `cmd-/`. Fix: one-line
  doc fix; the rest acceptable. Source: F4 re-review N1–N3.
- **G76: later.** Watching the file; key sequences and modes; rebinding the view keys (⌘F, ⌘G, ⌘C, ⌘V, ⌘Q stay
  reserved); a "Change Shortcut…" UI; layout twins for user chords. These still show the fixed default hints: pane
  header tooltips, sidebar and title tooltips, Settings → Shortcuts, the quick-open Claude/Codex rows, the Undo Close
  notice. Source: `task-F4-report.md` "Left for later".

F6, ports chip
- **G77: apps built before F6 must be quit before an F6+ daemon runs (upgrade note).** `read_loop`
  (`crates/client/src/daemon.rs`) of older builds. Scenario: an older app (egui, a `main` build, an older gpui-port
  build) cannot decode `DaemonMsg::Ports` and reconnects every 200 ms, listing, attaching and redrawing, until it is
  quit; the daemon cannot tell builds apart because the protocol stays 7. Fix: none for old builds; builds from F6 on
  skip undecodable frames. Source: F6 review I1, `task-F6-report.md` "KNOWN-GAPS".
- **G78: servers outside the shell's session get no chip.** Session membership (`getsid`) in
  `crates/agent/src/ports.rs`. Scenario: `setsid`/`daemon(3)` servers, anything inside tmux or screen, `brew
  services`/launchd jobs, `docker run -p`, and servers under `sudo` (EPERM) show nothing; `nohup`, `npm run dev`, vite
  and `python3 -m http.server` are found. Fix: none planned. Source: F6 review minor 1.
- **G79: a server bound to one non-loopback address gets a chip that does not open.** `ports.rs`. Scenario: `vite
  --host 192.168.1.5` shows `:5173`, but `http://localhost:5173` is refused. Fix: skip listeners whose `insi_laddr` is
  neither unspecified nor loopback, or open the bound address. Source: F6 review minor 4.
- **G80: no port lookup on Linux.** `ports.rs` is macOS-only. Scenario: the daemon reports no ports on Linux. Fix:
  `/proc/net/tcp` plus fd inodes. Source: `task-F6-report.md` "Left for later".
- **G81: every live session is polled while any client is connected.** The ticker (`crates/daemon/src/server.rs`).
  Scenario: with only the egui app attached (which shows no chip) the daemon still polls every 2 s (~1 ms a poll,
  capped at 2000 socket lookups). Fix: poll only the sessions a gpui client mirrors. Source: `task-F6-report.md`.
- **G82: later.** A menu to pick among several ports (today the chip opens the lowest and the tooltip lists the
  rest); filtering ports agents open, such as an OAuth callback. Source: `task-F6-report.md` "Left for later".

F7, macOS menu bar
- **G83: Close Pane, Close Tab and Activity show no chord.** `chordless_actions` (`crates/app-gpui/src/menu.rs`).
  Scenario: File shows Close Pane and Close Tab without ⌘W / ⇧⌘W and View → Activity without ⌘., unlike Rex. Fix: if
  the held-⌘W Mac check closes exactly one pane, switch the three items to their command actions (steps in
  `task-F7-report.md` fix round 1). Source: F7 review M1.
- **G84: later.** The Services submenu (`MenuItem::os_submenu`); Bring All to Front is approximated (gpui has no
  `arrangeInFront:`); no zoom reset (no command; batch G task G5 added View → Reset Font Size, ⌘0), no New Window (single window), no Cut/Undo/Redo; more command items
  (Undo Close, Add Repo, New Worktree, splits, CHANGES, Zoom Pane, the palette). Source: `task-F7-report.md` "Left for
  later".

Docs
- **G85: parity rows missing.** `docs/handoff/gpui-parity.md`. Scenario: no rows for E3, E4, E5 or F6, and the
  row-count line was not updated after F2's P59. Fix: add the rows with the tests the reports list, then set Result
  after the Mac run. Source: E3 review M4, E5 review M6, `task-E4-report.md`, `task-F6-report.md`,
  `task-F2-report.md`. Done: P60–P63, and the count line, after the Mac run of 2026-12-08.

F3, copy mode (merged 4d05990 and rx-f3b 487e8d0)
- **G86: a false history top can refuse a valid yank with "Copy cancelled: N lines were not available".**
  `CopyMode` top tracking (`cap`, `top_shown`, `seen_top`) in `crates/core/src/terminal/copy_mode.rs`. Scenarios:
  on Ghostty the history grows between page trims; if the view was away from the top meanwhile, `cap` is stale, and a
  frame the user places (key or wheel) at exactly that offset is taken for the top, so the yank warns about lines that
  still exist. A daemon that does not answer an upward scroll for 1 s or more also looks like the top (the yank warns
  `Gone(n)` rather than "could not be read"). After a Ghostty page trim with the view at the top, the cursor can sit
  invisibly above the view for up to 1 s. Rare; the clipboard is never touched, and re-entering copy mode clears it.
  Fix: forget `cap` when the count advanced while the previous frame was not at the top, with a rig test of the
  review's scenario. Source: F3 re-review 2 minor 1, `task-F3-report.md` fix round 2 "Still open".
- **G87: `w`, `b` and `e` stop at rows copy mode has not kept.** `next_pos` / `prev_pos` in `copy_mode.rs`. Scenario:
  `g`, `G`, `H`, then `b`: the line above the view was never shown, so `b` does nothing and does not scroll, where vim
  goes to the previous word. Fix: on a view edge with an unseen neighbour, scroll there and replay the motion when the
  frame lands (the round-3 queue could carry it). Source: F3 review minor 2, fix round 1 minor 2.
- **G88: a big yank is slow, heavy and silent.** `remember`, `MAX_YANK_LINES` (10,000) in `copy_mode.rs`. Scenario:
  `g V G y` over the daemon takes one frame per screen of rows it never saw (about 250 round trips for 10,000 lines on
  a 40-row pane), holds up to about 40 MB of cells at 80 columns (about 100 MB at 200) until it ends, shows no
  "Copying…" sign, and swallows keys other than Esc, `q` and ⌃C meanwhile; more than 10,000 lines are refused at `y`.
  Fix: keep slim rows or text in the cache, and a header mark while collecting. Source: F3 re-review minor 4,
  `task-F3-report.md` fix round 2 minor 4 and "Still open".
- **G89: edges of the key queue and of a scrollback clear.** `copy_mode.rs` (round-3 queue, `MAX_QUEUED` 32).
  Scenarios: `g` on a trimmed history whose view is already at the top, before that top was found, cannot move the
  view, so after 1 s the queued keys are dropped (a queued yank warns "Copy cancelled"; retyping works); keys past 32
  are dropped silently (harmless for held motions); a `CSI 3J` during copy mode can leave the cursor on a cleared line
  for up to 1 s. Fix: none planned. Source: `task-F3-report.md` fix round 3 "Left for later", "Left for later".
- **G90: notice wording.** `cancel_notice` in `copy_mode.rs`. Scenario: "a copy takes at most 10000 lines" has no
  separator, and an interrupted yank says only "Copy cancelled", with no reason. Fix: "10,000"; "Copy cancelled: the
  pane changed" or "the session ended". Source: F3 re-review 2 minor 2.
- **G91: later.** Counts (`5j`), `gg` as two keys, `f`/`t`/`%`, `W B E`, `{ }`, `zz`, block selection, `o`; `/` and
  `?` hand off to the find bar instead of searching in the mode, and `n`/`N` do not move the copy cursor; leaving does
  not scroll back to where the view was (Rex does, `research.md` §3); `j`/`k` past the edge centre the line instead of
  scrolling one row; no menu-bar item; the header's `COPY` mark has no tooltip. Source: `task-F3-report.md` "Left for
  later".

F5, Quick Terminal (merged db69eff, rx-f5b 76aaa22, rx-f5c cc41218)
- **G92: the global hotkey uses ANSI key positions.** `carbon_hotkey` (`crates/core/src/quick_terminal.rs`) and the
  `RegisterEventHotKey` call in `crates/app-gpui/src/quick_mac.rs`. Scenario: on AZERTY, `ctrl-a` registers the key in
  the ANSI A position, which is Q; on any non-US layout ⌃` means the key in the ` position. Fix: a layout-aware lookup
  (`TISCopyCurrentKeyboardLayoutInputSource` plus `UCKeyTranslate`) to find the key code for a character, Mac-only,
  after the Mac run. Source: Codex round 1 #2 (rejected for now), `task-F5-report.md` "Left for later".
- **G93: ⌘H, then the hotkey, brings the main window back.** `NativeWindow::present` (`quick_mac.rs`). Scenario:
  `unhideWithoutActivation` unhides every 22nd window, so hiding the panel afterwards leaves the main window up and the
  user's ⌘H is undone. Fix: if the Mac check confirms it, send the panel `setCanHide:NO` and drop the unhide (keep it
  only as a fallback when the panel is still not visible). Source: F5 re-review minor 2, Mac check 10.
- **G94: kept quick shells cannot be seen.** `QuickState::kept` (`crates/core/src/workspace/quick.rs`). Scenario: a
  second live `22nd:quick` session (from a pre-fix build, a spawn that landed in a lineage change, or a hand-made tag)
  holds a PTY in the daemon with no sign; it comes back only when the shown shell exits, one per exit. Rare, no data
  loss. Fix (optional): a status line note "N earlier Quick Terminal shells kept". Source: F5 re-review minor 5.
- **G95: the hotkey is `settings.json` only.** `quick_terminal_hotkey` is on `LEFT_OUT` in
  `crates/core/src/prefs/actions.rs`. Scenario: there is no Settings row or chord recorder, and an outside edit of
  `settings.json` is read only at launch, so changing the hotkey means quit, edit, relaunch. Fix: a Settings row once a
  chord field exists. Source: `task-F5-report.md` "Left for later".
- **G96: the native panel has no automated test.** `crates/app-gpui/src/quick_mac.rs`, `crates/app-gpui/src/menu.rs`.
  Scenario: `tests/quick.rs` runs through `FakeHotkeys` and the test platform, so the Carbon hotkey, the frame, the
  ⌘H path, `hidesOnDeactivate:NO` and the Bring All to Front / Minimize / Zoom skips are covered only by hand checks.
  Fix: a gpui test for the Bring All to Front skip at least. Source: F5 re-review minor 6, "Tests".
- **G97: later.** Hiding during screen sharing (`NSWindowSharingNone`); a slide animation; height, edge and display
  settings (Rex: pin to top, left, right or bottom, width, height, display); no ports chip (no header); none on Windows
  or egui, as specified. Source: `task-F5-report.md` "Left for later", `research.md` §3.

### Rex parity batch G: gaps left

Built on Windows on 2026-12-08 and merged into `gpui-port` (tasks G1 2a737a4 + b014cd5, G4 c16c138, G7 7549ba3, G2
c61bb9e, G5 8d42163, G6 620cb18, G3 1b9b425 + 692c45a, G8 9da6fca), not yet run on the Mac. Sources are in
`.superpowers/sdd/rex-parity-3/` (`task-G<n>-report.md` with its fix rounds, `task-G<n>-review.md`, `progress.md`,
`g-batch.md`, `research.md`); "G2 review M2" means `rex-parity-3/task-G2-review.md`, finding M2. The Mac run list
and hand checks are in `docs/handoff/2026-12-07-session-handoff.md`, "Night of 2026-12-08: Rex parity batch G".

Closed by the batch, pending the Mac run: G55 for gpui (task G4); G84's zoom reset (task G5).

Task G1, text-editing keys
- **G98: no opt-out for the typed bytes (owner call).** `TEXT_EDIT` and `EditKeys::effective`
  (`crates/core/src/terminal/input.rs`). Scenario: in vim normal mode ⌘← sends ^A and silently turns `port = 8080`
  into `8081`; with a C-a tmux or screen prefix ⌘← starts a prefix sequence; ⌥→ in vim insert mode sends ESC f, which
  leaves insert mode. iTerm2 and Ghostty send the same bytes but let the user unbind them; in 22nd the only way is to
  bind the chord to some command in `keybindings.json`. Fix: let `keybindings.json` free a text-edit chord, or a
  Settings toggle. Source: G1 review M1.
- **G99: nothing pins copy mode's precedence over the five chords.** `on_key_down`
  (`crates/app-gpui/src/terminal/view.rs`). Scenario: a refactor moves `key_down_with` above the copy-mode branch;
  then ⌥← types ESC b and ⌘⌫ types ^U into the shell during copy mode, and every test stays green
  (`copy_mode_keys_never_reach_the_session` uses a standalone view whose `edit_keys` are `NONE`). Fix: a `flows.rs`
  test that enters copy mode with ⇧⌘X and presses the five chords, asserting no writes. Source: G1 review M2.
- **G100: later.** ⌥←/→ as CSI 1;3D/1;3C, or a setting for full-screen programs; ⇧⌘←/→ and ⌥⇧ arrows to select;
  ⌘⌦ and ⌥⌦ forward kills; an "Option sends Alt" setting for letters. Source: `task-G1-report.md` "Later".

Task G2, paste files and images
- **G101: a TIFF-only image is pasted as `.tiff`.** `write_paste_image` (`crates/core/src/terminal/paste.rs`).
  Scenario: an app that puts only TIFF on the pasteboard gives `paste-<ms>.tiff`, which Claude may not read (it reads
  PNG, JPEG, GIF, WebP). Fix: convert to PNG (needs the `image` crate in app-gpui). Source: `task-G2-report.md`
  "Later".
- **G102: an image that comes with a string is never seen.** gpui's `Pasteboard::read` stops at the string. Scenario:
  a browser "Copy Image" that adds the URL or alt text pastes that text. Fix: a gpui change or our own NSPasteboard
  read. Source: `task-G2-report.md` "Later".
- **G103: the image is written on the UI thread.** `on_paste` → `resolve_paste`
  (`crates/app-gpui/src/terminal/view.rs`). Scenario: ⌘V of a large Retina screenshot writes up to 50 MB inside the
  frame; usually a few MB and unnoticed. Fix: `write_paste_image` in `cx.background_spawn`, feed the path when done.
  Source: G2 review M2.
- **G104: E4's open N1/N2 now cover pastes too.** `dropped_paths_text` (`crates/core/src/terminal/input.rs`).
  Scenario: G49 (fish marker code points) and G50 (bidi characters) apply to copied Finder names as well as drops.
  Fix: refuse those code points there; that covers both. Source: G2 review M5.
- **G105: the paste dir's owner check has no test.** `check_dir` (`paste.rs`). Scenario: refusing a dir owned by
  another uid needs a second uid or root, so only mode, symlink and sticky-parent rules are unit-tested. Also by design:
  the sweep runs only at launch, so a long-running app keeps the day's images. Fix: the `sudo` hand check in the
  handoff. Source: `task-G2-report.md` fix round 1 M4, "Later".

Task G4, double- and triple-click
- **G106: on alacritty a word stops where a wide character wrapped.** `word_at`
  (`crates/core/src/terminal/selection.rs`). Scenario: 79 `x` then `中` in 80 columns: Ghostty's spacer head is
  stepped over, but alacritty's leading wide-char spacer reaches `Screen` as a plain space, so the word breaks there.
  Fix: a `Screen` field or a term snapshot change (which would change egui's copy). Source: `task-G4-report.md`
  "Later", G4 review "The alacritty limit".
- **G107: a trailing `.`, `:` or `?` is part of the word.** The word set in `selection.rs`. Scenario: double-clicking
  `/tmp/foo` in `see /tmp/foo.` selects `/tmp/foo.`. Fix: trim trailing punctuation as link detection does, or a
  setting for word characters (Ghostty's `selection-word-chars`). Source: `task-G4-report.md` Design and "Later".
- **G108: later.** A word or line is cut at the viewport edge (scrollback, or a wrapped line taller than the screen):
  `word_at`/`line_at` see only the snapshot; the word set is a constant; no shift-click extend; 4+ clicks act as a
  triple-click; egui has no multi-click selection; no gpui test streams output during a unit drag. Source:
  `task-G4-report.md` "Later", G4 review "Test quality".

Task G5, scrollback and standard chords
- **G109: no engine test sends the ±2^30 scroll.** `scroll_display_and_scroll_to_move_the_offset`
  (`crates/term/src/engine/conformance.rs`). Scenario: ⌘Home / ⌘End send `±SCROLL_ALL` (`1 << 30`); alacritty's sum
  is covered by a `const` assert, but nothing runs either engine with that delta (the tests use ±1000). Fix: add
  `scroll_display(1 << 30)` (offset = history) and `scroll_display(-(1 << 30))` (offset 0); Ghostty runs it on the Mac.
  Source: G5 review #5.
- **G110: later.** Select All in Pane covers the visible screen only (scrollback needs a history read the backend
  does not offer); no Scroll Line Up/Down (Rex lists them without a chord); ⌃Tab would need unbinding if 22nd ever
  speaks the kitty keyboard protocol. Source: `task-G5-report.md` "Later".

Task G6, Rename Tab / Rename Pane
- **G111: the prompt field takes unlimited text.** `prompt_popup` (`crates/app-gpui/src/launcher.rs`),
  `crates/app-gpui/src/kit/text_field.rs`. Scenario: paste a 10,000-character line: the field shows and scrolls all of
  it, and Enter keeps the first 64 with no hint. Fix: a `max_chars` on `TextField` in prompt mode, or a "max 64" footer.
  Source: G6 review M5.
- **G112: labels are not used in Activity, notification titles, the Undo Close notice or a pane-only label in the
  palette.** `crates/core/src/models/activity.rs`, `name_of` (`crates/core/src/workspace/program.rs`),
  `crates/core/src/workspace/undo_close.rs`, `crates/core/src/workspace/models.rs`. Scenario: a pane renamed "server"
  still reads "zsh" in Activity, its banner and "Reopened zsh". Fix: use `pane_title` / `tab_label` there; Activity and
  notifications are the owner's call (Rex's docs are silent). Source: G6 review M6.
- **G113: later.** A context-menu "Rename…" on the capsule and the header (G9, owner); double-click a capsule to
  rename (not in Rex's docs); no menu-bar items. Source: `task-G6-report.md` "Later".

Task G7, theme rows
- **G114: no "Change Theme…" picker (owner call).** `PER_SECTION` (`crates/core/src/launcher.rs`). Scenario: a query
  shows at most 6 rows per section, so `theme` lists the dark built-ins and 22nd Light, and Paper, Mint, Mist and every
  imported theme are cut; "dark theme" or "light theme" lists one whole list. Fix: a second-step picker listing every
  theme, as Rex also offers. Source: G7 review minor 2, `task-G7-report.md` "Later".
- **G115: invisible characters in imported theme names.** `clean_name` (`crates/core/src/prefs/theme_store.rs`).
  Scenario: `char::is_control` drops only Cc, so `22nd\u{200B} Dark.theme` shows a second row that reads like 22nd Dark
  (the Themes page too). Fix: also drop format characters (bidi and zero-width ranges). Source: G7 review minor 1.
- **G116: later.** No theme swatch on the rows; two imported themes with the same display name give two identical
  rows (the ids differ, so picking works). Source: `task-G7-report.md` "Later".

Task G3, clickable URLs
- **G118: the Quick Terminal does nothing on a file or mailto ⌘-click with Ask or Never.** `QuickView`
  (`crates/app-gpui/src/quick.rs`) does not subscribe to its view's events. Scenario: with the default Ask, ⌘-click
  `file:///tmp/` in the Quick Terminal: no band, no notice, nothing opens. It fails safe, web links and Always work,
  and Quick drops `PasteRefused` and `CopyCancelled` the same way. Fix: subscribe in `QuickView` and route
  `AskOpenLink` and `LinkRefused` to the main window's band and notice, or show a one-line notice in Quick. Source: G3
  review M7.
- **G119: a URL with non-ASCII characters stops early.** `find_urls` (`crates/core/src/terminal/links.rs`) takes only
  RFC 3986's ASCII set. Scenario: `https://ja.wikipedia.org/wiki/東京` links only up to `wiki/`. (A URL pasted straight
  into CJK text, `…/a中文`, stopping at the CJK text is wanted.) Fix: accept IRI characters, keeping control, bidi and
  zero-width ones out. Source: `task-G3-report.md` Design, "Later".
- **G120: a wrapped URL cut by the viewport edge opens truncated.** `links_in` / `link_at` (`links.rs`) read only the
  `Screen` snapshot. Scenario: a wrapped line whose start has scrolled off the top is read from row 0, so ⌘-click opens
  the URL without its start; scrolled back, a bottom row showing `https://example.com/very/lo` opens that partial URL.
  It matches what is visible, so it is not a spoof. Fix: read history rows (as G108 needs for words). Source:
  `task-G3-report.md` "Later", G3 review M8.
- **G121: two URLs joined by a comma are one link.** `find_urls` (`links.rs`). Scenario: `https://a.io,https://b.io`
  underlines and opens as one URL, because `,` is a URL character. Fix: end a URL where a new scheme starts right after
  a `,`. Source: `task-G3-report.md` "Later".
- **G122: the hover underline is always `term_fg`.** The link underline in `crates/app-gpui/src/terminal/view.rs`.
  Scenario: it ignores the cell's own colour and is not dimmed in an inactive pane; how it looks on Glass is a Mac
  judgement. Fix: follow the cell colour or the accent, dimmed like the text, after the Glass hand check. Source:
  `task-G3-report.md` "Left out", `research.md` §4.
- **G123: the shell misses modifier changes when nothing has focus.** `Shell::modifiers_changed`
  (`crates/app-gpui/src/shell/mod.rs`); gpui sends `ModifiersChanged` only along the focus path. Scenario: with nothing
  in the window focused, ⌘ over a URL shows no underline, and releasing ⌘ leaves a stale underline and hand, until the
  next pointer move or frame. A ⌘-click still works. Not seen in the running app. Fix: a handler on the stage root.
  Source: `task-G3-report.md` fix round 1, M1.
- **G124: a click can open a URL that has not been painted yet (Codex R2 #1, rejected for now).** `refresh_link` /
  `link_to_click` (`crates/app-gpui/src/terminal/view.rs`): the hover link cache reads the backend's newest screen,
  not the painted frame. Scenario: a pointer move and a click inside one frame, while output rewrites the same cells,
  open a URL the user never saw. Rejected for now: it is a one-frame window, programs get no pointer events, a web link
  is something the program could print anyway, and file and mailto links still go through Ask with the exact URL.
  Fix: resolve clicks against the last painted screen. Source: `progress.md`, Codex R2.
- **G125: later.** OSC 8 hyperlink targets (a `Screen` field and an appended proto change); Quick Look (⌘Y) on this
  detector; Rex's "Trusted links" list. Source: `task-G3-report.md` "Later".

Task G8, autobalance splits
- **G126: Undo Close does not bring back a split's drag mark.** `place_of` and `wrap_sibling`
  (`crates/core/src/workspace/undo_close.rs`): `Place::Beside` does not record `user_sized`, and the rebuilt split is
  unmarked. Scenario: in A | (B | C), drag B|C, close C (the split and its mark go), then ⇧⌘T: C comes back beside B
  and is evened to half. Fix: record `user_sized` in `Place::Beside` and pass it to `wrap_sibling`. Source: G8 review
  M1.
- **G127: a drag is marked even while the setting is off (by design).** `drag_pane_divider`
  (`crates/core/src/workspace/tabs_ops.rs`) → `Tab::drag_ratio` (`panes.rs`). Scenario: in gpui, any pane divider
  drag writes `"user_sized": true` to `layout.json` with Autobalance off. Ratios and behaviour do not change, older
  builds ignore the key and egui never writes it; the mark lets Autobalance, turned on later, keep dividers dragged
  before. Fix, if the owner wants the key out while off: mark only when `autobalance_on()`, and lose that. Source: G8
  review M2, `task-G8-report.md` fix round 1.
- **G128: no autobalance when a saved layout is restored.** `reconcile` and `LayoutFile::dedupe`
  (`crates/core/src/workspace/layout.rs`), `apply_rebuild` (`rebuild.rs`). Scenario: a layout saved uneven (the
  setting was off, or an older build) stays uneven at startup and on reconnect, and a rebuild that drops panes is not
  evened until the next split or close. Deliberate: these restore a saved shape rather than open or close a pane. (A
  pane dropped by the sessions poll is evened.) Fix: decide whether they should autobalance. Source:
  `task-G8-report.md` "Left out", "Later".
- **G129: a hidden worktree with several groups is autobalanced in the whole pane area.** `WorkspaceCore::tab_area`
  (`tabs_ops.rs`). Scenario: a pane closes in a worktree that is not shown and has several groups; its tab is evened
  as if it filled the whole pane area, so its dragged dividers land about one divider width off. Fix: none needed
  (pins are proportional), or keep each group's last area. Source: G8 re-review, "Area".

Docs
- **G117: no parity rows for F3, F5 and batch G.** `docs/handoff/gpui-parity.md`. Scenario: copy mode, Quick Terminal
  and tasks G1–G8 have no row, so the Mac run has nowhere to record a result. Fix: add the rows with the tests the
  reports list, then set Result after the Mac run. Source: `task-G1-report.md` and `task-G2-report.md` "Later".
  Done: P64–P72 (G7 is in P55), with Results from the Mac run of 2026-12-08.

### Mac run of 2026-12-08: gaps left

The results are in `docs/handoff/2026-12-07-session-handoff.md`, "Mac run of 2026-12-08: results".

Paste (task G2)
- **G130: the paste dir is checked by path, not through an open fd.** `prepare_dir`, `check_parent` and `check_dir`
  (`crates/core/src/terminal/paste.rs`). Scenario: the checks (owner, 0700, not a symlink, parent not group- or
  world-writable unless sticky) look the path up, and the file is then created by path. Between the check and the
  create there is a short race in which another local user who can write the parent could swap the dir. The parent
  check (8c2b0b0) leaves only a parent the user owns or a sticky one, which narrows it. Fix: open the dir once
  (`O_DIRECTORY | O_NOFOLLOW`), `fstat` it, and create the file with `openat`. Source: the Codex review of the paste
  fix (8c2b0b0), `progress.md` "Mac run 2026-12-08".

Ghostty alt-screen count (f010537)
- **G131 (fixed 7dc424b, merge 0c94192): review lows of the alt-screen resize count (L1–L4).** A stateful `AltSwitch` scanner (`engine/sync_scan.rs`) now catches a switch split across writes on both engines; RIS on alt after a resize moves the epoch once; leave-piece output is counted; tests cover nested `?1049h`, a real rewrap, RIS and `CSI 3 J` on alt. Left (low, from the re-review): no CSI parameter cap in the scanner (harmless extra piece), a terminal restored mid-switch starts its scanner fresh. Original text: `count_piece`, `resized_in_alt`
  (`crates/term/src/engine/ghostty/history.rs`).
  - An alternate-screen switch split across writes is seen only when a write ends at the switch's final `h`. In
    other cuts the entry is not seen, and the marks go on leaving after a resize, as before the fix.
  - RIS (`ESC c`) sent on the alternate screen after a resize: the review left this case open.
  - Output written in the same piece as the leave (`?1049l` and then text): the review left this case open.
  - No test for a rewrap (reflow) across the leave, for a nested `?1049h` while already on the alternate screen, or
    for `CSI 3 J` sent on the alternate screen.
  Fix: tests first, then handle any cut the tests show. Source: f010537 review, `progress.md`.
- **G132 (fixed 7dc424b): a test name is out of date (N1).** Renamed `scroll_epoch_moves_on_full_reset_not_on_alt_screen_resize`. Original text: `scroll_epoch_moves_on_full_reset_and_alt_screen_resize`
  (`crates/term/src/engine/ghostty/tests.rs`). Since f010537 a resize on the alternate screen is counted and the epoch
  stays; only RIS moves it in that test. Fix: rename it, for example `scroll_epoch_moves_on_full_reset_only`. Source:
  f010537 review.
- **G133: SGR 21 differs between the engines (N2).** Ghostty (libghostty-vt) maps SGR 21 to a double underline
  (ECMA-48, xterm); alacritty (vte 0.15, `[21] => Attr::CancelBold`) cancels bold. Scenario: a program that sends
  SGR 21 shows an underline on Ghostty and none on alacritty. The render corpus now uses `4:2` for its double-underline
  case. Also, `.superpowers/sdd/2026-12-07-ghostty-engine/task-GE5-report.md:114` says "`SGR 21` being a double
  underline in both", which is wrong. Fix: none needed in the engine; correct the GE5 report. Source:
  `mac-run-core.md` item 2, f010537 review.
- **G134: Ghostty keeps about 4% less scrollback than configured.** libghostty-vt trims history in whole pages, so a
  5000-line limit kept 4793 lines on the Mac. Scenario: the oldest ~200 lines of a full scrollback are gone earlier
  than on alacritty. `tests/session.rs` already allows `4000..=5000`, and the long-history round trip now allows 4/5.
  Fix: none planned; ask libghostty-vt for a little more than the limit if exact parity matters. Source:
  `mac-run-core.md` item 3.

Worktree delete and parked sessions (750926e, 97ee4fe, 186fe3f, ed574f9, fix-tagged)
- **G135: lows left by the parked-delete fix.**
  - A daemon that cannot answer `ListTagged` (ClientMsg 19), whether built before it (it closes the connection or
    answers `UNKNOWN_REQUEST`) or one of the dev builds of 230733b..efe65cd (which knew only the parked-only
    `ListParked` at 18), makes every worktree delete abort: "This daemon cannot list the worktree's terminals;
    nothing was deleted…". The live terminals of the worktree are stopped before the abort. It never falls back
    to `List`. It happens only when `connect_upgrading` failed to take over the old daemon; quitting and
    reopening 22nd retries the takeover.
  - A worktree reached through a symlinked path gets a different tag. `Registry::tagged` matches the exact
    tag, so a session spawned under one spelling of the path is not found by a delete under the other.
  - The req-first rule for appended `ClientMsg`s (index 20 and up start with `req: u32`, so the daemon can answer
    `UNKNOWN_REQUEST`) is enforced only by a test, `appended_client_msgs_carry_req_first`
    (`crates/proto/tests/proto.rs`), not by the type.
  Fix: canonicalise worktree paths before tagging; the others need nothing now. Source:
  `task-parked-delete-report.md` and its follow-ups (1 to 4).

Text-editing keys (task G1)
- **G136: in vim, ⌘← sends ^A and ⌥→ sends ESC f.** Seen on the Mac (`vim -u NONE -N`). Normal mode: ⌘← increments
  the number under the cursor (10 → 11); ⌥→ leaves an `f` motion pending. Insert mode: ⌘← re-inserts the last insert;
  ⌥→ leaves insert mode and arms `f`, so the next key jumps. ESC b/f suits zsh and readline but misfires in vim. Fix:
  the opt-out (G98) or CSI 1;3D/1;3C for ⌥←/→ (G100). Source: `mac-hand-G1-G5-G6.md` G1 check 5.

Hand-check method
- **G137: notes for the next background hand-check run.** Not product gaps.
  - Parallel GUI instances cross-talk. Every instance opens at the same frame (320,155 1280×800) and covers the
    others; input meant for one agent's instance reached another's (a shell history held a command its agent never
    typed); an instance came to the front without being asked; the clipboard was written by another agent's
    instance. Run one GUI agent at a time, or move each window apart first.
  - A covered window stops redrawing. Input is still processed, but screenshots show a stale frame until the window
    is uncovered (a band appeared about a minute late). A non-key window also repainted only on its next input.
    Read results from files or the clipboard, or keep the window visible.
  - A fresh `TWENTY2ND_HOME` has no repo, so the body shows "⌘O add a repo" and a palette Terminal spawns nothing.
    Adding one needs the ⌘O system dialog. Instead, quit, write `repos.json` and `layout.json` pointing at a
    `git init`ed dir (as `crates/app-gpui/scripts/probe-lib.sh` does), and relaunch.
  Source: `mac-hand-G1-G5-G6.md` findings, `mac-hand-G2-G3-G4.md` setup notes, `mac-hand-G7-G8.md` notes.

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
- **Rex parity batch** (E1–E7, F1–F7): none of its gpui, daemon or `twenty2nd-agent ports` code has run. The ordered
  test list is in `docs/handoff/2026-12-07-session-handoff.md`, "Night of 2026-12-07: Rex parity batch". F3 (copy
  mode) and F5 (Quick Terminal) are in that list too: `--test copy_mode`, `--test quick`, and the Quick Terminal's
  native panel and Carbon hotkey, which only hand checks cover (G96).
- **Rex parity batch G** (tasks G1–G8): none of its gpui code has run. On the Mac only: G2's `cfg(unix)` paste-dir
  tests (`cargo test -p twenty2nd-core terminal::paste`), G6's layout fixture tests on an LF checkout, and every new
  gpui test (`text_edit_keys_reach_the_focused_pty`, `ctrl_tab_steps_tabs_and_types_nothing`, the double-click and
  paste tests in `terminal_input.rs`, `rename_tab_and_pane_through_the_prompt`,
  `enter_on_theme_row_applies_and_repaints`, the menu tests, G3's `cmd_` tests in `terminal_input.rs`,
  `open_link_band_opens_on_enter_and_not_on_esc` in `band.rs`, `an_open_link_band_asks_with_the_url_and_enter_opens`
  in `band/mod.rs`, and the `links_open_apps_dropdown_writes_settings` and `autobalance_splits_toggle_writes_settings`
  tests in `settings_window.rs`). The ordered list and hand checks are in
  `docs/handoff/2026-12-07-session-handoff.md`, "Night of 2026-12-08: Rex parity batch G".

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
The Rex parity batch's hand checks (E1–E7, F1–F7) are a checklist in `docs/handoff/2026-12-07-session-handoff.md`,
"Night of 2026-12-07: Rex parity batch", and batch G's are in "Night of 2026-12-08: Rex parity batch G". They are not
repeated here.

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
- Rex parity batch (`.superpowers/sdd/rex-parity-2/`):
  - **E3: ⌘↩ for Split Pane Best Fit** (Rex's chord). It is free in 22nd (Zoom is ⇧⌘↩), but the batch made every new
    command palette-only. Binding it is one `chord_for` Mac arm plus moving it out of `PALETTE_ONLY`
    (`task-E3-report.md`, "Owner choice").
  - **E3: no fallback direction for Best Fit.** When the longer side is too small to split, it says "pane too small
    to split" even if the other direction fits. Ghostty and Rex do not fall back either (E3 review M2).
  - **E3: Balance Splits leaves group splits alone.** It evens the active tab's pane splits only, not the
    `GroupNode` ratios (E3 review M3).
  - **E7: `kind.or(last)` for the per-agent switch** (G58).
  - **F4: refuse or warn on ctrl/alt chords that take terminal keys** (G73).
  - Controller calls the owner may revisit: a program title names the tab only while its record is live, so Done
    and Error fall back (E1 M1); a pane moved into a tab takes that tab's mute (E2 M2); every new command is
    palette-only with no chord (`progress.md`); the batch F designs (`resume_agents` and `sidebar_tabs` default on,
    keybindings reload by command rather than a watcher, ports read with `proc_pidinfo`) are in `f-batch.md`.
  - **F3: copy mode on ⇧⌘X, not Rex's ⇧⌘C.** ⇧⌘C is Show Changes in core's macOS table, which egui shares, so moving
    it changes egui. Either keep ⇧⌘X (WezTerm's copy-mode key is Ctrl+Shift+X), or move Show Changes. The owner can
    already rebind with `{"command":"copy_mode","keys":"cmd-shift-c"}` in `keybindings.json` (Show Changes then loses
    ⇧⌘C, with a warning) (`task-F3-report.md` Design).
  - **F5: ⌘H, then the hotkey** (G93): keep `unhideWithoutActivation`, or switch to `setCanHide:NO` after the Mac check.
- Rex parity batch G (`.superpowers/sdd/rex-parity-3/`):
  - **G9: right-click menus on tab capsules and pane headers.** Skipped tonight: Rex's docs do not describe context
    menus (`research.md` row 10, `g-batch.md`). The design is ready in `research.md` §5 G9 (Rename, Mute, Mark as
    Unread, splits, Balance, Zoom, Close, through the existing commands and sidebar menu kit).
  - **G1: ⌘⌫ sends ^U, which kills the whole line in zsh** (`kill-whole-line` in the default emacs keymap; iTerm does
    the same; fish and bash delete to the line start). Options: keep it, a zsh-specific binding, or a Settings choice
    (`task-G1-report.md` "Later"). With it, the opt-out for all five chords (G98).
  - **G5: Select All in Pane does not copy, even with `copy_on_select` on.** Copy on select fires only on a drag's
    mouse-up; Rex documents neither behaviour, so today the user presses ⌘C (G5 review #6).
  - **G6: labels in Activity and notification titles** (G112). **G7: a "Change Theme…" picker** (G114).
  - **G8: Autobalance is off by default, and Balance Splits clears the drag marks.** Both are inferences: Rex's docs
    give neither its default nor how the two interact (`task-G8-report.md` Design). A drag is marked even while the
    setting is off (G127).
  - **Built differently from Rex, kept as they are** (`research.md` §3, `g-batch.md`):
    - Toggle Sidebar is ⌘B (Rex: ⌘/).
    - Close Tab is ⇧⌘W (Rex: ⌥⌘W; Rex's ⇧⌘W is Close Window).
    - ⌥⌘←/→ focus a group and ⌥⌘↑/↓ change worktree (Rex: directional pane focus), so a Rex habit lands on a group or
      worktree switch.
    - ⌘T opens the launcher and Enter makes a terminal (Rex: a new tab at once).
    - Program resume keeps only the conversation id, so flags such as `--model opus` are lost (Rex keeps 44
      allowlisted flags; G68).
