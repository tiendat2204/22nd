# Task D report: sidebar row drag and drop (G7)

Branch `rx2-drag`, base `main` 780b137.

## Spec rows covered

- **G7** (§3.2 "Drag a tab row", §12 Batch 2 item 2):
  - Drag a row within its worktree to reorder it, with a 2 pt accent insertion line above or below the target row.
  - Drop a row on another worktree's header (the header is tinted) or among its rows (insertion line) to move the tab
    there. The move is saved to `layout.json`.
  - The dragged tab becomes the selected one, as in Rex.
  - Esc cancels. The list autoscrolls near its top and bottom edges: one row-high band, up to 12 pt per frame, and it
    keeps going while the pointer rests there.
- G8 (rename) is not part of this task. Task M owns menus, hover ×, header click and chevron.

## Design

- **Core.**
  - New `SidebarAction::MoveTab { pane, worktree, at }`, handled in `sidebar_action` by
    `WorkspaceCore::drop_tab_row` in the new file `workspace/sidebar_move.rs`.
  - `at` is the row index in the target worktree's flat list (reading order, counted before the move).
  - New `WorktreeTabs` helpers: `flat_slot`, `remove_tab`, `insert_tab`.
  - A drop on the tab's own place is a no-op, with no layout write.
  - Unknown panes or worktrees are refused, and so is a move while the epoch is pending.
  - A worktree emptied by the move loses its layout entry, the same as when its last tab closes. Its header stays and
    no new shell is spawned.
  - The moved session is attached when the destination was already selected.
  - egui never sends this action, so egui sees no difference.
- **gpui.**
  - New `sidebar_dnd.rs` holds the `DraggedRow` payload, the ghost (the row's capsule), the `RowDrop` state, and
    `row_target` (pure: it works on core's `side_layout` and maps a filtered list's rows back to the whole list).
    It also holds `autoscroll_step` and the `SideDnd` hooks.
  - `sidebar.rs` gets only small hooks: an import, a `dnd` field on `SidebarState`, one `SideDnd::frame` call, one
    `dnd.rows(...)` line that wraps each row, and `.map(|l| dnd.list(l))` on the list.
  - Esc and the window losing focus reuse the shell's existing handlers (`drag_key`, `drag_window_activation`), which
    stop any active drag. The next render clears the row target.
  - `shell/mod.rs` is unchanged.

## Session tag (decision)

The daemon tags each session with the worktree it was spawned in (`SpawnSpec::tag`). There is no protocol message to
retag a session, and adding one would change the wire format, so the move only changes the layout.

- The shell keeps its cwd. Rex's move ignores cwd too.
- `reconcile` keeps the pane where the layout puts it, so the tab survives restarts.
- **Deleting the old worktree also stops the moved session.** `with_tagged_sessions` stops everything tagged with
  it. The delete band counts the moved session among that worktree's terminals.
- The old worktree's `status_of` and its notification labels still include the moved session.

This is documented in the `workspace/sidebar_move.rs` module docs.

## Not done (by design)

- **Dropping a row onto a pane is not supported.** The body drop never merges a tab into a pane's split. A row
  released over the panes drops nothing, because the panes and the shell only accept `DraggedTab` and
  `ExternalPaths` payloads.
- Finder folder drops stay safe, because gpui matches drops by payload type.

## Files

- Core:
  - `crates/core/src/models/sidebar.rs`: the `MoveTab` variant.
  - `crates/core/src/workspace/commands.rs`: the `MoveTab` arm in `sidebar_action`.
  - `crates/core/src/workspace/groups.rs`: `flat_slot`, `remove_tab`, `insert_tab`.
  - `crates/core/src/workspace/sidebar_move.rs` (new): `move_tab_to`.
  - `crates/core/src/workspace/mod.rs`: module registration.
  - `crates/core/src/workspace/tests/sidebar_move.rs` (new): 5 tests.
  - `crates/core/src/workspace/tests/mod.rs`: test module registration.
- gpui:
  - `crates/app-gpui/src/sidebar_dnd.rs` (new): 5 unit tests.
  - `crates/app-gpui/src/sidebar.rs`: the hooks.
  - `crates/app-gpui/src/lib.rs`: module registration.
  - `crates/app-gpui/tests/sidebar_drag.rs` (new): 6 tests.

## Tests

- Core (`tests/sidebar_move.rs`):
  - reorder, and selecting the moved tab;
  - a drop on its own slot is a no-op with no write;
  - a move to another worktree is selected, attached and saved in `layout.json`, with no kill and no fallback;
  - moving a worktree's last tab away spawns no shell;
  - unknown targets are refused.
- gpui unit (`sidebar_dnd`): row halves, own place, another worktree's header and rows, a filtered list, the
  autoscroll bands.
- Harness (`tests/sidebar_drag.rs`):
  - reorder with the insertion line;
  - a header drop moves the tab and persists it in `layout.json`;
  - Esc cancels;
  - the list autoscrolls at the bottom edge;
  - a Finder folder dropped on a row still adds a repo;
  - in the Above layout, both the bar's tab drag and the row drag work.
- No old tests needed changes.

Gates:
- `cargo fmt`
- clippy for the workspace and for the Windows target
- `cargo test -p twenty2nd-core`: 1191 tests pass
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 424 tests pass
- gpui: fmt and clippy are clean; the full suite ran 565 passed, 1 failed (`--no-fail-fast`)
  - The failure is `flows::dock_badge_follows_a_matrix_change_at_once`, a timing test of the Dock badge that doesn't
    involve the sidebar. Run alone it passed twice and failed once (flaky under load).

## Merge with main (task M, a0334de)

- **`SidebarAction`.** M's `SelectWorktree`, `NewTabIn`, `RenameWorktree`, `ToggleWorktreeCollapse` and `Tab { op }`
  (with `TabOp`) are kept alongside `MoveTab`, and `sidebar_action` handles both sets.
- **`sidebar.rs`.** M's `state.menu.render(MENU, …)` is kept together with the dnd frame and `dnd.rows(...)`. The old
  `menu_popover` lines are gone.
- **One move.** There is now a single cross-worktree move, `WorkspaceCore::move_tab_across` in `sidebar_move.rs`. It
  uses M's `remove_tab(pane)`; my `remove_tab(group, index)` is deleted.
  - It runs M's `moved_into`, which carries the tab's mute and does the attach and detach.
  - An emptied source worktree loses its layout entry.
- **Its two callers.**
  - The drag (`drop_tab_row`, renamed from `move_tab_to`) passes `Some(at)`, which makes the moved tab active, then
    selects it.
  - M's "Move to Worktree ›" (`rex_menus::move_tab_to`) passes `None`: the tab is appended at the end, the
    destination's active tab stays, and the selection follows only when the moved tab was the current one.
- **Unchanged:** M's Move Tab Up and Move Tab Down.
