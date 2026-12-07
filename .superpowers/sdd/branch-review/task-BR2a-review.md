# Review of task BR2a (G33, G34)

Change: `git diff rx-br1...rx-br2a`, commit `1aa4260`. It touches `crates/core/src/workspace/undo_close.rs` and
`crates/core/src/workspace/tests/undo_close.rs`. Line numbers below are at `rx-br2a`.

## Verification

- `cargo test -p twenty2nd-core` (target dir `D:/bai tap/22nd-targets/review-br2a`, `CARGO_INCREMENTAL=0`):
  `746 passed; 8 failed`. The 8 failures are exactly the G30 list: shell_spec_adds_shim_env,
  daemon_exe_is_sibling, lock_refuses_second_holder,
  a_tool_on_the_login_path_counts_as_installed_without_its_config_dir, settings_fixture_round_trips_bytes,
  layout_pane_cwd_is_optional, layout_fixture_round_trips_bytes, plan_covers_every_leaf_in_order. Both new
  tests pass.
- The worktree is clean. Nothing was edited.

## Critical

None.

## Important

None.

## Minor

1. **G34: when the newest close is refused but an older close that was also still parking succeeds, ⇧⌘T
   reopens the older close.** `undo_close.rs:691` sets `want_parked` for any park that becomes an item
   while an undo is queued, not only for the park that ⇧⌘T was aimed at (`parking.last()` at
   `undo_close.rs:809`).
   - Scenario A (one tab): in a | b | c, close c, then close b before c's park answers. `try_park` joins
     both into one `Parking` (`undo_close.rs:533-540`). Press ⇧⌘T. c parks and b is refused, so
     `finish_park` builds a per-pane item for c, sets `want_parked`, and `poll_undo` reopens c. The user's
     newest close was b.
   - Scenario B (two tabs): close a pane in tab T1 (P1), then one in tab T2 (P2). Press ⇧⌘T while both are
     parking. P2 is refused and P1 is accepted, in either order, so P1 is reopened.
   - This follows the G34 fix as written ("keep want_undo only for parks that became items"), and the
     close that is reopened was itself still parking when ⇧⌘T came, so it is newer than anything on the
     stack. It is still the same symptom as G34 ("reopens an older item"), only rarer: both closes must
     fall inside one park round trip.
   - In scenario A the "… is gone" label is wrong when both parks are refused. `Parking::label`
     (`undo_close.rs:392`) uses the tab snapshot from the first close, whose focused pane is c, so the
     message says "c is gone" although the newest close was b. Both are gone, so the text is only half
     wrong.
   - Fix, if the stricter rule is wanted: record the session ⇧⌘T was aimed at (the last label's
     `SessionId` of `parking.last()`). Set `want_parked` only if that session is in `parked`, and name it
     in the "is gone" text. Otherwise, write down in the `want_undo` doc comment
     (`undo_close.rs:419-422`) that the newest pending close which *parks* wins. That would close G34 as
     designed. Not blocking.

2. **G33: the hint still outlives its item when the stack empties some other way.** `newest_gone`
   (`undo_close.rs:873-878`) is false on an empty stack.
   - Scenario: close a pane ("Closed zsh — ⇧⌘T to undo"), then the daemon restarts. `undo_on_new_epoch`
     (`undo_close.rs:859`) resets `UndoState`, so the stack is empty and the hint stays forever. ⇧⌘T then
     says "Nothing to undo". Deleting the hint's worktree has the same effect through
     `undo_forget_worktree` (if older items remain, the hint stays until the next one expires).
   - This existed before this change, and G33 only covers the timed expiry, so it is outside the gap as
     written.
   - Fix: `items.last().map_or(true, |e| e.deadline <= now)`. That is harmless while an unpark is on its
     way, because `finish_unpark` clears a `Closed …` message anyway. Alternatively, clear the hint in
     `undo_on_new_epoch` and `undo_forget_worktree`.

