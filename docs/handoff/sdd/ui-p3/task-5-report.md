# Task 5 report: Tab bar preferences applied

**Status:** DONE_WITH_CONCERNS (the concerns are small; see below)
**Worktree / branch:** /Users/admin/WebstormProjects/22nd-p3-t5, `ui-p3-t5` (base 31ab401)
**Commit:** 659122e `tabs: bar position and behaviour, status and icon colour from settings`
**Files:** `tabs.rs`, `group_view.rs`, `chrome.rs`, `workspace_view.rs` (`groups_ui`, `group_bar`, new `title_strip_ui`, `pane_area`), `sidebar.rs` (audit only), `group_tests.rs`. I did not touch `run`, `popover_ui` or `shortcuts.rs` (Task 3 owns them).

## What changed

- **`TabBarOptions`** has three new fields: `show_status`, `icons: TabIcons` and `vertical`. They default to today's behaviour (true, `Always`, false).
  - With `show_status = false` no capsule draws a status mark, and the title gets that room. Close on hover still works.
  - With `ActiveOnly`, the inactive capsules draw the icon plate in `t().surface` with a `t().faint` glyph. With `Never`, every capsule does. `Always` is unchanged (R16).
- **`group_view::SIDE_TABS_W = 200`.** `bar_and_body(rect, position)` places the bar for each position:
  - Above is unchanged.
  - Below puts a `BAR_H` row under the body.
  - Left and Right put a column beside the body, 200 wide and clamped to 40 % of the group.
  - `GroupGeom` gains `vertical`. In vertical bars, drop slots, the insertion mark and the gap targeting use y (`tabs::drop_slot_at`, `tabs::slot_pos`).
- **Vertical bar** (`tabs::show_vertical`, called when `opts.vertical` is set):
  - 30 px capsules stack top to bottom with 6 px gaps. Each spans the column's width, 6 px in from both sides.
  - The strip scrolls with the wheel and keeps the active tab in view.
  - A footer row at the bottom holds the `+` and the close-group button. It has its own 36-high clip, so its button plate passes the existing bar audit rule.
- **Shared drawing.** I split the per-tab drawing (`draw_tab`), the `+` plate and the bar buttons (`draw_tools`) out of `show`, so horizontal and vertical bars draw the same way. Horizontal behaviour is unchanged; all existing tab tests pass.
- **`chrome::title_strip_height(position, behaviour, platform, sidebar_hidden)`** returns:
  - 36 for Always and On hover, in every position.
  - 12 (`HIDDEN_STRIP_H`) for Hidden.
  - 36 for Hidden on Mac with the sidebar hidden, because the traffic lights and the toggle need the room.
- **`chrome::frame_layout_with(…, strip_h)`.** The main column starts under the strip, and the Mac title cell over the sidebar stays 36 tall. `frame_layout` now wraps it with 36, so its results are unchanged.
- **Left, Right and Below** (spec call 3): `title_strip_ui` draws a 36 px strip using `tabs::title_strip`.
  - The strip holds the Windows sidebar toggle at its left (`bar_toggle_slot`), the eye and ⌘ at its right, and a drag area everywhere else.
  - On Mac the toggle stays in the title cell.
  - The eye and ⌘ run without moving keyboard focus between groups, as in the phase-2 fix.
  - Only the tabs move. The bars are no longer in the title row, so `drag_window`, the corner buttons and the toggle no longer go into group bars.
- **Show on hover.**
  - The bar's room stays reserved: the body and the grid never change size.
  - `tabs::bar_shown` reads only the pointer and the drag payload, so the capsules draw only while the pointer is in the bar or a tab is being dragged. It schedules no repaint.
  - Otherwise `tabs::show_idle` paints the bar's background, clears the visible-tab rects, and makes the room a window drag area in the title row.
  - On Windows the toggle in the leading slot always shows. The eye and ⌘ show with the bar, only on hover.
