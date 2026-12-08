# Task G6: Rename Tab and Rename Pane through a palette prompt (report)

Branch `rx-g6`, worktree `D:/bai tap/22nd-rx-g6`, base gpui-port d1ae080. Not rebased; the controller merges.

## Design

- **Prompt mode (core `launcher.rs`).** New `Prompt { title, value, placeholder, confirm }` and `Confirm::{RenameTab, RenamePane} { worktree, pane }`. This is Rex's `rex.ui.input` pattern.
  - `Launcher::with_prompt(anchor, prompt)` opens the launcher as a prompt. The text starts as `value`.
  - `prompt()` returns the open prompt. `answer()` returns `(confirm, text)`.
  - In a prompt, `key()` only acts on Esc, which closes it. The arrow keys and Tab do nothing.
  - `placeholder` is one field beyond the brief. It shows the automatic title, which is what an empty answer leaves.
  - Workspace:
    - `launcher_rows` is empty while a prompt is open.
    - `launcher_set_query` stores the text without ranking.
    - `launcher_accept` closes the prompt and calls `rename(confirm, text)`.
  - `Outcome` and `Pick` are unchanged, so the egui code did not need to change.
- **What gets renamed.** `open_rename` (new `workspace/rename.rs`) targets the focused group's active tab, or that tab's focused pane. It is named by a pane id. If that tab or pane has closed by the time Enter is pressed, nothing changes.
  - Rename Tab: the field is prefilled with the tab label. The placeholder is the focused pane's title.
  - Rename Pane: the field is prefilled with the pane label. The placeholder is the header's title without a label.
- **Model.**
  - `Tab::label: Option<String>` and `Node::Leaf { label: Option<String> }`. Both use `serde(default, skip_serializing_if = "Option::is_none")`. Their lenient deserializer cleans the text again and turns a non-string into `None`, so a bad label never fails the layout.
  - Helpers:
    - `Node::leaf(pane, session)`;
    - `Tab::pane_label`, `session_label`, `set_pane_label`.
  - Old files load unchanged. An unlabeled layout writes no `label` key, so the v2 fixture saves back identical.
- **Sanitising.** `models::tabs::clean_label`:
  - C0, C1, DEL, U+2028 and U+2029 become spaces;
  - then `twenty2nd_term::program::sanitize` removes bidi and invisible characters; it keeps ZWJ emoji;
  - then the text is trimmed and cut to `MAX_LABEL = 64` characters;
  - if nothing is left it returns `None`, so an empty or blank answer clears the label.
- **Display order.** `display_title(label, info, program, shell)` uses the first that exists: user label, program title (E1), OSC title, session name.
  - `pane_title` passes the pane label, so the pane header follows this order.
  - `tab_info.title` uses the tab label, then the focused pane's `pane_title`. The capsule, sidebar tab rows (F2) and drag ghost all read `tab_info.title`, so they all follow.
  - The palette's TABS rows show the tab label when there is one, so a renamed tab can be found by its name.
  - While Waiting, the capsule still shows the blocked message (P47), as before.
- **egui.** Labels are shown only with `Features::full_palette`; the gate is in `WorkspaceCore::pane_label` and `tab_label`.
  - egui (`Features::NONE`) shows none, and the two commands do nothing there.
  - egui does rewrite `layout.json`, through the shared core's `layout::save`. Labels are fields of the serde structs, so they round-trip. A test saves and loads with `Features::NONE`.
- **Where labels survive (decided):**
  - **Undo Close.** A closed tab is restored from its own copy. The pane ids are renumbered, but the labels sit in the leaves, so they come back. A closed pane carries `pane_label` in `Closed::Pane` and gets it back beside its neighbour, or in a tab of its own.
  - **Rebuild (F1).** The saved tree is kept, and only the sessions change, so labels stay.
  - **Moving a pane.** The label is in the leaf, so it moves with the pane. Today the only such move is Undo Close putting a pane back.
  - **Split.** The old pane keeps its label and the new pane starts with none.
