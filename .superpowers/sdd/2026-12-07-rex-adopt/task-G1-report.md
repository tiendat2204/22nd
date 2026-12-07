# Task G1 report: status surfaces on tabs, pane headers and the sidebar

Worktree `/Users/admin/WebstormProjects/22nd-rx-g1`, branch `rx-g1`, base a86a29d. Commit: `afb9336` (`app-gpui: program status on tabs and headers`). Only `crates/app-gpui` changed; no core, egui or shared-crate edits.

## What was done

- **`kit/status_mark.rs`**
  - New signature `status_mark(kind, theme, phase, progress: Option<u8>)`, plus `still_mark(kind, theme, progress)`, which never calls `spinner::painted` and so never asks for frames.
  - New pure `shapes(kind, theme, progress) -> Vec<Shape>` (`Arc | Dot | Ring | Pie`). It drives the painting, and the tests read it.
  - Running with `Some(progress)` is a static pie, 11 pt (`PIE_SIZE` = spinner size): a `running` track at 0.25 alpha with a `running` wedge from 12 o'clock clockwise. 0 % draws only the track, ≥100 % a full disc. Without progress it is today's spinner.
  - `MarkKind::Error` is a 3 pt dot in `theme.error` inside a 1.5 pt `error` ring (radius 5.25, so the outer edge is 6 pt, inside the 14 pt box).
  - Circles are paths or the existing "radius: pill" dot, so there is no new radius.
