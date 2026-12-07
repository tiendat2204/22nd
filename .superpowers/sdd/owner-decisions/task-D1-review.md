# Task D1 review: `osc_notify` defaults to All (rx-d1, b82ad44)

Read-only review of `git diff gpui-port...rx-d1` (6 files, +41 / -11). Worktree `D:/bai tap/22nd-rx-d1`, clean.

Ran here: `cargo test -p twenty2nd-notify` (`CARGO_TARGET_DIR=D:/bai tap/22nd-targets/review-d1`, `CARGO_INCREMENTAL=0`):
`test result: ok. 59 passed; 0 failed`. This includes `osc_notify_defaults_to_all`, `notify_matrix_loads_per_field`,
`old_notify_json_round_trips` and `notice_agents_only_drops_shell_sessions`. Nothing else was run. The core and app-gpui claims below were checked by reading the code.

## Checks

1. **egui is unaffected. Confirmed.** Only one non-test path builds `Event::Notice`:
   `WorkspaceCore::poll_notices` (`crates/core/src/workspace/program.rs:157-185`) → `NotifyGlue::notices`
   (`crates/core/src/notify.rs:665-695`) → `Policy::observe`. That path has two gates. `poll_notices` returns at `program.rs:159`
   unless `features.osc_notices`. `NotifyGlue::notices` returns at `notify.rs:672` unless `self.osc`. `WorkspaceCore` starts with
   `Features::NONE` (`core.rs:348`). `NotifyGlue::inert()` starts with `osc` false. `set_notify` re-applies the core's own
   features (`models.rs:479`). Only app-gpui calls `set_features(Features::GPUI)` (`shell/mod.rs:401`, `app_icon.rs:318,399`).
   `osc_notify` has one reader that makes a decision, `Policy::notice` (`crates/notify/src/policy.rs:370-374`). The only other reader
   is the gpui settings dropdown. egui's settings never mention it. egui keeps the value it loads when it saves `notify.json`, and
   writes `"all"` only when the file has no key, which matches the new default.
2. **No test lost its intent.** The tests that relied on Agents now set it explicitly:
   `notice_agents_only_drops_shell_sessions` (`policy.rs:1002`) and `notice_from_shell_dropped_under_agents_only`
   (`core/src/workspace/tests/program.rs:528-532`). The others either use agent sessions (`notice_from_agent_session_notifies`,
   `notice_off_without_feature`, `blank_notice_is_dropped`, the FU1 dedupe tests and the gpui `tests/notify.rs:358`, all
   `kind: Some(..)`) or already set All (`notice_flood_is_rate_limited`, `untyped_notice_keeps_tracked_kind_and_text_is_capped`,
   `notice_of_a_session_not_in_infos_is_dropped`). `notice_off_without_feature` is stronger now: with All, a dropped notice
   can only come from the feature gate. In `osc_dropdown_writes_notify_json`, `notify_shell` starts with no `notify.json`,
   so `load` returns All. The test ends on Agents, so the final wait can only pass once something has written `notify.json`.
   That is as strong as before, but see M3.
3. **Docs.** README:37 and gpui-parity P52 are updated. The plan, briefs, task reports and
   `2026-12-07-session-handoff.md:190` are dated history and can stay. `KNOWN-GAPS.md` is out of date (I1). No code comment
   says the default is Agents (`core/src/notify.rs:104` and `:661` describe the Agents rule, which is still right).
4. **Noise with All.** The gates in `Policy::notice` (`policy.rs:375-379`) apply to a shell tab (`kind: None`) as well:
   - the master `notifications_enabled` switch;
   - `ctx.suppresses(session)`, the focused pane in a focused window (`policy.rs:136-138`);
   - the per-session limit of 1 per 10 s and the global limit of 6 per 60 s (`policy.rs:383-397`);
   - FU1 same-event dedupe (`core/src/notify.rs:727`);
   - blank text dropped (`program.rs:166`).

   The per-agent switches (`kind_enabled`) only apply when the pane is known to be an agent. A shell tab has no agent switch,
   which is correct. See M2 for the edge case. Scanner (`crates/term/src/osc.rs:226-270`):
   - `9;4;…` goes only to `Progress`, never to a notice. An invalid state (`9;4;5`, `9;4;`) gives nothing. A bare `9;4` hits the
     digit rule and gives nothing.
   - `9;<digits>[;…]`, the ConEmu codes including `9;9;` on Unix, gives nothing.
   - `777` is a notice only with the `notify;` prefix. `777;preexec`, `777;precmd` and `777;container;…` give nothing.
   - Control characters reject the whole notice. Text is cut to `MAX_NOTICE_CHARS`. An empty notice gives nothing.

   Nothing other than an explicit OSC 9 text or 777 notify can become a notice.