- **Commands.** `RenameTab` and `RenamePane` ("Rename tab" / "Rename pane") are palette-only GPUI_ONLY commands. They are appended at the end of every append point:
  - the enum, `GPUI_ONLY` and `PALETTE`;
  - the hint and `chord_for` arms (none);
  - `IDS` (`rename_tab`, `rename_pane`) and its golden list;
  - `PALETTE_ONLY` (now 10);
  - the gpui `actions!` and `command_table!`;
  - the `matches!` guard in `flows.rs`.

  They are gated on `full_palette`, so there is no new flag and the count test stays at 16. G5 may also append, so expect a textual conflict for the controller.
- **Debug info.** `diagnostics.rs` is unchanged, because it never reads the layout. A test checks that labels are absent from Copy Debug Info.
- **gpui.** `LauncherView` in a prompt shows a caption (the prompt's title), the same `TextField` and a footer: "↵ rename (empty clears)   esc cancel". It has no list.
  - `open()` prefills the field with the value and selects all of it, so typing replaces it and → keeps it. It also sets the placeholder.
  - `TextField` gained `set_placeholder` and `select_all_text`.
  - Outside clicks and the window losing focus cancel the prompt, as they close the launcher.

## Commits

- `96268b9` G6: Rename Tab and Rename Pane through a palette prompt (Rex parity)

## Tests (red → green)

Red: the core test build failed to compile (105 errors): no `Prompt`/`Confirm`/`clean_label`/`MAX_LABEL`, no `Tab::label`/`pane_label`, no `RenameTab`/`RenamePane`, and `display_title` had the old arity.

On the first green run, `labels_survive_a_rebuild` failed: label `None`. Its rig used non-existent worktree directories, so the rebuild dropped the panes. I moved it to `epoch.rs` as `rebuild_keeps_labels` on `RealTree`, where it passes. Green:

- `models::tabs`:
  - `user_label_beats_every_automatic_title` (display order; a blank label falls through);
  - `labels_are_cleaned_and_capped`.
  - The existing `display_title` tests were updated to the new arity.
- `workspace::panes`:
  - `labels_round_trip_and_stay_optional`: old JSON, no keys when unset, a hand-edited label is cleaned, a non-string is dropped;
  - `split_and_close_keep_labels_on_their_panes`.
- `workspace::layout::labels_are_optional_in_the_layout`: the v2 fixture loads unlabeled and saves back identical, with line endings normalized so it runs on Windows. Labels are written and read back.
- `launcher::prompt_mode_answers_with_the_text`.
- `workspace::tests::labels`:
  - `rename_tab_prompts_prefilled_and_enter_sets_the_label`;
  - `escape_cancels_and_empty_clears`;
  - `labels_are_cleaned_and_capped`;
  - `pane_label_names_its_header_and_the_tab_while_focused`: tab label beats pane label on the capsule, sidebar rows, palette TABS rows;
  - `labels_are_ignored_and_commands_inert_without_the_feature`: egui; also a save and load keeps them;
  - `labels_save_and_load_with_the_layout`;
  - `labels_never_reach_debug_info`;
  - `labels_survive_undo_close`: whole tab, and one pane.
- `workspace::tests::epoch::rebuild_keeps_labels`.
- Golden lists updated: `ids_are_pinned` (IDS), `PALETTE_ONLY`.

## Gate (Windows, `CARGO_TARGET_DIR=22nd-targets/g6`)

- `cargo fmt --all -- --check`: ok at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core`: 982 passed, 8 failed. The 8 are exactly the known G30 Windows failures (shim env, daemon_exe_is_sibling, lock, login path, settings fixture, layout fixture ×2, rebuild plan).
- egui app tests: not run. egui code is untouched; it builds in the workspace clippy, and its paths are gated by `Features::NONE`.
- gpui cross-clippy (`aarch64-apple-darwin`, `gpui-mac-check`): clean, Finished.

## Run on the Mac

- `cargo test -p twenty2nd-core labels rename prompt_mode display_title` (with LF, `layout_fixture_round_trips_bytes` and `layout_pane_cwd_is_optional` should pass too: labels add no key).
- app-gpui:
  - `cargo test --test launcher rename_tab_and_pane_through_the_prompt` (new);
  - `cargo test --test flows no_keys_reach_ptys_from_new_chords`;
  - then the full GPUI gate.
- **Hand check:**
  1. ⌘K, type "rename tab", Enter. The palette becomes a one-line field titled RENAME TAB, with the automatic title as its placeholder. Check that it reads well anchored under the focused group (research §4).
  2. Type "auth" and press Enter. The capsule and the sidebar tab row say "auth".
  3. ⌘K "rename pane", type "server", Enter. The pane header says "server".
  4. Quit and relaunch, and do one daemon restart. Both labels persist.
  5. ⌘K "rename tab", ⌫, Enter. The capsule falls back to the pane or program title.
  6. Paste a 100-character name. It is cut to 64, and the capsule and header ellipsize it without overflowing.
  7. Close the tab, then ⇧⌘T. The labels come back.

## Later

- Context-menu "Rename…" on the capsule and the pane header (G9, owner's call), and a double-click on the capsule to rename (Rex does not document this).
- The Undo Close notice ("Reopened zsh") still names the session, not the label.
- No menu-bar entry (F7) for Rename Tab / Rename Pane.

## Fix round 1

Commits:
- `c4fcc67`: merge of gpui-port at 3fe4dc4 (G7). The merge was clean; G5 had not landed yet, so there was no append conflict.
- `967cd48`: the fixes below, from `task-G6-review.md`.

Fixes:
- **M1. A renamed tab is still found by its name.**
  - `launcher::Entry` gained an `alias` field. It is searched the same way as the label but never shown.
  - `rows_with` scores the label and the alias, and keeps the better score.
  - A renamed tab's row shows the label and keeps its session name (`claude`, `zsh`) as the alias. An unlabeled tab has no alias.
  - The frozen `rows_today` test copy is unchanged.
  - Test: `a_renamed_tab_is_still_found_by_its_name`. Both `claude` and `auth` select the renamed Claude tab, and its row shows "auth".
- **M2. Rename Tab targets the tab.**
  - `Confirm::RenameTab { worktree, panes }` now holds every pane the tab had when the prompt opened.
  - `rename` labels whichever tab still holds any of those panes.
  - Test: `rename_tab_survives_its_focused_pane_closing`.
- **M3. Tests for the edge cases.** `a_closed_target_is_left_alone_and_an_unknown_epoch_refuses` covers three cases:
  - a pane closed while its prompt is open: no label is set anywhere;
  - a tab closed while its prompt is open: nothing anywhere;
  - `epoch_pending`: neither prompt opens.
- **M4. The cut no longer splits a character cluster.**
  - When the 64-character cut falls inside a cluster, the start of that cluster is dropped too. A cluster continues with a combining mark, ZWJ, a variation selector (VS1–16) or a skin tone.
  - A trailing ZWJ is always removed.
  - The cut label is idempotent, so it survives a save and load unchanged.
  - This uses `unicode_normalization`, which core already depends on.
  - Test: extra cases in `labels_are_cleaned_and_capped`: a ZWJ emoji, e+U+0301, 👍+skin tone, and a whole cluster inside the cap.
- **M5. No cap while typing.** `TextField` has no maximum length, so per the instruction the field is left uncapped. Accept still cuts to 64.
- **M6. Left for later.**
  - Labels are not yet used in Activity, notification titles, the Undo Close notice ("Reopened zsh") or for a pane-only label in the palette's TABS row. Those still use `name_of`.
  - Activity and notifications are the owner's call (Rex's docs are silent).

Gate (Windows):
- fmt passes at the root and in app-gpui.
- `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- `cargo test -p twenty2nd-core`: 995 passed, 8 failed. The 8 are the known G30 Windows failures.
- gpui cross-clippy is clean.

Later (added):
- M5: a `max_chars` on `TextField` so the prompt stops at 64 while typing.
- M6, as above.
