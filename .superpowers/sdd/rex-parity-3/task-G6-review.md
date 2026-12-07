# Task G6 review: Rename Tab / Rename Pane through a palette prompt (rx-g6, 96268b9)

Reviewed: `git diff d1ae080...rx-g6` (20 files, +1054/-60), against `g-batch.md`, `research.md` §5 G6,
`task-G6-report.md` and `../rex-parity-2/common.md`. app-gpui was read, not run. I ran one cargo command:
`cargo test -p twenty2nd-core --lib label` (25 passed, all G6 core tests among them). The gpui test
`rename_tab_and_pane_through_the_prompt` has never run (Windows only cross-clippies app-gpui). It must run on the Mac.

## What was checked and holds

- **Prompt mode leaves the search launcher alone.**
  - `Launcher::with_prompt` only adds `prompt: Some(..)`. Every other path tests `prompt().is_some()` first:
    - `launcher_rows` returns nothing;
    - `launcher_set_query` skips ranking;
    - `launcher_key` ranks against no rows, and `Launcher::key` returns early with only Esc → Close;
    - `launcher_accept` answers before any ranking.
  - `Outcome` and `Pick` are unchanged, and egui never opens a prompt: `Features::enables` gates both commands on
    `full_palette`.
  - Opening the prompt from the palette works. `launcher_outcome` clears `self.launcher` *before* `launcher_pick`
    (`commands.rs:397-399`), so the prompt `open_rename` installs survives. `fx.open_launcher` then goes through
    `effects.rs:46-51` into `LauncherView::open`. A click on the row takes the same path (`click_row`).
  - `open()` resets the placeholder to `PLACEHOLDER` for the search launcher. ⌘K from a prompt
    (`run_shortcut` → `launcher = None`) or a re-open gets the search placeholder back. `set_text` emits no
    `Changed` (`text_field.rs:167`), so the field and the core query both start as `value`.
  - Shortcuts do nothing while the launcher is open (`run_shortcut`, `commands.rs:313-319`). An outside press
    (`pressed_outside`) or a window blur cancels the prompt before any capsule ×, sidebar row or menu acts. The
    prompt's popup keeps `key_context(CONTEXT)` and `on_mouse_down_out`.
- **The right target, or none.**
  - `Confirm` names worktree + pane id. Pane ids come from `alloc_pane` and only go up. `dedupe` gives a fresh id
    only to a second copy, and `restore_due` keeps `next_pane = max(..)`, so interim panes never reuse a saved id.
    Undo Close renumbers the panes it brings back.
  - The panes that can change while the prompt is open are those whose session exits, F1 dropping a pane, and the
    interim layout after a daemon restart. In each of these `rename` finds no pane and changes nothing. A rebuild
    keeps the pane ids, so the same leaf is renamed.
  - Dragging the tab to another group keeps it findable, because `locate_pane` searches every group.
  - `open_rename` refuses while `epoch_pending`. No wrong-target rename is possible.
- **Text-field edges.**
  - Paste goes through `one_line` (newlines become spaces), and `clean_label` cleans it again.
  - Submit and Esc both end an IME composition first. The marked text is already in the buffer and was reported by
    `edited`.
  - `select_all_text` ends the IME, so typing replaces the selection and → collapses it to the end.
  - Very long input is cut to 64 chars on accept. The field itself is not capped (Minor 5).
- **Sanitising.**
  - C0, C1, DEL, U+2028 and U+2029 become spaces, then `program::sanitize` removes bidi controls (202A-202E,
    2066-2069, 200E/F, 061C) and invisible characters.
  - The text is trimmed and cut with `chars().take(64)`, so the cut always lands on a char boundary.
  - A blank result is `None`, which clears the label.
  - Loaded labels are cleaned by `lenient_label`. A non-string loads as `None`, so the layout still loads. They
    are cleaned again on display (`tab_label`, `display_title`).
- **Display order.**
  - `display_title(label, program, osc, name)` is used for:
    - the pane header (`header.rs:125` → `pane_title`);
    - `tab_info.title`, read by the capsule, the sidebar rows (F2, `models.rs:191`) and the drag ghost
      (`DraggedTab` from the cell);
    - the placeholders.
  - A tab label beats the focused pane's label on the capsule, and the header keeps the pane label.
  - E1's program title ranks below the label.
  - E2 is unchanged: `shown_title` still puts the Waiting message over the title, and the mute width is reserved
    as before.
  - egui's tab strip (`models.rs:474`) and the egui code never read the labels.
- **Persistence.**
  - **Undo Close.** A whole tab comes back from its clone, carrying `Tab::label` and the leaf labels. A single
    pane comes back with `Closed::Pane::pane_label`, beside its neighbour or in a tab of its own.
  - **F1.** The tree is the saved clone (`rebuild.due = layout.clone()`) and only the sessions are swapped
    (`set_session` / `replace_session` keep the leaf).
  - **Pane moves.** No code moves a leaf between tabs. Tab moves carry the whole `Tab`.
  - **egui round-trip.** The labels are serde fields, and no egui path rebuilds a leaf. The workspace clippy would
    have failed on any struct pattern that missed the new field.
  - **The fixture test is meaningful.** `save` writes LF, so comparing it with the LF-normalised fixture catches
    any new key, including `label: null`. The fixture itself is untouched, and the strict byte test still holds
    on LF checkouts (the Mac).