## Findings

### Critical

None.

### Important

**I1. `docs/handoff/KNOWN-GAPS.md:323-325` and `:372-374` still describe Agents as the default.** This is the controller's file;
the report left it alone on purpose.
- Scenario: on the Mac, the tester follows the checklist line "`printf '\e]9;hello\a'` in a plain shell posts nothing by
  default". With D1 it posts, so a correct build looks like a regression. The owner's own `notify.json` probably already holds
  `"osc_notify": "agents"`, because any notify save since A0 wrote it. In that case nothing posts and the line "passes"
  for the wrong reason. `:372` still lists the default under "For the owner to decide" and says "Today it is `Agents`".
- Fix (controller, when merging): rewrite `:323` to "check `notify.json` first. With no `osc_notify` key, or `"all"`, a plain
  shell's `printf '\e]9;hello\a'` posts from a background pane. With `"agents"` it posts nothing. OSC 777 gives 'Build: done'.
  A blank `\e]9;   \a` posts nothing". Move `:372-374` to the decided or fixed list (D1, b82ad44).

### Minor

**M1. Existing files keep Agents. There is no migration, as the brief says** (`crates/notify/src/config.rs:161-164`; `save` writes the whole
struct). Anyone who changed any notify setting on gpui-port since A0 has `"agents"` saved and keeps it, even if they never
touched the dropdown. Two users who made the same choices in the UI can see different behaviour. The report states this, and
the brief chose not to migrate. Fix: none in code. Tell the owner, and if they want All on the Mac, they pick "All tabs" once or
delete the key.

**M2. The per-agent switch checks the pane's current kind, not the tracked one** (`policy.rs:377`:
`kind.is_some_and(|k| !self.config.kind_enabled(k))`; `known` is computed only at `:381`). This was already so before D1, but
the old default hid it.
- Scenario: `notify_claude` is off, and Claude runs in a way the detector and report do not identify at that moment, so
  `poll_notices` gives `kind: None` (`program.rs:170-173`). Its OSC 9 used to be dropped under Agents. Under All it posts.
- Fix (optional): gate on `kind.or(tracked kind)`. The trade-off: right after an agent exits, the pane is a shell, and its
  stale tracked kind would mute a real shell notice. It is reasonable to leave this as it is. Note it in KNOWN-GAPS if left.

**M3. `crates/app-gpui/tests/settings_window.rs:750-765`: the final wait does not pin the last pick.** Step 3 already writes
Agents, and `saved_notify` returns at the first read that matches. So the test proves the dropdown writes `notify.json`, not
that the file ends on the last value picked. The old version had the same weakness: it ended on All, which step 2 had written. So this is
not a regression. Fix (optional): end on a value that appears only once, for example the order opt-1 Agents, opt-2 All, opt-1
Agents, opt-0 Off, then wait for Off.

**M4. All widens the source of banners.** This is Rex parity and is noted only for awareness. With All, any program can post a banner: a
remote host over ssh, or `cat` of a file containing `ESC ]9;text BEL`. The banner title is always the pane label, the text is
sanitized and capped, and the limits above apply. With the matrix on and Blocked's Dock switch on (the default), a shell's
notice also marks its worktree unread (`policy.rs:402-407`). Fix: none. The README already says programs' notices pass through
from all tabs and can be limited or turned off.

## Verdict

**Ready.** Nothing in the branch blocks the merge. The controller should make the I1 edit to `KNOWN-GAPS.md` when it merges,
before the Mac checklist is used. `osc_dropdown_writes_notify_json` and the GPUI gate still need to run on the Mac, as
the report says.