- **`tab_status.rs`**
  - `TabStatus { msg, progress, still }` and `tab_status(core, tab, status, watched)`.
    - `msg`: the first Waiting session (the tab's focused one first) whose `attention().msg` is non-empty.
    - `progress`: from a Running session's attention.
    - `still`: the tab holds `focused_session_now()`.
  - `pane_extras(core, session, focused)`: the header's msg (only when unfocused) and progress.
  - `blocked_messages(core)`: worktree → its blocked msgs in tab order.
  - `tooltip_text(msgs)`: one message per line, each cut to 100 chars.
  - `contrast_pairs`: the blocked message on `card`, on `surface`, hovered `fg` on `surface`, and `dim` on `pane_inactive`. It also holds A0's three Error pairs (header "error" on `pane` and `pane_inactive`, `ink_on(error)` on `error`), moved here from `palette.rs` so they are not listed twice.
- **`shell/tab_bar.rs`**
  - `plan_bar` takes `status: &[TabStatus]` after `tabs`; a missing entry means none.
  - `TabCell` gains `label` (the tab's own title, which a drag carries), `blocked`, `progress` and `still`.
  - While blocked, the title is the msg (natural width and `fit_width` ellipsis use it), drawn in `dim` on both the active and inactive capsule, and `fg` on hover. The tooltip is the msg, cut by `tooltip_text`.
  - The mark is `still_mark` when `still`.
- **`shell/header.rs`**
  - An unfocused pane that is Waiting with a msg shows the msg in place of "needs you", in `dim`. It is cut to min(260 pt, 40 % of the header) so `header_fit` does not drop buttons for it.
  - `HeaderPlan` gains `progress` (pie) and `still` (= focused).
- **`shell/groups.rs`** (the only `plan_bar` caller; not in the brief's file list): builds the `TabStatus` per tab inside the existing layout `with_mut` step.
- **`sidebar.rs`**: `Sidebar::blocked(map)` builder. A worktree row with blocked messages gets a tooltip listing them. Other `status_mark` calls pass `None`.
- **`shell/mod.rs`**: two lines. The map is computed in the existing layout `with_mut` and passed to the worktree sidebar (not to G7's activity body).
- **`tests/kit.rs`**: call updated to the 4-argument signature.

SharedCore rule: every core read happens inside the existing `with_mut` layout step (`groups::plan`, `plan_header`, `blocked_messages`). Views get plain data.

## Tests

- New `tests/tab_status.rs` (Harness, fake backend `set_report`, then `core.tick`):
  - `blocked_tab_shows_message_as_title`: inactive, active, long (ellipsis) and msg-less blocked cases; the drag label is unchanged.
  - `message_cleared_when_state_changes`
  - `sidebar_tooltip_lists_blocked_messages`
  - `error_mark_uses_error_colour`
  - `progress_draws_pie_not_spinner`: shapes, `wants_frame` None, no renders over 1 s; the spinner returns without progress.
  - `focused_tab_requests_no_spinner_frames`: root `render_count` and shell renders flat for 2 s; the control is an unfocused working tab, whose renders grow.
- `tests/header.rs`: `unfocused_header_reads_blocked_message`.
- Unit tests:
  - `tab_status::tests::{tab_status_pairs_meet_4_5, tooltip_cuts_long_lines}`
  - `status_mark::tests::{error_is_a_dot_in_a_ring_inside_the_box, pie_starts_at_twelve_and_goes_clockwise}`
- Red check (done after a first green build, because the tests compiled only against the new API): with `tab_status()` returning the default and the header's `still` forced false, 4 of the 6 tab_status tests and the header test fail. With only `still` disabled, the frame assertion of `focused_tab_requests_no_spinner_frames` fails, so it measures something.
- GPUI Gate:
  - `cargo fmt --check`: ok.
  - `cargo clippy --all-targets -D warnings`: clean.
  - `cargo test --no-fail-fast`: 25 targets, 0 failed (lib 108, plus every integration target, including tab_status 6 and header 6).
    - The first full run lost 7 test binaries mid-run ("No such file or directory"): a parallel worktree rebuilt the shared gpui target. Those 7 targets were rerun on their own.
    - In that rerun, `focused_tab_requests_no_spinner_frames` saw 12 renders vs 11 (one unrelated redraw in 2 s, not spinner frames, which would be about 40). The test now allows ≤ 2 incidental renders in the quiet window and asks for ≥ 5 in the spinning control, and it still asserts `wants_frame() == None`. It then passed 3 times in a row.
- Main Gate: not run, because no main-workspace crate changed.

## Deviations

1. **`shell/groups.rs` and `shell/mod.rs` edited** (outside the brief's file list): `plan_bar`'s only caller and the sidebar mount. The edits are minimal.
2. **The focused pane's header mark is still too**, not only its tab's. Otherwise the 2 s flat `render_count` cannot hold (the header of the watched pane would spin).
3. **"dim weight swap to fg"** read as: the blocked msg is drawn in `dim` (the subtitle colour, decision 11), including on the active tab, and swaps to `fg` under the pointer.
4. **The pie replaces only the Running spinner.** A Blocked program's progress keeps the Waiting dot.
5. **A0's Error pairs moved** from `palette.rs` into `tab_status::contrast_pairs`, as the brief asks, rather than duplicated.

## Concerns

- **G8 merge:** `plan_bar` has a new `status: &[TabStatus]` parameter (3rd), and `TabCell` has new fields. G8 must keep them on rebase.
- **The sidebar's Running count and worktree-row spinner still animate** while the only running pane is the watched one. Only tabs and headers go still. Hiding the sidebar was needed in the frame tests.
- **`blocked_messages` runs once per frame** over all sessions (cheap: map lookups and small clones).

## Owner hand checks

- A Claude permission prompt in an inactive tab: its capsule reads the prompt's message in grey, ellipsised, and hovering shows the full text. In a split, the unfocused pane's header reads the message where "needs you" was.
- The worktree row's tooltip lists the blocked messages.
- An Error report shows a red dot with a thin ring. A program with OSC 9;4 progress shows a still pie.
- With the sidebar hidden and only the focused pane working, Activity Monitor shows the app idle (no 20 fps spinner).

## Fix round 1

Step 0: `git merge gpui-port` (no conflicts, `78f4403`). Fix commit: `6ff1d79` (`app-gpui: G1 fix round 1 (program redraw, still sidebar marks)`).

1. **Progress- or message-only reports now redraw** (`shell/pump.rs`). `Seen` has a new `program: Vec<(SessionId, msg, progress)>`, taken from `core.attention` for every session with a status. A report that moves only the progress (40→50 %) or changes the message while still Waiting now makes the pump draw.
   - Test `progress_only_report_redraws`: only `set_report` is called, with no `core_mut` nudge. It waits for the pump to show 50 %, and `shell_renders` rises.
   - Red check: with `program` blanked in `Seen`, the pie never reaches 50 %.
2. **Sidebar marks go still** when every Running session they count is the watched one (controller decision), the same rule as the tabs.
   - `tab_status::side_still(core) -> SideStill { counts, rows }`, computed in the shell's layout `with_mut`. `Sidebar::still(..)` draws `still_mark` for the Running count and for those worktree rows.
   - `focused_tab_requests_no_spinner_frames` now runs with the sidebar shown and stays flat.
   - Red check: with `SideStill` empty, `wants_frame()` is `Some(50ms)`.
   - `progress_draws_pie_not_spinner` keeps the sidebar hidden, on purpose: its pie is on an unwatched tab, so the sidebar's Running count (which has no pie) rightly spins.
3. **Frame-test tolerance.**
   - Cause pinned: the 10 s session refresh (`REFRESH_INTERVAL`) lands a pump turn and one redraw.
   - The tests now drain it first (`drain_refresh`: settle, advance 11 s past the real clock, settle), then measure 2 s.
   - Tolerance is back to ≤ 1 render (a spinner gives about 40). The tab_status binary passed 3 runs in a row.
4. **Measure cut** (`tab_bar.rs`): a capsule title is cut to `MSG_MEASURE_MAX` = 200 chars before it is measured (natural width and `fit_width`). `full` keeps the whole message.
5. **Documented on `TabStatus::still`:** it is true when any leaf of the tab is watched, so a tab whose watched pane is quiet while another leaf runs also stands still.
6. **New tests:**
   - Header progress → pie: the `unfocused_header_reads_blocked_message` extension checks `HeaderPlan.progress == Some(70)`, the mark is Running and the text is "running…".
   - `vertical_bar_shows_blocked_message` (Left bar).
   - The blocked tooltip is cut by `tooltip_text`: new `TabCell::tip()`, now used by the capsule, checked in `blocked_tab_shows_message_as_title` (100 chars).
7. **Owner hand check added:** hovering the trash on a worktree row that has blocked messages shows only "Delete worktree…", not the blocked-messages tooltip. Unchecked in code: gpui's nested tooltips should give the innermost hovered element's, but this is not proven in a test.

Merge note for G8: `plan_bar` takes `status: &[TabStatus]` after `tabs`. `shell/groups.rs` `use` lines: keep both sides.

GPUI Gate (fix round 1):
- fmt: ok. clippy `--all-targets -D warnings`: clean.
- `cargo test --no-fail-fast`: 25 targets, 379 passed, 0 failed.
  - A parallel worktree pruned 15 test binaries mid-run ("No such file or directory"). Those 15 targets were rerun together: 187 passed. The first pass covered the other 10: 192 passed.
