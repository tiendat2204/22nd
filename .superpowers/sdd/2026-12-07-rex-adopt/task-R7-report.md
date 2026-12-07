# Task R7 report

Commit: `core: back / forward and prompt-jump commands` on rx-r7.

## What
- `crates/core/src/workspace/focus_history.rs`: `FocusTrack` now holds the `FocusHistory` (+ a tick counter).
  - `track_focus`: with `focus_history` on, `visit(actual spot)` every tick (selected worktree, focused group's active tab's focused pane); every 64 ticks `prune` dead spots.
  - `navigate(dir)`: per the module contract: alive = worktree in layout and pane located in some tab; back/forward; on `Some(s)`: `select(worktree)` (the worktree switch), activate the pane's tab, `focus_pane`, `mark_changed`, then `visit(actual focus)` immediately. `None`: nothing.
  - `prompt_jump(dir)`: with `prompt_jumps` on, `scoped.jump_prompt(focused_session_now, dir.signum())`, send-only; nothing under CHANGES (no focused session).
  - `prune_focus_history()` public helper (callable on close).
- `crates/core/src/workspace/tests/focus_history.rs` (+ `mod focus_history;` in tests/mod.rs): the four brief tests (`navigate_back_returns_to_previous_pane_across_worktrees`, `navigate_skips_closed_panes`, `prompt_jump_sends_to_focused_session`, `nothing_without_features`) plus `navigate_switches_tab_to_the_pane`, `prune_runs_on_a_slow_tick`.

## Gate
fmt, 3 clippy runs (-D warnings), `cargo test --workspace --no-fail-fast` (85 result lines, 0 failed), light-scheme `-p twenty2nd`, check-standalone: all green. app-gpui not built (no core signature changed; `FocusTrack` gained a pub field only).

## Deviations / concerns
- Tests live in `workspace/tests/focus_history.rs` (needs `Rig`, private to `tests`), one extra line in tests/mod.rs (trivial merge-conflict risk with parallel tasks).
- Prune is tick-counted (64), not called on pane close; `prune_focus_history()` is available if the shell wants a close hook.
- `navigate` uses `select` + `focus_pane` (N2's `focus_session` not merged). It does not leave CHANGES if open.
- Frontend wiring (gpui keys/menu to Command::NavigateBack etc.) already routes via commands.rs; P3/P4 implement the terminal side of jump_prompt.
- Owner hand check: with two worktrees, click between panes, press ⌥⌘[ / ⌥⌘]; ⌘↑/⌘↓ once P3/P4 land.

## Merge
Merged gpui-port (7e97cef) into rx-r7 (clean); gate rerun green (fmt, 3 clippy, workspace tests, light scheme, check-standalone). tick still calls track_focus; R7 guards itself on the flag.

## Follow-ups
PrevPrompt/NextPrompt pass through CHANGES in run_inner; prompt_jump no-ops while epoch pending; tests added; TODO(N2) in navigate. gpui-port 7e97cef is an ancestor (the earlier merge was a fast-forward, so no merge commit exists). Gate green; one flake (usage codex timeout test) passed on rerun.
