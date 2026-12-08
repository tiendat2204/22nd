# Task F2 review: Tabs in the sidebar (rx-f2, b2e16fd)

Reviewed: `git diff 978b175...rx-f2` (20 files, +727/-25), against `f-batch.md` F2, `common.md` and
`task-F2-report.md`. app-gpui was read, not run. I did not run cargo. I did a read-only trial merge into gpui-port
15d42a7 (`git merge-tree --write-tree gpui-port rx-f2`, tree 8995683) to check how F2 meets E2.

## Critical

None.

## Important

1. **The merge with E2 breaks the gpui build without a textual conflict.** `crates/app-gpui/src/sidebar.rs:676-680`
   builds `static NONE: TabStatus = TabStatus { msg, progress, still }`. E2 (0d6e59a) added a fourth field,
   `TabStatus::muted` (`tab_status.rs`, and `tab_bar.rs` `status_of` got `muted: false`). E2 did not touch
   `sidebar.rs`, so git merges the file cleanly. The trial merge confirms this: the only conflicts are the expected
   append files (`keymap.rs`, `flows.rs`, `commands.rs`, `features.rs`, `keybindings.rs`, `workspace/commands.rs`).
   The merged tree still has the three-field literal at `sidebar.rs:676`.
   - Scenario: the controller resolves the six append conflicts, the Windows gate (fmt, workspace clippy, core
     and egui tests) passes because app-gpui is not in the workspace build, and then the gpui cross-clippy, or
     `cargo build` on the Mac, fails with E0063 "missing field `muted`".
   - Fix (one line, safe before and after the merge, since `TabStatus` derives `Clone + Default`): replace the
     static and line 683 with `let status = ctx.tab_status.get(k).cloned().unwrap_or_default();`.

## Minor

1. **A muted tab's sidebar row does not show the mute** (after the E2 merge). `side_tabs` goes through
   `tab_status`, so from 0d6e59a on each row's `TabStatus` carries `muted`. `tab_row`
   (`sidebar.rs:675-765`) ignores it. The capsule draws a struck bell before the title (`tab_bar.rs`
   `mute_mark`).
   - Scenario: the user runs Mute Tab on "claude". The capsule shows the struck bell, and the sidebar row for the
     same tab looks unmuted.
   - `capsule_mark` does not need E2. Mute leaves the status mark alone (E2's
     `muted_tab_capsule_is_marked_and_keeps_its_status`). Mark as Unread works through `PaneStatus::Done`, which
     `capsule_mark` already maps.
   - Fix: when `status.muted`, draw the same small struck bell before the label and narrow the label by
     `MUTE_W`. Or list it in the parity row as later.
2. **One inline copy of the mark rule is left.** `crates/app-gpui/src/shell/tab_bar.rs:328` still sizes capsules
   with `opts.show_status && t.status.shows_mark()`. Today this equals `capsule_mark(..).is_some()`, because
   `From<PaneStatus>` is `Some` for every status where `shows_mark` is true. But the commit's stated goal is that
   the views "cannot disagree".
   - Scenario: someone later hides the mark in some state (a mute rule, say) inside `capsule_mark`. The drawn
     capsule loses its mark, but `natural_w` still reserves room for it, so the widths drift.
   - Fix: `capsule_mark(t.status, opts.show_status).is_some()`.
3. **The tab rows' extras and their shell wiring are untested.**
   - `tab_status::side_tabs` (`tab_status.rs:113`) and `.tab_status(tab_status)` (`shell/mod.rs:1465`) have no test.
   - The sidebar tests mount a bare `Host` with no `tab_status`, so the pie, the still frame and the blocked
     tooltip on tab rows never run.
   - Scenario: a refactor drops `.tab_status(tab_status)`. Every test stays green. On the Mac, the watched tab's
     sidebar row then spins while its capsule stands still, and a blocked tab row loses its message tooltip.
   - Fix: add a test in `tests/tab_status.rs` (it already has `two_tabs`/`report`). Assert that
     `side_tabs(core, &core.sidebar_model().tabs)` equals the capsules' `TabStatus` per tab for a watched Running
     tab and a blocked one.
4. **The stale-row click and multiple groups are untested in core.** `clicking_a_tab_row_focuses_that_tab` covers
   the live path only.
   - The stale path is safe as written: `focus_tab` (`tabs_ops.rs:359`) selects the worktree, then returns at
     `locate_pane`.
   - Scenario: a later change makes `focus_tab` unwrap the located pane. A click that lands between a tab's close and
     the next frame then panics, and no test catches it.
   - Fix: in that test, close the tab and send `SelectTab` with its old pane. Assert no panic and an unchanged
     active tab. Also add a split-group case, where the rows list both groups' tabs and only the focused group's
     active tab is `selected`.

