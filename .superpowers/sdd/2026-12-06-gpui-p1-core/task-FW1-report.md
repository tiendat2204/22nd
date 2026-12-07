# Task FW1 report: phase-1 final-review fix wave

Worktree: /Users/admin/WebstormProjects/22nd-gp-fw1, branch gp-fw1 (on a50a247, descends from 706f586). Not pushed or merged.

## Commits
- 19a321a core: find bar hears of gaps through FindBar::hidden, not a pass counter (item 1, plus the FindFrame.now doc from item 4)
- 09fdfd9 core: one now_unix, in models::clock (item 3)
- ad933d6 scripts: check-standalone fails closed on cargo tree, bans egui's text stack (item 2)
- 81bcfed core: docs on time units (blink_since, run_age, update_pane_statuses) (item 4)

## Item 1: FindFrame.pass replaced by FindBar::hidden()
I picked `FindBar::hidden()` over `shown_continuously: bool`. A flag would make gpui track "drawn last frame", which is the problem being fixed (cached views are not re-rendered). `hidden()` is an event a retained-mode frontend already knows about: unmount or tab switch.
- Core: `FindFrame.pass` and `FindBar.last_pass` are gone. `track_focus(focused)` no longer looks at a counter. `hidden()` holds the old gap branch unchanged: if `was_focused && !terminal_typing` it sets `restore_field`, then sets `was_focused = false`.
- egui adapter (crates/app/src/find_bar.rs): `skipped_passes(ctx, id)` keeps the last `cumulative_pass_nr` per session in egui temp memory under `Id::unique(("22nd-find-bar-pass", id))`, defaulting to 0. If `pass > last + 1`, `update` calls `bar.hidden()` before `bar.update`. This is the same position and order as the old in-update check.
  - Keying by session is safe because core keeps one TerminalState (and so one FindBar) per session.
  - A stale count left by an earlier bar of the same session only affects a fresh bar's first update. There, `hidden()` makes no difference; the new core test checks that, and I verified it by hand for every focused/typing case.
- Tests:
  - The core test `a_pane_that_loses_the_keyboard_...` keeps the same assertions. `r.pass += 5` became `r.bar.hidden()`, and the Rig no longer has `pass`.
  - New test: `hidden_before_the_first_frame_makes_no_difference`.
  - The existing egui test `a_pane_that_was_not_drawn_meanwhile_also_gets_the_field_back` still passes. It fails if the adapter's gap detection is disabled (checked, then reverted).
- app-gpui never used `pass`, so it needed no change. Its check is clean.

### Contract for gpui (G7), as documented on FindFrame / FindBar::hidden
- On each frame the bar is drawn, build one `FindFrame` and call `FindBar::update` before the terminal handles that frame's input.
- `FindFrame.now` is the frontend's monotonic seconds: any origin, never going back, and the same clock across frames and bars. Use the same clock for `TerminalState.blink_since`.
- `FindFrame.focused` means this pane has the keyboard on this frame.
- Call `FindBar::hidden()` when the bar's pane goes out of view: the pane unmounts, or its tab, group or worktree is switched away. Call it at the latest before the next `update` after the gap.
  - Do NOT call it merely because a cached view was not re-rendered while it is still on screen.
  - It is idempotent, and calling it on a bar that has had no update yet makes no difference.
- Effect: if the field had the keys when the pane was hidden, `want_focus_take()` returns true on the first focused update after it is shown again. If the terminal had the keys (`terminal_clicked`), they stay with the terminal.

## Item 2: check-standalone.sh
- The script now writes `cargo tree -e normal --target all` to `$tmp/tree.txt` under `set -e`, then greps that file.
- The banned regex now also has `ab_glyph|fontdue|cosmic-text`, and the header comment names egui's text stack.
- Proof, with `--bogus-flag` added to `cargo tree` temporarily:
  - New script: exit 1 with cargo's error.
  - Old script with the same break: prints "check-standalone: ok" and exits 0, which confirms it failed open.
  - Both changes were reverted. The unbroken script prints ok.

## Item 3: now_unix
- `models::clock::now_unix` is the only definition, and it carries the doc.
- `prefs::update_check` now does `pub use crate::models::clock::now_unix;`. That keeps the path that crates/app (settings_window/general.rs, main.rs) and crates/app-gpui (settings_window/pages/general.rs) import.
- `accounts/panel.rs` imports it, and its private copy is removed (the `UNIX_EPOCH` import went with it).
- Same body, same behaviour.

## Item 4: time-unit docs (docs only)
- `FindFrame.now` and `FindBar.pending_first/last`: "the frontend's monotonic seconds" (find.rs, in commit 19a321a).
- `TerminalState.blink_since` (state.rs): the frontend's monotonic seconds, the same clock as `FindFrame::now`.
- `WorkspaceCore::update_pane_statuses` and `run_age` (crates/core/src/workspace/core.rs, about 3 doc lines each; no code): `now` must come from `WorkspaceCore::clock`, which is what `tick` passes.
  - The update_pane_statuses doc also notes that the egui app, which does not call `tick`, feeds both from egui's time, and that using one clock for both is what matters.
  - This file is in G5a's area. Expect a possible doc-only merge conflict in the two comment blocks above `update_pane_statuses` and `run_age`.

## Gate (all green, CARGO_INCREMENTAL=0, shared target)
- clippy -D warnings: `--workspace --all-targets`, `--workspace`, `--workspace --target x86_64-pc-windows-msvc --all-targets`: clean.
  - The first run caught a deprecated `egui::Id::new`. I switched to `Id::unique`, as the rest of the app does.
- `cargo fmt --all -- --check`: clean.
- `cargo test --workspace --no-fail-fast`: 85 result lines, 1886 passed, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 426 passed, 0 failed, 3 ignored.
- `bash scripts/check-standalone.sh`: ok.
- app-gpui `cargo check --all-targets` (22nd-gpui-target): clean.
- No flakes, and no path-artefact reruns were needed.

## Concerns
- The egui app's status-line callers (crates/app/src/workspace_view.rs, which I did not touch) pass egui's `input.time` to both `update_pane_statuses` and `run_age`, not `WorkspaceCore::clock`. They are consistent with each other, so behaviour is correct. The doc says so; only `tick` users must use `clock`.
