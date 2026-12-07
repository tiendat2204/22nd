# Task D2 review: C3 pinned (rx-d2, 19e4ff0)

Reviewed `git diff gpui-port...rx-d2` (one commit, 19e4ff0): the doc comment on `route` in
`crates/app-gpui/src/notify_mac.rs:371-373` and the test
`stale_click_for_a_worktree_with_no_tabs_opens_one_shell` in `crates/app-gpui/tests/notify.rs:141-204`.
This is a read-only review. The app is macOS-only, so the test was read, not run.

Ran here:
- `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings`:
  `Finished dev profile`, no warnings.
- `cd crates/app-gpui && cargo fmt --all -- --check`: exit 0.

## Checks

**Does the test pin C3? Yes.** `route` (`notify_mac.rs:374-389`) calls `focus_session(b)`. That returns false
because b's pane is gone, so `route` falls through to `core.select(APP)`. `select` (`core/src/workspace/sessions.rs:188-212`)
calls `new_tab()` when the worktree has no tabs and the snapshot knows it. Here is what happens to the test under
each mutation:
- `select` stops calling `new_tab` on an empty worktree: `/r/app` is selected but `layout.worktrees` has no entry for
  it. The wait "app's new shell" (`notify.rs:180-186`) times out after 15 s and the test panics, so it fails.
- `route` returns `Nothing` (for example, `known` checks only the layout): same timeout.
- Two shells are opened: `tabs.len() == 1` and `spawns - before == 1` catch it.
- The shell opens in the wrong worktree or is not focused: `worktrees[APP]`, `selected == APP` and
  `focused == Some(shell)` catch it.
- A placeholder or an old session shows instead of a new one: `![a, b, x].contains(&shell)` catches it.

**Is the scenario reachable? Yes.** Closing the last tab of the selected worktree does not open a shell in core:
- `request_close_tab` (`tabs_ops.rs:202-228`) asks for confirmation only when the tab has agents. The rig's
  shells are not agents, so it goes straight to `close_tab` (`tabs_ops.rs:308-326`), which calls `kill` on each pane.
- With `Features::GPUI.undo_close` on, `kill` (`closing.rs:42-58`) calls `try_park`. Then `poll_undo` and
  `finish_park` (`undo_close.rs:566-701`) call `forget_pane`. When a park is refused, `stop_session` and
  `poll_closing` call `forget_pane` instead.
- `forget_pane` (`closing.rs:23-35`) drops the empty worktree entry. None of these paths calls `new_tab`.
- Outside tests, the only callers of `new_tab` and `open_shell_tab` are `select` (only on a change of
  selection), `on_new_epoch` (`core.rs:566`), the rebuild fallback (`rebuild.rs:311`), `Command::NewTab`, the palette's
  Quick Terminal, and agent launches.
- The fake backend hides parked sessions from `sessions()` (`fake_backend.rs:189-192`), so no poll adopts a or b back
  into `/r/app`.
- The test also asserts the precondition again just before the click (`notify.rs:162-169`).

**Is the test robust? Yes.**
- Every wait is a `wait_core` predicate with a 15 s deadline, plus `settle`, the same pattern as the file's other tests.
- `before` is read after `pending_spawns` is empty and the core has settled.
- `FakeBackend::calls` only grows, so `spawns - before` cannot underflow.
- Harness tests in a binary are serialized by `ONE_AT_A_TIME` (`support/mod.rs:36,71`), so the process-wide `Bridge`
  is not shared by two tests at once. The test uses the same bridge as its three sibling click tests.
- The epoch in the tag is hard-coded. See Minor 2.

**SharedCore rule: kept.**
- The test reaches core only through `h.core`, `h.command`, `h.wait_core` and `h.backend`.
- `src` has only doc changes. `deliver_clicks` still calls `route` inside a single `core.with_mut`, and nothing calls
  `view.update` or `entity.read` inside a borrow.

**Is the doc comment accurate? Mostly.** "Acts like a sidebar click" is exact: `SidebarAction::Select(path)`
calls `self.select(&path)` (`commands.rs:486`), and `route` calls the same `select` after closing CHANGES. One
clause claims more than the code does. See Minor 1.

## Critical

None.

## Important

None.

## Minor

1. **The doc comment says every worktree with no tabs gets a shell. A worktree that is already selected does not.**
   `crates/app-gpui/src/notify_mac.rs:371-373`.
   - Scenario: the user closes every tab in `/r/app` and stays on it. Nothing opens a shell, as traced above.
     The user switches to another app, then clicks an old `/r/app` notification.
   - `route` calls `select(APP)`, which returns at once because `/r/app` is already selected (`sessions.rs:189-191`).
     The window comes forward on an empty worktree and no shell opens.
   - A sidebar click on the selected worktree does the same, so the behaviour matches C3 ("like a sidebar click").
     Only the clause "so a worktree with no tabs left gets a new shell" claims too much.
   - Fix: change the clause to "...so a worktree with no tabs left gets a new shell (unless it is already the
     selected one: a sidebar click on it opens nothing either)". Optionally, the parenthesis can also name the other
     stale cases: a tag with epoch 0, or an epoch that is still pending. Do not change the behaviour without an owner
     decision.

2. **The epoch in the tag is hard-coded to 1.** `crates/app-gpui/tests/notify.rs:179`.
   - The comment says "Tagged with the current epoch". That holds only while `Harness::wiring_on` keeps the fake
     epoch at 1.
   - Scenario: the harness default epoch changes. The click then takes the other-epoch branch. The test still
     passes, and C3 is still pinned, because both branches end in `select`. But the "current epoch, pane gone"
     path the comment describes is no longer the one being tested.
   - Its sibling tests (`:88`, `:136`) hard-code 1 the same way.
   - Fix (optional): `let epoch = h.core(notify_mac::current_epoch); assert_ne!(epoch, 0);` and then
     `notify_mac::tag(epoch, b, APP)`.

3. **Note, not a defect in this diff: C3 has a second way in.** `.superpowers/sdd/owner-decisions/progress.md:3`
   says C3 is "Only reachable when the user closed every tab there". That is not the only way.
   - Scenario: the daemon restarts and the layout cannot be rebuilt. `on_new_epoch` reconciles every worktree to
     empty (`core.rs:561`) and opens a shell only in the selected one.
   - A click on an old-epoch notification for another worktree then reaches `select` with no tabs there, and a
     shell opens. This follows the same sidebar-click rule, so the behaviour is fine.
   - Fix: if the progress note is edited later, mention the restart case. No test change is needed, because both
     cases go through the same `select` path.

## Verdict

**Ready.** Nothing blocks. The only change worth making is the one-clause doc fix in Minor 1. As with every task
here, the test still has to run on the Mac: `cd crates/app-gpui && cargo test --test notify`, then the GPUI gate.