- **Hidden.** There are no group bars (`Rect::NOTHING`), so each body is its whole group. A plain 12 px drag strip remains. Shortcuts still switch tabs (tested with ⌘⇧]).
- **`pane_area(body, column, bar)`.** The pane gap now goes on the bar's edge, wherever the bar is, as well as on the column's outer edges. In Above this is the same as before, because the top edge always touched the bar.
- **`chrome::icon_button`** now senses `click_and_drag`. Before, a press that moved more than egui's click distance on the Mac title-cell toggle fell through to the title-cell drag area and moved the window. The new `drag_region_excludes_buttons_in_every_position` test uses real drag distances and exposed this phase-2 bug.
- **Shape audit.** `tabs::square_capsules_in` / `assert_tab_bar_shapes_in` also allow the capsule shapes inside the given Left/Right column rects, and nowhere else. `sidebar::assert_frame_shapes_in(shapes, &frame, platform, popover, side_bars)` audits the frame as drawn. The old functions are wrappers with no columns, and no new radius appears.
- For tests, the view records `frame` (the frame as drawn) and `group_bars`.
- Kept unchanged: drag to reorder and between groups, merge on group close, the `+` launcher, the corner eye and ⌘, the Windows and Mac toggle slots, and the guard that keeps a squeezed bar from inverting (the clamp only runs in the title row, where it always did).

## TDD evidence

**RED.** First I added API stubs that kept today's behaviour, so the tests compiled and failed on assertions. Then `cargo test -p twenty2nd -- <the 10 tests>` gave **0 passed, 10 failed**:

- `below_puts_bar_under_body`: the bar was `[0 36]-[800 72]`, i.e. still on top.
- `left_and_right_stack_capsules_vertically`: the bar was `[300 36]-[1300 72]`.
- `status_mark_hidden_when_setting_off`: the spinner was still drawn.
- `icons_active_only_and_never`: the fills were `[claude, running, dim]`.
- `drag_reorder_works_in_vertical_bar`: the slot was 2, not 0.
- `hover_bar_reserves_space_and_draws_on_hover`: "no capsules off-hover" failed.
- `hidden_bars_keep_a_12px_drag_strip`: the strip was 36.
- `side_positions_keep_toggle_and_corner_buttons`: "Mac Left: tabs moved out" failed.
- `dragging_a_tab_down_the_left_column_reorders_it` (an extra view-level test): the order was unchanged.
- `drag_region_excludes_buttons_in_every_position`: first "the title row's free part" (the test's drag moves were too small, so I fixed the test). After that it failed with "Mac Above: [80 18] drags the window", which is the real toggle fall-through bug above.

**GREEN.** All 10 pass. One test fix along the way: in the hover test, the drag now starts inside the bar before it leaves, which is how a real drag passes egui's click distance.

## Verification

- `cargo fmt --all -- --check`: clean.
- All three clippy runs (`--workspace --all-targets`, `--workspace`, `--workspace --target x86_64-pc-windows-msvc --all-targets`) with `-D warnings`: clean. The Windows run caught one `useless_vec` in a test, which I fixed.
- `cargo test -p twenty2nd`: 652 passed, 3 ignored.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 652 passed, 3 ignored.
- `cargo test --workspace`:
  - The first run had one load flake, `diff_view::tests::list_shows_statuses_paths_and_counts` (a git timing issue in a file I did not touch). It passes alone and on the next runs.
  - In every `--workspace` run, the daemon suites (client, daemon, detail, handoff, search), `twenty2nd-agent --test live` and `twenty2nd-term --lib` fail with "spawn daemon / spawn: NotFound". This still happens after `cargo build -p twenty2nd-daemon` and a rerun.
  - These failures are environmental. The same thing is recorded for this base in the Task 6 and Task 9 reports, and none of those crates are touched here.
  - `cargo test -p twenty2nd-daemon`, `-p twenty2nd-agent` and `-p twenty2nd-term` each pass in full when run alone.

## Concerns / notes for review

1. **Windows + Hidden.** The 12 px strip has no room for the sidebar toggle, so on Windows with Hidden the toggle and the eye/⌘ are reachable only by shortcut (Ctrl+B, Ctrl+Shift+G / Ctrl+T). This follows the brief: 12 px everywhere except Mac with the sidebar hidden. Worth an owner glance.
2. **On hover, Above.** The corner eye and ⌘ hide with the bar off-hover, and on Windows the toggle always stays. I read "the rect is a drag area" as covering the whole bar.
3. **On hover off the title row.** In a Left/Right/Below bar off-hover, the bar's room is plain background rather than a window drag area, because those bars are not in the title row (`drag_window` false). The brief's "drag area" wording fits the title row.
4. **`icon_button` sense.** Changing it to `click_and_drag` is a phase-2 behaviour fix in shared chrome. It applies to every icon button, but none of the others sit over a drag area.
5. **Idle repaint.** No timer was added. The hover test checks that an idle frame with On hover asks for no sooner repaint than with Always. I did not measure CPU.
6. **CHANGES view.** It still takes the area from the strip's top, as today. With Hidden its 36 px header covers the 12 px strip, which is fine because the groups are not drawn then.
