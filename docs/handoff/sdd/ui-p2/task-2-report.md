# Task 2 report: ZoomPane and ToggleSidebar commands

Status: DONE. Commit `4ca4aa6` "commands: zoom a pane, toggle the sidebar" on branch `ui-p2-t2` (worktree `/Users/admin/WebstormProjects/22nd-p2-t2`).

## What changed
- **shortcuts.rs**: added `Command::ZoomPane` (Mac `⌘⇧↩` = `Key::Enter` + Cmd+Shift; Windows `Ctrl+Shift+Enter`) and `Command::ToggleSidebar` (Mac `⌘B`; Windows `Ctrl+Shift+B`). They are in `mac_command`, `windows_command`, `chord_for` and `hint`, and in `LISTED` as "Zoom pane" and "Show or hide sidebar", appended at the end. The launcher picks them up from `LISTED` and shows its default icon for both. No new icons.
- **panes.rs**: `Tab.zoomed: Option<PaneId>` (`#[serde(skip)]`).
  - `Tab::toggle_zoom()` zooms the focused pane or restores. A tab with one pane stays unzoomed.
  - `Tab::layout(area)` returns `[(zoomed, area)]` while zoomed. Otherwise, or when the zoomed pane is no longer in the tree, it returns `rects(area)`.
  - Zoom clears on `split`, on any successful `close`, and when `focus_next`/`focus_prev` actually move the focus.
  - `split_rect` and `DIVIDER` are untouched (ruling R10).
- **chrome.rs**: the signature is now `frame_layout(window, platform, sidebar_hidden)`, with new `pub const HIDDEN_TITLE_WIDTH = TRAFFIC_LIGHTS_WIDTH + 36.0`. When the sidebar is hidden:
  - Sidebar width is 0 and the main column starts at the left edge.
  - Mac: the title cell is 98 pt wide and the tab bar starts after it.
  - Windows: the title cell is empty and the tab bar spans the whole row.
  - `title_cell` now draws "22nd" and the version only if they fit. In the narrow cell it draws only the background, the rules and the drag area, so no text is clipped.
- **layout.rs**: `LayoutFile.sidebar_hidden: bool`. The struct already has `#[serde(default)]`, so older files load with the sidebar shown.
- **workspace_view.rs**:
  - `run(ZoomPane)` toggles zoom on the active tab. `run(ToggleSidebar)` flips `layout.sidebar_hidden`, closes the ⚙ popover (it hangs off the sidebar footer) and marks the layout changed.
  - ToggleSidebar leaves CHANGES open; ZoomPane closes it like the other pane commands.
  - `ui()` passes the hidden flag to `frame_layout`. When the sidebar is hidden it skips `sidebar::show` and `sidebar_marks`.
  - Panes draw from `tab.layout(area)`, and a zoomed tab draws no dividers.
  - `focus_pane` (click or launcher) clears zoom when the focus moves to another pane.
  - New `clear_exited_zooms()` runs every frame after `poll_sessions`: if the zoomed pane's session has `exit.is_some()`, the zoom is cleared. A session that disappears is handled by `close` through reconcile or `forget_pane`.
- Every caller of `frame_layout` now passes `false`: sidebar.rs test helpers, accounts_screen_tests.rs and visual_check.rs.

## Tests
- panes: `zoom_shows_only_the_focused_pane`, `toggle_zoom_restores`, `split_or_close_clears_zoom` (also covers focus moves and a stale zoom id), `zoom_is_not_persisted`.
- chrome: `sidebar_hidden_frame_has_no_sidebar` (Mac and Windows, plus a tiny window), `narrow_title_cell_draws_no_words`.
- shortcuts: `new_chords_do_not_collide`. `mac_hints_unchanged` was extended with the two new hints.
- view (group_tests.rs): `zoom_command_shows_only_the_focused_pane`, `exited_zoomed_session_clears_zoom` (covers both an exited session and a session that disappears), `sidebar_hidden_round_trips_in_layout_json`. The last one checks the panes area widens to x=0 and back, the on-disk JSON, and that an older file without the field loads.