3. **The G34 test does not check which close is reported, and does not cover several parks.**
   `tests/undo_close.rs:664` asserts only `ends_with(" is gone")`. That would also pass with an empty
   label (`Parking::label` falls back to `unwrap_or_default`). In the rig every session probably has the
   same name, so a label check would also need distinct names to be useful.
   - Fix (optional): assert `!r.message().starts_with(" ")` or the exact label, and add a two-tab
     P1-accepted / P2-refused case once the rule in Minor 1 is decided.

## Checks asked for

- **Hint clearing is scoped correctly.**
  - It clears only when (a) the stack's newest item is past its deadline and (b) `message ==
    info_message`, starting with `Closed ` and ending with ` — ⇧⌘T to undo`.
  - Several items expiring at once: the check runs before `stack.expire`, so if the newest is among them
    it is cleared once, and `undo.expired` keeps the newest label for a later ⇧⌘T. If only older items
    expire, a newer hint stays.
  - The hint always names `items.last()` when it is set (`finish_park` sets it after pushing, with
    `last` = the last pushed label). This holds even when parks finish out of order, because the stack
    is in push order.
  - While the newest item is being unparked, `items.last()` is an older item. If that item expires, the
    hint is cleared early. That is harmless, because `finish_unpark` would clear it anyway.
  - Another message (a Warning, or an Info that is not the hint) is never touched.
- **`Notice::Info` and `info_message` stay consistent.** Both fields are cleared together, and only when
  they are equal. `status_model` (`models.rs:415-420`) then shows no notice, which the test checks
  (`notices == []`). The G34 "… is gone" goes through `set_info`, so it is Info, as the other undo
  notices are.
- **Redraw.** gpui's pump redraws on a change to `Seen.status` (`app-gpui/src/shell/pump.rs:39-79,
  190-191`), which includes the notices. A hint cleared to `None` therefore repaints even though
  `tick.messages` is empty. The tick wakes at the item's deadline (`expire_undo`'s return value). The
  hint goes within one turn.
- **G34 logic.**
  - The label comes from `parking.last()` at ⇧⌘T time.
  - `want_parked` is set only after `finish_park`'s early returns (epoch mismatch, nothing parked). It is
    taken together with `want_undo` in `poll_undo`, so it cannot be left set.
  - With a partial refusal inside one parking, the parked panes become items and are reopened. With
    every park refused, the result is "… is gone" and the older stack item is untouched, which is what
    the test shows.
  - When a park is accepted after a refusal, it wins (Minor 1).
  - When `forget_worktree` drops the wanted parking, the result is now "… is gone" instead of reopening
    an older item, which is an improvement.
  - Pressing ⇧⌘T twice while parking still overwrites the label and runs one undo. That was already the
    case.
- **egui `Features::NONE`.** It is unchanged and undo-close is not active there:
  - `Features::NONE.undo_close == false` (`features.rs:39`).
  - `expire_undo` and `undo_close` return early.
  - `poll_undo` runs only under `features.undo_close` (`closing.rs:79-81`).
  - `kill` parks only with the flag on (`closing.rs:52`).
  - `crates/app` never references undo-close.
- **Would the tests fail without the fix?** Yes, by reading the code:
  - `undo_hint_goes_when_its_item_expires`: before the fix, `expire_undo` never touched `message`, so
    `assert_eq!(r.core.message, None)` fails. Its later parts catch the two easy wrong fixes: clearing on
    any expiry (the newer hint must stay) and clearing any message (the Warning must stay).
  - `undo_while_parking_a_refused_park_is_gone`: before the fix, `want_undo: bool` ran `undo_close()`,
    which popped c and issued `Call::Unpark`, so the "older item was not reopened" assertion fails. The
    implementer reports the same red results.
  - The timing in the G33 test (a 1 s window, then checking "before the deadline") follows the existing
    tests at `tests/undo_close.rs:238` and `:251`. The mock park answers in milliseconds, so this is not
    flagged.
- **The TODO(N2) reasoning is sound.** `focus_session` (`tabs_ops.rs:61`) takes a `SessionId` and
  `navigate` has a pane, and `focus_session` closes CHANGES while `navigate` does not. The report missed
  two more differences, both of which support leaving the code alone:
  - `focus_session` returns false for provisional (placeholder) sessions. `navigate` focuses a
    placeholder's pane.
  - `navigate` selects `spot.worktree` even when the pane is no longer found. `focus_session` changes
    nothing then, and searches every worktree rather than the spot's.

  Leaving it for a separate gap (suggested G38) is right.

## Verdict

**Ready.** No Critical or Important findings. Minor 1 is a choice to make for G34: accept the rule as
implemented and document it, or narrow it to the session ⇧⌘T was aimed at. Minors 2 and 3 are optional
follow-ups.

## Re-review round 1 (commit 4078bc7)

Diff: `git diff 1aa4260..4078bc7`. It touches `undo_close.rs`, `tests/undo_close.rs` and
`fake_backend.rs`. Line numbers below are at 4078bc7.

### Verification

- `cargo test -p twenty2nd-core` (target `D:/bai tap/22nd-targets/review-br2a`): `751 passed; 8 failed`.
  The 8 failures are the same G30 list as before. All 5 new and changed undo tests pass. The worktree is
  clean at 4078bc7.

### The specific checks

1. **Raising the item to the top does not wrongly reorder others.**
   - `UndoStack::raise` (`undo_close.rs:473`) removes one entry and pushes it, so every other item keeps
     its relative order, whatever its worktree.
   - `poll_undo` (`:591`) calls `undo_close()` right after the raise, and that pops the raised entry. The
     net effect is "remove the target item", the same as popping it from the top.
   - In a multi-pane tab close where every pane parks, the item is one `Closed::Tab` that holds every
     session, so `raise` moves the whole tab. In a one-tab batch, each `Closed::Pane` is its own entry,
     and only the target moves.
   - An entry stays raised without being popped only when `undo_close` bails out:
     `refuse_while_pending`, or `epoch == None` in `pop_entry`. It is then the newest close anyway, so
     the order is still correct.
   - The aim relies on `kill_jobs` being a single, in-order worker (`jobs.rs:1-14`). While any park is
     pending, the last-asked session's park is pending too. So `last_asked` (`:536`) always names a
     session in a pending `Parking` when ⇧⌘T copies it (`:829`), and `want_parked` (`:646`) cannot miss
     a target that had already parked. That holds today. See Minor R3.
2. **Each hint clear touches only our own Info message.**
   - `clear_undo_hint` (`:703`) clears only when `message == info_message`, starting with `Closed ` and
     ending with ` — ⇧⌘T to undo`. Only `finish_park` produces that text. The other `set_info` texts are
     "… is gone" and "Nothing to undo".
   - The three callers:
     - `expire_undo` (`:913`) clears when the stack is empty or its newest item is past its deadline.
       The hint is only ever set right after a push, so an empty stack means its item went another
       way: popped for an unpark in flight (`finish_unpark` clears it anyway), a new epoch, or a
       worktree delete.
     - `undo_on_new_epoch` (`:894`) runs before `on_new_epoch`'s rebuild early return
       (`core.rs:555-559`). Without `rebuild_layout`, the Warning "the daemon restarted…" overwrites the
       message afterwards anyway.
     - `undo_forget_worktree` (`:874`) clears only when the newest entry belongs to the deleted
       worktree.
   - Each caller leaves a Warning or another Info alone. The new test checks this for the
     worktree-delete path and then `expire_undo` on an empty stack (`tests/undo_close.rs:797`).
   - `is_none_or` is already used in `crates/app`, so no toolchain concern.
3. **The fake-backend change does not affect other tests.**
   - `refuse_park` is a field on a `#[derive(Default)]` struct and starts empty. `park` checks it only
     for listed ids, and `unpark` ignores it.
   - Each `Rig::new()` builds its own backend, so nothing leaks between tests. app-gpui uses
     `FakeBackend::default()`.
   - Nit: `tests/undo_close.rs:782` clears the set on the first rig just before replacing `r` with a
     new rig. The line does nothing and can go.
