# Task G8 review: Autobalance Splits

Branch `rx-g8` (head 07fa3fe, feature 46a2878). Read-only review. I read the feature diff, the implementer's report,
g-batch.md, research.md (G8), common.md and mac-from-windows.md.

Ran `cargo test -p twenty2nd-core --no-fail-fast` in the worktree (target `22nd-targets/review-g8`): 1040 passed,
8 failed. The 8 are exactly the known G30 Windows failures. I did not run the gpui test (it needs a Mac).

## Important

### I1. A dragged divider that is not at the root moves when a pane opens or closes elsewhere, and an untouched pane can end up below `MIN_PANE`

`crates/core/src/workspace/panes.rs:214` (`Node::balance(keep_dragged)`) and `:203` (`span`).

A mark only pins the split's own ratio, and that ratio is relative to its parent. The unmarked ancestors in the same
direction are still evened by `span`. `span` counts the panes inside the marked subtree as if they were evenly
balanced. So the dragged divider keeps its relative ratio, but its place on screen moves.

In 22nd, ⌘D always nests the new pane under the focused leaf. N columns built that way form a right-leaning chain:
A | (B | (C | …)). That makes every divider except the first a nested split, so users will hit this all the time.

- **Scenario 1 (the divider moves).**
  1. With autobalance on, press ⌘D twice: A | (B | C), with dividers at ⅓ and ⅔.
  2. Drag the B|C divider (path `[true]`) to ratio 0.3. It now sits at about 0.533 W.
  3. Focus A and press ⌘D. The root is unmarked and its spans are 2:2, so the root becomes 0.5. B|C keeps 0.3, so its
     divider jumps to about 0.65 W (about 140 pt on a 1200 pt body).

  Splitting C instead moves the root to 0.25 and the divider to about 0.475 W. The user is told "keeping dividers you
  drag", and the divider they dragged visibly moves.
- **Scenario 2 (a pane below the minimum).**
  1. Use a body 1800 pt wide, with A | (B | C) at 600 pt each.
  2. Drag B|C to 0.85: C is 180 pt.
  3. Press ⌘D on A. The split check passes (A halves to 300/300). Autobalance then sets the root to 0.5, so C drops to
     135 pt, under `MIN_PANE.x` = 180, even though C was never split. Plain halving would have left C at 180.

  This contradicts the report's claim that "no pane gets narrower than plain halving would make it".
- **Tests miss it.** Every drag in the new tests is at the root: `a_dragged_divider_survives_autobalance` and the
  `tests/groups.rs` flow test.
- **Fix.** Balance each same-direction run as a whole:
  1. Turn the run into slots and find each marked divider's absolute offset in the run.
  2. Keep those offsets fixed and even the slots between each pair of fixed dividers.
  3. Rewrite every ratio in the run from that, including the marked splits' own ratios, so their absolute place
     holds.
  4. Add a test that drags `[true]` in A|(B|C), splits A, and checks that the divider's x position is unchanged.

  (A cheaper option: in keep-dragged mode, also pin any same-direction ancestor whose subtree holds a mark. That
  gives up evening on the far side.)

## Minor

### M1. Undo Close does not bring back a split's drag mark

`crates/core/src/workspace/undo_close.rs:254` (`wrap_sibling` builds the split with `user_sized: false`).

- **Scenario.**
  1. In A | (B | C), drag B|C, then close C. The B|C split collapses, and its mark goes with it.
  2. Press ⇧⌘T. C comes back beside B, unmarked, and is autobalanced to 0.5. The divider the user dragged is lost.

  The report already lists this under "Later".
- **Fix.** Record `user_sized` in `Place::Beside` (`place_of`) and pass it to `wrap_sibling`.
  Then let `finish_unpark`'s autobalance keep it.

### M2. With the setting off, a drag still writes `"user_sized": true` to layout.json

`crates/core/src/workspace/tabs_ops.rs:552`.

- **What happens.** The brief asks for "no layout.json change" while the setting is off. In gpui, every pane-divider
  drag now adds the key even with Autobalance off.
- **Impact.** Ratios and behaviour are unchanged, old builds ignore the unknown field, and egui never writes the key.
  So the only effect is the extra key. It is a deliberate, documented choice: drags made before you turn the setting
  on are kept.
- **Fix, if the owner wants the key left out while off.** Mark only when `autobalance_on()`. Accept that drags made
  before you turn it on are then not kept.

### M3. A pane removed by reconcile does not trigger autobalance

