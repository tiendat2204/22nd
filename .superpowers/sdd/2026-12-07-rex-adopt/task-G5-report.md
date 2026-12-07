# Task G5 report: Undo Close in the app

Branch `rx-g5` (worktree `/Users/admin/WebstormProjects/22nd-rx-g5`, base 7213972 = 91f8bb3). Commit `e362347` app-gpui: undo close.

## What
- R5 and A2 already did all the wiring G5 asks for:
  - `UndoClose` is bound to ⇧⌘T in the `Workspace` context (keymap.rs), and `Terminal` sits inside that context.
  - `fires_once` covers `UndoClose`.
  - Core's `message` reaches the status line as `Notice::Warning`, and the notice slot `status-notice` draws it.
  - The flow test `close_pane_then_cmd_shift_t_brings_it_back` exists.
- G5 is therefore tests only. New file `crates/app-gpui/tests/undo_close.rs`. No source changes.
- `status_line.rs` is unchanged. The undo notice uses the existing Warning colour (`waiting`) and slot. The brief asked for styling only if needed, and none was needed.

## Tests (`tests/undo_close.rs`)
- `cmd_shift_t_restores_closed_pane`:
  - Splits into two panes and closes one with `ClosePane`. The FakeBackend records `Park(id, _)`.
  - Focuses the Shell's own handle and asserts that no `Terminal` key context is on the stack (the `Workspace` context).
  - Presses ⇧⌘T: the backend records `Unpark(id)`, the pane order is back to the original, and there is no `Kill`.
- `cmd_shift_t_not_typed`:
  - The remaining pane has the keyboard (`Terminal` context).
  - ⇧⌘T reopens the closed pane with zero `Call::Write`.
  - A second ⇧⌘T on the empty stack gives "Nothing to undo", again with zero writes.
- `undo_notice_shown_then_cleared`:
  - Before the close, there is no `status-notice` element.
  - After the close, `message` is "Closed … — ⇧⌘T to undo" and `status-notice` is drawn.
  - After ⇧⌘T, `message` is `None` and the element is gone.
- TDD:
  - The three tests passed at once, because R5 had already built the behaviour.
  - Mutation check: I removed the ⇧⌘T binding from `keymap::bindings`. All three tests failed (timed out waiting for the reopen). I then restored the binding.
- GPUI gate: fmt ok, `clippy --all-targets -D warnings` clean, `cargo test`: 25 result lines, 369 passed, 0 failed.

## Deviations
- Tests went into a new `tests/undo_close.rs`, which the brief allows, not into `shell.rs`.
- The main gate was not run. Core, the protocol and egui are untouched, so only the GPUI gate applies.

## Concerns
- None blocking.
- The "Closed …" notice uses the Warning (yellow) colour. If the owner wants it neutral, that is a core change in `models/status.rs` (one `Notice` variant), outside G5's files.

## Owner hand checks
- Close a split pane: the status line shows "Closed zsh — ⇧⌘T to undo". ⇧⌘T, with the terminal focused, brings the pane back with its screen intact, the notice clears, and nothing is typed into the shell.
- Close a tab and press ⇧⌘T: the tab comes back at the same index.
- Press ⇧⌘T with nothing closed: the status line shows "Nothing to undo".
