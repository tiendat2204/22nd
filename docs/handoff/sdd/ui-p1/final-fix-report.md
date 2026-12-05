# Final-review fix wave: report

Branch `ui-refresh-p1`, base `c7fdae2`. Five commits:

| commit | group |
|---|---|
| `1381a48` | I1 status vocabulary |
| `3da42c9` | I2 gear badge also lights for accounts |
| `c1f8920` | C1 popover Esc folds the picker first |
| `61a7134` | I3 paint-path cost (also holds a one-line follow-up to I1: an unused `AgentState` import that only showed up in non-test builds) |
| `5b5ae78` | Minors M4 to M13 |

## I1: one status vocabulary (ruling R7)

What changed:
- `crates/ui/src/badge.rs:121`: new `AgentState::Done`. It is a solid `running` fill with `ink_on(running)` text, the `CircleCheck` icon and the text `DONE`. It works both as `Agent(Done)` and as `AgentCount(Done, n)`.
- `crates/app/src/controls.rs:113`: `agent_badge(PaneStatus) -> Option<AgentState>` replaces `agent_state(state, attention)`. The mapping is Running→RUN, Waiting→WAIT, Done→DONE, Idle→IDLE, None→no badge.
- `crates/app/src/workspace_view.rs`:
  - `status_of` (2134) is the most urgent status of a worktree's sessions; `mark_of` now uses it.
  - `pane_badge` (2151) reads `pane_statuses`.
  - The pane-header badge uses `pane_badge`. The status-line agent fact uses it too (2714).
  - Launcher tab and worktree entries use the same source. They also used the old meaning, so I moved them to keep one vocabulary.
  - Status-line counts come from `model.counts`, which is `status_counts()` (2765-2767).
- `crates/app/src/status_line.rs`: `StatusModel.idle` becomes `done`. The third count badge is `AgentCount(Done, n)`.
- Removed old-semantics code:
  - `sidebar::worktree_agent_state` and its test.
  - The `WorktreeRow.state` and `.attention` fields.
  - The `Totals.running/waiting/idle` fields.
  - `WorkspaceView::agent_of`.

Tests:
- `group_tests.rs:708` `quiet_agents_after_unwatched_runs_are_done_everywhere`. Three agents run and go quiet while the window is unfocused. Checks:
  - status model `(running, waiting, done) == (0, 0, 3)`;
  - `pane_badge == Done` for all three panes;
  - status-line fact is `Done`;
  - painted text has `DONE` ×3 (two visible pane headers plus the status-line fact) and `WAIT` ×0.
- `group_tests.rs:738` `an_attention_agent_is_wait_everywhere`. Checks counts `(0, 1, 0)`, pane badge WAIT, status-line fact WAIT, no badge on panes without an agent, and `WAIT` painted twice.
- `crates/ui/tests/badges.rs`: `Done` added to the sheet. The contrast test therefore covers DONE in both themes. Fill, ink, icon and text are asserted.

Evidence:
- RED: the build failed with `no method named pane_badge`, `no field done on StatusModel` and `no variant Done` (7 errors).
- GREEN: `cargo test -p twenty2nd -- everywhere` gave 2 passed. The full app suite then gave 521 passed.

## I2: gear badge also lights for accounts

What changed:
- `crates/app/src/accounts_panel.rs:855` `AccountsPanel::needs_attention()` is true when:
  - the `banner` or `problem` is set; or
  - an installed tool's selected account (`Selection::Account`) has status `SignedOut`.
- `workspace_view.rs:2227`: `gear_badge = quota::needs_attention(&quota) || self.accounts.needs_attention()`.

Tests:
- Unit test `accounts_panel::tests::needs_attention_when_a_selected_account_is_signed_out_or_setup_failed`. It covers: none, Checking, SignedOut, a tool not installed, the System selection, banner, and a failed login.
- View test `group_tests.rs:756` `gear_badge_lights_when_an_account_needs_attention`.

Evidence:
- RED: the unit test did not compile (missing method). The view test panicked at the `gear_badge` assertion.
- GREEN: both pass.

## C1: Esc with the picker expanded

What changed:
- `crates/app/src/quota_popover.rs:111`: after consuming Esc, `!accounts.close_picker()` decides the outcome. The first Esc folds an open picker and the popover stays. The next Esc closes the popover.

Test:
- `accounts_screen_tests.rs:603` `first_esc_folds_the_picker_second_closes_the_popover`.

Evidence:
- RED: panicked with "the popover stays".
- GREEN: all 17 popover tests pass.

## I3: paint-path cost