`crates/core/src/workspace/layout.rs:225` (`reconcile_keeping`, via `apply_sessions`).

- **Scenario.** A session killed outside this view is dropped by the sessions poll. Examples: the daemon drops it, or
  another client stops it. Its pane goes without `forget_pane`, so the tab is not evened even with the setting on.
- **Impact.** This is rare. An exited shell stays on screen until you close it, and that goes through `forget_pane`.
  The report leaves this out on purpose.
- **Fix, if wanted.** In `apply_sessions`, autobalance each tab whose leaf count dropped, when `autobalance_on()`.

### M4. The report misdescribes where the G6 labels live

The merge notes say "G6's labels are on `Tab`, not on `Node`". In fact the pane labels are on `Node::Leaf` (`label`)
and the tab label is on `Tab`. There is no conflict, because `user_sized` is on `Node::Split`. Only the report needs
correcting.

## Checked and fine

- **Gating.**
  - `autobalance_on()` needs both `Features::autobalance_splits` and the setting. It is used in `split`,
    `forget_pane` and `finish_unpark` (`Closed::Pane` only).
  - egui (`Features::NONE`) uses `set_ratio`, which never sets a mark. The test with the setting hand-edited on proves
    this.
  - `Tab::balance` returns the same values as before on unmarked trees.
- **Persistence.**
  - `user_sized` is `serde(default, skip_serializing_if = Not::not)`, so pre-G8 JSON loads, and unmarked trees save
    with the same bytes. There is no `deny_unknown_fields` anywhere.
  - G6's leaf and tab labels coexist with the new field.
  - The layout and serde round-trip tests are good.
- **Close and flags.** `remove` carries `user_sized` on a surviving split. A collapsed split drops it, and the sibling
  moves up with its own marks. `close_keeps_a_mark_only_on_the_same_split` pins this.
- **Edge cases.**
  - One-pane tabs: balancing a leaf is a no-op.
  - Zoom: split and close already clear it.
  - Split Best Fit goes through `split`, which only autobalances on a successful split.
  - Tab moves carry whole trees, and no operation moves a single pane.
  - A failed shell start runs `forget_pane` on the placeholder, which autobalances back.
- **Locking.** `autobalance_on` takes `lock_settings` briefly. No caller of `split`, `forget_pane` or
  `finish_unpark` holds the guard (checked every held-guard site).
- **Settings and palette.** I checked:
  - the setting is not written at its default (tested);
  - `BoolKey` mapping and the palette entry, which is gated by `full_palette` in gpui only;
  - the diagnostics destructure and line;
  - `INTERFACE_EXTRA_LABELS`, so egui's index is unchanged;
  - the gpui toggle row and selector `autobalance-splits-toggle` (via `slug`);
  - the flag count, 18 after the merge.
- **Out of scope.** No protocol or SharedCore changes. The tests use the temp HOME rigs and no network.
- **Test strength.**
  - The flow test would fail without the `forget_pane` autobalance (the ratio at `[true]` would stay at ⅓).
  - The undo test would fail without the restore autobalance (half, quarter, quarter).
  - The setting-off and egui test pins the absent marks and key.
  - The one gap is nested drags (I1).

## Verdict

Needs fixes (I1).

## Re-review (fix round 1)

Commit `9872252` on `rx-g8`. Read-only.

- I read the fix diff and the report's "Fix round 1" section.
- I ran `cargo test -p twenty2nd-core --no-fail-fast` in the worktree: 1045 passed, 8 failed. The 8 are exactly the
  known G30 failures.
- I also ran two probe tests. They were in a scratch export of `9872252` (via `git archive`), not in the worktree.
  Their results are quoted below.

### I1: fixed

- **Each row is balanced as one.** `Node::autobalance` (`panes.rs`) treats each run of same-direction nested splits
  as one row, via `run_slots`, `run_slots_mut` and `size_run`.
  - A row without a drag is evened by pane count, as Balance Splits does.
  - In a row with drags, each dragged divider is pinned at its on-screen place. The slots between two pins, or between
    a pin and the row's end, share that space evenly, after the divider widths are taken out (`pinned_sizes`).
  - Every ratio in the row is rewritten from those sizes, the dragged splits' own ratios included.
  - Each slot then recurses from its old rect to its new one, so an inner row's pins scale with its slot.
- **Close uses the pre-close positions.** `forget_pane` → `autobalance_shrunk(&before)` → `autobalance_from(old,
  area)`. A pin is found again by the panes on each side (`p.a ∋ a.first()`, `p.b ∋ b.first()`). That pair has a
  unique lowest common split in a tree, and a close keeps that relation, so the right pin is always found.
