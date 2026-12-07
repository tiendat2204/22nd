# Task G7 report: Activity sidebar mode ⌘.

Worktree `/Users/admin/WebstormProjects/22nd-rx-g7`, branch `rx-g7`, base 3784412 (= the a86a29d given). Commit `2b25f5f` (`app-gpui: Activity sidebar mode`).

## What was done

- **core `models/activity.rs`** (`ActivityState { on, highlight: Option<SessionId>, index }`, G7's own state struct):
  - `toggle_activity` (no-op without `Features::activity`; entering shows a hidden sidebar and highlights the top row), `activity_mode` (flag && on), `leave_activity`.
  - `activity_items()`: every pane of every worktree (provisional skipped) with `attention(session)` → status, non-empty `msg`, `since`; `worktree_label` (branch / dir), `tab_label` = `tabs::tab_label(i, name_of(session), false)` (e.g. `1:claude`). Done comes from `pane_statuses`, which S8 already latches only while unseen, so no extra "seen" filter.
  - `activity_list(now)` = `activity_rows(items, now)`; `activity_highlight_in(rows)` (by session, else last index clamped), `activity_highlight()`, `activity_move(dir)` (clamped), `activity_enter()`, `activity_open(id)` (focus pane, highlight follows, mode stays).
- **gpui `activity_view.rs`**: `actions!(activity, [Up, Down, Open, Leave])` bound in the `Activity` context (up / down / enter / escape); the list (caption row "ACTIVITY" + "esc" hint, rows: status mark, `worktree / tab`, age, message on a second line; empty state `EMPTY_TEXT = "Nothing needs you"`); neutral fills (selection for the highlight, surface on hover, `RADIUS_SM`); `ActivityColors` + 12 `contrast_pairs`.
- **gpui `sidebar.rs`**: `Sidebar::list(AnyElement)` replaces the column captions + worktree list; head, counts and footer unchanged (worktree rows not built in that case).
- **gpui `shell/mod.rs`**: `activity_focus` / `activity_was` fields; render computes rows + highlight inside the one `with_mut`; `activity_act` (move / enter / click / leave via `with_mut`, then focus outside it); `sync_focus`: on entry the list takes the keys, terminals do not take them back while the list holds them; on leaving, the keys return to the focused pane. **keymap.rs**: one line in `install` (`activity_view::bind_keys`).

## Tests

- gpui `tests/activity.rs` (the brief's 7): `cmd_period_toggles_activity`, `rows_ordered_by_urgency`, `enter_focuses_pane_across_worktrees` (also ↑ ↓, click, keys stay with the list, no PTY write), `esc_leaves_activity_mode` (that Esc writes nothing; typing then reaches the pane), `empty_state_text`, `activity_idle_renders_flat` (blocked row, 5 s, no frame), `activity_pairs_meet_4_5`. Plus unit `rows_are_neutral`.
- core `workspace/tests/activity.rs` (9): items across worktrees with labels/msg/since and order, idle not listed, toggle needs the flag, entering shows a hidden sidebar, highlight moves/clamps, Enter across worktrees stays in mode, open picks a split pane in another tab, empty list, highlight keeps its place when its row goes.
- Red check: removing the list focus on entry fails `enter_focuses…` and `esc_leaves…`. (Core red was compile-level: the methods did not exist.)
- GPUI Gate: fmt ok, clippy `--all-targets -D warnings` clean, all targets pass except `glass_fills_only_sidebar_and_title` once under load (passes 2/2 alone; Glass fill, untouched path).
- Main Gate: fmt, 3 clippy runs clean; workspace tests 86 result lines, 2105 passed; failures were `exited_zoomed_session_clears_zoom` (known flake) and `term --test session` path artefacts, both pass after touch + rerun. Light scheme 423 passed. check-standalone ok. crates/app, crates/ui untouched by this commit.

## Deviations

1. **N2 `focus_session` is not on the base**, so `activity.rs` has a private `focus_session_pane` copying N2's body (select, group, tab, pane, closes CHANGES) with `TODO(N2)`: swap for `focus_session` at integration.
2. Files outside the brief's two: `sidebar.rs` (the `list` override, ~20 lines; G1 also edits sidebar.rs, row tooltip, different function), `shell/mod.rs` (fields, `activity_act`, `sync_focus`, the A2 mount call; G3/G8 also edit this file, separate spots), `keymap.rs` (one `install` line), `workspace/tests/mod.rs` (`mod activity;`). The A2 `render` signature gained an `ActivityList` argument.
3. Extra public core methods beyond the brief's three (`leave_activity`, `activity_list`, `activity_highlight[_in]`, `activity_move`, `activity_enter`, `activity_open`), all in G7's file.

## Concerns

- While in Activity mode the list holds the keyboard; a click on a terminal gives the keys back to it (the list stays shown until ⌘. / Esc from the list). After a launcher/dialog closes in Activity mode the keys go to the pane, not the list.
- The highlighted row is not scrolled into view on ↑ ↓ (lists are short).
- `activity_list` is rebuilt each frame while the mode is on (iterates all panes; cheap).
- Entering Activity with the sidebar hidden un-hides it (persisted like ⌘B).

## Owner hand checks

- Claude permission prompt in another worktree → ⌘. shows it on top with "Allow …?" under it; Enter opens that worktree's pane, list stays; Esc returns keys to the pane (first Esc never reaches the PTY).
- Running rows spin; with only blocked/done rows the app stays idle.

## Fix round 1

Step 0: merged `gpui-port` (7213972) into rx-g7 (`e218fcb`, clean). `activity_open` calls `self.focus_session(id)`; the private copy and its TODO are gone.

1. **Deferred hand-over** (`shell/mod.rs`): `list_wants_keys` is set on entry (any path: chord, palette), by ⌘. in the mode, and by a press on the list; cleared when a pane is pressed, on Enter / row click, and on leaving. `sync_focus` focuses the list on the first frame where nothing else holds the keys (no dialog, band, launcher, popover, menu, CHANGES). Test `list_takes_the_keys_once_the_launcher_closes` (red with the pending flag dropped while not free).
2. **Rex-like jump**: Enter / row click → `focus_session`, the list lets go (`blur`, `keyboard = None`) so `sync_focus` gives that pane the keys; mode stays. ⌘. in the mode while the list lacks the keys gives them back (does not leave); ⌘. from the list leaves. A press on the list (caption / empty space) takes the keys. `enter_focuses_pane_across_worktrees` rewritten: typing after Enter / click lands in that session (`yz` → a, `x` → b), ⌘. and a caption click return the keys to the list.
3. **Sidebar** (core): `ActivityState::shows_sidebar`; `sidebar_hidden()` = `layout.sidebar_hidden && !activity_shows_sidebar()`, so the mode shows a ⌘B-hidden sidebar without touching (or saving) `layout.sidebar_hidden`; ⌘B in the mode hides it again with no layout change (`ToggleSidebar` arm in `workspace/commands.rs`, 3 lines); ⌘. in the mode with the sidebar hidden shows it instead of leaving; leaving hides it again. Tests: core `entering_shows_a_hidden_sidebar_for_the_mode_only`, gpui `cmd_period_unhides_a_sidebar_hidden_in_the_mode`.
4. **Scroll**: `ScrollHandle` on the rows (`track_scroll`); the shell calls `scroll_to_item` when the highlight changes (once, so a wheel scroll is kept). Test `highlight_scrolls_into_view` (12 blocked tabs, 420 pt window; red without the call).
5. `set_features` leaves the mode when `activity` is off (`workspace/core.rs`, 3 lines); `toggle_needs_the_feature` checks it does not come back when the flag returns.
6. Tests: Esc test waits on non-empty writes; contrast test asserts the exact 12 names; new `esc_reaches_the_terminal_after_a_terminal_click` (writes `\x1b`, mode stays).
7. `sidebar::line_height(size)` shared by the sidebar and the Activity lines.

Gate: fmt (both workspaces) ok; gpui clippy `--all-targets -D warnings` clean; main clippy (`--workspace --all-targets`, Windows) clean; core lib 770 passed; gpui `tests/activity.rs` 11 passed; full gpui suite 24 targets, 378 passed, 0 failed (a first run was cut short by the pruned target; rerun clean); egui `-p twenty2nd` 423 passed.

Merge note: G1's `status_mark(kind, theme, phase, progress)` → pass `None` in `activity_view::row` at merge. gpui-port has moved on since 7213972 (TermEngine commits); not merged here.
Commit: `bf1c8e9` on top of merge `e218fcb`.

## Merge after G1/G8/G6/G3/N3/G2

Merged gpui-port (`df5dc6d`): kept `list` beside G1's `blocked` / `still` in sidebar.rs and the Activity rows in the shell's render tuple; `status_mark(..., None)` in the Activity rows. GPUI Gate: fmt ok, clippy clean, 27 targets / 422 passed / 0 failed; core lib 772 passed.

## Follow-up after merge (76fe074)

Commit `7f54ae8`: the Activity sidebar gets G1's `side_still` (Running count stands still for the watched pane) and the watched session's row uses `still_mark`; `activity_scrolled` resets when the mode turns off; the list takes the keys on `on_click` (a row click stops propagation), so a row click costs one frame. Test `watched_running_row_requests_no_spinner_frames` (≤ 1 render in 2 s; an unwatched Running row spins; red with the row always animated). GPUI Gate: fmt ok, clippy clean, 27 targets / 423 passed / 0 failed.