4. **Two panes of one tab closed within one park round trip come back in separate tabs: this was there
   before this round.**
   - The join into one `Parking` (`try_park`, lines from f222130a, older than BR2a) keeps the tab
     snapshot from the first close. `finish_park` computes each `Closed::Pane`'s `place_of(&p.tab, …)`
     against that snapshot, in which the other closed pane is still the sibling. So the neighbour of
     whichever pane is reopened is itself closed, and `restore` falls back to a tab of its own.
   - Before round 1 the same thing happened to c, which was then reopened instead of b. Round 1 only
     changes which pane meets it.
   - Worth a KNOWN-GAPS entry (computing a batch's later places against the tab after the earlier
     closes); not BR2a's to fix.

### Findings

#### Critical

None.

#### Important

None.

#### Minor

R1. **In a tab close, a refused last pane makes ⇧⌘T say the whole tab is gone.** The target is
   `last_asked` (`:536`), which is the last leaf that `close_tab` kills (`tabs_ops.rs:324-326`).
   - Scenario: close tab a | b and press ⇧⌘T while it is parking. a parks and b's park is refused (b
     exited in between). The status line says "b is gone" and nothing is reopened. a stays on the stack
     as a pane item, and a second ⇧⌘T brings it back.
   - Before round 1, the first ⇧⌘T reopened a.
   - This needs a partial refusal inside a tab close plus a ⇧⌘T within the round trip. It is defensible,
     but a tab close is one close.
   - Fix (optional): aim at the sessions of the newest close *action*. For example, `try_park` could
     add a session to the target set when it joins the same `Parking` within the same close call. Or,
     on "gone", fall back to raising another session of the target's `Parking` if one parked.
     Alternatively, record this as known behaviour.

