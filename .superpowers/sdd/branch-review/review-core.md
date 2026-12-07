# Branch review: core (`crates/core/**`, `git diff main...gpui-port`)

Scope: 45 files, +9823 / -80. I read every non-test source change and the seams between them:
features gating, commands and palette, settings and layout files, the status model and
`Notice::Info`, notify glue, undo close, rebuild, program status, activity, focus history, link,
and the agent-hook install. I also ran `cargo test -p twenty2nd-core` on Windows (own target dir):
744 passed and 8 failed. All 8 failures are G30 tests that were already known to fail on Windows.

## Checked and fine (no finding)

- **egui (`Features::NONE`) behaviour is unchanged.** Every new step in `tick`, `maybe_start`,
  `bind_layout`, `on_new_epoch`, `kill`, `poll_closing`, `update_pane_statuses`, `notify_tick`, the
  delete flow and `set_accounts` checks its flag first. `rows_options()` with the default options
  equals the old `rows` (test). `blocked_msg` is gated, so launcher details are unchanged.
  `feature_env` and `codex_hook_env` return nothing. `RebuildState::holds_save()` is false. For
  `ToggleSidebar` and `sidebar_hidden()`, `activity_mode()` is false, so they behave as before. The
  status model pushes notices in the same order (message, banner, accounts banner), all as Warning,
  because `info_message` is only set by undo close. The notify glue moves `keep.set_running` before
  `observe`, which has no effect on the policy. With the matrix off, `deliver` always has a banner
  and never a sound, and `same_event` returns early.
- **Command and setting order.** The new `Command` variants come last. `Command` is not
  serialized. `LISTED` is unchanged (frozen test). `PALETTE` is `LISTED` followed by `GPUI_ONLY`.
  `command_for_on` (the egui chord table) matches a frozen copy. `Features::enables` passes every
  non-`GPUI_ONLY` command.
- **Files written by `main` still load.**
  - `settings.json`: `undo_close_secs` and `codex_hook` are read leniently with defaults, are not
    written at their defaults, and unknown keys go to `extra`.
  - `layout.json`: `pane_cwd` is optional and lenient (a malformed value loads as an empty map),
    and it is not written when empty. Only gpui prunes it. Layout saves are still atomic
    (tmp + rename), and the `unreadable` guard on settings still applies to palette setting picks.
- **`~/.claude`, `~/.codex`, `~/.claude.json`:** nothing in core writes there. Hooks go to
  `<accounts root>/agent-hooks/` through `install_hooks`. The test checks that the fake home stays
  empty.
- **Test hygiene.** Tests use temp dirs: the rig, the fake daemon socket under a tempdir, and temp
  accounts and home. No test touches the network.

## Findings

### Minor

1. **The "⇧⌘T to undo" hint stays after the undo time has passed.**
   `crates/core/src/workspace/undo_close.rs:672` sets the message, and `expire_undo`
   (`undo_close.rs:845-854`) never clears or updates it. No other code clears `message` (the only
   `message = None` in core is `undo_close.rs:774`, after a successful reopen).
   - Scenario: close a pane and wait 31 s with the default setting. The status line still says
     "Closed zsh — ⇧⌘T to undo". Pressing ⇧⌘T then says "zsh is gone".
   - Fix: when `expire_undo` drops the newest item and `message == info_message` starts with
     "Closed ", either clear the message or set "… is gone" through `set_info`.

2. **A pending ⇧⌘T reopens an older item when the park it waited for fails.**
   `undo_close.rs:571-574`: `want_undo` runs `undo_close()` once parking is empty, even when
   `finish_park` pushed nothing. That happens when every park was refused and killed
   (`undo_close.rs:616-621`).
   - Scenario: close pane A, and press ⇧⌘T before its park answers. The daemon refuses the park
     (for example, the session exited in between), so A is killed. ⇧⌘T then reopens pane B, which
     was closed earlier, instead of saying A is gone.
   - Fix: set `want_undo` only for parks that become items. If `finish_park` parked nothing,
     clear `want_undo` and say "… is gone".

3. **Leftovers from merges.**
   - `crates/core/src/workspace/focus_history.rs:191`: `TODO(N2)` is stale. N2 has landed, and
     `navigate` still duplicates the select, group, tab and pane block of
     `WorkspaceCore::focus_session` (`tabs_ops.rs:61`).
   - `undo_close.rs:5`: the module doc still says "Scaffold (A0): the entry points, no-ops".
   - Fix: make `navigate` call `focus_session` (or delete the TODO), and drop the scaffold line.

## Verdict

**Ready to merge** (core). There are no Critical or Important findings.
