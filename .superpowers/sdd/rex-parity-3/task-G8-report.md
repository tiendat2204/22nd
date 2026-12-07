# Task G8: Autobalance Splits (Rex parity, row 9)

Branch `rx-g8`, worktree `D:/bai tap/22nd-rx-g8`. Commits: `46a2878` (feature) and `07fa3fe` (merge of gpui-port
533d9f1, which brings in G5 and G6). Written on Windows and cross-checked. The gpui test is written but has NOT run;
it needs a Mac run.

Rex doc (`reference/mac-settings`, Interface › Splits & Focus): "Evenly resize a tab's panes when one opens or
closes, keeping dividers you drag."

## Design

### Built

- **Setting.** `Settings::autobalance_splits: bool` is off by default. Rex does not document its default, so off is
  an inference that keeps today's behaviour. It is not written while off, so the settings fixture stays
  byte-identical.
  - It shows as an "Autobalance splits" toggle row on the gpui Interface page, after "Resume agents". The row label
    is a gpui-only `settings_nav::AUTOBALANCE_SPLITS` in `INTERFACE_EXTRA_LABELS`, so egui's search index does not
    change.
  - The full palette gets "Toggle autobalance splits" through the new `BoolKey::AutobalanceSplits`.
  - Copy Debug Info prints the line `autobalance_splits: on|off`.
- **Feature flag.** `Features::autobalance_splits` is on in `GPUI` and off in `NONE`. Autobalance runs only when the
  flag AND the setting are both on (`WorkspaceCore::autobalance_on`). So egui never autobalances, even if someone
  hand-edits the key on. `gpui_only_commands_each_have_a_flag` now counts 18: gpui-port's 17 (including G5's
  `standard_chords`) plus this one.
- **Drag mark.** `Node::Split` gains `user_sized: bool`, stored as `#[serde(default, skip_serializing_if = Not::not)]`.
  Ratios already persist in layout.json (`balanced_ratios_persist`), so the mark persists too. It is optional: old
  files load unmarked, and an unmarked tree saves exactly as before.
  - A divider drag goes through `drag_pane_divider` to `Tab::drag_ratio`, which sets the ratio and the mark. This
    happens only with the feature flag on. Without it (egui), the drag uses the plain `set_ratio` as before, so egui's
    layout.json never gets the key.
  - With the flag on, a drag is marked even while the setting is off. Turning the setting on later then keeps the
    divider you dragged before.
- **Autobalance.** `Tab::autobalance()` balances like `Tab::balance()`, except that a split marked `user_sized`
  keeps its ratio. Its halves, and every other split, are still evened by the same span-weighted rule. It runs at
  three points:
  - after a successful split (`WorkspaceCore::split`; ⌘D, ⇧⌘D and Split Best Fit all go through it);
  - after a pane leaves a tab (`forget_pane`). This is the single path for a confirmed kill, a confirmed Undo Close
    park, a cancelled or failed shell start, and sessions lost on undo;
  - after Undo Close puts a pane back beside its siblings, which counts as a pane opening. A whole tab brought back
    keeps its own ratios.
- **Close and marks.** The close code was not changed. When a close collapses a split, that split disappears and so
  does its mark. The sibling subtree moves up with its own marks. A parent that survives (same split, one half
  smaller) keeps its mark. This matches "keeps its flag only if it is still the same split".
- **Manual Balance Splits.** It still balances every split, and now also clears every mark. It returns true when it
  cleared a mark, so the layout is saved. This is my choice: I read "Balance" as an explicit reset. That is an
  inference; Rex does not document how the two interact.

### Left out, and why

- No autobalance on load or reconnect (`reconcile`, `dedupe`), or when rebuild drops panes (`apply_rebuild`). These
  restore a saved shape rather than open or close a pane in front of you.
- A pane brought back by Undo Close does not get back the drag mark of the split it left. `Place` does not record
  the mark.
- Like manual Balance, autobalance is not clamped to the drag range or to `MIN_PANE`. In a balanced tree a split
  never makes a pane smaller than the split's own size check allowed. With dragged splits pinned, the rest of the
  tree can come out uneven, but no pane gets narrower than plain halving would make it.

## Files

- `crates/core/src/workspace/panes.rs`: `user_sized`; `Node::balance(keep_dragged)`; `Tab::autobalance`,
  `Tab::drag_ratio`; tests.
- `crates/core/src/workspace/tabs_ops.rs`: `autobalance_on`, autobalance in `split`, marking in
  `drag_pane_divider`.
- `crates/core/src/workspace/closing.rs`: autobalance in `forget_pane`.
- `crates/core/src/workspace/undo_close.rs`: the new field in its patterns and constructors; autobalance after a
  pane is restored.