## What was checked and holds

- **The `capsule_mark` refactor.**
  - Before: `Option::<MarkKind>::from(info.status).filter(|_| opts.show_status && info.status.shows_mark())`.
  - After: `Option::<MarkKind>::from(status).filter(|_| show_status && status.shows_mark())`. The expression is
    the same, with the same inputs (`info.status`, and `opts.show_status`, which is `prefs.status_on_tabs`,
    `groups.rs:235`).
  - The result for each status: None and Idle give no mark (Idle's `Some(Idle)` is filtered out by
    `shows_mark`). Running, Waiting, Done and Error give their marks while status-on-tabs is on, and nothing
    while it is off.
  - The new test pins all six statuses in both modes.
  - The sidebar reads the same `core.tab_info(tab).status` and `prefs.status_on_tabs` the capsule reads.
  - In the trial-merged tree, the `cell` hunk merges cleanly next to E2's `MUTE_W` change.
- **Row grid and layout.**
  - `TAB_H = ROW_H`.
  - `list_layout` adds rows only after a row with `selected`, so empty `tabs` gives today's rows (pinned by a test).
  - `tabs_worktree` mirrors `list_layout`'s rule for visible rows (repos that are not collapsed, then `other`).
  - Core's `WorktreeRow::selected` and `sidebar_tabs()` read the same `layout.selected`, so there is never a
    second selected row.
  - `side_tabs` is computed in the same `with_mut` as the model, so it lines up with `model.tabs` by index. A
    short vector falls back to `NONE`.
- **Hit-testing.**
  - Each row's click closure is rebuilt every render and carries `(worktree, pane)`, not an index. Adding, closing
    or reordering tabs changes the layout, so the pump's `Seen` (layout, infos, statuses, sidebar) redraws.
  - A stale click is safe, as described in Minor 4.
  - Element ids are `NamedInteger("side-tab", ix)` with the hover group `side-tab-{ix}`. These are distinct from
    `side-wt` and `side-repo`, and are as index-based as the existing rows.
- **Scrolling and keyboard.**
  - `reveal_selected` still scrolls to the worktree row: the child index equals `list_layout`'s index.
  - The sidebar has no keyboard row navigation. Worktree stepping is a core command that never reads `ListRow`,
    so tab rows cannot capture it.
  - After a click, `sync_focus` returns the keys to the focused pane, as with a worktree row.
- **The click route.**
  - The handler calls `on_action`, then `Intent::Sidebar`, then `core.with_mut(|c| c.sidebar_action(..))`, with
    effects applied after the closure. The click handler and core contain no `view.update` or `entity.read`.
  - Like the other sidebar intents, it is dropped while `epoch_pending`.
  - `close_changes` then `focus_tab` is the launcher's `Target::Tab` sequence, copied exactly.
  - `toggle_changes` only sets `pending_changes` (a sync), so an extra bump when CHANGES was closed does no harm.
- **`Features::sidebar_tabs`.**
  - It is `false` in `NONE` and `true` in `GPUI`. egui never calls `set_features`, and core starts at `NONE`.
  - The flag gates both the rows (`sidebar_tabs()`) and the command (`enables`).
  - The 12-flag test lists `sidebar_tabs` and checks that each GPUI_ONLY command is enabled by exactly one flag.
- **egui is unchanged.**
  - The `ListRow::Tab(_) => {}` arm and the `tabs: Vec::new()` test literal are inert, because egui's model is
    always empty.
  - egui's `list_layout` and content height are unchanged.
- **The batch rules.**
  - Protocol: no proto file changed.
  - Append-only: `Command`, `GPUI_ONLY`, `PALETTE`, `PALETTE_ONLY`, `IDS` and the golden list, and the keymap
    `actions!`/`command_table!` all append at the end.
  - The flows `matches!` lists `ToggleSidebarTabs`.
  - Settings: `default_true` and `skip_serializing_if = "is_true"`, loaded through `take_as`. A wrong type keeps
    the default, and a test pins that the default is not written. The v1 fixture is not in the diff.
  - `toggle_sidebar_tabs` has `apply_setting`'s side effects, so an unreadable settings file is still never
    saved.
  - The new tests use `tempdir`/`Rig`.
  - No new dependencies and no GPL.

## Verdict

**Needs fixes.** One Important finding (the post-E2 `static NONE` compile break, a one-line fix). Everything else
is Minor.
