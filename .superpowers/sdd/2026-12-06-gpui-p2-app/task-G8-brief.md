### Task G8: dialog band and CHANGES diff view (L)

**Files:**
- Create: `crates/app-gpui/src/{band/mod.rs, band/add_repo.rs, band/new_worktree.rs, band/delete.rs, band/close.rs, diff_view.rs}`
- Modify: `crates/app-gpui/src/shell/{mod.rs, effects.rs}` (band slot over the main column; consumes `pending_changes`)
- Test: `crates/app-gpui/tests/{band.rs, diff.rs}`

**Interfaces:**
- Consumes:
  - C12b: `workspace::dialogs_flow::{Dialog, DialogOutcome}`, `WorkspaceCore::{dialog, dialog_mut, apply_dialog_outcome, open_add_repo, open_new_worktree, open_delete, want_diff}`.
  - C3: `workspace::dialogs::*` (copy, validation).
  - C9c: `models::diff::{DiffState, DiffDoc, Row, display_text, split_path, SCROLL_ROWS, MAX_LINE_CHARS}`.
  - G1b: `TextField`, kit. G5a: `Shell`.
- Produces:
  - `band::band(dialog: &Dialog, fields: &mut BandFields, ...) -> impl IntoElement`.
    - Context `Band`: blocks the `Workspace` shortcuts except Quit, and the terminals' typing.
    - Esc closes. Cancel is focused on delete.
    - Each band's buttons produce a `DialogOutcome` for `core.apply_dialog_outcome`.
  - `band::BandFields`: the band's `TextField`s (repo path with `~`, worktree name, branch).
  - `diff_view::DiffView` (entity) over `DiffState`:
    - opened by ⌘⇧C, the eye, or Δ;
    - drawn over the panes;
    - file list and diff pane with per-side line numbers;
    - keys `j` / `k` (scroll `SCROLL_ROWS`), `r` (refresh), Esc / back (close);
    - follows the selected worktree;
    - `poll()` is driven by the shell pump.

- [ ] **Step 1: Write the failing tests.** Twins of `fix_tests.rs`, `workspace_view.rs` and `diff_view.rs`:
  - Band: `dialog_blocks_shortcuts_and_typing`, `cmd_q_closes_even_with_dialog_open`, `delete_band_focuses_cancel`, `created_worktree_is_selected_with_a_shell`, `close_band_keeps_its_target_when_tabs_shift`, `close_band_asks_again_when_more_agents_appeared`, `close_button_confirms_running_agent`, `a_group_with_an_agent_asks_before_its_tab_closes`, `add_repo_band_accepts_tilde_path`.
  - Diff: `list_shows_statuses_paths_and_counts`, `selecting_a_file_loads_its_diff`, `binary_file_gets_a_notice`, `truncated_diff_has_a_notice_and_stays_virtual`, `escape_and_back_close_the_view`, `empty_worktree_says_no_changes`, `j_and_k_scroll_the_diff_and_r_reloads`, `changes_view_follows_the_selected_worktree`, `close_shortcuts_only_dismiss_changes_never_the_hidden_pane`, `a_settled_view_asks_for_no_repaint`.
  - Add the pairs to `contrast_pairs`.
- [ ] **Step 2: Run** `scripts/cargo.sh test --test band --test diff`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: dialog band and CHANGES view`.