- `crates/core/src/prefs/settings.rs`, `crates/core/src/prefs/actions.rs`, `crates/core/src/settings_nav.rs`,
  `crates/core/src/diagnostics.rs`, `crates/core/src/features.rs`: the setting, the palette toggle, the label, the
  diagnostics line, the flag.
- `crates/core/src/workspace/layout.rs`: layout round-trip test.
- `crates/core/src/workspace/tests/groups.rs`, `crates/core/src/workspace/tests/undo_close.rs`: core flow tests.
- `crates/app-gpui/src/settings_window/pages/interface.rs`: the toggle row.
- `crates/app-gpui/tests/settings_window.rs`: the gpui test.

## Tests

On TDD order: I wrote the `panes.rs` field and `autobalance` together with their tests, not strictly test-first.
The new tests could not compile before the API existed. Each test below now passes on Windows except the gpui one.

- `panes.rs`:
  - `autobalanced_splits_give_thirds`: splitting twice gives 3 equal columns.
  - `plain_splits_still_halve_the_focused_pane`: with autobalance off, the result is 396 / about 194 / about 194, as
    today.
  - `a_dragged_divider_survives_autobalance`: covers splits on both sides of the dragged divider, and checks that a
    plain `set_ratio` does not mark.
  - `close_then_autobalance_evens_the_rest`: 4 equal panes, close 1, then 3 equal panes.
  - `close_keeps_a_mark_only_on_the_same_split`: a collapsed split drops its mark; a split that moved up or survived
    keeps its own.
  - `manual_balance_clears_drag_marks`.
  - `drag_marks_round_trip_and_are_optional`: the JSON has the key only while marked, and pre-G8 JSON loads.
- `layout.rs`: `layout_drag_marks_are_optional`. The v2 fixture is parsed, not byte-compared, so the test also runs
  on CRLF. It loads unmarked and saves without the key; a dragged tab saves and loads back.
- `tests/groups.rs`:
  - `autobalance_splits_evens_on_split_and_close_keeping_dragged_dividers`: the full flow through `WorkspaceCore` —
    ⌘D twice, drag, ⌘D, ⌘W, then Balance Splits.
  - `without_autobalance_splits_halve_and_drags_are_unmarked`: setting off; then no feature (egui) with the setting
    on.
- `tests/undo_close.rs`: `undo_close_autobalances_the_restored_pane`, with the setting on and off.
- Settings and palette: `autobalance_splits_defaults_off_and_is_not_written_off`, plus updates to
  `every_bool_and_enum_setting_has_entries`, `settings_fields_are_covered`, `extra_labels_are_the_gpui_rows`,
  `report_has_no_home_token_email_or_path` and `gpui_only_commands_each_have_a_flag`.
- gpui (written, NOT run): `settings_window.rs` `autobalance_splits_toggle_writes_settings`.

## Gate (Windows, after the merge of gpui-port at 07fa3fe)

- `cargo fmt --all --check`, root and `crates/app-gpui`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: ok.
- `cargo test -p twenty2nd-core --no-fail-fast`: 1040 passed, 8 failed. The 8 are exactly the known G30 failures:
  `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`,
  `a_tool_on_the_login_path…`, `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`,
  `layout_pane_cwd_is_optional`, `plan_covers_every_leaf_in_order`.
- `cargo test -p twenty2nd-ui --no-fail-fast`: 1 failure, `fallback_covers_vietnamese` (fonts). It is already known
  in KNOWN-GAPS ("font fallback on this Windows host") and has nothing to do with this change.
- The two known failures the brief named (`typing_filters_tabs_worktrees_and_commands_across_worktrees` and
  `whole_app_audit_at_scales`) are in the egui package `twenty2nd`, not `twenty2nd-ui`.
  `cargo test -p twenty2nd --no-fail-fast`: 373 passed, exactly those 2 failed.
