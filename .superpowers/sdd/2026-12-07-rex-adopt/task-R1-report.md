# Task R1 report: undo-close stack and placement

Commit (branch rx-r1): `core: undo-close stack and placement`. Only `crates/core/src/workspace/undo_close.rs` changed; the `impl WorkspaceCore` stubs are untouched.

## What
- `Place`, `Closed` (plus helpers `sessions()` and `label()`), `UndoStack` (`UNDO_CAP = 10`), `place_of`, `restore`, as in the brief.
- `place_of`: sibling subtree decides. Pane was the `a` child: neighbour = first leaf of `b`, `after=false`. Pane was the `b` child: neighbour = last leaf of `a`, `after=true`. Lone pane: `OwnTab`.
- `restore`: Beside with the neighbour alive anywhere in the worktree splits that leaf (same dir, same side, ratio 0.5), focuses the new pane, activates that tab and group. Otherwise the pane gets its own tab in the old group; if the group is gone, in the focused group. The index is clamped. A Tab item is reinserted whole (its own pane ids) and returns `None` if any of its pane ids is live already.
- `pop` drops stale items it meets (expired or other epoch). `expire` returns the sessions of the dropped items and the next deadline. `forget_epoch` clears everything.

## Tests
7 brief tests, inline in `undo_close.rs` (`cargo test -p twenty2nd-core undo_close`: 8 pass, the 8th is an unrelated settings test matching the filter).
Gate: fmt, three clippy runs (-D warnings), `cargo test --workspace --no-fail-fast` (65 ok result lines, no failures), light-scheme app tests, check-standalone all passed. No flakes seen.

## Deviations and notes
- Tests were written together with the implementation rather than seen failing first.
- `UNDO_CAP = 10` items, as the brief says. The owner's 16 is the daemon's parked-session cap (R4). One tab item can hold several sessions, so ten items may exceed 16 sessions; the daemon then kills the oldest and R5 reports "<label> is gone". Say if the item cap should be 16.
- `Closed::Tab` restore keeps the stored pane ids; R5 must not reuse them for other panes while the item is on the stack (the clash returns `None`).
- `alloc` is used only for restored single panes.

## Owner hand checks
None for this pure-logic task (R5 and G5 cover the flow).

## Fix round 1
- MUST 2: `restore` of a `Closed::Tab` renumbers every leaf pane id (and `focused`) through `alloc`, so it cannot clash. `None` only when the worktree has no group; nothing is changed then and R5 must re-push the item (documented).
- MUST 8: `focused` is always a leaf after restore (stale focus falls to the first leaf); test helper `tab()` focuses the first leaf.
- SHOULD 1: `Place::Beside` gained `sibling: Vec<PaneId>` and `ratio` (`neighbour`, `dir`, `after` kept; `Place` is now Clone, not Copy). `restore` wraps the smallest subtree holding the live siblings with the old ratio. Tests: R(1,D(2,3)) with 70/30 round-trips.
- SHOULD 3: `pub const MAX_PARKED: usize = 16` in `undo_close.rs`; `push` also evicts oldest while total sessions > 16 (newest item always stays). R4's daemon cap must use the same value. UNDO_CAP stays 10.
- SHOULD 4/6: `alloc` runs after the host is found; docs say a Beside restore follows the neighbour's tab and group; `pop` doc says callers run `expire_undo` first or rely on the daemon as reaper.
- New tests: other tab and group, empty group at index 0, zoom reset, other-epoch-only pop, 12+6 pane session cap, clashing ids, stale focus. 15 undo tests pass; full gate green (fmt, 3 clippy, workspace tests 86 ok lines, light scheme, check-standalone).
