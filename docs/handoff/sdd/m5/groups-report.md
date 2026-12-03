# M5 tab groups report (Orca-style split groups)

Status: **DONE_WITH_CONCERNS** (see Unverified). Worktree `/Users/admin/WebstormProjects/22nd-m5-groups`, branch `m5-groups`. Not pushed, not merged.

## Commits (on top of 80e95cf)

| Commit | What |
|---|---|
| `2ceb5a0` | feat(ui): the `color.drop_zone` token (`#fafafa14`, fg at 8 %), plus its schema entry and a parse test |
| `eddaa23` | feat(app): the group model, layout.json v2, the group UI, drag-and-drop and the shortcuts |
| `9acfee3` | test(app): tab groups tested through the whole view (`group_tests.rs`) |
| `150bee3` | test(app): headless PNG screenshots (`raster.rs`), and the two-group fixture now waits for shell info |

Files touched:
- New: `groups.rs`, `group_view.rs`, `group_tests.rs`, `raster.rs`.
- Changed: `layout.rs`, `tabs.rs`, `shortcuts.rs`, `controls.rs`, `dialogs.rs` (call sites and tests), `panes.rs` (`split_rect` is now `pub(crate)`), `main.rs` (module lines), and `Cargo.toml` (dev-dependency `png`, already in the lock through eframe).
- `workspace_view.rs` (about +330/−170):
  - `tab_bar` became `groups_ui`, `group_bar`, `group_action`, `group_dividers`, `tab_drop` and `drop_tab`.
  - `panes` takes a group.
  - The tab call sites now go through the model API.
  - A shared `divider_drag` helper was added.
  - One `include!` line pulls in the group tests.
- The accounts files and the sidebar were not touched.

## Model (`groups.rs`, pure)

- `WorktreeTabs { groups: GroupNode, focused: GroupId }`.
- `GroupNode` is one of:
  - `Group(Group { id, active, tabs: Vec<Tab> })`
  - `Split { dir, ratio, a, b }`. `Dir::Right` puts `a` on the left; `Dir::Down` puts `a` on top.
- The pane split tree (`panes::Tab`) stays unchanged inside each tab.
- Group ids are unique within a worktree, allocated as max + 1.
- Operations, each with unit tests:
  - `split_group(target, Side, tab, area, min)`: the new group holds `tab` and gets the focus. It is refused when a half would fall below `min`.
  - `move_tab(from, i, to, at)`: moves a tab between groups, or reorders it within one (dropping a tab on its own slot changes nothing). The moved tab becomes active and its group gets the focus.
  - `move_tab_to_new_group`: what a drop on an edge does. It refuses to split a group's only tab off beside itself.
  - `close_group`: the group's tabs move, in order, to the end of the neighbouring group (the nearest group of the sibling subtree), and that group gets the focus with the moved active tab still active. No session is stopped. The last remaining group cannot be closed.
  - `collapse_empty`: runs after every removal. An empty group disappears unless it is the only one.
  - `retain_tabs`: keeps the active tab active when tabs before it go.
  - `set_ratio`: clamps to 0.1–0.9; NaN becomes 0.5.
  - `focus_step`, `select_tab` (⌘1..9 within the focused group), `locate_pane`, `rects`, `dividers` and `split_area`.
- `normalize()` repairs hand-edited files: duplicate ids, ratios out of range, stale `active` indexes, empty groups and a stale focus.
- **Close semantics (my decision, please confirm):**
  - Closing a group never kills anything: its tabs join the neighbouring group. So the close guard is not needed for a group close.
  - The guard still runs on every path that kills sessions: closing a tab (its X or ⌘⇧W) and closing a pane. Closing a group's last tab collapses the group. If that tab runs an agent, the existing Close band asks first (tested).

## UI

- The main column (the title-row tab strip plus the main area) is split by the group tree.
- Each group is a 36 px tab bar (`group_view::BAR_H` = `LAYOUT_TITLE_HEIGHT`) over its body. With one group the layout is identical to M4.
- Each bar has its own id salt, `TabBarOptions::new(("22nd-group-bar", id))`. Pane divider ids are salted with the group too.
- Only bars in the title row drag the window (`drag_window`).
- Bar plates:
  - **Split right** (⌘\\) and **split down** (⌘⇧\\). These now split the *group*. In-tab splits stay on ⌘D / ⌘⇧D, but no longer have a plate.
  - **Close group** (`Action::CloseGroup`, icon-only X, not red). It is shown only when more than one group exists.
