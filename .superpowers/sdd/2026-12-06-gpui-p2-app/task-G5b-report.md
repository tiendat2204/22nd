# Task G5b report: tab drag and drop within and across groups

**Status:** DONE_WITH_CONCERNS (only the physical-mouse hand check is left for the owner; see Concerns).

Branch `gp-g5b` in `/Users/admin/WebstormProjects/22nd-gp-g5b`, base `ce4958f` (gp-g5a). Nothing was pushed or merged elsewhere.

Commits (first-parent order), each ending with the Co-Authored-By trailer:
1. `2137ce5` app-gpui: tab drag and drop over core drop targeting (the brief's message). It builds and passes on its own, against the pre-fix `core()` / `borrow()` API.
2. `075794b` Merge gp-g5a (`d8187d4`, G5a fix round 1) into gp-g5b. The only conflict was the append-only block in `tests/support/mod.rs`; I kept both sides. In the same commit, `dnd.rs` moved to `SharedCore::with` / `with_mut`.
3. `a3af201` Merge gpui-port (`9475523`: the G5a fix round and FW2), as the coordinator asked. It merged cleanly with no adaptation needed. `git diff gpui-port..HEAD` outside `crates/app-gpui` is empty.

Main workspace: untouched. `git diff ce4958f..HEAD -- . ':!crates/app-gpui'` is empty, apart from what the gp-g5a merge brought in.

## What was built

### `crates/app-gpui/src/shell/dnd.rs` (new)

This follows spike 4's pattern on gpui's typed drags. The targeting is core's (`group_geom::drop_target` / `drop_zone`, `tabs::drop_slot_at` inside it). I did not use the spike's `targeting.rs`, and I used no Zed workspace or pane code.

- **`DraggedTab { pub drag: TabDrag, pub label: SharedString, pub program: Program }`**: the gpui payload.
  - `program` was added beyond the brief, so the ghost can show the program glyph.
  - `DraggedTab::ghost(offset, cx)` builds the `Ghost` view. It is a capsule: `CAP_H`, radius `CAP_RADIUS`, the `card` fill, `shadow_md`, the neutral `Palette::plate` square with an `fg` (emphasised) monochrome glyph, and the title in 13 px Plex Mono `fg`, at most 260 pt wide with an ellipsis.
  - It sits at pointer + (12, 8), as egui's ghost does. gpui places the view at pointer − press offset, so the ghost pads that offset back.
- **`DropState { pub target: Option<Drop>, pub drag: Option<TabDrag> }`**: `drag` was added beyond the brief. "The state is set" means a drag was seen, which is what the release-outside sweep needs.
  - `moved(drag, pos, geoms, from)`: core's `drop_target`, filtered by `Drop::is_noop_for(source group)` (a group's own middle shows no zone, as in egui). It returns whether anything changed, so the shell repaints only on a change.
  - `clear()`.
- **`overlay(state, geoms, rec)`** (painted above the terminal views and dividers; pushed after the status line, before the `…` menu and the popover):
  - a bar slot gets a 2 px insertion mark in `fg`;
  - a split or a join gets a zone tinted `fg` at alpha 0x14 (egui's `drop_tint`), with four `+` marks (`MARK_ARM` 11, `MARK_STROKE` 1) set 6 pt inside the corners (egui's `corner_marks(zone.shrink(6))`).
  - It records `ShellFrame::drop = Some((zone, is_mark))` for the tests.
- **`impl Shell`:**
  - `drop_state()` (tests).
  - `drag_moved`: the root's `on_drag_move::<DraggedTab>` → `retarget` over `ui.geoms`, the frame's own layout pass, which G5a's `groups::plan` fills. While the epoch is pending, nothing is targeted.
  - `dropped`: the root's `on_drop::<DraggedTab>`. It retargets at the release position (`window.mouse_position()`), clears the state, then calls `core.drop_tab(&drag, target)` unless the epoch is pending, and wakes the pump for the save. The core refuses own-slot and own-middle drops, so nothing is marked changed and nothing is written.
  - `drag_key`: `capture_key_down` on the root. It runs before the focused terminal and before G5a's `escape_unseen` stand-in. Esc while `cx.has_active_drag()` calls `cx.stop_active_drag(window)`, clears the state and stops propagation. Without a drag, Esc passes through untouched.
  - `sweep_drag`: called in `render`. If `!cx.has_active_drag()`, the state is cleared. This covers a release outside the window: gpui ends the drag without a drop event.

### Other files (small, separate blocks)

