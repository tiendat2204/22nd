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
