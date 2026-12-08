# Task C report: Rex close behaviour, selection fallback, flat tab groups (G18, G20)

All of it is behind a new `Features::rex_tabs` flag (on in `Features::GPUI`, off in
`Features::NONE`). egui never turns it on, so its behaviour is unchanged.

## Covered
- **§4 close / G18:**
  - ⌘W on a tab's last pane closes the tab. This was already the case and is now tested.
  - When the selected worktree's last tab closes, the selection jumps back to the tab viewed
    before it. The jump uses the R7 focus history (`FocusHistory::back`), the same way Rex
    goes back to the previously viewed session.
  - The worktree stays: it is a git checkout. Its sidebar header keeps zero rows, and no shell
    opens in it.
  - ⇧⌘T uses the existing Undo Close. It reopens the tab with the same session, and
    `finish_unpark → focus_tab` selects that worktree again.
- **"Close session" without deleting:**
  - New core API: `SidebarAction::CloseWorktreeTabs(path)` →
    `WorkspaceCore::request_close_worktree_tabs`. It closes every tab of the worktree. It asks
    first when agents run, and each tab parks for ⇧⌘T. The worktree is never deleted.
  - The header menu item that sends it belongs to tasks M/D (sidebar rendering). Its label per
    §11.1 is "Close All Tabs".
- **Selection fallback:**
  - Each tick, `tick_rex_tabs` records the selected tab (its worktree and pane ids). This runs
    before `track_focus`.
  - The fallback triggers when none of that tab's panes is left anywhere in the layout. That
    covers a close, a worktree delete, the daemon dropping the sessions, and a rebuild after a
    restart that drops the tab because its directory is gone.
  - Where it goes:
    1. If the selected worktree still has tabs: the tab viewed before *in that worktree*,
       else the neighbour that `retain_tabs` left active.
    2. Otherwise: the newest live spot anywhere in the focus history.
    3. With no live history: the nearest worktree above in sidebar order that has tabs, else
       the nearest below.
  - `poll_jobs` tries the same fallback before `initial_selection` when the selection is gone
    after a delete.
- **G20 / §11.3, flattening (Codex #4):**
  - New `WorktreeTabs::flatten()` puts the groups' tabs into the first group in reading order.
    The focused group's active tab stays active, and every tab keeps its pane tree, labels and
    focus.
  - It is idempotent: it returns false and changes nothing when there is one group.
  - The tick runs it while `rex_flat()` is true (the flag on, tabs Left or Right) and marks the
    layout changed, so the next save writes it to `layout.json`.
  - Nothing creates a group in Left/Right:
    - The split-group commands (⌘\ / ⇧⌘\, and the palette entries) split the focused pane
      instead (Right / Down). The spec allows this remap.
    - `drop_tab` refuses `Drop::Split`.
    - New tabs and moves already stay in the one group.
  - `shell/groups.rs` (the bug at ~278): in the sidebar layout the plan draws only the focused
    group, over the whole column, with no group dividers. This holds even for a frame drawn
    before the core's tick has flattened.
- **Above/Below keep their groups (decision).** The reasons:
  1. The bars are there to show and manage groups (focus, close-group, drag to an edge).
     Rex's horizontal mode is still one tab list, but §11.3 keeps groups as a 22nd extra
     exactly where they are visible.
  2. Keeping them means flattening never runs in a layout where the user can see and rely on
     groups, so a user in Above loses nothing.
  3. It keeps the change scoped to the layout the owner asked about.

  The consequence: switching to Left flattens for good. Going back to Above shows one group,
  because the flatten is not undone, and new groups can be made there again.

## Files
- core:
  - `features.rs` (`rex_tabs`)
  - `workspace/rex_tabs.rs` (new)
  - `workspace/groups.rs` (`flatten` and unit tests)
  - `workspace/focus_history.rs` (`land_on` factored out of `navigate`; `spot_alive` made
    `pub(crate)`)
  - `workspace/core.rs` (the `rex_watch` field, the tick step, the `poll_jobs` fallback)
  - `workspace/tabs_ops.rs` (split-group remap, drop refusal)
  - `workspace/commands.rs` (the new sidebar action)
  - `models/sidebar.rs` (the `CloseWorktreeTabs` variant)
  - `workspace/mod.rs`, `workspace/tests/{mod.rs,rex_tabs.rs}`
- gpui:
  - `src/shell/groups.rs` (one region, no group dividers in Left/Right)
  - `tests/rex_tabs.rs` (new)
  - ported tests (see below)

## Tests
- **core** (`workspace/tests/rex_tabs.rs`, 14 tests):
  - the last pane closes the tab;
  - the last tab jumps back, and the worktree stays with no new shell;
  - off: the emptied worktree stays selected (egui);
  - with no history, the nearest worktree;
  - ⇧⌘T brings the tab back and selects it;
  - a tab close goes to the tab viewed before (off: the neighbour);
  - Close All Tabs keeps the worktree, and an agent asks first;
  - the fallback after a delete, after the daemon drops the sessions, and after a rebuild that
    drops the selected worktree;
  - flatten: once, saved, idempotent, Above untouched, flag off untouched;
  - no new group in Left (commands and drop), while Above still splits.
- **core unit tests:** `flatten_keeps_order_active_tab_and_pane_trees` and
  `flatten_maps_the_focused_groups_active_index`.
- **gpui** (`tests/rex_tabs.rs`):
  - Left flattens saved groups into one region (and saves);
  - clicking a sidebar tab shows only that tab;
  - Left creates no new group, while Above does;
  - the last tab jumps back and ⇧⌘T returns.
- **egui:** `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` passes unchanged.
- **Ported, not deleted:**
  - In `groups.rs`, `two_groups` asserts one group plus two panes in Left (⌘\ splits the pane
    there) and two groups in Above. `bar_loses_eye_and_launcher_when_title_has_them` now checks
    Left last, because Left flattens.
  - These tests run on `Harness::with_bars()` (Above), since they are about groups:
    - `shell.rs`: `groups_survive_a_restart…` and `gpui_saved_layout_round_trips_through_core`;
    - `launcher.rs`: `typing_filters…`, `enter_in_the_same_frame…` and `picking_a_tab_or_worktree…`;
    - `find.rs`: the two unfocused-pane bar tests.
  - `notify.rs` `stale_click_for_a_worktree_with_no_tabs_opens_one_shell`: closing app's last
    tab now jumps back to app-x itself (G18), so the test no longer sends ⌥⌘↓ to get there.
- **Gates:**
  - main: fmt, clippy (macOS and Windows), `cargo test -p twenty2nd-core` (1172) and the egui
    `cargo test -p twenty2nd` (424) all pass.
  - gpui: fmt and clippy pass, and every test file passes on its own.
  - `flows.rs` `dock_badge_follows_a_matrix_change_at_once` failed twice inside full suite
    runs and passed when run alone. It is a timing flake under load that this change does not
    touch.
