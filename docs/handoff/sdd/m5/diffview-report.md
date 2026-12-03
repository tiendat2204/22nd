# M5 CHANGES view (branch m5-diffview, worktree 22nd-m5-diffview, commit 81ff233)

## What
New `crates/app/src/diff_view.rs`: `DiffView` (file list + unified diff), `DiffSource` trait (`GitSource` = twenty2nd_git::diff), `DiffDoc` (rows flattened on the worker thread).
- Own `Jobs` worker per view (`Jobs::sibling()`, new in jobs.rs); dropped with the view, so the worker, list and diff rows are freed on close. Each file switch drops the previous diff.
- Layout: header (back button, Doto CHANGES, summary, branch), list left (status plate A/M/D/R/?, dim dir + bright filename, +N/-N, `bin`), diff right (old/new gutters, +/- marker, tinted rows, hunk headers, terminal font). Both lists use `show_rows`. Notices: binary file, truncated, no textual changes. Empty: "No changes" on the hatch.
- Keys: Esc / back button close; Up/Down files; j/k scroll 3 rows; r reload (keeps selected file). Only while no dialog is open.
- No continuous repaint (test asserts the repaint delay after settling).
- Backend has no staged flag in `changed_files`, so one list. The diff of a file = staged hunks followed by unstaged hunks (two `file_diff` calls in the job).

## Hooks (minimal)
- workspace_view.rs: field `changes`, `open_changes`/`changes_ui`, `ui()` replaces tab_bar+panes (rect from tabbar.min to panes.max) when open, `Command::ToggleChanges`, `SidebarAction::OpenChanges`, status line click. The view follows the selected worktree (retargets on change). Sessions untouched (test compares backend calls).
- shortcuts.rs: Cmd+Shift+C toggles (Cmd+F/G/Shift+G are find; C was free).
- sidebar.rs: `SidebarAction::OpenChanges`; click on the Δ badge (dirty > 0).
- status_line.rs: `status_line()` now returns bool (diff fact clicked); the DIFF segment is drawn in a `scope` with a click interact.
- jobs.rs: `Jobs::sibling()`. main.rs: `mod diff_view`. visual_check.rs: CHANGES state added to the whole-app shape/hairline/no-egui-default audit at 1x/1.5x/2x.

## Known limits
- Sidebar Δ click does not work on deletable worktrees while hovered: the Δ cell turns into the delete (trash) plate there. Main worktrees work; for others use Cmd+Shift+C or the status line fact.
- Staged and unstaged hunks of one file are concatenated; unstaged line numbers are relative to the index.
- Lines are cut at 1000 chars for display; tabs shown as 4 spaces.
- Screenshot: not produced. visual_check is a shape audit on headless `run_ui`, no pixel renderer exists in the repo; no diff-screens/ dir created.

## Tests (all in temp dirs)
diff_view: statuses/paths/counts in list, selecting a file loads its diff via job, binary notice, truncated notice (25k-line file, <200 texts on screen), Esc closes, No changes, j/k/r, gated source proves list and diff jobs never run inline, no repaint request when settled, row numbering. workspace_view: Cmd+Shift+C opens/Esc closes without touching sessions, toggles, follows selection. shortcuts test.
fmt clean; clippy --workspace --all-targets -D warnings clean; `cargo test -p twenty2nd -p twenty2nd-git` 232 + git crate tests pass.

## Fix round 1
Merged m4 first (conflicts in shortcuts.rs and workspace_view.rs: kept both sides).
1. sidebar: Δ keeps its cell and always opens CHANGES; the trash plate now takes the AGENT cell (far right) under the pointer. Test clicks both (`delta_and_trash_have_separate_hit_areas`). This also removes the earlier known limit.
2. diff_view: `item_spacing.y = 0` on the list and diff scroll areas, so rows are contiguous and the offsets used by step()/j/k are the true pitch. Test: ArrowDown to the last of 200 files keeps it in view (offset = 200 rows - viewport), and back up.
3. A click on a file requests a repaint; diff_pane shows "Loading diff…" unless doc path == selected path.
4. A new selection now spawns its diff at once (previously a pending old load blocked it) and drops the old handle; queued stale jobs skip git via an atomic ticket. Test: f000 blocked in git, select f002 twice quickly: git is called for f000 and f002 only, f002 shown.
5. j/k/r ignored when `ctx.egui_wants_keyboard_input()` (no test: the view has no text field of its own).
6. `open_changes` is a no-op when CHANGES is already open for the selected worktree.
Checks: fmt, clippy workspace -D warnings clean; 263 app tests + git tests pass.