- **`shell/tab_bar.rs`:**
  - `TabCell.key` (the tab's `TabInfo::key`).
  - Each capsule gets `.on_drag(DraggedTab { TabDrag { source: group.0, index, key, label: full title }, … }, ghost)`, as egui's `drag_source = group.0`.
  - The capsule's left-press `stop_propagation` does not block it. gpui's pending-press listener is registered after the user's mouse-down listeners, so it runs first in the bubble phase (checked in `div.rs` at the pin).
  - A drag never selects the tab: gpui clears the click state when the drag starts.
- **`shell/mod.rs`** (G5b lines only):
  - `pub mod dnd;`
  - `ShellFrame::drop`;
  - the `Shell::dnd` field and its initialiser;
  - the overlay and sweep block in `render`;
  - three root listeners: `on_drag_move`, `on_drop`, `capture_key_down`.
- **`shell/groups.rs`: unchanged.** G5a's layout pass already produces `GroupGeom`s from this frame's plan (bars, bodies, visible tab rects, vertical flag) into `ui.geoms`. That is exactly what the targeting needs, with no one-frame lag.
- **`palette.rs`:** `("tab ghost title", fg, card)` appended to `contrast_pairs`.
- **Harness (append-only block "G5b"):**
  - `drag_hold(from, to)`: press, then 8 moves with the button still down.
  - `drag_move(to)`.
  - `release_at(at)`.
  - The existing `drag` and `release_outside` are used as they were.

## Tests: `crates/app-gpui/tests/dnd.rs` (11)

Twins of egui's `group_tests.rs` drag cases and `tabs.rs::drag_reorder_still_works`. All are driven through real gpui mouse and key events.

- **`dragging_a_tab_onto_another_bar_moves_it_there`:** slot 0 of the right bar, then back after the last tab. The focus and the active tab follow, `changed_at` is set, nothing is killed, and no state or overlay is left.
- **`dragging_the_last_tab_out_collapses_its_group`:** one group with 3 tabs is left, the moved tab is active, and the frame draws one group.
- **`dragging_a_tab_onto_a_body_edge_splits_the_group`** (all four edges):
  - while the tab is held, the target is `Split{side}` and the zone is exactly the expected half: a zone, not a mark;
  - after the release there are 3 groups of 1, and the new group lies on that side of the old one;
  - no overlay or drag is left.
- **`drop_on_middle_joins_group`:** the zone is the whole body, and the tab is appended to the end.
- **`gap_targets_nearer_group`:**
  - a quarter into the gap at mid-height gives `Split{left, Right}`;
  - level with the bars, nearer the right group, gives `Insert{right, 0}`;
  - the drop makes a new group between the two.
- **`escape_cancels_a_drag`:**
  - the drag stops and the state and zone are cleared;
  - moving on with the button still held does not restart the drag;
  - the release changes nothing;
  - no byte reached the focused PTY;
  - a plain Esc afterwards does reach it, which proves the check is live.
- **`dropping_a_tab_on_its_own_body_does_nothing`:** no target or zone while the tab is held, and the worktrees are unchanged.
- **`dropping_a_tab_on_its_own_slot_writes_nothing`:** after `save_now`, the drop leaves the worktrees unchanged and `changed_at` None. After `advance_synced(3 s)`, `layout.json`'s bytes and mtime are unchanged.
- **`dragging_a_tab_down_the_left_column_reorders_it`:** Left bar. While the tab is held: `Insert{slot 2}` and a horizontal mark at the third tab's top. After the release the order is [1, 0, 2].
- **`drag_reorder_still_works`:**
  - while held, the payload is `TabDrag{source: group.0, index 0, key, label}` and the target is `Insert{slot 3}`, with a vertical mark;
  - after the release the order is [1, 2, 0].
- **`release_outside_window_clears_drop_state`:** a held drag over an edge, then the button comes up outside. There is no active drag, the state is default, there is no zone, and the layout is unchanged.

**TDD:**
- **Red step:** the tests were written against a stub `dnd.rs` (types only, no wiring). 9 of 11 failed. The 2 no-op tests passed trivially, as expected, because nothing moves.
- **Mutation checks after green** (both files were restored afterwards):
  - `sweep_drag` as a no-op makes `release_outside…` fail;
  - `drag_key` as a no-op makes `escape_cancels_a_drag` fail.

## Gates (final tree `a3af201`, after the gpui-port merge)

- **GPUI Gate** (from `crates/app-gpui`, `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target`, `CARGO_INCREMENTAL=0`, after touching core/design `lib.rs`):
  1. `fmt --all -- --check`: clean.
  2. `clippy --all-targets -- -D warnings`: clean. `clippy --lib --bins -- -D warnings` is also clean.
  3. `cargo test`: **234 passed, 0 failed** (lib has 76 after FW2):

     | Binary | Passed |
     |---|---|
     | lib | 76 |
     | dnd | 11 |
     | groups | 18 |
     | harness | 1 |
     | header | 5 |
     | kit | 12 |
     | settings | 22 |
     | shell | 13 |
     | sidebar | 18 |
     | smoke | 10 |
     | status_line | 17 |
     | terminal | 8 |
     | terminal_input | 23 |

     `contrast_pairs_meet_4_5` covers the new ghost pair.
  4. `build --release`: OK.
  5. `tree -e normal | grep -E 'egui|eframe|winit|epaint'`: prints nothing.
  6. `tree -d -e normal | grep -E '^gpui'`: prints nothing.
- **Main** (workspace not touched by this task; `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target`):
  - `cargo fmt --all -- --check`: clean.
  - `clippy --workspace --all-targets -D warnings`: clean.
  - `scripts/check-standalone.sh`: ok.
- No flakes.

## Owner hand checks

From `crates/app-gpui`, run `scripts/run.sh` (temp home; a `repos.json` as in the G5a report), or `scripts/run.sh --real-home` with egui closed.

1. ⌘T for a second tab, then ⌘\ for a second group. Drag a tab with the physical mouse:
   - within its bar: the 2 px mark follows the slot;
   - onto the other bar;
   - onto each of the four body edges: a tinted half with `+` marks;
   - onto the middle of the other group: the whole body tinted;
   - into the gap between groups: the nearer group's edge, or its bar when level with the bars.

   The ghost capsule follows the pointer. The overlay is drawn over live terminals.
2. Drag the last tab of a group out: the group collapses.
3. Start a drag, press Esc while holding the button: the zone goes, nothing types into the terminal, and the release does nothing.
4. Drag a tab off the window and release outside: no zone is left behind and nothing moves.
5. Settings → Interface → tab bar Left / Right: drag down the column.
6. Drop a tab onto its own slot, then quit and reopen: the layout is unchanged.
7. Look: compare the ghost and the zone against Rex and egui (decision 11: neutral fills; only the `fg` mark, tint and glyph emphasis).

## Concerns

1. **No physical-mouse check was done by me.** All checks went through gpui's event dispatch in `TestAppContext`. The AppKit path for a release outside the window was not exercised. If AppKit delivers that mouse-up with an outside position, gpui's root `on_drop` does not fire there (its hitbox is not hovered), gpui ends the drag, and `sweep_drag` clears the state on the next render. That is the same path the test takes.
2. **`groups.rs` was not modified**, contrary to the brief's file list. G5a's layout pass already writes the `GroupGeom`s that the targeting reads, so nothing was needed there.
3. **`DraggedTab` and `DropState` carry one extra field each** (`program`, `drag`). Both are additive to the brief's interface.
4. **The drop retargets at the release position** rather than trusting the last move. In practice the two are the same point.
5. **Esc order:** `drag_key` is a capture-phase root listener, so it beats the terminal and G5a's `escape_unseen` stand-in. G7 and G8's real Esc handlers sit deeper (Launcher / Band contexts) and also run after a capture-phase root listener, so a live drag is always cancelled first. That is the innermost thing while the button is held.
6. **Not ported:** the source capsule is not dimmed during a drag (spike 4 dimmed it; egui does not), and hover styling on capsules under a moving drag is left as gpui gives it. Both are cosmetic and are left for the look review.
7. **OnHover bars:** an un-hovered OnHover bar shows no tabs, so its group can only be targeted by body edges, its middle or the gap, until the pointer hovers its bar.

## Fix round 1

**Important #1: hover-only tab bars vanished during a drag.**
- Cause: gpui stops reporting hover while a drag is live, so the bar hid its tabs.
- Fix:
  - `UiState::tab_drag` is set to `cx.has_active_drag()` just before the layout pass.
  - In `groups::plan`, an OnHover bar now shows when `ui.hover_bar == Some(id) || ui.tab_drag`, as egui does with a `TabDrag` payload.
- New test: `hover_only_bar_stays_shown_while_a_tab_is_dragged`.
  - With the bar set to show on hover, it hovers the bar, then holds the first tab just left of the third one's centre.
  - It asserts that the bar still shows 3 tabs mid-drag, that the target is `Insert{slot 2}`, and that the mark's x equals the third tab's left edge.
  - After the release, the order is [1, 0, 2].
  - Red before the fix: 0 tabs mid-drag. Green after.

**Minor #2: no drags while the epoch is pending.**
- `BarOpts::tab_drag` and `BarPlan::tab_drag` are set to `!core.epoch_pending` in `groups::plan`.
- `capsule` attaches `on_drag` only when the flag is set, as egui's `drag_source = None`.
- No test: while the epoch is pending, the layout already draws no tabs, so this is a guard.

**Minor #3 (hardening): window deactivation stops a drag.**
- `Shell::new` now observes window activation (`drag_window_activation` in `dnd.rs`). When the window becomes inactive, it calls `cx.stop_active_drag(window)` and `dnd.clear()`, then repaints if either did anything.
- New test: `window_deactivation_stops_a_drag`. It holds a drag, deactivates the window, and checks that there is no active drag, no state and no zone, and that the release changes nothing.

**#4–#6:** accepted, no change.

**Gate:**
- From `crates/app-gpui`:
  - `fmt --check`: clean.
  - `clippy --all-targets -D warnings`: clean. `clippy --lib --bins -D warnings`: also clean.
  - `cargo test`: **236 passed, 0 failed** (dnd: 13).
  - Both `tree` greps print nothing.
  - `build --release`: OK.
- Main workspace untouched.
