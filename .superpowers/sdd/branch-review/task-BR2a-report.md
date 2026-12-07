# Task BR2a report (G33, G34)

Branch `rx-br2a` (worktree `D:/bai tap/22nd-rx-br2a`), base `a1aa5c6` (rx-br1).

## Commits

- `1aa4260` core: the undo hint goes with its item; a refused park under a pending ⇧⌘T is gone (G33, G34)

Only `crates/core/src/workspace/undo_close.rs` and `crates/core/src/workspace/tests/undo_close.rs` changed.
There is no new Command, setting or protocol variant. egui (`Features::NONE`) is unchanged, because
`expire_undo` and `undo_close` return early when `undo_close` is off.

## Fixes

- **G33 (fixed).** `expire_undo` now clears `message` and `info_message` when two things are true: the
  stack's newest item (the one the hint names) is past its deadline, and the message is still the
  Info hint. The Info hint means `message == info_message`, starting with `Closed ` and ending with
  ` — ⇧⌘T to undo`. An older item expiring leaves a newer item's hint alone, and any other message is
  never cleared. ⇧⌘T afterwards still says "… is gone" (`undo.expired` is unchanged).
- **G34 (fixed).** `UndoState::want_undo` is now `Option<String>`: the label of the newest close still
  parking when ⇧⌘T came, taken from `Parking::label`, which uses the tab's focused session or else the
  last pane asked. A new field, `want_parked`, is set when `finish_park` turns a park into an item
  while an undo is queued. When the parks have answered, `poll_undo` runs `undo_close()` only if
  `want_parked` is set. Otherwise it shows `"{label} is gone"` through `set_info`, so it is Info and
  uses the existing wording. The older item stays on the stack, and nothing is unparked.

## Tests (red, then green)

In `crates/core/src/workspace/tests/undo_close.rs`:

- `undo_hint_goes_when_its_item_expires`. Before the fix it failed at the `message == None` check: the
  status line still showed `Some("Closed … — ⇧⌘T to undo")` after the expiry. It passes now. It also
  checks that an older item's expiry keeps the newer item's hint, and that a non-hint message survives
  an expiry.
- `undo_while_parking_a_refused_park_is_gone`. Before the fix it failed with "the older item was not
  reopened", because an `Unpark` of the older item was issued. It passes now. It also checks that the
  refused session is killed, that the stack keeps the older item, and that the message is
  "… is gone" shown as Info.

All 38 `undo` tests in core pass, including `undo_while_parking_waits_for_the_park` and
`undo_prefers_the_close_still_parking`.

## Gate (Windows host, target dir `D:/bai tap/22nd-targets/br2a`)

- `cargo fmt --all -- --check`: OK
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no warnings
- `cargo test -p twenty2nd-core`: `test result: FAILED. 746 passed; 8 failed`. The 8 failures are
  exactly the G30 core list: settings_fixture_round_trips_bytes, layout_fixture_round_trips_bytes,
  layout_pane_cwd_is_optional, daemon_exe_is_sibling, shell_spec_adds_shim_env,
  a_tool_on_the_login_path_counts_as_installed_without_its_config_dir, plan_covers_every_leaf_in_order,
  lock_refuses_second_holder.
- No cross-clippy was run. Only core changed, every change is private to `undo_close.rs` (no public API
  changed), and app-gpui does not touch these fields.

## Run on the Mac

Nothing is owed for this task. Both tests are core tests and ran here. The usual full gate on the Mac
covers them too.

## Not done: stale `TODO(N2)` (for KNOWN-GAPS, suggested G38)

`crates/core/src/workspace/focus_history.rs:191`: in `navigate` (focus back/forward), the comment
`TODO(N2): swap this select + focus_pane block for focus_session when N2 lands` is stale, because N2
has landed. The dedupe was left alone because the behaviour is not identical:

- `WorkspaceCore::focus_session` (`tabs_ops.rs:61`) looks up a session id. `navigate` has a
  `FocusSpot` with a pane id, so it would first need a pane-to-session lookup.
- `focus_session` closes CHANGES, and `navigate` does not. (Setting `wt.focused` is the same in both,
  because `focus_pane` sets it.)

Fix later: either delete the TODO, or make `navigate` call `focus_session`, after deciding whether
back/forward should close CHANGES and adding a test for that.

