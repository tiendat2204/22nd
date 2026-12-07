# Task D2 report: owner decision C3 kept, pinned by a test

- Branch `rx-d2`, base gpui-port `4ecc7bb`, worktree `D:/bai tap/22nd-rx-d2`.
- Commit: `19e4ff0 gpui: a stale notification click acts like a sidebar click (C3 kept; test pins the shell)`.
- No behaviour change. `docs/handoff/KNOWN-GAPS.md` not touched.

## What changed

- `crates/app-gpui/src/notify_mac.rs`: the doc comment on `route` now states the decision. A stale click
  (another epoch, or its pane is gone) acts like a sidebar click on that worktree: `select` runs as it does there, so a
  worktree with no tabs left gets a new shell (owner decision C3, 2026-12-07).
- `crates/app-gpui/tests/notify.rs`: new test `stale_click_for_a_worktree_with_no_tabs_opens_one_shell`.
  No test like it existed before. `click_for_closed_pane_selects_worktree` closes only one of two panes, and
  `click_from_other_epoch_only_selects_worktree` and `worktree_fallback_closes_changes` keep the worktree's tabs. All
  three are unchanged.

## The test

Scenario: `two_panes_then_away` (`/r/app` has one tab with panes a and b, then `/r/app-x` is selected with its own
shell x). Back in `/r/app`, `CloseTab` closes the only tab (both panes). It waits until `/r/app` has no layout entry,
`closing` is empty and undo is not busy, then goes to `/r/app-x` again. A click tagged `tag(1, b, "/r/app")` arrives
(current epoch, closed session b).

Asserts:
- Before the click, `/r/app` has no tabs and the snapshot still knows it.
- After the click, `/r/app` is selected.
- `/r/app` has exactly one tab, and that tab has one pane.
- That pane's session is new (not a, b or x), and it is the focused session.
- Exactly one `Call::Spawn` went to the fake backend after the click.

It uses only harness helpers (`h.core`, `h.command`, `h.wait_core`, `h.backend`) and the file's own helpers
(`two_panes_then_away`, `click`, `focused`, `selected`). There is no direct `with`/`with_mut`, and nothing calls
`view.update` or `entity.read` inside a core borrow.

## Gate (ran here, on Windows)

- `cd crates/app-gpui && cargo fmt --all -- --check`: exit 0. The first run flagged one wrapped line, `cargo fmt` fixed
  it, and the recheck was clean.
- `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  `Finished dev profile [unoptimized + debuginfo] target(s) in 1m 07s`, no warnings.

Status: written and cross-checked, NOT verified. The test has not run.

## Run on the Mac

- `cd crates/app-gpui && cargo test --test notify stale_click_for_a_worktree_with_no_tabs_opens_one_shell`
- Then the whole file, `cargo test --test notify`, and the GPUI gate from the handoff.
- If it fails, check whether something re-opens a shell in `/r/app` as soon as its last tab closes while it is still
  selected. The wait "app's tabs closed" assumes nothing does (`forget_pane` drops the empty entry, and nothing in core
  re-opens one there).

## Fix round 1 (review: task-D2-review.md, verdict Ready)

- Commit `cb2797b ... (fix round 1)`.
- Minor 1: the doc comment on `route` now also says that, as with a sidebar click, no shell opens when the worktree is
  already the selected one, because `select` returns early.
- Minor 2: the new test reads the epoch with `h.core(notify_mac::current_epoch)` instead of hard-coding 1. It also
  asserts that the epoch is not 0. The sibling tests are unchanged.
- Gate: `cargo fmt --all -- --check` in `crates/app-gpui`: exit 0. gpui cross-clippy (same command as above):
  `Finished dev profile`, no warnings. Run on the Mac: unchanged from above.
