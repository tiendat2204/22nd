# Task S report: Rex-style sidebar list (batch 1)

Branch `rx1-sidebar` (base `main`). Spec rows covered: **G3, G4, G5 (header + header menu),
G9 (status marks on rows), G12 (footer)**, owner answers 2 (flatten), 3 (dirty dot), 4
(accounts/quota out of the status line and sidebar).

## What changed

- **Core read model** (`crates/core/src/models/sidebar.rs`, `crates/core/src/workspace/models.rs`):
  `SideList` / `SideSection` / `SideTab`, built by `WorkspaceCore::side_list()` (gpui only;
  egui never calls it, no new core state). One section per worktree of every repo, then per
  loose folder; rows for every tab of every worktree, tab groups flattened in reading order;
  `program cwd` (cwd from OSC 7 `pane_cwd`, else the worktree) for plain shells, the title
  alone for labelled or agent tabs; `panes`, `mark` (`capsule_mark`, honours Status on tabs),
  `selected`; header `· repo` only with >1 repo; `dirty`; repo root / can_branch / deletable
  for the header menu; `new_worktree` repo for the footer. `filtered(query)` for the footer
  filter. Geometry: `side_layout`, `side_cells`, `side_footer`, `side_filter_field`, `SIDE_*`
  constants (32 pt pitch, 30 pt capsule inset 10, 22 pt tile at x 19, title x 47, header x 20 /
  11 pt).
- **Tokens** (`design.tokens`, `tokens_schema.rs`): `color.side_capsule` #45484b,
  `side_capsule_edge` #6a6e71, `side_tile` #2b2e32, plus light variants.
- **View** (`crates/app-gpui/src/sidebar.rs`, rewritten): headers (11 pt semibold grey, `· repo`,
  faint dirty dot), rows (stacked tile up to 3, `program cwd` 13 pt with right-edge gradient
  fade, capsule selection with top edge), status (`row_look`: blue corner dot Blocked/Done, red
  Error, animated `•••` working, orange tile + pie with progress, blocked message as title until
  selected, mute mark kept), header right-click menu (Show Changes, New Worktree…, Delete
  Worktree…, Remove Repo from Sidebar, Refresh Repos), footer (filter glyph → capsule field
  that filters rows, Esc closes and gives the keys back; New worktree; Add repo = folder picker).
  Removed: head, counts, captions, Δ column, repo/worktree rows, add-repo row, ⚙/?/accounts.
  Row click → `SidebarAction::SelectTab` (selects worktree + tab; the shell focuses the pane).
  Activity mode still swaps the list; the footer stays.
- **tab_status.rs**: `side_rows(core, &SideList)` replaces `side_tabs`/`blocked_messages`;
  `SideStill`/`side_still` removed (the counts and worktree rows they served are gone).
- **status_line.rs**: `without_accounts()`: the gpui status line never shows quota groups or the
  account badge. Settings › Accounts still shows per-account quota bars, Use / In use, the
  status-bar-quota and warning-level options (checked in `pages/accounts.rs`).
- **shell/mod.rs** (small, contained in `render_frame`): build `side_list` before `take_reveal`,
  `side_rows`, pass them to `sidebar` / `activity_view::render`.
- **activity_view.rs**: `render` takes `&SideList`; `ActivityList.still` dropped.

Icons: filter = Lucide `search` (no funnel glyph in our subset; adding one means re-subsetting
the font, which would collide with task T), New worktree = `git-branch-plus`, Add repo =
`folder-plus`, shell tile = `terminal`, agent tile = `bot`.

## Tests

New: core `side_list_*` (headers/rows/flatten/pane count/repo suffix/dirty/menu facts), model
unit tests (filter, layout, cells, footer); gpui `tests/sidebar.rs` rewritten: structure (no
head/captions/counts/Δ/gear), layout on `side_layout`/`side_cells`, row click selects worktree
+ tab, repo suffix, dirty dot, status marks, tile stack, fade, footer actions and min width,
filter + Esc, header menu + Esc focus, scroll, reveal, large text, empty state; unit tests for
`row_look`, tokens, `contrast_pairs` (dark + light ≥ 4.5, also in `palette::contrast_pairs`).

Ported (old tests assumed the old sidebar): `tests/sidebar.rs` (all), `tab_status.rs`
(`blocked_messages`/`side_tabs` → `side_rows`, selectors `side-tab:i:j`), `activity.rs` (no
head; `SideList`), `add_repo.rs` (`add-repo` → footer `side-add-repo`), `groups.rs`
(`wt:main` → `side-head:main`), `glass.rs` + `accounts_screen.rs` (no ⚙: the popover is opened
through `Intent::Sidebar(OpenSettingsPopover)`; gear badge asserted in core, not drawn),
`status_line.rs` (no quota/account drawn).

Gates run: main fmt, clippy workspace, Windows clippy, `cargo test -p twenty2nd-core`,
`TWENTY2ND_SCHEME=light cargo test -p twenty2nd`; gpui fmt, clippy `--all-targets -D warnings`,
test.

## Notes for the controller

- The ⚙ quota popover (`popover/quota.rs`, `Shell::gear_anchor`) is now unreachable from the UI;
  it can be deleted in a follow-up.
- Not done here (batch 2 per spec): header hover ⊕ / collapse chevron, row context menu, drag,
  rename. The rows still use Plex Mono (the font switch is G13's).
