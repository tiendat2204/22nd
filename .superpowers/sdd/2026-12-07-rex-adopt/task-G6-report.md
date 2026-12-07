# Task G6 report: launcher as full palette

Worktree /Users/admin/WebstormProjects/22nd-rx-g6, branch rx-g6, base a86a29d. Commit `6a39c40` app-gpui: palette rows and list keys (7 files, +413 / −30). Not pushed.

## What I did
- **launcher.rs**
  - The render's single core step (`with_mut`) also returns a `Shown` for each row:
    - Setting toggles show `on` / `off` from the shared settings. This is display only; P1's searched `detail` stays empty.
    - Choice values keep core's `current` detail.
    - A TABS row is drawn with a message line when its `detail` equals the blocked message (`attention(session)` is Waiting with a `msg`). The session is found from the row's worktree and pane.
  - Blocked rows are `ROW_H2 = 40` high: the label on top, the message below it in `dim` (decision 11), with the status badge beside them. List offsets and heights use each row's own height.
  - Debug selectors for tests: `launcher-head-<TITLE>`, `launcher-detail-i`, `launcher-msg-i`, `launcher-badge-i`.
  - `contrast_pairs` now has 6 pairs: the setting value (`faint`) and the blocked message (`dim`), each on card, selection and surface.
- **keymap.rs**: new `launcher_bindings()`, installed from `install`, in the `Launcher` context only. ⌃J and ⌃N go down, ⌃K and ⌃P go up. They reuse the field's `NavDown` / `NavUp`, so they take the same `launcher_key` path as ↓ / ↑. They are kept out of `bindings()` because `every_binding_parses_back_to_core` requires every binding there to map to a core chord.
- **Carry-over: `Effects::settings_touched` did not exist, so I added it.**
  - Core: a new field in `workspace/commands.rs` (`Effects`), carried by `merge` and set by `apply_setting`.
  - gpui: `shell/effects.rs` notifies the `SettingsStore` when `settings_touched` or `font_step` is set.
  - Without this, a palette pick never reached the Settings window, nor `Root::apply_theme`, which also observes the store. A palette "Colour scheme: Light" pick would not re-theme.

## Tests (TDD: each failed first for the expected reason)
- gpui `tests/launcher.rs` `mod palette`:
  - `typing_pane_header_lists_its_values`
  - `enter_on_setting_applies_it` (checks the store observer fires)
  - `needs_you_tabs_listed_first_on_open` (the blocked row is taller, with badge and message)
  - `ctrl_j_k_move_highlight` (nothing typed into the query, nothing written to a PTY)
- gpui `launcher::tests::palette_pairs_meet_4_5`.
- core `palette::a_setting_pick_says_settings_touched`.
- **GPUI Gate:** fmt ok; clippy `--all-targets -D warnings` clean; `cargo test` 370 passed, 0 failed.
  - The first clippy run hit E0463 / E0432 (a crate not found) while parallel tasks were building in the shared gpui target. It was clean on rerun.
- **Main Gate:** fmt ok; the 3 clippy runs clean (including Windows); workspace tests 2107 passed, 1 failed; light scheme 423 passed; check-standalone ok; `git diff a86a29d -- crates/app crates/ui` is empty.
  - The 1 failure was `term` `alt_screen_round_trip`: "spawn: open pty", a PTY flake under load in code I did not touch. After touching the files the rules list and rerunning, `--test session` passed 23/23.
  - `git diff --stat origin/main` lists 103 files, because origin/main is far behind this branch's base. The diff against the base is the meaningful one.

## Deviations
1. **The core `Effects` field was added by G6.** It is a scaffold-style append, so I would normally have stopped and asked. I added it because the controller's carry-over (progress.md, P2 approval) assigns it to G6. Since core changed, the Main Gate was run.
2. **A toggle's on / off is computed in gpui at render time**, not stored in the entry's `detail`, so it is not searchable. That follows P1's doc ("the view may show the state as an unsearched hint").
3. **The footer still reads "↑↓ move".** ⌃J / ⌃K are not advertised there; the width is tight.

## Concerns
- **Blocked-row detection matches strings.** A blocked row is detected when `detail` equals the attention message. If a message happened to equal the repo:branch place, the plain shell row would also be drawn two lines high. This is harmless, and P2's `detail` has no flag to tell the two apart.
- **Every palette setting pick notifies the store twice.** The store notify makes the shell's observer call `settings_changed()` again after `apply_setting` already did. The save debounce absorbs it; there is no extra write.
- **G1, G7, G8 and G9 run in parallel in other gpui files.** On merge, check `palette.rs`, which I did not touch, and `shell/effects.rs`, which is one block.

## Owner hand checks
- ⌘K, type "pane header": three values, with "current" on the active one. Type "toggle cursor blink": the row shows on / off.
- ⌘K, "colour scheme light", Enter: the app re-themes at once. An open Settings window shows the new value without reopening.
- Make an agent ask for a permission in a background tab, then ⌘T: it is listed under TABS right after QUICK OPEN, in a two-line row with a WAIT badge and the question in dim.
- In the launcher, ⌃J / ⌃N / ⌃K / ⌃P move the highlight. Outside the launcher, ⌃K still reaches the terminal (kill line).

## Fix round 1

Commit `app-gpui: G6 fix round 1` on rx-g6 (after 6a39c40).

1. **Blocked rows (MEDIUM).** Core's `WorkspaceCore::blocked_msg` is now `pub`. The gpui side takes the session of the tab whose first leaf is the row's pane (`tab_session`, the same leaf `launcher_input` uses) and sets `msg_line = c.blocked_msg(session).is_some()`. gpui's own copy and the string comparison are gone.
2. **Tests**
   - `enter_on_setting_applies_it` now also sets Dark, picks "Colour scheme: Light" in the palette and asserts `t()` is Light. I went from Dark to Light because the default (Auto on the light test window) is already Light. I checked that the test goes red with the store notify removed.
   - The toggle test asserts the detail reads "on" / "off" (through the now-pub `launcher::shown`) and that it follows a settings change.
   - `needs_you_tabs_listed_first_on_open` now compares the blocked row's height with a plain TABS row, found by typing the plain tab's name, which has no message line.
   - New test `field_keeps_focus_after_ctrl_j_k`: after the four keys the launcher is open, the field is focused, and typing still reaches the query.
3. **Nits**
   - The footer reads "↑↓ ⌃J⌃K move …".
   - The duplicate setting-value pairs are removed; `palette.rs`'s "launcher detail …" pairs already cover them.
   - A toggle's state is read through the lock guard (`k.get(&lock_settings(..))`), with no `Settings` clone.
   - The message line uses the cap size (smaller than the label).
   - A clippy fix in the unit test (one-element loop).

**Gates**
- GPUI: fmt ok; clippy `--all-targets -D warnings` clean; `cargo test` 371 passed, 0 failed. The first clippy run caught the one-element loop.
- Core: fmt ok; clippy `-p twenty2nd-core --all-targets` clean; `cargo test -p twenty2nd-core` 719 passed, 0 failed.
  - The first core run failed to compile with "missing field `banner`" in `twenty2nd_notify::Notification`. That code is not on this branch: a stale artefact in the shared target, which had been pruned and was being rebuilt by other worktrees. Touching the files and rerunning cleared it.
