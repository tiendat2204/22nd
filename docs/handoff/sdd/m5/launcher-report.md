# M5 launcher report

Branch `m5-launcher` (worktree `/Users/admin/WebstormProjects/22nd-m5-launcher`), commit `2db5796`.
fmt, clippy `-D warnings`, `cargo test -p twenty2nd` (371 passed) and `cargo test --workspace` are green.

## What was built
- `crates/app/src/launcher.rs` (new)
  - Fuzzy scorer: subsequence DP, bonuses for word boundaries, camel humps, runs and a prefix. Multi-word queries: every word must match the label or the detail.
  - `rows()` builds the sections QUICK OPEN, TABS, WORKTREES, COMMANDS. The best match is pre-selected. Quick-open rows rank 4 points under a tab of the same name.
  - Square popup under the `+`, field from `widgets::field`, hairline rules only, `›` submenu (rows from `accounts_view::picker_rows`).
  - Keys: ↑↓ move, Enter runs, → or `›` or hover opens the submenu, ← closes it, Esc closes the launcher.
- `+` click toggles it; ⌘T and ⌘K open it (shortcuts.rs `Command::OpenLauncher`).
- ⌘⌥T runs Claude with the current account and ⌘⌥C runs Codex. Both were free: the alt branch only bound arrows.
- `LISTED` in shortcuts.rs is the command list. A test checks it never names launcher commands and has no duplicate hints.
- The clash test now allows the ⌘T/⌘K pair.
- `tabs::new_plate` gives the `+` rect, so the popup anchors under it (⌘T: the focused group's).
- Launch record: `AgentAccounts::expect(session, tool, Launched)`, carried by `Spawned.launch` from `spawn_shell_typing`. The launcher types `TWENTY2ND_<TOOL>_ACCOUNT=<id|system> <tool>` (the shim's one-shot override), or just `<tool>` for the current account. The first sighting of the agent uses the expectation instead of the picker's selection.
- Quick-open spawns in the focused group of the selected worktree.
- Picking a tab selects its worktree, group and tab. Picking a worktree selects it. Picking a command runs it.
- Terminals, the CHANGES keys and app shortcuts are off while it is open, so typing goes to the field and IME commits work. Only the field's cursor blink repaints.
- Only tools installed per `ToolState.installed` are listed. ⌘⌥T on a missing tool shows "claude is not installed".

## Tests
- 24 new: the launcher scorer and rows (unit), `launcher_tests.rs` (view-level), plus `session_accounts` and `shortcuts` tests.
- View-level tests cover:
  - ⌘T, ⌘K, `+` and Esc; anchoring; outside click, window blur and dialog closing it.
  - Filtering across worktrees.
  - Enter on Terminal spawns one shell in the focused group, with no writes.
  - Claude › account spawns with that account and the launch record shows it, while the picker stays on `side`.
  - System and current-account choices; ⌘⌥T and ⌘⌥C.
  - Picking a tab in another worktree or group focuses it.
  - Typing and IME never reach the PTY.
  - No per-frame repaint.
  - Shape audit at 1x, 1.5x and 2x.
- Existing tests that used ⌘T as a new tab now use `Harness::new_tab()` (⌘T, then Enter).
- Screenshots (ignored test `launcher_screens`) are in `.superpowers/sdd/m5/launcher-screens/`.
- Tests use fake backends and temp homes, so no real `~/.claude`, `~/.codex` or app data is touched and no real claude or codex starts.

## Notes and risks
- With Option held, macOS may report a different logical key for ⌘⌥T and ⌘⌥C. Cmd suppresses Text events, so nothing leaks to the PTY. This is unverified on hardware.
- Without accounts (`AccountsPanel::disabled`) no agent tool counts as installed, so the launcher offers Terminal only. That matches the "only installed tools" rule.
- The field shows `+` focus marks at the popup corners, as band fields do.
- Match highlighting is not drawn.
- With an empty query only QUICK OPEN shows; tabs and worktrees appear once you type.
