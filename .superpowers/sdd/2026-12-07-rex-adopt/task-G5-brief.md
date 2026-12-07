### Task G5: Undo Close in the app (S)

**Files:** Modify `crates/app-gpui/tests/shell.rs` (or a new `tests/undo_close.rs`); status-line notice styling only if needed in `crates/app-gpui/src/status_line.rs`.
- Produces: ⇧⌘T reaches `Command::UndoClose` from the `Workspace` and `Terminal` contexts (never typed into the PTY); the "Closed … ⇧⌘T to undo" message shows in the status line notice slot.
- [ ] **Step 1: Tests:** `cmd_shift_t_restores_closed_pane` (FakeBackend park / unpark), `cmd_shift_t_not_typed`, `undo_notice_shown_then_cleared`.
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: undo close`.