## Fix round 1

The review (`task-BR2a-review.md`) was Ready with three minors. All three are fixed in commit `4078bc7`
on `rx-br2a`.

1. **G34 with several parks (Minor 1).**
   - `UndoState` now has `last_asked: Option<(SessionId, String)>`, which `try_park` sets for every new
     park. A pending ⇧⌘T copies it into `want_undo`, so the undo aims at the newest close.
   - `finish_park` sets `want_parked` only when that exact session parked.
   - When the parks have answered, `poll_undo` does one of two things:
     - If the target parked, it raises the target's item to the top (`UndoStack::raise`) and runs
       `undo_close`.
     - Otherwise it shows `"{label} is gone"` and reopens nothing.
   - A second ⇧⌘T aimed at a newer close resets `want_parked`.
   - `Parking::label` is gone, which also fixes the wrong label when both parks are refused.
   - The raise is needed because a one-tab batch pushes its per-pane items in leaf order. Without it,
     ⇧⌘T after closing c and then b, with both parked, reopened c.
2. **G33 when the stack empties another way (Minor 2).**
   - A new helper, `clear_undo_hint`, clears the message only while it is still the Info
     "Closed … — ⇧⌘T to undo" hint. Three paths call it:
     - `expire_undo`, which now treats an empty stack as "the newest item is gone"
       (`is_none_or`).
     - `undo_on_new_epoch`. With `rebuild_layout` on (gpui), `on_new_epoch` returns before it would
       set its own "daemon restarted" message, so the hint stayed.
     - `undo_forget_worktree`, when the stack's newest item belongs to the deleted worktree, even if
       older items of other worktrees remain.
3. **Exact labels (Minor 3).** The tests give sessions distinct titles (`Rig::name`).
   `undo_while_parking_a_refused_park_is_gone` now asserts `"bee is gone"`.

The fake backend gets a per-session `refuse_park` set. It is test-only, and its Default is empty.

### Tests (all in `crates/core/src/workspace/tests/undo_close.rs`)

| Test | Before the fix | After |
|---|---|---|
| `pending_undo_newest_refused_older_parked_one_tab` (c, then b; b refused) | message `""`: c was reopened | "bee is gone", c stays on the stack, no unpark |
| `pending_undo_both_refused_one_tab` | "sea is gone" | "bee is gone", nothing reopened |
| `pending_undo_both_parked_reopens_the_newest_one_tab` | unpark `[c]` | unpark `[b]`, c stays on the stack |
| `pending_undo_newest_refused_two_tabs` (c in T1, d in T2; d refused, then both park) | message `""`: c was reopened | "dee is gone"; when both park, unpark `[d]` |
| `undo_hint_goes_with_a_new_epoch_or_its_worktree` | the hint stayed after `undo_forget_worktree` | cleared; another message stays |
| `undo_while_parking_a_refused_park_is_gone` (tightened) | — | exact "bee is gone" |

The epoch part of the new G33 test calls `undo_on_new_epoch` directly. The full restart flow without
`rebuild_layout` already overwrote the hint with its Warning, so that part was green before the fix.
Its red run came from the worktree part.

**Noticed, outside G34 and left alone:** when c and b of one tab are closed inside one park round trip
and then reopened, b comes back in a tab of its own. Its place is taken from the batch's a | b | c
snapshot, where its sibling c is closed too. When the closes are sequential (each park answered first),
the split comes back as before. The both-parked test therefore checks only that b is back and c is not.

### Gate (Windows host)

- `cargo fmt --all -- --check`: OK
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished`, no warnings
- `cargo test -p twenty2nd-core`: `test result: FAILED. 751 passed; 8 failed`. The 8 failures are the
  same G30 list as above. The `undo` subset (43 tests) passed in 3 out of 3 runs.
- Run on the Mac: nothing new. app-gpui only uses `FakeBackend::default()`, which still compiles with
  the new field.

### TODO(N2) (G38 text): two more differences, from the review

- `focus_session` refuses provisional (placeholder) sessions. `navigate` focuses a placeholder's pane.
- `navigate` selects `spot.worktree` even when the pane is not found. `focus_session` changes nothing
  then, and it searches every worktree, not only the spot's.

Both support leaving the code as it is.
