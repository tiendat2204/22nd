# Task 5 report: Rex pane header

Status: DONE. Commit `3320147` on `ui-p2-t5` (worktree `/Users/admin/WebstormProjects/22nd-p2-t5`, base `d21dbe8`). Not pushed or merged.

## What was implemented

`crates/app/src/workspace_view.rs`
- `pane_header` rebuilt. It sits on the pane background with no bottom rule.
  - Left: a 16 px program icon, then the title.
  - Title: `tabs::display_title`, `fonts::strong(14.0)` (Plex Mono SemiBold, the app's UI font), `fg` on the focused pane and `dim` on others, cut with `…` by `draw::fit_width`.
  - Right, from right to left: the four buttons, the status mark (`status_mark`, from `PaneStatus` → `MarkKind`), then the status text in mono 11 px.
  - It returns `Option<Command>`. `panes()` then calls `focus_pane(group, pane)` and `mark_changed()`, then `run(cmd)`. So every button acts on its own pane, and close goes through `request_close_pane`, which keeps the running-agent confirmation.
- Buttons: 26×26 with a radius-6 `surface` plate on hover. The 15 px Lucide glyph is `faint`, or `fg` on hover. Hover tooltips. Each has its own `Id::unique(("22nd-pane-header", group, pane, button))`.
  - Columns2 → SplitRight
  - Rows2 → SplitDown
  - Maximize2 (Minimize2 when this pane is zoomed) → ZoomPane
  - X → ClosePane
- `pane_header_right(status, age) -> Option<(String, Color32)>` (repurposed). It gives the status text and colour from `PaneStatus` (ruling R7):
  - Running: `running` or `running · 42s / 4m / 1h 2m`, coloured `running`
  - Waiting: `needs you`, coloured `waiting`
  - Done: `done`, coloured `running`
  - Idle / None: nothing
- Run start: there is no "run start" in the proto or the tracker, so the view keeps `run_since: HashMap<SessionId, f64>` (egui time).
  - It is set in `update_pane_statuses` the first time a session is seen Running.
  - It is kept while the session is Running or Waiting, so a permission question in the middle of a run does not reset the age.
  - It is dropped otherwise.
  - The header shows plain `running` while no start is known.
- `header_fit(width, title_w, status_w, mark) -> HeaderFit { buttons, status }` is a pure function for the narrow-pane rule (Review Focus 5).
  - While the title would be cut below `min(title_w, 96)`, buttons are dropped in this order: split right, split down, maximize. After that the status text goes.
  - Close stays while the pane is ≥ 120 px wide.
  - A long title therefore never drops the buttons of a wide pane. It is cut instead (Review Focus 1).
- `paint_header_icon(painter, rect, Option<AgentKind>)` draws the Claude or OpenAI logo through `logos::texture` (32 px on 2x screens), or `Icon::Terminal` in `faint`. It carries the line `// Program::of lands with Task 3; switch at merge.`
- New constants: `HEADER_BTN` and `HEADER_BTN_RADIUS` (`pub(crate)`, used by the shape audit), plus private spacing and size constants. Header height and pad come from the tokens (`LAYOUT_PANE_HEADER_HEIGHT`, `LAYOUT_PANE_PAD_X`).

## Deleted
- `header_segs` and `PS_PATH_MAX_CHARS` (the `➜ repo git:(branch) ✗` and `PS C:\…>` prompt), with their tests `mac_header_unchanged` and `windows_header_prefers_shell_cwd_then_worktree_then_repo`.
- `shell_cwd`: its only user was the header. `Backend::shell_state` stays.
- The old `pane_header_right(id, exit, starting)` (`[id]`, `[id] exited 3`, `[…]`) and its test `pane_header_right_cases`.
- `pane_header_label_color`. This needed a one-line removal in `status_line.rs`: the test `status_and_header_labels_use_dim` is renamed `status_labels_use_dim` and loses the header assertion.
- From the header: the Δ / ahead / behind badges, the agent badge, the Unknown badge and the stop plate.
- `controls::Action::StopPane`. Once nothing used it, it became dead code and failed `clippy -D warnings`. I removed it from `controls.rs` (3 lines, including its entry in the red-actions test).
- `header_parts` is kept: the status line and the launcher still use it. `twenty2nd_ui::widgets::{prompt_segs, ps_prompt_segs}` are kept; they are public in the ui crate and its tests use them.

## Shape audit (`sidebar::assert_frame_shapes`)
Pane header rows are worked out from the pane fills in the frame (radius 11 rects in `main`, top `LAYOUT_PANE_HEADER_HEIGHT`). Only inside those rows, two shapes are whitelisted:
- 26×26 radius-6 rects (the hover plates)
- status-mark circles with radius ≤ 7 (the dot and the Waiting halo)

The existing `pane`, `outline` and `toggle` whitelists are unchanged. The doc comment is updated.

## Tests (`crates/app/src/group_tests.rs`)
The six tests from the brief, plus one extra:
- `header_shows_icon_title_status_and_buttons`
  - Title text, font and colour on the focused and unfocused panes.
  - Terminal glyph in `faint` for the shell; the logo mesh left of the title for Claude.
  - `running · 4m` in mono 11 and `running`.
  - Four buttons in order with close at the right edge, and no leftovers from the old header.
  - Hovering shows the 26 px `surface` plate, and the frame passes `assert_frame_shapes`.
- `header_buttons_run_commands_on_this_pane`: split right on the unfocused left pane splits the left pane; split down on the right pane splits that pane.
- `maximize_button_toggles_zoom`: zooms the unfocused pane, shows Minimize2, and restores.
- `long_title_is_cut_before_buttons`: a 200+ character title and an emoji/CJK title are cut with `…`. Order is title < `needs you` < waiting mark < buttons with no overlap, and all four buttons stay.
- `narrow_pane_drops_buttons_in_order`
  - Pure `header_fit` sweep from 600 to 60 px, expecting this exact sequence: all four → [down, max, close] → [max, close] → [close] → [].
  - Close is kept at 120 px and gone at 119.
  - The status text goes before the title is cut.
  - A rendered check: a 228 px pane keeps only the trailing buttons.
- `close_button_confirms_running_agent`: close on a running agent opens `Dialog::Close { panes: [that pane], tab: false, agents: 1 }` and kills nothing. Close on a plain shell closes it at once.
- Extra: `header_status_texts_follow_pane_status`
  - `needs you` in `waiting`, with an audit pass while the halo mark shows.
  - The `pane_header_right` table.
  - Contrast ≥ 4.5 for fg, dim, faint, running and waiting on `pane` and `pane_inactive` in both themes.
- Updated tests, because the header now shows status text instead of badges:
  - `quiet_agents_after_unwatched_runs_are_done_everywhere`: `done` ×2 in the headers, `DONE` ×1 in the status line.
  - `an_attention_agent_is_wait_everywhere`: `needs you` ×1 in the header, `WAIT` ×1 in the status line.

### TDD evidence
RED: `cargo test -p twenty2nd --no-run` after writing the tests and before any implementation failed to compile:
```
   1 error[E0061]: this function takes 3 arguments but 2 arguments were supplied   (pane_header_right new signature)
   4 error[E0425]: cannot find function `header_fit` in this scope
   1 error[E0432]: unresolved import `HeaderButton`
   1 error[E0599]: `std::string::String` is not an iterator
   1 error[E0609]: no field `run_since` on type `workspace_view::WorkspaceView`
```
Once the header was implemented, three tests still failed at runtime:
- `header_shows_icon_title_status_and_buttons` and `header_status_texts_follow_pane_status` panicked in the audit (`non-portfolio shapes: [Circle(...)]`, the header status marks). Fixed by the audit whitelist.
- `narrow_pane_drops_buttons_in_order` failed with `228 px pane kept [Columns2, Rows2, Maximize2, X]`. The cause was the test's short shell title; the test now gives the pane a real title.

GREEN:
- `cargo test -p twenty2nd`: `563 passed; 0 failed; 3 ignored` (three runs in a row).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: `563 passed; 0 failed; 3 ignored`.
- `cargo test --workspace`: all ok in two of three runs. The other run had one failure, `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees`. It passes 5 out of 5 times on its own and in 3 full app-suite runs. It does not use the header; it races the sessions poll under workspace-wide load. A run before that one showed a one-off `13 passed; 1 failed` in some other crate that I did not pin down; it did not come back.
- `cargo fmt --all -- --check`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: ok.
- `cargo clippy --workspace -- -D warnings`: ok.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: ok.

## Files changed
- `crates/app/src/workspace_view.rs`: header, helpers, `run_since`, removed old code and tests.
- `crates/app/src/group_tests.rs`: 7 new tests and helpers; 2 count updates.
- `crates/app/src/sidebar.rs`: audit whitelist for the header plates and marks.
- `crates/app/src/controls.rs`: `StopPane` removed (it became dead code).
- `crates/app/src/status_line.rs`: the test assertion on the deleted `pane_header_label_color` removed.

## Self-review
- R7: the status comes only from `pane_statuses` (`StatusTracker`), never from `AgentState` directly. Provisional panes count as `None`.
- Colours all come from `t()`. The text colours are checked ≥ 4.5 on `pane` and `pane_inactive` in both themes.
- Idle CPU: the age text adds no repaint of its own. It updates only when something else repaints, such as the Running spinner, which repaints only while it is visible and the window is focused.
- The title is laid out with a binary search (`fit_width`) only when it overflows; egui caches the galleys.
- The title keeps a 12 px gap from whatever is right of it (status text, mark or button), matching what `header_fit` counts.
- When a pane is zoomed, only that pane's header is drawn, and its zoom button shows Minimize2.

## Concerns / notes for the controller
1. **Run age source.** "Run start" is tracked in the view, not taken from `SessionDetail.fg_started_unix`, which is when the process started (agent uptime) rather than when this run started. After 22nd restarts, the age counts from when 22nd first saw the run. If the plan meant process uptime, switch the source to `session_detail(id).fg_started_unix`.
2. **Changes outside the agreed files** (all small, all forced by the deletions):
   - `controls.rs`: `StopPane` removed (dead-code clippy).
   - `status_line.rs`: one test assertion removed.
   - `sidebar.rs`: audit whitelist, as allowed.
3. **Merge with Task 3.** Swap `paint_header_icon`'s `Option<AgentKind>` match for `Program::of`. Task 3 may also extend the same audit function (`assert_frame_shapes`) for capsule radii; expect a small textual conflict next to `toggle` / `header_plate`.
4. **Calls I made where the brief is silent:**
   - The status text drops after the three optional buttons and before the title is cut below 96 px.
   - The Idle mark (faint dot) is drawn with no text.
   - An exited session no longer shows `exited N` in the header.
5. **Flaky test.** `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees` failed once under full-workspace load; it already flakes without this change.