## RED / GREEN evidence
- RED: `cargo test -p twenty2nd --no-run` failed with 56 errors. Representative ones: no variant `ZoomPane`/`ToggleSidebar`, no method `toggle_zoom`/`layout`/`sidebar_hidden`, no field `zoomed`/`sidebar_hidden`, and `frame_layout` takes 2 arguments, not 3.
- Mutation check: with the `clear_exited_zooms()` call commented out, `exited_zoomed_session_clears_zoom` fails. Restored before committing.
- GREEN:
  - `cargo test --workspace`: all suites pass, twenty2nd 539 passed / 3 ignored.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 539 passed.
  - `cargo clippy --workspace --all-targets`, `cargo clippy --workspace` and `--target x86_64-pc-windows-msvc --all-targets`, all with `-D warnings`: clean.
  - `cargo fmt --check`: clean.
- No daemons from this worktree are left running. The two still running are from the t4 worktree.

## Chord collision check
None of the four new chords collides with anything.
- Mac `⌘⇧↩` and `⌘B`, Windows `Ctrl+Shift+Enter` and `Ctrl+Shift+B` are not a view key and not any other command's primary chord.
- The brute-force test `no_chord_is_bound_twice_on_either_platform` still passes; it includes the new commands through `LISTED`.
- Plain `⌘↩`, `⌘⇧B`, `Ctrl+B` and `Ctrl+Enter` still reach the terminal (asserted in the test).

## Concerns / notes for later tasks
1. The brief named a `WorkspaceView.sidebar_hidden` field. I stored the flag once, in `LayoutFile.sidebar_hidden`, the way `collapsed` is stored, and added the accessor `WorkspaceView::sidebar_hidden()` so there is no second copy to keep in sync. Tasks 5 and 6 should call `self.sidebar_hidden()` and toggle with `self.run(Command::ToggleSidebar)`.
2. Zooming a pane whose session has already exited is undone on the next frame, because `clear_exited_zooms` checks state, not the moment of exiting. This is a rare edge case; it could be changed to clear only on the exit itself if wanted.
3. With the sidebar hidden, the Windows title cell is 0 wide. The brief only sized the Mac cell, so Task 6 has to decide where the Windows toggle button goes.
4. `Tab` derives `PartialEq`, so `zoomed` is part of equality. Layout comparisons in tests are unaffected because zoom is never persisted and is `None` after a load.

## Fix round (controller review)
Commit: `zoom: a split while zoomed restores first; reveal reset while hidden` (see `git log -1` on ui-p2-t2).
1. **Split while zoomed**: `Tab::split` now clears `zoomed` before its size check. The check runs against the restored split, so a split while zoomed behaves exactly like a split after un-zooming, and a refused split leaves the zoom cleared. `WorkspaceView::split` also clears zoom on the real tab before its trial split, so the "pane too small to split" refusal path leaves the zoom cleared too. New test `split_while_zoomed_unzooms_then_splits_normally`:
   - a zoomed split equals the same split made after un-zooming;
   - when the restored pane is too small, the split is refused, the tree is unchanged and `zoomed` is `None`.
2. **Stronger exit test**: the second half of `exited_zoomed_session_clears_zoom` now waits until the tab is down to one pane, then asserts the tab still exists with one leaf and `zoomed == None`. It can no longer pass because the tab disappeared.
3. **Pending reveal**: `reveal_selected` is reset every frame whether or not the sidebar is hidden, so a pending reveal no longer waits for the sidebar to come back.

Verification:
- Focused tests: 9 passed.
- `cargo test --workspace`: all 73 suites pass.
- The 3 clippy commands with `-D warnings`: clean.
- `cargo fmt --check`: clean.