Finding: the Dark fast path from c42cc1e did **not** return before the lookup. `blended()` called `term_color` (a HashMap lookup) for fg and bg before the `ptr::eq(dark)` check.

What changed:
- `crates/ui/src/theme.rs:319`: `term_color` returns the raw colour for Dark before any lookup. This is the identity, which `dark_term_color_is_the_identity` asserts for every slot.
- `theme.rs:267`: `linear()` reads a 256-entry `OnceLock` table. The test `linear_table_matches_the_formula` checks it is bit-identical to the formula for all 256 values.
- `crates/app/src/terminal_view.rs:681` `screen_colors`: each cell's `(fg, bg)` is computed once per frame. A cell with the same style as its neighbour reuses the previous result; the cache key is fg, bg, inverse, dim, hidden. Both `backgrounds` and `glyphs` share the result through `row_glyphs_with` (843). `row_glyphs` survives as a `#[cfg(test)]` wrapper, so the existing tests are unchanged.
- `crates/ui/src/status_mark.rs:38`: the Running spinner only animates and requests repaints when `viewport().focused` is true (unknown counts as focused). Otherwise it is drawn still at angle 0.

Tests:
- New: `crates/ui/tests/status_mark.rs:119` `running_in_an_unfocused_window_is_static_and_schedules_no_repaint`. RED: the shapes differed between t=0.3 and t=0.6. GREEN after the fix.
- New: the two theme unit tests above.
- All 57 existing terminal_view tests pass unchanged.

### CPU measurement

Setup:
- Release builds:
  - "before" was `c7fdae2`, built in a temporary worktree at `/tmp/22nd-before`. Its target directory and the worktree were removed afterwards.
  - "after" was `61a7134`, i.e. I1+I2+C1+I3. The minors don't touch the paint path.
- Script: `scratchpad/measure-cpu.sh`, a variant of `measure-rss.sh`. It uses:
  - a fresh `TWENTY2ND_HOME` and `HOME` under `/tmp`;
  - one repo;
  - a first shell whose `.zshrc` runs `while :; do date; sleep 0.05; done` (one busy terminal, no keystrokes needed).
- Each run waits 3 s, then sets focus:
  - focused: System Events makes the app frontmost;
  - unfocused: Finder is activated.
- Each run then waits 2 s and samples `ps -o time` for 10 s. Frontmost was checked every run: `app_front=yes/no` as intended each time.
- Only the app and daemon each run started were killed, and the temp home was removed. No processes or `/tmp/22cpu.*` remain.

22nd CPU % over 10 s, two runs each (daemon 0.3-0.5 % in every run):

| scheme | window | before (c7fdae2) | after (61a7134) |
|---|---|---|---|
| Dark | focused | 8.7 / 8.9 | 8.1 / 8.1 |
| Dark | unfocused | 9.2 / 9.1 | 8.3 / 7.9 |
| Light | focused | 12.3 / 12.0 | 8.0 / 6.0 |
| Light | unfocused | 12.8 / 12.4 | 8.4 / 8.2 |

What this shows:
- Light, which pays for the remap and contrast checks per cell, drops from about 12.4 % to about 7.7 % and now matches Dark.
- Dark drops about 0.8 points.
- Unfocused CPU stays near focused. The busy terminal's own output still repaints, as it should. The spinner change only matters when an agent is Running, and the plain loop is not detected as an agent.

## Minors

- **M4.** `sidebar.rs:971` `assert_sidebar_shapes(shapes, platform)` takes the platform. All callers pass `h.view.platform` (the harness pins Mac): visual_check, launcher_tests, group_tests and workspace_view. `visual_check::check(out, ppp, platform)` passes it through. The sidebar unit test uses `Platform::Mac` explicitly.
- **M5.** `sidebar.rs:990` `assert_frame_shapes(shapes, platform, popover)` squares the approved radii outside the sidebar, then runs the sidebar audit:
  - `quota::BAR_RADIUS` (3), on rects at most `BAR_MAX_H` (6) tall, inside the status line or the popover;
  - `quota_popover::RADIUS` (10), the card and its shadow, within the popover expanded by 16;
  - the popover's inner radii 4 and 6 (refresh/picker hover plates and the buttons), inside the popover.

  Tests:
  - `accounts_screen_tests.rs:767` `quota_bars_and_the_open_popover_pass_the_shape_audit`, at ppp 1 and 2. It asserts bars exist both in the status line and in the popover. RED with the old audit: RoundedRect ×7 and Shadow.
  - `sidebar.rs:1602` `frame_audit_allows_bar_and_card_radii_only_where_they_belong`: the same radii are rejected in the panes, on a taller rect, and away from the popover.

  The audit also caught an OutlineBox on the popover's "Manage accounts" button. The button is now a framed fill (`card` fill, `surface` on hover, rule hairline), visually the same (`quota_popover.rs:468`).