- **Rules.**
  - Each command is appended at the end of every point: the enum, `GPUI_ONLY`, `PALETTE`, the hint and
    `chord_for` arms, `IDS` + golden, `PALETTE_ONLY` (10), `actions!`, `command_table!` and the flows
    `matches!`.
  - There is no new flag, so the count stays at 16.
  - The protocol is untouched. `diagnostics.rs` never reads the layout, and a test pins that labels stay out of
    Copy Debug Info.
  - SharedCore is only used through `with` / `with_mut`: `open()` clones the prompt out of `with`, then updates
    the field.
  - Tests use the temp dirs from `Rig` and `test_env::tempdir`. No dependencies were added, so there is no GPL.
- **Merge.** `git merge-tree --write-tree gpui-port(3fe4dc4) rx-g6` is clean (b441e6a). G7 touched
  `launcher.rs` (`THEME_PENALTY`) and `prefs/actions.rs`. Nothing in it uses `display_title`, `Node::Leaf` or
  `Tab` literals. The expected G5 append conflict is not counted here.

## Critical

None.

## Important

None.

## Minor

1. **A renamed tab can no longer be found by its agent or session name in the palette.**
   `crates/core/src/workspace/models.rs:327` replaces `info.name` with the label, and `detail` is the place.
   - Scenario: rename the Claude tab "auth", then ⌘K, type `claude`, Enter. The open tab no longer matches, so
     the only hit is the quick-open "New Claude tab" row. Enter starts a second Claude session instead of jumping
     to the open one. `QUICK_PENALTY` exists to prevent exactly this.
   - Fix: keep the name searchable, for example `detail: format!("{name} · {place}")` when a label is set, or
     have `score_entry` also match the name.
2. **Rename Tab is keyed on the focused pane, not the tab.**
   `crates/core/src/workspace/rename.rs:60` (and `:75`).
   - Scenario: a two-pane tab is open with the prompt showing. The focused pane's shell exits and auto-closes,
     but the tab survives. Enter changes nothing, and the typed name is silently lost.
   - Fix: store every pane id of the tab at open (or try `tab.leaves()` in order) and rename the tab holding any
     of them.
3. **The stale-target rule has no test.** The report says a closed tab or pane is left alone, but
   `crates/core/src/workspace/tests/labels.rs` never closes the target while the prompt is open. The
   `epoch_pending` refusal in `rename.rs:19` is not tested either.
   - Scenario: a refactor that resolves the target by index or by "the focused tab at Enter" would rename the
     wrong tab, and every test would still pass.
   - Fix: add a test. Open RenamePane, close that pane (`close_pane`), focus another, Enter, and assert that no
     label changed. Add one assert that `run(RenameTab)` with `epoch_pending` opens nothing.
4. **The 64-char cut can leave a dangling ZWJ, and then `clean_label` is not idempotent.**
   `crates/core/src/models/tabs.rs:81-82`: `sanitize` keeps a ZWJ between two emoji *before* the cut.
   - Scenario: 62 × "a" + "👩‍💻" is cut after the ZWJ. The saved label ends in U+200D. On the next load
     `lenient_label` removes it, so the label after load differs from the one saved. A combining mark at the cut
     is split off the same way.
   - Fix: cut first, then `sanitize` (or run `sanitize` again after the cut). Add the case to the idempotence
     assert.
5. **The prompt field takes unlimited text and only cuts it on accept.** `crates/app-gpui/src/launcher.rs`
   (`prompt_popup`), `kit/text_field.rs` (`paste`).
   - Scenario: paste a 10 000-char line. The whole line shows and scrolls in the field, and Enter keeps only the
     first 64 chars with no hint.
   - Fix: cap the field at `MAX_LABEL` in prompt mode (a `max_chars` on `TextField`), or have the footer say
     "max 64".
6. **Labels are missing from Activity, notifications and the Undo Close notice.**
   - Where: `crates/core/src/models/activity.rs:161`, `workspace/program.rs:201` and `workspace/undo_close.rs:545`
     use `name_of`. The palette TABS row also ignores a pane-only label (`models.rs:327`).
   - Scenario: a pane renamed "server" still reads "zsh" in Activity, in its notification title and in
     "Reopened zsh", while its capsule says "server".
   - Fix: use `pane_title(session)` (and `tab_label` where a tab is meant) in those three places. Activity and
     notifications are the owner's call, because Rex's docs don't say. Logged in the report's "Later" for Undo
     Close.

## Not verified

- The gpui test and the gpui flow were not run here (no macOS). Run on the Mac:
  - `cargo test --test launcher rename_tab_and_pane_through_the_prompt`;
  - `cargo test --test flows no_keys_reach_ptys_from_new_chords`;
  - the hand check in the report.

## Verdict

**Ready to merge.** No finding is Critical or Important. Minors 1-4 are small and worth folding into a fix round
or the next batch. Minor 1 matters most, because it changes what Enter does for a common query.
