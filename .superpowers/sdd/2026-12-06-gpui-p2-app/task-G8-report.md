# Task G8 report: dialog band and CHANGES diff view

**Status:** DONE_WITH_CONCERNS (see Concerns). Branch `gp-g8` in `/Users/admin/WebstormProjects/22nd-gp-g8`. Nothing pushed or merged.

## Commits
- `gpui-port` @ `cf383e4` (G5a fix round + FW2) was merged first, as the coordinator asked. gp-g8 had no commits of its own yet, so this was a fast-forward. My work-in-progress was stashed and re-applied on top. The conflicts were in `shell/mod.rs` (sync_focus, render) and `shell/pump.rs` (the spinner scheduling was removed upstream). I kept both sides and moved all of my core access onto `SharedCore::with` / `with_mut`.
- `8385e80` app-gpui: dialog band and CHANGES view (with the Co-Authored-By trailer).

The main workspace is untouched: `git diff gpui-port -- . ':!crates/app-gpui'` is empty.

## What was built (all in `crates/app-gpui`)

### `src/band/` (mod.rs, add_repo.rs, new_worktree.rs, delete.rs, close.rs)
- **Look.** One band docked at the bottom of `frame.main` (`core.frame().panes_area`), over a full-window `COLOR_SCRIM` scrim.
  - Both the scrim and the band `occlude()`, so the window behind takes no clicks.
  - The band has a 2 pt top rule: fg for the primary tone, `COLOR_DESTRUCTIVE` for the destructive tone.
  - The label column is 200 pt: the kind (icon + CAPS, `error` when destructive), the Doto title, and the caption.
  - The body holds the lines, fields and foot: a faint hint, then Cancel and the action plate.
  - Its height comes from the content (gpui layout), so it does not need egui's measure-then-discard step.
- **Content.**
  - `band::body(dialog, theme) -> Body` gives the lines, foot (action, label, key, enabled, busy, outcome), branch rows and whether the band can be cancelled.
  - This is the same copy egui uses: `delete_message` with egui's line styles, `close_message`, `validate_branch_name`, and the busy labels.
  - The pump's fingerprint (`Seen.band`) uses `Body`. When a preview loads or a job finishes, the band redraws. Before this, `Seen` only tracked `dialog: bool`.
- **Input.**
  - Key context `Band`: `escape`→Cancel, `enter`→Confirm, `tab`/`shift-tab`→FocusNext.
  - Buttons and keys produce a `BandIntent`. `Shell::band_act` turns it into a `DialogOutcome` and calls `core.apply_dialog_outcome`.
  - Esc does nothing while `Dialog::busy()`.
  - Enter submits on Add repo and New worktree when the input is valid, and stops-and-closes on the Close band.
  - On the Delete band, Enter acts on whichever button has the focus. Focus starts on Cancel, so Enter cancels until the user tabs to Delete.
- **`BandFields`.** The kit `TextField`s (path, name, base, filter), plus the focus handles for the root, Cancel and the action.
  - They are made once per dialog kind (`band::sync` runs in render), and the keyboard goes to the band at that point: the first field, Cancel on Delete, the band itself on Close.
  - Field events go to `Shell::band_field`. `Changed` writes the text into `core.dialog_mut()`. `Submitted` and `Escaped` act like the band's own Enter and Esc.
  - IME goes through the G1b field unchanged.
- **Shortcuts.** While a band is open, `Workspace` shortcuts are held by G5a's existing gate in `Shell::shortcut`. The terminals lose the keyboard. ⌘Q is a global binding handled by Root, so it still quits.
  - The ⚙ popover closes when a band opens, as in egui.
- **Removed.** The dialog half of G5a's temporary `escape_unseen` is gone, along with its TODO(G8). The launcher half stays, still marked TODO(G7).

### `src/diff_view.rs`
- **Structure.** `DiffView` is an entity over core's `DiffState`. `set_metrics(FILE_ROW_H=24, ROW_H=22)` is called in `new`, as the C9c carry requires.
- **Layout.**
  - Header: `← BACK`, Doto `CHANGES`, the worktree label (faint, cut at the start), and the summary `N files  +a −d` in dim.
  - File list: `uniform_list`, at most 340 pt wide or 45 % of the column.
  - Diff pane: a strip for the selected file (rename shows `from →`), then a virtualised `uniform_list` of rows. Old and new line numbers have their own gutters, and long rows scroll horizontally.
  - Notices and centred messages, as egui: Loading…, Could not read…, No changes, Binary file: no preview, Loading diff…, truncated, no textual changes.
