# Task M report: menus, rename prompt, header click, hover ×, collapse chevron (G5, G6, G8, §4)

Everything is gpui-only. The new `SidebarAction`s come only from the gpui sidebar. egui never
sends them, and its files are unchanged: the new `LayoutFile` fields are never written while
empty.

## Covered
- **Tab row menu (G6, §3.2).** Rex's order, with Session renamed to Worktree:
  - Rename Tab…, Mute Tab (Unmute Tab while muted), Mark as Unread
  - ─ Move Tab Up, Move Tab Down (greyed at the ends), Move into Current Tab (greyed on the
    current tab), Move to Worktree › (a submenu with every other header)
  - ─ Close Tab, shown with our ⌘⇧W.

  Every entry acts on that row's tab and leaves the selection alone. The core API is
  `SidebarAction::Tab { worktree, pane, op: TabOp }` → `WorkspaceCore::tab_op`.
  - When the selected tab moves to another worktree, the selection follows it.
  - Moved sessions attach or detach to match whether their worktree is shown, and they take
    their tab's mute.
- **Worktree header menu (G5, §11.2).**
  - New Tab in Worktree ─ Rename Worktree… ─ Collapse / Expand, Show Changes, New Worktree…
    ─ Close All Tabs (task C's `CloseWorktreeTabs`, greyed with no tabs) ─ Remove Repo from
    Sidebar, Refresh Repos, then Delete Worktree… last.
  - Rename sets a display label in `LayoutFile::worktree_labels`. The branch is never touched.
    An empty answer, or the branch name itself, clears the label.
- **Pane header menu (§4).** Rename Pane…, Reset Terminal ─ Split Right, Split Down ─ Float
  Pane, Zoom Pane (Restore Pane while zoomed) ─ Close Pane.
  - Each runs on that pane, focused first, through `Intent::PaneClick`.
  - Reset Terminal and Float have no backing feature, so they are greyed, like the Float
    button.
  - Zoom and Close follow the buttons' single-pane rule.
- **All menus use the new `kit::menu`** (`MenuSlot`, on the kit popover):
  - ↑ ↓ skip separators and greyed entries, and wrap.
  - Enter or Space runs the highlighted entry; → and ← open and close the submenu.
  - Esc closes. It has its own binding, deeper than the popover's.
  - A click outside closes. The keyboard goes back to whatever had it before.
  - Highlighted rows use the accent fill with its ink, as in Rex.
- **Header click (Codex #2).** Clicking a header sends `SelectWorktree`, which selects the
  worktree without opening a shell. It goes through `select_with(path, false)`, factored out of
  `select`. A worktree with no tabs shows its empty state, and the title row's + opens a tab
  there.
- **Rename prompt (G8).** G6's existing palette prompt now draws as Rex's: 330 × 88 at the top
  centre of the panes (top = panes' top + 69, so y 76 in Left).
  - The field sits in a capsule with a magnifier. Under it is a centred hint: "Type a new
    tab / pane / worktree name".
  - There is no caption and no footer.
  - This applies to the palette's Rename Tab/Pane too. Nothing is duplicated:
    `launcher::prompt_rect` and `prompt_hint` do it.
- **Hover × (Codex #1).** The row under the pointer shows a × at the capsule's right end
  (x≈213), over the working dots. It sends `TabOp::Close` → `request_close_tab_at`, which asks
  while an agent runs and parks each pane for ⇧⌘T.
- **Header hover tools.**
  - ⊕ (New Tab in Worktree) at x≈191 and the chevron at x≈215 (⌄ open, › collapsed), shown
    only on hover.
  - Collapse is saved in `LayoutFile::collapsed_worktrees`. `side_layout` skips the rows of a
    collapsed section.
- **Contrast:** the menu, prompt, hover-tool and × pairs are added to the palette pairs, and all
  are ≥ 4.5 in dark and light.

## Not done
- Header Move Up / Move Down (§11.2): they need a saved worktree order that also drives
  ⌥⌘↑/↓.
- Reset Terminal: no reset path to the daemon terminal yet.
- ⊕ uses Lucide `plus`: there is no `circle-plus` in our icon font.

## Files
- **core:**
  - `models/sidebar.rs` (actions, `TabOp`, `SideSection::collapsed`, `side_layout`)
  - `workspace/rex_menus.rs` (new)
  - `workspace/layout.rs`, `launcher.rs` (`Confirm::RenameWorktree`), `workspace/rename.rs`
    (`tab_rename_prompt`)
  - `workspace/sessions.rs` (`select_with`), `workspace/groups.rs` (`remove_tab`),
    `workspace/program.rs` (`toggle_mute_of` / `mark_unread_of`)
  - `workspace/models.rs` (labels and collapsed in `side_list`), `workspace/commands.rs`,
    `workspace/mod.rs`
  - `workspace/tests/{rex_menus.rs (new), mod.rs}`
- **gpui:**
  - `src/kit/menu.rs` (new), `src/kit/mod.rs`
  - `src/sidebar.rs`. The new code is in separate functions (`header_menu`, `tab_menu`,
    `header_tools`, `hover_tool`, `row_close`, `Ctx::track_hover`) for task D.
  - `src/shell/header.rs` (`pane_menu`, `HeaderPlan::{zoomed, multi}`)
  - `src/shell/mod.rs`: kept small. It holds `Intent::PaneMenu`, `UiState::pane_menu`, its
    render and closes, and `pane_menu_labels`.
  - `src/launcher.rs` (prompt), `src/palette.rs`
  - `tests/rex_menus.rs` (new)

## Tests
- **core** (`workspace/tests/rex_menus.rs`, 10 tests):
  - a header click opens no shell (with the flag off, the old select still opens one)
  - New Tab in Worktree
  - collapse hides rows and is saved
  - rename worktree: label, prefill, clear
  - rename the row's own tab
  - move up/down keeps the selection, and the ends refuse
  - move into current tab
  - move to worktree: attach and detach, and the selection follows the selected tab
  - close from a row closes only that tab, and an agent makes it ask
  - mute from a row
- **gpui** (`tests/rex_menus.rs`, 13 tests):
  - each menu's entries, order and actions, with greyed entries inert
  - Unmute label
  - keyboard: ↑↓, wrap, →/←, Enter, Esc; the focus is restored and no key reaches the terminal
  - header click on an empty worktree selects it, and + opens a tab there
  - New Tab in Worktree from the menu and from ⊕
  - rename tab and worktree from the menus, with the prompt's rect and centre checked
  - hover × close and ⇧⌘T Undo brings back the same session
  - collapse persists across a relaunch, over the saved `layout.json`
  - pane header menu, by mouse and keys
  - `kit::menu` unit tests (stepping, submenu, contrast)
- **Ported:**
  - `tests/sidebar.rs` `row_click_selects_worktree_and_tab`: a header click now sends
    `SelectWorktree` (Codex #2).
  - `tests/launcher.rs` `rename_tab_and_pane_through_the_prompt`: it checks the field and the
    hint instead of the old caption and footer.
  - The fixtures gained `collapsed: false`.

## Gates
- **main:**
  - `cargo fmt`: clean.
  - clippy `--workspace --all-targets -D warnings`: passes on macOS and on
    `x86_64-pc-windows-msvc`.
  - `cargo test -p twenty2nd-core`: 1182 tests pass.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` (egui): 424 tests pass.
- **gpui:**
  - fmt and `clippy --all-targets -D warnings`: clean.
  - The lib tests (140) and every test file pass.
  - The test files were run one at a time (`--test X`). The shared target's pruner deleted the
    binaries of a whole-suite run, so it could not complete.