- **M6.** `Theme.disabled_text` and `Theme.key_rule` are new fields.
  - Dark: `COLOR_G3` and `COLOR_KEY_RULE`.
  - Light: `#80808a` (lighter than `dim`, ≥3:1 on bg/pane/card) and white at 28 % premultiplied (visible on the dark primary/success/warning fills).
  - `plate.rs` primary/success/warning use `t.key_rule`; disabled unfilled plates use `theme.disabled_text` (229).
  - The secondary key rule stays `COLOR_G3` (not in scope).
  - Test: `crates/ui/tests/theme.rs:220` `disabled_text_differs_from_dim`. RED: no such fields.
- **M7.** `main.rs:120` calls `theme::apply(&ctx, self.scheme)` before matching on the stage, with `App.scheme = scheme_from_env()`. Choice: the gate band stays a self-consistent dark pair. Its background (dark red) and accent are fixed, and the text is now `BAND_TEXT`/`BAND_DETAIL` = Dark's `fg`/`dim` (`daemon_gate.rs:34`). The page behind it and the band border follow the theme. Before this, Light would have put dark text on the dark red. Test: `band_text_is_dark_themes_and_reads`, which checks ≥4.5 on the band.
- **M8.** The `quota_popover.rs` module doc now describes the real behaviour: Esc folds the picker, then closes; outside click; ⚙ again; any dialog band or the launcher closes it, and the `has_dialog` checks are defensive; one tick a minute. The inline comment at the Esc branch says the same.
- **M9.** `popover_refresh_goes_through_the_service` now asserts the fetch count grows. It runs on `accounts_harness_with(true, ServiceConfig { min_spacing: 0, .. })` because the default 60 s floor swallows an immediate refresh; with the default config the assertion timed out after 15 s.
- **M10.** `sidebar_model` reads `active_usage()` once into `SidebarModel.quota` (`workspace_view.rs:2217`). The gear badge, the status line (`m.quota = model.quota.clone()`) and the popover (`QuotaPopover::ui(.., usage)`) all reuse it.
- **M11.** While open, the popover calls `request_repaint_after(TICK = 60 s)` (`quota_popover.rs:116`). Test `open_popover_ticks_once_a_minute`: closed means no repaint; open means 59-60 s. RED: the open popover asked for no repaint.
- **M12.** `README.md:116` documents `TWENTY2ND_SCHEME=light|dark|auto` as a temporary override until Settings.
- **M13.** Drift guard `crates/app/src/theme.rs:134` `dark_terminal_colours_match_the_daemon_palette` checks:
  - Dark's `term_fg`, `term_bg` and `ansi` equal `palette::DEFAULT_FG`, `DEFAULT_BG` and `ANSI`;
  - `theme::dim_shade` equals `palette::dim` for every slot;
  - the daemon's dim colour of each slot remaps to Light's own dim shade.

  To allow this, `palette::dim` (`term/src/screen.rs:112`) and `theme::dim_shade` became `pub`.

## Verification (final tree, `5b5ae78`)

- `cargo fmt --all -- --check`: OK.
- `cargo clippy --workspace --all-targets -- -D warnings`: Finished, no warnings.
- `cargo clippy --workspace -- -D warnings`: Finished, no warnings.
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: Finished, no warnings.
- `cargo test --workspace`: 73 suites, 1261 passed, 0 failed, 8 ignored. The app binary suite is 529 passed, 3 ignored. None of the known flaky tests failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 529 passed, 0 failed, 3 ignored.
- No `22nd`/`22nd-daemon` processes are left, no `/tmp/22cpu.*` directories, and the temporary worktree plus its target directory are removed.

## Not done, or worth knowing

- **M7 has no behavioural test** for `App::ui`, because `eframe::App` can't be driven headless here. The band colours are tested instead.
- **M10 is a refactor** with no call-count test. It is covered by the existing quota and popover tests.
- **Launcher entries changed too.** The brief listed three surfaces; the launcher used the same old `agent_state`, so I moved it to `pane_badge`/`status_of`.
- **Popover button change.** M5's audit made me change the popover button from an outline to a framed fill. It looks the same but is a visual-code change.
- **No visual check of the CPU runs.** The numbers come from one machine, two runs per cell. Light-focused after varied between 6.0 and 8.0.