- **No drift.** A repeated run that moves nothing within float noise (`same_ratios`, 1e-5) puts the exact old ratios
  back.
- **Area.**
  - For the selected worktree, the group's `pane_areas` entry from the last frame. Zoom does not change it, and both
    split and close clear zoom anyway.
  - For a worktree not shown, the whole `panes_area`. In a hidden worktree with several groups, that area is too big.
    Since the pins are proportional, this costs only about a divider's width of error. No fix is needed.
  - Pins are recomputed from the ratios in the current area on every run. So a window resize between the drag and the
    autobalance cannot make a pin infeasible.
- **The tests would catch a regression.**
  - The round-0 code fails `a_nested_dragged_divider_stays_put_when_a_pane_opens`, `…_when_a_pane_closes` and
    `…_across_directions`: the divider moves.
  - `autobalance_does_not_squeeze_a_pane_beside_a_dragged_divider` pins the review's 1800 pt case.
  - The `tests/groups.rs` flow would fail without `autobalance_shrunk` in `apply_sessions`: B would take B′'s space,
    so A ≠ B.
- **M3 is done.** `apply_sessions` calls `autobalance_shrunk(&before)` after `reconcile_keeping`. That only touches
  tabs whose pane count dropped, matched by a pane id they still hold, and returns early when Autobalance is off.
- **egui is untouched.** `forget_pane` clones only when `autobalance_on()`. `autobalance_shrunk` checks it again.
  `Tab::balance` behaves as before. `drag_pane_divider` is unchanged from round 0.

### New findings

#### Important

**R1. Undo Close now moves a dragged divider that sits in the restored pane's sibling subtree.** This is a regression
from round 0. See `crates/core/src/workspace/undo_close.rs:818` (`tab.autobalance(area)` after `restore`).

- **Why.** `restore` uses `wrap_sibling` to put the pane back. That wraps the closed pane's whole sibling subtree in a
  new split at the saved ratio, so the restored pane takes a share of the sibling's space. Any dragged divider inside
  that subtree moves on screen.
- **Why autobalance does not undo it.** `autobalance(area)` pins dividers where they are now, which is after the
  restore moved them. The report's statement that "Splits and Undo Close move no dividers" holds only for splits.
- **Scenario.** Probed through `WorkspaceCore`, with Undo Close and Autobalance on, on a 1000 pt pane area.
  1. Press ⌘D twice, then drag the B|C divider (`[true]`) to 0.3. C's left edge is at 822.7.
  2. Focus A and close it. It stays at 822.7, which is correct.
  3. Press ⇧⌘T. It is now at 978.8.

  The divider moves about 156 pt, and C shrinks to a sliver. With Autobalance off, Undo puts it back exactly. Round 0
  also kept it, because the relative ratio survived.
- **Fix.**
  1. Before `restore`, clone the target tab, or the whole `wt` and find the tab by a pane it shares.
  2. Then call `tab.autobalance_from(&snapshot, area)` instead of `autobalance(area)`. The lowest-common-split
     matching then pins each drag where it was before the Undo.
  3. Add this scenario as a test in `tests/undo_close.rs`.

#### Minor

**R2. `pinned_sizes` can panic in `f32::clamp`.** See `crates/core/src/workspace/panes.rs:451`:
`((at - start) * scale).clamp(lo, len_new)`.

- **When.** After a pin, `lo = hi + DIVIDER`. If that exceeds `len_new`, the next pin calls `clamp` with min > max,
  and `f32::clamp` panics.
- **Probe.** A row with two dragged dividers, autobalanced in a zero-size rect, panics at `core/src/num/f32.rs`.
- **How likely.**
  - From the UI I could not reach it. The window minimum is 800×500, the default `panes_area` is 800×600, and splits
    and closes only grow the space between pins.
  - Only a nested row whose slot is scaled down a long way (below about DIVIDER over the width after a pin) or a
    degenerate frame rect would trigger it.
  - It is still a crash path in code that runs on every close and every sessions-poll change.
- **Fix.** Replace the call with `((at - start) * scale).max(lo).min(len_new.max(lo))`, or bail out to
  `even_run(dir)` when `len_new <= 0.0`.

**M1 and M2 from the first review are unchanged.** Both are accepted as documented.

### Verdict

Needs fixes (R1). R2 is a one-line hardening and worth doing in the same round.
