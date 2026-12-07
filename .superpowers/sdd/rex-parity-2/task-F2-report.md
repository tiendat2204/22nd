# Task F2: Tabs in the sidebar (Rex B2, survey item 12)

Branch `rx-f2` (worktree `D:/bai tap/22nd-rx-f2`). Base: gpui-port 978b175 (E1, E3–E7 and F4
merged). Not rebased.

## Design

**What I built (the MVP in `f-batch.md` F2).**
- In the gpui sidebar, the selected worktree's row is followed by one row per tab, group by
  group.
- Each tab row shows:
  - the program glyph (bot or terminal, from `tabs::tab_icon`), placed under the branch text;
  - the capsule's title (`TabInfo::title`, which is E1's `pane_title`, so it uses the
    program title while that is live);
  - the capsule's status mark, in the worktree marks' column.
- The mark comes from a new core function, `tabs::capsule_mark(status, status_on_tabs)`. The
  capsule now calls it too, so the two cannot disagree. The pie (progress) and the still frame
  (watched pane) come from the existing `tab_status::tab_status`, through the new
  `tab_status::side_tabs`.
- The focused group's active tab has the selected fill. Other tab rows get the hover fill.
- Clicking a tab row sends `SidebarAction::SelectTab { worktree, pane }`. Core selects the
  worktree, closes CHANGES and focuses the tab (`focus_tab`), the same way the launcher's tab
  rows do.
- Other worktrees stay collapsed. A selected worktree inside a collapsed repo shows no tab
  rows.
- Long titles are cut before the mark with `fit_width`. A cut title gets a tooltip with the
  full title. A blocked program's message is the tooltip instead, as on the capsule.
- Tab rows are `ROW_H` (30 pt) tall, on the existing row grid (`TAB_H = ROW_H`). Their fill
  is indented by `TAB_INDENT = GLYPH + GAP` (21 pt), so the glyph sits exactly under the
  branch text.
- Setting `sidebar_tabs`:
  - default on;
  - not written while on, so the settings-v1 fixture is unchanged;
  - added to `Prefs` and listed in `diagnostics.rs`.