R2. **If the target's park takes longer than its undo window, an older item is reopened.**
   `poll_undo` (`:591`) raises the target, and then `undo_close` runs `expire_undo` first. If the
   target's deadline has already passed (the park took at least `undo_close_secs`, so at least 1 s), it
   is dropped, and `pop_entry` reopens the next older item.
   - This is G34's symptom in a corner case that is very unlikely.
   - Fix (optional): in `poll_undo`, check the raised entry's deadline before calling `undo_close`, and
     say "… is gone" if it has passed.

R3. **`want_parked` depends on parks answering in order, and that is not written down.** If `kill_jobs`
   ever stopped running jobs in order (a pool, or a sibling worker for parks), the target could park
   while an older `Parking` is still pending. Then `want_parked` stays false (`:646` runs only for
   later finishes), and ⇧⌘T would say "X is gone" while X sits on the stack.
   - Fix (optional): drop `want_parked` and use `stack.raise(id)` alone. The target is on the stack
     exactly when it parked and was not evicted or dropped since. Alternatively, add a one-line comment
     on `last_asked` saying it relies on the in-order `kill_jobs` worker.

### Tests

The four `pending_undo_*` tests and the G33 worktree test target the round-1 changes, and the implementer
lists a red result for each before the fix. By reading the code:

- The both-parked one-tab test fails without the raise: leaf-order pushes put c on top, so the unpark
  is `[c]`.
- The newest-refused tests fail with the round-0 `want_parked |= want_undo.is_some()`: c is reopened.
- The worktree part of the G33 test fails without the `undo_forget_worktree` clear.

The `close_then_undo_while_parking` helper never ticks between the closes and ⇧⌘T, so both parks are
pending in the core however fast the worker is. That makes the tests deterministic.

### Verdict (round 1)

**Ready.** No Critical or Important findings. R1-R3 are optional follow-ups or notes for KNOWN-GAPS, and
so is the separate-tabs restore in check 4, which was there before this round.