- gpui cross-clippy in `crates/app-gpui`, with
  `CARGO_TARGET_DIR=".../gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  ok.
- The same gate also passed before the merge, on 46a2878: core 1009 passed with the same 8 failures, and the egui
  and ui results were the same.

## Merge notes

- `features.rs`: both flags kept, gpui-port's `standard_chords` first and `autobalance_splits` after; the count is 18.
- `layout.rs`: G6's `labels_are_optional_in_the_layout` comes first, then G8's `layout_drag_marks_are_optional`.
- G6's tab label is on `Tab` and its pane labels are on `Node::Leaf` (`label`). `user_sized` is on `Node::Split`,
  so the optional fields do not overlap. (Corrected in fix round 1; the first version wrongly said labels were only
  on `Tab`.)

## Run on the Mac

- The tests: `cargo test --test settings_window autobalance_splits_toggle_writes_settings` (in `crates/app-gpui`),
  plus the full GPUI gate from the handoff.
- Hand checks:
  1. Settings › Interface: "Autobalance splits" is off. Turn it on; `settings.json` gains `"autobalance_splits": true`.
     Turn it off; the key goes away.
  2. With it on, press ⌘D three times in one tab: 4 equal columns. Without it: half, quarter, eighth, eighth.
  3. Drag the first divider to about 25%, focus the last pane and press ⌘D. The dragged divider stays where it was
     and the other panes share the rest equally. Quit and relaunch: it is still kept (`user_sized` is in layout.json).
  4. Press ⌘W on one pane: the remaining panes even out, and the dragged divider stays.
  5. Palette › Balance Splits: everything is even, including the dragged divider. The next ⌘D moves it too.
  6. The palette's "Toggle autobalance splits" flips the setting.
  7. With Undo Close on, close a pane and press ⇧⌘T: the tab is evened again.

## Later

- Restore a split's drag mark when Undo Close puts its pane back (add the mark to `Place::Beside`).
- Decide whether `reconcile` or rebuild dropping panes should autobalance.
- Rex's real default and its interaction with manual Balance are unknown; check them if Rex documents either.

## Fix round 1 (commit `9872252`)

Review: `task-G8-review.md`. Verdict was "needs fixes (I1)".

### I1: a nested dragged divider moved

Fixed. ⌘D nests, so most dividers are nested. The first version pinned only the dragged split's own ratio. Its
parents were still evened by pane count, so the divider moved on screen and could push a pane under the minimum.

How autobalance works now (`Node::autobalance`, `pinned_sizes` in `panes.rs`):
- Each run of same-direction nested splits is one row.
- A row with no dragged divider is evened by pane count, exactly as Balance Splits does. So an undragged tab gets the
  same ratios as before.
- In a row with dragged dividers:
  - every dragged divider stays at its on-screen position;
  - the panes between two dragged dividers, or between one and the row's end, share that space evenly, after the
    divider widths are taken out;
  - every ratio in the row is recomputed from those sizes, the dragged splits' own ratios included.
- Then each pane or cross-direction block in the row is autobalanced from its old place to its new one.
- If balancing an outer row changes an inner row's length, the inner row's dragged dividers are scaled with it.
- A recomputation that moves nothing (only float noise) puts the exact previous ratios back. So repeated runs do not
  drift, and they report "no change".

Closes:
- A close moves dividers by itself: the closed pane's sibling takes its space and carries its dividers along.
- `Tab::autobalance_from(before, area)` therefore pins each dragged divider where it was BEFORE the close.
- The divider is found again by the panes on each side: the split whose two halves start with a pane from the old
  `a` side and a pane from the old `b` side.
- Splits and Undo Close move no dividers, so they use the current layout (`Tab::autobalance(area)`).

Autobalance now needs the tab's on-screen area (`WorkspaceCore::tab_area`):
- for the selected worktree, the group's pane area from the last frame;
- otherwise, the whole pane area. The window is the same size whichever worktree shows.

The report's earlier claim "no pane narrower than plain halving" was false; it is now pinned by a test.

New tests in `panes.rs`:
- `a_nested_dragged_divider_stays_put_when_a_pane_opens`: A | (B | C), drag `[true]`, split A. The divider's x is
  unchanged (within 1e-3), and A, A′ and B are equal. Splitting C keeps it too. A second run changes nothing.
- `a_nested_dragged_divider_stays_put_when_a_pane_closes`: A | (B | (C | D)), drag C|D, close B. The test checks that
  the close itself moved the divider (by more than 50 pt), and that `autobalance_from` puts it back.
- `autobalance_does_not_squeeze_a_pane_beside_a_dragged_divider`: the review's 1800 pt scenario. C keeps its width,
  and no pane is narrower than min(MIN, what plain halving gives).
- `a_dragged_divider_stays_put_across_directions`: (A | (B | C)) / D. The test splits D sideways and C downwards,
  then drags a Down divider nested in a Right block. Every dragged divider stays put, and the rows and new splits
  are evened.

New test in `tests/groups.rs`: `autobalance_keeps_a_nested_dragged_divider_through_splits_and_the_sessions_poll`. It
runs the same flow through `WorkspaceCore`: drag `[true]`, split B, then drop B′'s session from the poll.

`a_dragged_divider_survives_autobalance` was updated. Rows that contain a drag are now evened pixel-exactly, so its
ratios are checked as near values and as widths, not as exact ratios.

### M3: a pane removed by the sessions poll

Done; it was cheap. `apply_sessions` now calls `autobalance_shrunk(&before)`, which `forget_pane` also uses. That
helper autobalances every tab whose pane count dropped since `before`, finding each tab by a pane it still holds. It
pins dragged dividers where they were in `before`.

### M4

Corrected above, in "Merge notes".

### M2: kept as is

With the feature on (gpui), a drag writes `"user_sized": true` even while the setting is off. That is deliberate:
the mark records that you placed this divider, so switching Autobalance on later respects dividers you dragged
before. Behaviour and ratios do not change while the setting is off, and older builds ignore the field. egui never
writes it.

### M1: left as later

Undo Close does not bring back a split's drag mark. This is already listed under "Later".

### Gate (Windows, 9872252)

- `cargo fmt --all --check`, root and `crates/app-gpui`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: ok.
- `cargo test -p twenty2nd-core --no-fail-fast`: 1045 passed, 8 failed. The 8 are exactly the known G30 failures.
- `cargo test -p twenty2nd-ui --no-fail-fast`: only `fallback_covers_vietnamese` fails, which is known (fonts on this
  host).
- `cargo test -p twenty2nd --no-fail-fast`: 373 passed. Only the 2 known failures:
  `typing_filters_tabs_worktrees_and_commands_across_worktrees` and `whole_app_audit_at_scales`.
- gpui cross-clippy (aarch64-apple-darwin) in `crates/app-gpui`: ok.

### Mac hand checks added

1. With autobalance on, press ⌘D twice and drag the second divider.
2. Split the first pane: the dragged divider does not move.
3. Close a pane on either side: it still does not move.
4. Kill a pane's session from another client: its tab is evened again.

## Fix round 2 (commits `801742b` fix, `3b17c78` merge of gpui-port 1291d29)

Re-review: the "Re-review (fix round 1)" section of `task-G8-review.md`.

### R1: Undo Close moved a dragged divider (fixed)

- **Cause.** `restore` puts the pane back by wrapping the closed pane's sibling subtree. That moves any divider inside
  the subtree, and `autobalance(area)` then pinned dividers at their moved places.
- **Fix in `finish_unpark`.** When Autobalance is on, the worktree's tabs are copied before `restore`. The host tab is
  then autobalanced with `autobalance_from(<the same tab before>, area)`. The tab before is found by a pane both tabs
  share; a pane restored into a tab of its own falls back to `autobalance(area)`.
- **Pin lookup.** A pin is now found by ANY pane on each side of the split, not only by each half's first pane. A pane
  restored at a half's front no longer hides the split. Panes on both sides of a split have it as their lowest common
  split, so the match is unique.
- **Test.** `tests/undo_close.rs` `undo_close_keeps_a_dragged_divider_beside_the_restored_pane` runs the reviewer's
  scenario through `WorkspaceCore` on a 1000 pt area: A | (B | C), drag B|C to 0.3, close A, then ⇧⌘T.
  - Red before the fix: "after the undo: 978.7993 vs 822.6667".
  - Green after it.

### R2: clamp panic (fixed)

- `pinned_sizes` now uses `.max(lo).min(len_new.max(lo))` instead of `f32::clamp(lo, len_new)`, which panics when
  min > max.
- A zero-length or too-short row now gives zero-size slots instead of a panic.
- **Test.** `panes.rs` `autobalance_in_a_zero_area_does_not_panic` uses a row with two drags. It runs
  `autobalance` and `autobalance_from` in a 0×0 area and in a 10 pt area.

### Merge of gpui-port

G3 brought in the `links_open_apps` setting. In each conflict, gpui-port's entries come first and G8's after:
- `diagnostics.rs`: the destructure.
- `prefs/actions.rs`: the struct literal in `settings_fields_are_covered`.
- `prefs/settings.rs`: the field, the default and the load.
- `settings_nav.rs` tests: I dropped G8's stale `extra_labels(Page::Terminal) == [COPY_ON_SELECTION]` assert. G3's
  `[COPY_ON_SELECTION, LINKS_OPEN_APPS]` replaces it.

### Gate (Windows, after the merge, 3b17c78)

- fmt (root and `crates/app-gpui`): ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: ok.
- `cargo test -p twenty2nd-core --no-fail-fast`: 1066 passed, 8 failed. The 8 are exactly the known G30 failures.
- `cargo test -p twenty2nd-ui --no-fail-fast`: only the known `fallback_covers_vietnamese` fails.
- `cargo test -p twenty2nd --no-fail-fast`: 373 passed. Only the 2 known failures:
  `typing_filters_tabs_worktrees_and_commands_across_worktrees` and `whole_app_audit_at_scales`.
- gpui cross-clippy (aarch64-apple-darwin): ok.
- Before the merge, 801742b passed fmt and clippy, and the targeted autobalance and undo_close tests ran green.

### Mac hand check added

1. With Autobalance and Undo Close on, make A | B | C and drag the B|C divider.
2. Close A, then press ⇧⌘T: the B|C divider stays where it was.