- Focus:
  - The focused group's bar gets a 2 px FG accent rule along its top, and only its active tab is inverted.
  - An unfocused group's active tab is drawn on SURFACE.
  - With a single group there is no accent.
  - Clicking a bar or a pane focuses that group.
  - Only the focused pane of the focused group takes the keyboard.
- The status line (agent, state, pid and the rest, plus the tab list) follows the focused pane of the focused group.
- Dividers between groups are 1 px hairlines with a 5 px drag strip, clamped to 0.1–0.9.
- Drag and drop (egui `DragAndDrop`, payload `tabs::TabDrag { source, index, key, label }`):
  - The tab key is its first pane id, so the drop finds the tab by key even if indexes shifted during the drag.
  - Dropping on a bar inserts at the slot under the pointer, shown by a 2 px FG insertion mark.
  - Dropping in the middle of a body appends to that group.
  - Dropping within 25 % of a body edge creates a new group on that side. The half it would take is tinted with `COLOR_DROP_ZONE` and marked with the `+` corner marks.
  - A ghost plate with the tab label follows the pointer.
  - Esc cancels the drag (egui's DnD consumes Esc).
  - Bar actions are applied after every group has been drawn, so the tree never changes mid-frame.
- RAM/CPU: nothing new calls `request_repaint`. The overlay is painted only on frames that already happen (pointer events) while a payload exists. A drag left at rest costs nothing.

## Shortcuts (checked against `shortcuts.rs` and `terminal_view`)

| Keys | Command |
|---|---|
| ⌘\\ | split the group right (new shell in a new group) |
| ⌘⇧\\ (or `Pipe`) | split the group down |
| ⌘⌥→ / ⌘⌥← | focus the next / previous group, in reading order |
| ⌘1..9 | select a tab in the focused group |
| ⌘D / ⌘⇧D, ⌘[ / ⌘] | unchanged (in-tab split, pane focus) |

- ⌘⌥↑/↓ stays worktree navigation.
- ⌘⌥←/→ were free: pane focus uses ⌘[ / ⌘], and `terminal_view` drops every ⌘ key.
- A test checks that every bound key maps to exactly one command.

## layout.json format (version 2)

```json
{
  "version": 2,
  "selected": "/r/app-x",
  "collapsed": [],
  "worktrees": {
    "/r/app-x": {
      "groups": {"split": {"dir": "Right", "ratio": 0.5,
        "a": {"group": {"id": 1, "active": 0, "tabs": [ {"root": {"Leaf": {"pane": 1, "session": 11}}, "focused": 1} ]}},
        "b": {"group": {"id": 2, "active": 0, "tabs": [ ... ]}}}},
      "focused": 2
    }
  },
  "next_pane": 4,
  "epoch": 77
}
```

- A version-1 worktree entry (`{"active", "tabs"}`) is read through `#[serde(from = "RawWorktreeTabs")]` and becomes a single group. Its session ids and the epoch are kept, so sessions reattach after a restart.
- `load` sets `version = 2`, so the next save writes the new format.
- A file from a newer version logs a warning and is read best effort.
- Tests:
  - `v1_layout_migrates_to_one_group`: also checks that reconciling against the live sessions leaves the layout unchanged.
  - `grouped_layout_round_trip`.
  - `groups_survive_a_restart_and_their_sessions_reattach`: a saved two-group layout with ratio 0.3 and an epoch match keeps both groups and attaches sessions 1 and 2, with no spawn.

## Tests

- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- `cargo test -p twenty2nd`: **252 passed, 1 ignored** (the screenshot generator), 4 consecutive clean runs. M4 had 207.
- `cargo test --workspace`: **781 passed, 6 ignored**, 0 failed on the clean run.
  - Two loaded parallel runs each had one failure. One was the pre-existing timing test `daemon::grid_size_is_clamped_to_what_clients_accept`; the daemon crate is untouched.
  - The other was an app-crate failure. It is probably the race in `a_group_with_an_agent_asks_before_its_tab_closes`, where the fixture read session info before the poll delivered it. The two-group fixture now waits for that info. The failure name was not captured, though, and the app crate has passed in every run since (4 `-p twenty2nd` runs plus the clean workspace run).
- New tests:
  - `groups.rs`: 15 (split, close to sibling, nearest side, move and collapse, reorder, edge drop, retain, ratio clamp, focus and ⌘N, locate, v1 serde, round trip and repair).
  - `group_view.rs`: 4 (bar/body split, bar slots, edge vs middle targeting, zone rects).
  - `layout.rs`: 3 (grouped round trip, v1 migration with reattach, reconcile collapsing a dead group and adopting orphans into the focused group).
  - `shortcuts.rs`: 1 (group keys, no clash).
  - `group_tests.rs` (headless, through the whole view): 11 + 1 ignored. They cover:
    - Two groups with in-tab splits and **no egui id clash**. Checked: with a shared salt the test fails.
    - Shape audit.
    - Focus and the status line follow the focused group; ⌘1..9; clicking a body focuses its group.
    - **Dragging a tab to another bar changes the model** (slot 0, then back to the end).
    - Dragging out a group's last tab collapses it.
    - A drop on an edge splits the group, and the drop-zone tint is painted over the bottom half.
    - Esc cancels a drag.
    - The close plate merges tabs and kills nothing.
    - ⌘⇧W on a group's last tab collapses it.
    - The agent close guard still asks.
    - Restart and reattach.
    - Divider clamp.

## Screens

Saved to `/Users/admin/WebstormProjects/22nd/.superpowers/sdd/m5/groups-screens/`:
- `groups-two.png`: two groups. The left has an agent tab and an in-tab split, and its active tab is unfocused, so it is drawn on surface. The right is focused, with the inverted tab and the accent rule. Each bar has its own split and close plates (⌘\\, ⌘⇧\\, X).
- `groups-drag-to-edge.png`: a tab dragged onto the right group's bottom edge, with the tinted bottom half, the `+` corner marks and the ghost `2:zsh*`.

How they were made:
- `raster.rs` software-rasterizes `ctx.tessellate` output: no window, no GPU, nothing real touched.
- The fake backend and a `MemoryWorkspace` provide the data; layouts go to temp dirs only.
- To regenerate:
  `TWENTY2ND_SCREENS=<dir> cargo test -p twenty2nd group_screens -- --ignored`

## Unverified / concerns

1. **Not run in the real app window.** No real pointer drag, cursor icons or GPU rendering were checked. The software rasterizer shows faint dotting along the 2 px accent rule where it meets the hatch; this is probably a rasterizer artifact (double-blended triangle edges) and should be checked on screen.
2. The group close semantics (merge into the sibling, never kill) are my reading of the brief; see Model.
3. The in-tab split plates (⌘D) were replaced on the bar by the group split plates, following the spec line "vẫn giữ chia bên trong từng tab (⌘D)". In-tab splits are keyboard-only now.
4. Group focus with ⌘⌥←/→ follows reading order, not geometry. In a 2×2 arrangement, ⌘⌥→ from the top-right group goes to the bottom-left one.
5. Dragging a tab to another *worktree* (a sidebar row) is not supported.
6. `slow_daemon_never_blocks_a_frame_on_spawn` and the daemon `grid_size…` test remain timing-tight under load (pre-existing).
7. Merge risk with the Accounts work is limited to `workspace_view.rs` hunks around tabs and panes and `main.rs` module lines; nothing in the accounts or sidebar code was touched.

## Fix round 1 + m4 merge

### Commits

| Commit | What |
|---|---|
| `fe9d3f8` | Merge m4: the Accounts screen, CHANGES, notifications, quota and session_accounts |
| `b42e9ca` | fix(app): tab group review round 1 (items 1–5 below; tests written first) |
| `e91758a` | Merge m4 again: notify round 2, the CHANGES guards, conflicted-file diffs |

### Merge resolution (both sides kept)

- `groups_ui` now runs inside m4's `if !self.changes_ui(..)`, so CHANGES still covers the main column.
- The shortcuts sit side by side: ⌘⇧C (CHANGES) and ⌘, (Accounts) next to ⌘\\, ⌘⇧\\ and ⌘⌥←/→. The clash test now covers C and Comma too.
- In `run()`, the group commands take m4's default path, so they dismiss CHANGES and reveal the panes. Like m4's pane commands, they act on the panes.
- **Active-tab readers now use the focused group's active tab.** They go through two helpers in `notify_glue.rs`:
  - `focused_session_now()`: notification focus. It keeps m4's guard and returns None while CHANGES or the Accounts screen covers the terminals.
  - `focused_pane_session()`: unguarded. The status line's `focus_facts` uses it, as m4 did before the guard, so that path stays unguarded. The launched-account lookup (`session_accounts`) gets its session through `focus_facts`, so it follows too.
- `active_tab_mut`, close pane/tab, ⌘N, step tab and login tabs were already focused-group based.
- `diff_view.rs` reads no tabs, and there is no find bar in the tree yet.
- Test: `notification_focus_is_the_focused_groups_pane`.

### Review fixes

1. **A drop on the tab's own group body is a no-op.** A body's middle is now `Drop::Join { group }`.
   - `Drop::is_noop_for(from)` filters it out, so no drop zone is painted and nothing moves.
   - A join into another group appends there.
   - Tests: `dropping_a_tab_on_its_own_body_does_nothing` and the `group_view` targeting test.
2. **`move_tab` refuses a drop on the tab's own slot.** When the source and target group are the same and `at` is `index` or `index + 1`, it returns false. The tree, the active tab and the focus stay as they were, and `drop_tab` writes no layout.
   - Tests: `reorder_within_a_group` (the model is unchanged, including a two-group case) and `dropping_a_tab_on_its_own_slot_writes_nothing` (`changed_at` stays None).
3. **A layout.json with version > 2 is not lost.** `load` copies it byte for byte to `layout.json.v<N>.bak`; an existing backup is kept as is.
   - If the copy fails, `LayoutFile.keep_newer_file` is set and `save` refuses with an error, so the original is never overwritten.
   - Test: `newer_layout_is_backed_up_before_it_is_overwritten`. It covers the backup, saving over the file, the backup never being rewritten, a read-only directory, and the refusal flag.
4. **`WorktreeTabs::dedupe` runs on load, across all worktrees** (`LayoutFile::dedupe`).
   - A pane id already seen (in the same tab or elsewhere) gets a fresh id.
   - A leaf repeating a session already shown is closed, and its tab goes if it was the tab's last pane.
   - If its pane id was renamed, the tab's focus follows the new id; if the focused pane is gone, focus goes to the first leaf.
   - Worktrees left empty are dropped, and `next_pane` moves past every id in use.
   - Tests: `dedupe_reallocates_panes_and_drops_repeated_sessions` and `load_makes_panes_and_sessions_unique`.
5. **⌘\\ on a worktree without a layout entry** creates the entry (`or_default()`, one empty group) and splits it. The empty group then collapses, which leaves one group with the new shell, the same result as ⌘T.
   - Test: `split_group_on_a_worktree_without_tabs_opens_one_group`.
6. **Closing a group: PENDING OWNER DECISION.** The current design is kept: its tabs move, in order, to the neighbouring group and no session stops. So the agent close prompt is never needed for a group close; it still guards every tab or pane close. The alternative is "close group = close its tabs behind the same prompt", which would be a small change in `group_action`.

### Results

- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- `cargo test -p twenty2nd`: 324 passed, 1 ignored (the screenshot generator).
- `cargo test --workspace` after the final merge: run 1 had 858 passed, 0 failed, 6 ignored; run 2 had the same.
- One flaky test showed up in a workspace run before the final merge: `twenty2nd-daemon` `tests/detail.rs::detail_follows_foreground_change`. That run had 1 failure, and the next run passed. The daemon crate is untouched by this branch.
- An earlier run on the original branch also flaked `daemon::grid_size_is_clamped_to_what_clients_accept`. Both are timing tests that ran while the machine was loaded.
- The screens in `groups-screens/` are from before this round. The look did not change, apart from no drop zone over a tab's own group's middle.