- **Keys.** Context `Changes` (a new context name, not in the plan's list): ↑/↓, j/k (core `scroll_rows`, SCROLL_ROWS), r (refresh), Esc. Esc and `← BACK` emit `DiffEvent::Close`.
- **Scrolling.** Offsets go to and from core through the scroll handles. gpui offsets are negative, so the sign is flipped at the boundary. A diff scroll request is taken only by a frame that paints rows, as in egui.
- **Polling.**
  - `poll()` redraws only when a fingerprint changes: files state and count, selection, doc state and path, generation.
  - In the shell, the jobs are core's `changes_jobs`. They wake the core's waker, and each pump turn calls `poll`.
  - `DiffView::standalone` has its own waker for tests.
- **Colour (decision 11).**
  - Added and deleted rows keep a coloured mark and a 14 % tint: `running` or `error` over `bg`.
  - The truncation notice is `waiting`.
  - Status plates are neutral: a `Palette::plate` fill with the letter in fg. egui colours A, M and D.
  - Per-file `+N −N` and the summary use `palette.delta` / `delta_zero` (dim / faint).
- **Test view.** `Shown` records the texts of the last frame: header, message, strip, laid-out file rows and laid-out diff rows by index.

### Shell wiring (`shell/mod.rs`, `pump.rs`, `effects.rs`)
- **Fields.** New fields `band`, `changes: Option<(Entity<DiffView>, Subscription)>` and `changes_seen`. These are in one separate `impl Shell` block marked G8.
- **`sync_changes` (render).**
  - It follows `core.changes_gen` / `pending_changes` and builds a new view from `ChangesTarget` on each open or move.
  - While the selection differs from what CHANGES shows, it wakes the pump so that `changes_follow` starts its debounce. A sidebar click does not otherwise run a pump turn.
- **While CHANGES is open:**
  - The strip, bars, groups and dividers are not drawn, and `sync_views` is skipped (`drawn` is empty, so find bars hide).
  - `sync_focus` gives no terminal the keyboard (an added `&& self.changes.is_none()`).
  - `sync_band` focuses the diff view when nothing above it holds the keyboard.
- **Placement.** The view covers `frame.tabbar.min..frame.main.max`, as egui. It is drawn before the title cell.
- **Pump.** After effects are applied, the pump polls the diff view.
- **Other files.** `keymap::install` binds the band and Changes keys. `palette::contrast_pairs` appends `band::contrast_pairs` and `diff_view::contrast_pairs` (all ≥ 4.5 in Dark and Light). `lib.rs` has the two `mod` lines. `Cargo.toml` adds `twenty2nd-git` by path; it is already in core's graph and supplies the `ChangedFile` / `LineKind` types.

## Tests (TDD caveat)
I wrote the tests after the code, so I never saw them fail first. Instead I ran mutation checks; each one below was caught and the code restored:
- **No pump poll of the diff view:** caught by `changes_view_follows_the_selected_worktree`. That test now also requires the in-shell view to leave Loading.
- **Band Esc binding removed:** caught by `delete_band_focuses_cancel` and `close_button_confirms_running_agent`.
- **Delete band focusing the action instead of Cancel:** caught by `delete_band_focuses_cancel`.
- **`changes.is_none()` keyboard gate removed:** caught by `close_shortcuts_only_dismiss_changes_never_the_hidden_pane`, after I added an assertion that `keyboard_session()` is None. Before that assertion, this mutant survived.

The test files:
- **`tests/band.rs` (9):** `dialog_blocks_shortcuts_and_typing`, `cmd_q_closes_even_with_dialog_open`, `delete_band_focuses_cancel` (Esc cancels; Enter on Cancel cancels and deletes nothing), `created_worktree_is_selected_with_a_shell` (⌘N, type, Enter, then the new branch is selected with one tab and a Spawn), `close_band_keeps_its_target_when_tabs_shift`, `close_band_asks_again_when_more_agents_appeared`, `close_button_confirms_running_agent`, `a_group_with_an_agent_asks_before_its_tab_closes`, `add_repo_band_accepts_tilde_path` (`~/proj` becomes `$HOME/proj`; MemoryWorkspace, nothing on disk).
- **`tests/diff.rs` (10):** `list_shows_statuses_paths_and_counts`, `selecting_a_file_loads_its_diff` (also a row click), `binary_file_gets_a_notice`, `truncated_diff_has_a_notice_and_stays_virtual` (fewer than 200 rows laid out, top and end), `escape_and_back_close_the_view`, `empty_worktree_says_no_changes`, `j_and_k_scroll_the_diff_and_r_reloads`, `changes_view_follows_the_selected_worktree`, `close_shortcuts_only_dismiss_changes_never_the_hidden_pane` (⌘W only dismisses, Esc too, no Write or Kill), `a_settled_view_asks_for_no_repaint`.
  - The git tests use temp repos only, through `test_env::tempdir` with `isolate_git`, global config set to /dev/null and NOSYSTEM.
- **Unit tests:** band (2), add_repo (1), delete (1), new_worktree (2), diff_view (2). `contrast_pairs_meet_4_5` covers all the new pairs.

## Gates (final tree, CARGO_INCREMENTAL=0, shared targets, R2 touch)
- **GPUI:**
  - `fmt --check`: clean.
  - `clippy --all-targets -D warnings`: clean.
  - `cargo test`: **250 passed, 0 failed** (lib 84, band 9, diff 10, groups 18, harness 1, header 5, kit 12, settings 22, shell 13, sidebar 18, smoke 10, status_line 17, terminal 8, terminal_input 23).
  - `build --release`: OK.
  - Both `tree` greps print nothing.
- **Main workspace (untouched):** `cargo fmt --check` clean; `clippy --workspace --all-targets -D warnings` clean; `check-standalone.sh` ok.
- No flakes in these runs.

## Owner hand checks
Launch with `crates/app-gpui/scripts/run.sh`.
1. **Add repo.** ⌘O: the band slides up docked at the bottom of the main column, and the rest of the window is dimmed and unclickable. Type `~/some/repo` and press Enter: the repo is added and selected. Try Telex in the field.
2. **New worktree.** ⌘N: type a branch and press Enter, and it is selected with a shell. Also check the existing-branch toggle, the filter and picking a branch, and that an invalid name shows a warning line.
3. **Delete.** The sidebar trash: focus starts on Cancel (the ring). Enter cancels. Tab moves to Delete, and Enter deletes. Check the "stopping terminals…" and "deleting…" busy labels.
4. **Close with an agent.** Close a tab or pane with an agent running: the band asks. Enter stops and closes; Esc cancels.
5. **Keys under a band.** ⌘T, ⌘D and typing do nothing while a band is open. ⌘Q quits.
6. **CHANGES.** Open it with ⌘⇧C, the eye, or a Δ. Check: the list and diff, ↑/↓, j/k, r, Esc and ← BACK. Selecting another worktree switches it after about 0.2 s. ⌘W only dismisses it.
7. **Look.** Compare against Rex and egui.
   - Status plates are neutral, and the +/− counts are dim. egui colours both; this is my reading of decision 11.
   - The band's plates (primary fg, destructive red) and the focus ring.

## Concerns / deviations
1. **Held ⌘W after dismissing CHANGES.** egui ignores the auto-repeat, but gpui dispatches repeated keydowns as actions, so a held ⌘W can dismiss CHANGES and then close a pane. This is the same family as P19 "held keys fire once" (G7). I could not simulate `is_held` through the Harness's keystroke API, so the test omits egui's repeat step.
2. **Neutral status plates and counts** in CHANGES, a decision-11 call that differs from egui. It needs owner sign-off.
3. **New key context `Changes`**, which is not in the plan's shared list.
4. **Simplified pieces.**
   - The "No changes" hatch is not drawn: it is a plain dim message.
   - The focus mark is a 1 pt fg ring rather than egui's `+` corner marks.
   - The plate key hint has no key rule.
   - The CHANGES label is cut with gpui's `text_ellipsis_start`; egui used its own `fit_left`.
   - File paths are fitted at a fixed 60 characters (directory start first), then clipped. egui measures the available cells.
5. **Windows leading slot.** `DiffState::leading` is honoured, but the Windows sidebar toggle over CHANGES is not drawn. gpui is macOS-only in this phase.
6. **TDD order:** code came before tests (mutation checks above).
7. **No screenshot** was taken.

## Fix round 1

**Step 0.** Merged `gpui-port` @ `a64dd56` (G5a fixes, FW2, G10, G5b). Commit `abca88a`.
- Conflicts were in `palette.rs` (I kept the G8, G10 and G5b pairs) and in `shell/mod.rs` (fields, init, render: Glass fills and `sync_glass`, the G5b drop overlay, plus G8's `sync_band`, CHANGES and the band). I kept both sides.
- `escape_unseen` is left as merged. Its launcher half still carries TODO(G7).

**Important 1: Tab in band fields (fixed).**
- `band::ring(dialog)` gives each band a focus ring:
  - new branch: [name, base, Cancel, action]
  - existing branch: [filter, Cancel, action]
  - Add repo: [path, Cancel, action]
  - Delete / Close: [Cancel, action]
- `band::walk` steps forward or back and wraps. The shell's `band_walk` finds the focused stop (`BandFields::focused`) and moves the keyboard.
- `FieldEvent::Nav(Tab)` from a field calls `band_walk(false)`.
- The `Band` context binds `tab` → `FocusNext` and `shift-tab` → a new `FocusPrev`. The kit field binds no shift-tab, so the band's binding reaches it in a field too.
- Test `tab_walks_the_new_worktree_fields`: ⌘N, name, Tab, base. It asserts the dialog's name and base, checks name→base→Cancel→action→wrap and Shift-Tab back, then Enter creates the worktree.
- Mutation check: with Nav(Tab) made a no-op, this test fails.

**Minors.**
- **4. Fresh fields on replacement.** `band::sync` is keyed on `band::identity(dialog)`, which is the kind plus its target: the repo, the worktree, or the Close band's panes and tab. A replacement of the same kind therefore gets fresh fields and focus.
  - A Close band that asks again for the same panes keeps its focus, which is intended.
  - Unit test: `a_close_band_for_other_panes_is_another_dialog`.
- **5. Horizontal scroll kept.** j/k and the list's keyboard scroll now keep `offset().x` on both lists.
- **6. Selection bar.** The selected file row's bar is now a 2 pt absolute child, so the bottom hairline stays `rule2`.
- **7. New tests in `tests/band.rs`:**
  - `esc_closing_a_band_gives_the_terminal_back`: `keyboard_session` is the same `Some` again after Esc.
  - `tab_to_delete_then_enter_deletes`.
  - `esc_is_ignored_while_a_delete_stops_terminals`: the fake's `kill_delay` holds the stop; Esc keeps the busy band; the delete then finishes.
  - `a_band_over_changes_gives_the_keyboard_back_to_changes`: CHANGES' handle is focused again, and its own Esc closes it.
- **9. Decision 11 for CHANGES (controller ruling).**
  - Line tints and the +/− marks are unchanged (running / error).
  - Per-file and header `+N` are `running`, `−N` are `error`. Zero counts and `bin` are faint. The header summary is now three spans: `N files` (dim), `+a`, `−d`.
  - Plates keep the neutral `Palette::plate` fill. The letter is A `running`, D `error`, M / R `fg`, ? `dim`.
  - In 22nd Dark, `error` on the plate falls short of 4.5:1: 4.08 over the selection and 4.46 over the row hover. The letter is therefore `lift_contrast`ed against every fill its row can show (`row_fills`: `bg` + `surface`, or the selection). Where it already reads, the meaning colour is kept.
  - Contrast pairs were added for running and error counts on `bg`, the selection and the hover; for the A / D / ? letters on the plate over `bg`, the selection and the hover; and for faint zero counts. All are ≥ 4.5 in Dark and Light.

**Report note.** `Changes` is a new key context, alongside `Band`. It is not in the plan's shared list.

**Gate after fix round 1.**
- GPUI: fmt clean; clippy `--all-targets -D warnings` clean; `cargo test --no-fail-fast`: **284 passed, 0 failed** (18 binaries; band 14, diff 10); both tree greps print nothing.
- I skipped the release build, as the coordinator asked after the disk filled up.
- Main workspace: untouched since the merge base (`git diff a64dd56 -- . ':!crates/app-gpui'` is empty). fmt clean, clippy `--all-targets` clean, `check-standalone` ok.
- One earlier test run hit the full disk: test binaries failed to link and the counts were short. I reran it after space was freed.

**Merge-time (coordinator's):** #2, the held-⌘W test after G7; #3, removing `escape_unseen`.
