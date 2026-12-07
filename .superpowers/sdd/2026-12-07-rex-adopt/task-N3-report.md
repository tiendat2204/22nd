# Task N3 report: OSC notices into notifications

Status: DONE. Branch `rx-n3` (worktree `/Users/admin/WebstormProjects/22nd-rx-n3`, base 7213972), one commit `1106ae8`: "core: terminal notifications from OSC 9 and 777". Not pushed.
Files: `crates/core/src/notify.rs`, `crates/core/src/workspace/program.rs`, `crates/core/src/workspace/core.rs` (one call line), tests in `crates/core/src/workspace/tests/program.rs` (`mod notices`). Nothing in `crates/app`, `crates/ui`, `crates/app-gpui`, `crates/notify`, `models.rs`.

## What
- `core::notify::NoticeFact { id, worktree, label, kind: Option<AgentKind>, text }` (new pub type).
- `NotifyGlue::notices(now, Vec<NoticeFact>, focused_session, window_focused)`: feeds each as N1's `Event::Notice` and sends what the policy releases through `deliver`, the same path as the other notifications. It is guarded by its own flag `osc`, which `set_features` sets from `Features::osc_notices`. While the flag is off it does nothing. All rules are N1's: `osc_notify` (Off / Agents / All), the master and per-kind switches, the watched pane dropped, 1 per session per 10 s and 6 per 60 s overall. Sound: the existing `wants_sound_for`, so a notice uses the Blocked row and only with the matrix on. No new deadline: notices are one-shot.
- `WorkspaceCore::poll_program(now, window_focused)` calls `poll_notices` first:
  - It calls `scoped.take_notices()` on every run. Without `osc_notices` the notices are dropped, so turning the flag on never replays old ones. Notices of sessions missing from `infos` are dropped, and so are notices with empty text.
  - **Title** = `"<pane name> · <worktree label>"`. The pane name comes from `name_of` (`claude` / `codex` / shell title) and the worktree label is the branch or directory name. The Notification's `worktree` field is the worktree tag.
  - **Body**: OSC 777 gives `"title: body"`, or the title alone when the body is empty. OSC 9 gives the body.
  - **Kind** = the detector's `status.agent`, else the report's `app` (claude / codex). The glue's remembered kind is not used, so a shell where Claude has already exited counts as a shell under `Agents`.
- `tick` passes `window_focused` to `poll_program`; the signature is `pub(crate)` and tick is its only caller. The call site is still guarded by `program_status || osc_notices`. Program-report logic is unchanged and still returns early without `program_status`.
- **egui (`Features::NONE`)** is unchanged. egui never calls `tick`/`poll_program`, and the glue's `osc` flag is false. The `ReportCache` notice queue stays as today: capped at 32, drop-oldest.

## Tests (end to end: FakeBackend `push_notice` → `core.tick` → glue → FakeNotifier)
- `notice_from_agent_session_notifies`: covers the title, body (777 and 9 forms), worktree and reason, and checks that the watched pane's notice is dropped.
- `notice_from_shell_dropped_under_agents_only`: with Agents (the default), only the agent's notice arrives; with All, the shell's also arrives.
- `notice_flood_is_rate_limited`: 100 notices in 1 s from 3 sessions deliver 3. Starting at 61 s, notices every 10 s for 30 s deliver exactly 6 more (the global cap).
- `notice_off_without_feature`:
  - With `Features::NONE` and with `program_status` only, nothing is delivered, including when calling the glue directly.
  - With `program_status` on, the notices are taken from the backend, and turning `osc_notices` on afterwards does not replay them.
- Red first: the tests failed to compile because `NoticeFact` and `notices` were missing, then went green. Mutation check: draining only while the flag is on makes `notice_off_without_feature` fail.

Gate:
- fmt ok.
- clippy `--workspace --all-targets`, `--workspace`, Windows `--all-targets`: all clean with `-D warnings`; `Checking twenty2nd-core` confirmed in the output.
- `cargo test --workspace --no-fail-fast`: 86 result lines, 2144 passed, 0 failed, 10 ignored.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
- check-standalone ok.
- GPUI Gate (core API grew additively): fmt ok, clippy clean; tests 366 passed / 0 failed over 24 targets (first full run: 7 targets SIGKILL / "No such file" from the shared gpui target being rebuilt under us; those 7 rerun alone all green).

## Deviations
- `core.rs`, which is not in the brief's file list, gets one line: `poll_program(now, window_focused)`. The notices need the window focus for the watched-pane rule. The alternative was making `window_was_focused` `pub(crate)`.
- The brief says the notification is "titled with the pane's label and worktree". I read this as title `"<pane> · <worktree>"`, since N1 puts `label` into the title. TermNotice's own title goes into the body, because N1's `Event::Notice` has only `text`.

## Concerns
- G3: a notice's `reason` is `Reason::Notice` and `phase()` is `None`. Its sound maps to the Blocked row (N2's `unwrap_or(Blocked)`). With the matrix on and `blocked.sound` on, an OSC notice therefore plays "Ping".
- The delivery queue keeps one item per session. A notice queued in the same instant as that session's phase notification replaces it, or the other way round. This is existing behaviour that N2 documented.
- Debounce: N1 drops a notice that arrives within 10 s of the session's last one; it is not retried.
- Kind: a pane is an "agent" only while the detector sees one or its report names claude/codex. An agent that posts OSC 9 from a non-detected TUI is treated as a shell under `Agents`.
- The test `notice_from_agent_session_notifies` checks "dropped" by allowing 30 ms for an extra delivery, the same as the existing `wait_sent` pattern.

## Owner hand checks
- In the gpui app with Features on, window unfocused or another pane focused: `printf '\e]9;hello\a'` in a plain shell posts nothing (default Agents). With `osc_notify: "all"` in `notify.json` it posts "zsh · <branch>" / "hello". `printf '\e]777;notify;Build;done\a'` gives the body "Build: done".
- From Claude's pane (Codex `tui.notifications` emits OSC 9): a notice arrives titled "claude · <branch>". In the focused, watched pane there is none.
