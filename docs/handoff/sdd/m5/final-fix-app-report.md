# M5 final fix wave: app crate

Branch `fix/final-m5-app` (from `m4`, worktree `/Users/admin/WebstormProjects/22nd-m5-launcher`). Only `crates/app` was touched.
Tests are in `crates/app/src/fix_tests.rs` (view-level) plus unit tests next to each module.

| # | Item | Commit | How |
|---|------|--------|-----|
| 1 | Close band target | `8ca797c` | `Dialog::Close { sessions, tab, epoch, agents }` holds the sessions captured when the band opens. At confirm it drops sessions no longer in the layout, does nothing if the epoch differs, and re-asks when more agents are now running. Tests cover tabs shifting, a vanished target, the pane target after the focus moved, a new agent appearing, and a foreign epoch. |
| 2 | Option and the physical key | `a8b42f` | `take_commands` uses `physical_key.unwrap_or(key)` while Option is held. Without Option the logical key rules, so other layouts keep their letters. The test uses a different logical key (`Key::Z`, there is no `Key::Unknown` in egui 0.38) with a physical `T` or `C`. |
| 3 | Key repeat | same | `OpenLauncher`, `NewClaudeTab` and `NewCodexTab` ignore `repeat` like the close keys. Tested through `take_commands` with a press followed by repeats. |
| 4 | Quoted account id | same, then `36cc335` | The launch line is `TWENTY2ND_<TOOL>_ACCOUNT='<id>' <tool>`, after `AccountId::parse` at the call site. |
| 5 | Launcher toggle | same | ⌘T and ⌘K close an open launcher. A `+` click on the same group closes it, and on another group moves it there (`launcher_group`). |
| 6 | Find bar and focus | `8e2d6d0` | `FindBar::track_focus` restores the field when the pane gets the keyboard back, also after it was not drawn at all (a pass gap). `show()` takes `focused` and surrenders egui focus when the pane is not focused. A press on the bar of an unfocused pane sets `Outcome.pressed`; `TerminalView::bar_pressed()` makes the workspace focus that pane. Tests cover egui focus released, no key reaching the field or the PTY, restore, and the workspace-level click. |
| 7 | Find after output or reconnect | same | While scrolled back, a rise of `display_offset` with no user input in the last frames counts as output. The hits rebase by the rows added (`line` and `end_line` shift up, `history` grows) and a re-search is scheduled. A `Lost` search keeps the old hits (cleared for a fresh query), shows `…` instead of "0 results" and retries after 1 s, at most 5 times in a row. |
| 8 | Narrow group bar | `51f8404` | `tabs::tools_mode` picks Full (icons and hints), Compact (icons only) or Overflow (a `…` menu), and the pick always fits next to a minimum tab. New `Action::GroupMenu` (Ellipsis icon). A 250 px render test clicks `…`, then each of Close group, Split group right and Split group down. |
| 9 | CHANGES stepping | `4093e33` | One shared `changes_jobs` worker (`Jobs` is now `Clone`). The view retargets only after the selection has rested 200 ms. A dropped `DiffView` flags `alive = false`, so its queued git jobs skip themselves. Test: five steps open no view; one retarget after the rest. |
| 10 | Epoch change | `0f054f9` | `on_new_epoch` resets `agent_accounts`, so a reused id cannot inherit an old launch record. |
| 11 | Accounts bands | `4c929c1` | `AgentAccounts::counts()` feeds `AccountsPanel::set_agent_counts` every frame. The Remove band adds the line "N running agents were launched with this account and will lose it." Log out from the Accounts screen opens a confirm band only when N > 0, and otherwise signs out at once as before. |
| 12 | Enter and typing in one frame | `d1cac50` | Enter is consumed after the field applies the frame's text and the rows are re-ranked. Test: with "close pane" typed, `z` plus Enter together run nothing. |
| 13 | Explicit account override | `36cc335` | `launch_agent` resolves one `Selection` (the explicit one, else the picker's) and uses it for both the typed line and the record. When accounts have not loaded it types the plain tool and records Unknown. Test: a picker change after launch changes neither the typed bytes nor the record. |

## Things to know
- **Test harness:** egui reads a second press of a key that was never released as a repeat. `Harness::cmd` and `press` now send the release too. That changed no existing assertion, but it shows why repeat-ignoring matters.
- **Item 7 limit:** the backend exposes no content revision (that is in the term and client crates, which another agent owns), so output while scrolled back is inferred from the scrollback offset rising without input. At the 5000-line scrollback cap the offset no longer grows, so output is not detected there. That is the same limit as review item 6; the fix is the monotonic history count in the term crate, after which `track_output` should use it.
- A re-search under a lost answer retries every second, at most 5 times, then waits for the next query or screen change.

## Checks
- `cargo fmt` is clean and `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- `cargo test -p twenty2nd`: 395 passed (three runs).
- `cargo test --workspace` completed with no failures. The last clippy-only commit (`style(app)`) was not followed by another full run.

## Round 2

Branch `fix/final-m5-app2` (from `m4`). Items 3 and 6 were reassigned to another agent mid-round. I had started both: 6 was committed locally and 3 was uncommitted. Both were reverted (`git reset --hard` to the item 5 commit; no trace remains), so this branch holds items 1, 2, 4 and 5 only.

| # | Item | How |
|---|------|-----|
| 1 | Narrow group bars | `tools_mode` now reserves the `…` plate whenever it plus the new-tab plate fit the bar. The tab strip gets what remains and scrolls. `Plan::new` no longer drops the plates for lack of a minimum tab. Test at 120, 190 and 250 pt: click `…`, then Close group and both splits reach their actions. |
| 2 | Close confirm | `Dialog::Close` now holds `panes: Vec<PaneId>` plus the epoch, not session ids. At confirm each pane is resolved to its current session in any worktree (so a starting placeholder that became a real session counts), and all of them are closed. A pane that is gone gives nothing; the epoch check and the agent recount are unchanged. Test: an agent pane is split and the new shell is slow; Close Tab opens while the new pane shows "starting…"; the shell appears; Enter stops both and the tab is gone. |
| 4 | env prefix | The launcher types `/usr/bin/env TWENTY2ND_<TOOL>_ACCOUNT='<id|system>' <tool>`. `env` runs the tool through the inherited `PATH`, so the shims dir still comes first, and the assignment is an argument, so csh-family and fish shells work. Tests updated. The login-tab line from `AccountsHome::login_command` (accounts crate) is unchanged. |
| 5 | Unknown accounts | `AgentAccounts::unknown_counts()` counts running agents per tool whose launch account is `Unknown` (adopted after a restart). The Remove and Log out bands add "N running Claude agents may use this account" (Codex likewise), and Log out requires the band when known plus unknown is above 0. Agents of the other tool do not count. Tests cover the session record, the view bands and the panel's Log out decision. |

Checks: fmt and workspace clippy `-D warnings` clean on this branch. The `cargo test --workspace` runs (two) were started in the background at the end; see the reply for the result.

## Round 2b

Commit 4df6ff6 on fix/final-m5-app3 (worktree 22nd-fixapp3).

1. Find bar at the scrollback cap (crates/app/src/find_bar.rs)
   - New `Backend::scrolled_rows(id) -> Option<u32>` (default `None`; wire protocol untouched), `Session::scrolled_rows()` exposing the counter from 99a8fda, and `InProcessBackend` returns it.
   - `track_output` now treats a rise of that counter as output (also at the cap where `display_offset` stops growing): matches are rebased by the rows added, `history` follows, and the next debounced search refreshes them, which drops evicted matches.
   - Daemon mirror (no counter): the old offset-growth rebase stays, plus a hash of the shown cells while scrolled back; a change with no user input bumps `output_rev` and triggers the debounced re-search. The `history` of each result rebases the selection as before.
   - Test `highlights_stay_on_their_text_at_the_scrollback_cap` (real InProcessBackend, `cat` session, 5400 rows, scrolled back, unique row, output until the offset caps, then until eviction): highlight stays on the same text, then counter becomes "0 results". Verified it fails (stale "1/1") with the counter and cell-hash paths disabled.
2. Git env isolation (crates/app/src/test_env.rs, cfg(test) mod in main.rs)
   - `isolate_git()` via `Once`: HOME to `target/22nd-app-test-home` unless HOME is already under target/, the temp dir or /tmp (kept as is), `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`, `XDG_CONFIG_HOME` removed.
   - Called from: diff_view test `git()`, `repo()`, `Harness::with`; workspace_view `Harness::unstarted` (one line, covers every Harness constructor); wiring test `temp_paths`. No app test sets HOME itself; accounts tests pass fake homes by value, so they are unaffected.
   - Test: `git config --global --list` returns empty output under isolation.
3. Verification: `cargo fmt --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test -p twenty2nd` twice: 397 passed, 0 failed, 2 ignored, both runs (CARGO_INCREMENTAL=0).

## Round 3

Branch `fix/final-m5-app4` (from `m4`). `find_bar.rs` and `test_env` were not touched.

| # | Item | How |
|---|------|-----|
| 1 | Very narrow bars | When `+` and `…` together would leave less than one minimum tab width (a bar under about 198 pt), `+` moves into the `…` menu as "New tab or launcher (⌘T)", and the bar shows `…` plus as much of the active tab as fits. `tabs_tests` now checks 60, 86, 120, 190 and 250 pt: the active tab keeps clickable width, and every menu entry (including New tab below 198 pt) returns its action. Divider drags now stop at 140 pt per group (`MIN_GROUP_W`, and `MIN_GROUP.y` for stacked groups) through `min_extent_ratio`; before, only the 0.1 ratio floor applied. `group_dividers_resize_and_stay_clamped` now asserts the left group is about 140 pt, not a ratio of 0.1. |
| 2 | Shim by absolute path | Launches with an explicit account type `/usr/bin/env TWENTY2ND_<TOOL>_ACCOUNT='<id>' '<abs shim>'`, with the path from `AccountsHome::layout().shim(tool)`. If the shim file is missing, accounts are not ready, or the path has a quote or newline, `launch_agent` shows a message and opens no tab, spawns no shell, types nothing and records nothing. Tests cover both the line and the missing shim. |
| 3 | Adoption keeps the tool | `AgentAccounts::adopt` takes `(session, Option<Tool>)` and `WorkspaceView::new` passes the tool from the first session snapshot. A view created with agents already running counts them in `unknown_counts()` and in `agents_at_risk` before any poll. Tests cover `AgentAccounts` and the view (an unstarted harness, no frame run). |

Checks: fmt clean, workspace clippy `-D warnings` clean, `cargo test -p twenty2nd`: 403 passed (two runs).