- The palette toggle is a command, `Command::ToggleSidebarTabs` ("Show or hide tabs in
  sidebar"):
  - GPUI_ONLY and palette-only, with no chord and no hint;
  - appended after `CopyDebugInfo` in the enum, `GPUI_ONLY`, `PALETTE`, `PALETTE_ONLY`, the
    keybindings `IDS` (`toggle_sidebar_tabs`) and its golden list, and the gpui keymap action
    table;
  - added to the flows.rs `matches!`.
- New flag `Features::sidebar_tabs`. It gates both the model rows and the command. egui runs
  with `Features::NONE`, so it never gets tab rows.

**Why a command, not a `BoolKey` palette toggle.** A `BoolKey` needs a Settings window row
(`setting_names_are_the_settings_windows`). The MVP asks only for a palette toggle, and the
controller's merge order puts F2 among the Command/PALETTE appends. So `sidebar_tabs` is in
`LEFT_OUT` of `settings_fields_are_covered`, with a comment saying the command toggles it.

**Left for later.**
- A Settings window row (Interface page) for the setting.
- Tab rows for worktrees that are not selected (Rex's full tree).
- A close button on hover, a right-click menu, drag to reorder, unread dots per tab.
- Keyboard navigation inside the tab rows.
- Showing each group's active tab when there are several groups. Today only the focused
  group's active tab is highlighted.

**egui.** egui looks and behaves the same as before. It needed two compile-only touches:
- `crates/app/src/sidebar.rs` has an arm `ListRow::Tab(_) => {}`. egui's model never has tabs,
  so the arm never runs.
- `tabs: Vec::new()` was added to that file's test `demo_model`.

`list_layout` with empty `tabs` gives exactly today's rows. A core test pins this.

### Sketch (sidebar, the `feat` worktree selected, its two tabs below it)

```
 Worktrees                               (R)
 1 repo . 3 trees . ~/code
 BRANCH                                   D
 [#] 22nd                              rust
     Y main                         D0   o
   ( Y feat                         D3   * )   <- selected worktree (selection fill)
          ( [bot] fix the login bug      * )   <- active tab: selected fill, capsule mark
            [>_]  zsh                          <- tab, no mark (shell / idle)
            [bot] codex: review the pa... @    <- cut before the mark; @ = pie / spinner
     Y docs                         D0
 [+] Add repo                            ^O
 ------------------------------------------
  @ Running                               1
  * Waiting                               1
  o Done                                  0
 ------------------------------------------
 [gear] [?]               claude system
```

## Commits

- `b2e16fd` gpui: tabs in the sidebar under the selected worktree (Rex B2; F2)

## What and why (files)

- **`core/models/sidebar.rs`.**
  - New items: `TabRow`, `SidebarModel::tabs`, `ListRow::Tab(k)`, `SidebarAction::SelectTab`,
    `TAB_H`, `TAB_INDENT`.
  - `list_layout` puts the tab rows after the selected worktree's row, in a repo or under
    `other`.
  - New geometry functions:
    - `tabs_worktree`: the visible selected row's path;
    - `tab_fill`;
    - `tab_cells`: glyph, label and mark. The mark is `worktree_cells(row).1`.
- **`core/models/tabs.rs`.** New `capsule_mark`.
- **`core/workspace/models.rs`.** New `sidebar_tabs()`. It returns the selected worktree's tabs
  from `tab_info`, and only when the feature and the setting are both on.
- **`core/workspace/commands.rs`.**
  - Handles `SelectTab`.
  - Runs `ToggleSidebarTabs`. It does not close CHANGES and needs no session, so it works
    while reconnecting.
- **`core/prefs/actions.rs`.** New `WorkspaceCore::toggle_sidebar_tabs()`. It has the same side
  effects as `apply_setting`: a save is scheduled, `settings_touched` and `repaint` are set,
  and the waker is woken.
- **`core/prefs/settings.rs`, `diagnostics.rs`, `features.rs`, `commands.rs`,
  `keybindings.rs`.** The setting, its flag and its command, as described in Design.
- **gpui.**
  - `sidebar.rs` draws `ListRow::Tab` with `tab_row` and takes a new builder,
    `.tab_status(Vec<TabStatus>)`.
  - `tab_status.rs` gets `side_tabs`.
  - `shell/mod.rs` computes `side_tabs` in the layout pass, inside `with_mut`, as it does for
    `blocked` and `side_still`.
  - `shell/tab_bar.rs` uses `capsule_mark`.
  - `keymap.rs` gets the action.
- **Redraw.** The pump's `Seen` already compares the whole `SidebarModel`, so tab rows redraw
  when a tab's title, mark or selection changes.
- **Docs.** I added a P59 row to `docs/handoff/gpui-parity.md`. I left the "Count: 58 rows"
  line for the controller, because other tasks may add rows too.

## Tests (red → green)

Core, new; all pass:
- `models::sidebar::tests::tab_rows_follow_the_selected_worktree`. It checks that empty `tabs`
  gives today's rows, the tab rows' order and grid, collapsed repos, `other`, and no
  selection.
- `models::sidebar::tests::tab_cells_sit_under_the_branch_text`
- `models::tabs::tests::capsule_mark_is_the_status_while_status_on_tabs`
- `prefs::settings::tests::sidebar_tabs_defaults_on_and_is_not_written_on`
- `workspace::tests::models::sidebar_tabs_list_the_selected_worktrees_tabs_like_the_capsules`.
  It checks:
  - no rows without the feature (egui);
  - labels, icons and marks equal the capsule's;
  - the active tab is the selected one;
  - "Status on tabs" off removes the marks;
  - the setting off removes the rows;
  - another worktree's tabs show when it is selected.
- `workspace::tests::models::toggle_sidebar_tabs_flips_the_setting_only_with_the_feature`
- `workspace::tests::models::clicking_a_tab_row_focuses_that_tab` (switches worktree, closes
  CHANGES)

Existing tests changed on purpose:
- `features::gpui_only_commands_each_have_a_flag` now has 12 flags, including `sidebar_tabs`.
- `commands` `PALETTE_ONLY` has 5 entries, including `ToggleSidebarTabs`.
- `keybindings` golden id list gains `toggle_sidebar_tabs`.
- `prefs::actions::settings_fields_are_covered`: the `Settings` literal has `sidebar_tabs`,
  and `LEFT_OUT` has `"sidebar_tabs"`.
- gpui `tests/flows.rs` `no_keys_reach_ptys_from_new_chords`: the chordless `matches!`
  gains `ToggleSidebarTabs`.
- gpui `tests/sidebar.rs` `layout_follows_side_regions_and_list_layout`: its exhaustive
  `ListRow` match gains `Tab(k) => "side-tab:{k}"`. Its model has no tabs, so its expectations
  are unchanged.

None of the other existing gpui sidebar tests change. They build `SidebarModel` directly with
`..Default::default()`, so `tabs` is empty even though the setting is on by default.

gpui, new (written and cross-clippy'd here; they run on the Mac):
- `tab_rows_sit_under_the_selected_worktree`
- `tab_row_click_focuses_the_tab`
- `long_tab_titles_stop_before_the_mark`

## Gate (Windows)

- `cargo fmt --all -- --check`: OK, at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: OK.
- `cargo test -p twenty2nd-core`: 816 passed, 8 failed. The 8 are the known G30 Windows
  failures (fixture CRLF, lock, paths, rebuild, accounts), and the same 8 fail on the base.
- `cargo test -p twenty2nd` (egui; I touched its test literal and match): 373 passed, 2
  failed. The 2 failures also happen on the base 978b175 with my change stashed, so F2 did
  not cause them:
  - `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees` (left 2,
    right 1);
  - `visual_check::whole_app_audit_at_scales` ("accounts on Windows arrive in W3").
- gpui cross-clippy (`--target aarch64-apple-darwin -D warnings`, shared target dir): OK.

## Run on the Mac

- Tests:
  - `cd crates/app-gpui && cargo test --test sidebar` (23 tests, 3 new);
  - `cargo test --test flows no_keys_reach_ptys_from_new_chords`;
  - `cargo test --lib keymap`.
  - The full gpui suite is worth a run too: tab rows are on by default in shell-level tests,
    and no shell test that I could find asserts on sidebar row positions.
- Hand check:
  - Select a worktree that has two or three tabs, one of them running Claude. The tabs appear
    under its row, with the same title and mark as the capsules, and the spinner and pie
    update.
  - Clicking a tab row focuses that tab.
  - A long title is cut before the mark.
  - ⌘K → "Show or hide tabs in sidebar" toggles the rows, and the setting persists across a
    restart.

## Fix round 1

Commit `9c7375e`: merges gpui-port 15d42a7, which brings in E2, and applies the review fixes. I
merged; I did not rebase. The merge and the fixes are in this one commit, because the merged
tree does not build without I1.

- **Merge.** The six conflicts were all append points, and every arm from both sides is kept.
  - The order after `CopyDebugInfo` is `MuteTab`, `MarkTabUnread`, then `ToggleSidebarTabs`.
  - It is applied in the enum, `GPUI_ONLY`, `PALETTE`, the hint and chord arms, the keymap
    `actions!` and `command_table!`, the keybindings `IDS` and golden list, the flows
    `matches!`, and the `workspace/commands.rs` arms.
  - `PALETTE_ONLY` has 7 entries (E2 had 6; `ToggleSidebarTabs` is the 7th).
  - `features.rs` keeps both arms: `MuteTab | MarkTabUnread => program_status` and
    `ToggleSidebarTabs => sidebar_tabs`.
- **I1.** The static three-field `NONE: TabStatus` is gone. `tab_row` now reads
  `ctx.tab_status.get(k).cloned().unwrap_or_default()`. The gpui cross-clippy is clean on the
  merged tree.
- **M1.** A muted tab's row draws the capsule's struck bell before its title, and the title's
  room shrinks by `MUTE_W`. `tab_bar::mute_mark` and `MUTE_W` are now `pub(crate)` so the
  sidebar uses the same ones. The bell is wrapped in a `side-tab-muted:{k}` debug selector
  for tests.
- **M2.** `plan_bar` sizes capsules with `capsule_mark(t.status, opts.show_status).is_some()`.
  This was the last inline copy of the mark rule.
- **M3.** New gpui test `tab_status::sidebar_tab_rows_share_the_capsules_status`. With a
  blocked tab and a watched, muted tab with progress, it checks that `side_tabs` equals each
  capsule's message, progress, still frame and mute. It also checks that the shell draws the
  mute mark on the muted row only, which exercises the `.tab_status` wiring.
- **M4.** Two new core tests:
  - `clicking_a_closed_tabs_row_is_a_no_op`: after ⌘⇧W, a `SelectTab` with the old pane
    selects the worktree, does not panic and leaves the active tab as it was.
  - `sidebar_tabs_span_every_group`: with two groups, the rows list the tabs group by group,
    only the focused group's active tab is selected, and clicking the left group's tab
    focuses that group.

**Gate.**
- fmt OK (root and app-gpui).
- Workspace clippy OK.
- `twenty2nd-core`: 833 passed; 8 failed. The 8 are the known G30 Windows failures, unchanged.
- gpui cross-clippy (`aarch64-apple-darwin`, `-D warnings`) OK.

**Mac, added.**
- Run `cargo test --test tab_status sidebar_tab_rows_share_the_capsules_status`.
- Hand check: Mute Tab shows the struck bell on both the capsule and the sidebar row.
