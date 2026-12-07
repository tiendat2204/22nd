### Task G7: find bar and launcher (M-L)

**Files:**
- Create: `crates/app-gpui/src/{find_bar.rs, launcher.rs}`
- Modify:
  - `crates/app-gpui/src/terminal/view.rs` (mounts the find bar)
  - `crates/app-gpui/src/shell/{mod.rs, effects.rs}` (consumes `pending_launcher`; anchors at the focused group's top)
- Test: `crates/app-gpui/tests/{find.rs, launcher.rs}`

**Interfaces:**
- Consumes:
  - C7: `terminal::find::{FindBar, FindFrame, FindUpdate, Outcome, counter_text, DEBOUNCE, MAX_WAIT}`.
  - C8: `launcher::{Launcher, LauncherKey, rows, Row, Input, Outcome, Pick, Section, WIDTH, PER_SECTION}`.
  - C12b: `WorkspaceCore::{launcher_input, launcher_pick(Pick) -> Effects}`.
  - G1b: `TextField` (events `Changed`, `Submitted`, `Escaped`, `Nav(NavKey)`, `caret_at_end`).
  - G3: terminal focus and typing isolation. G5a: `Shell`, `effects::apply`.
- Produces:
  - `find_bar::find_bar(view: &mut TerminalView, field: &Entity<TextField>, ...)`. Each frame it builds a `FindFrame { now, pass, focused, nav, close, user_input }`: `nav` and `close` come from the field's `Submitted { shift }` / `Escaped` and the `FindNext` / `FindPrev` actions; `user_input` is true when terminal output or keys arrived since the last frame. Then it calls `FindBar::update`. `repaint_after` goes into the shell pump's timer. The counter and the case / visible-only toggles are drawn here; the highlights are G2's.
  - `launcher::LauncherView` (entity):
    - `open(anchor: geom::Rect)`, with the field focused;
    - each field event maps to `Launcher::set_query` or `Launcher::key(LauncherKey, caret_at_end, &rows, &input)`; Enter → `Outcome` → `core.launcher_pick` → `effects::apply`;
    - outside click, a dialog opening or Esc closes it;
    - width `WIDTH` (400), with the account submenu to the right.

- [ ] **Step 1: Write the failing tests.** Twins of `find_bar.rs` and `launcher_tests.rs`:
  - Find: `cmd_f_opens_and_focuses_the_field`, `typing_and_keys_in_the_bar_never_reach_the_pty`, `ime_composition_works_in_the_field`, `next_and_prev_wrap_around`, `matching_case_narrows_the_results`, `escape_closes_and_the_terminal_types_again`, `search_is_debounced_and_not_repeated_while_idle` (Harness `advance(150 ms)` → one search on the fake backend), `counter_shows_an_ellipsis_until_the_reply_arrives`, `a_visible_only_backend_is_marked`, `clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane`, `text_committed_as_the_find_bar_closes_stays_out_of_the_shell`.
  - Launcher: `cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it`, `cmd_t_hangs_under_the_focused_groups_plus`, `an_outside_click_and_a_dialog_close_it`, `typing_filters_tabs_worktrees_and_commands_across_worktrees`, `enter_on_terminal_spawns_one_shell_in_the_focused_group`, `claude_account_submenu_spawns_with_that_account_and_records_it`, `only_installed_tools_are_offered`, `picking_a_tab_or_worktree_focuses_it`, `typing_never_reaches_the_pty_and_ime_works`, `held_launcher_and_agent_keys_fire_once`, `no_repaint_loop_while_open`, `enter_in_the_same_frame_as_typing_acts_on_the_new_rows`.
- [ ] **Step 2: Run** `scripts/cargo.sh test --test find --test launcher`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the GPUI Gate.
- [ ] **Step 5: Commit** `app-gpui: find bar and launcher`.

