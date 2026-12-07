# Task A2 report: gpui scaffold (actions, mount points, module stubs, contrast hooks)

Branch `rx-a2` (worktree `/Users/admin/WebstormProjects/22nd-rx-a2`), base 6063dcc (A0 tip, not yet merged or reviewed).

Commit: `587cf2c` app-gpui: Rex-adopt scaffold (actions, mount points). Only `crates/app-gpui` changed (15 files, +247 / −12).

## What was done

- **Actions and bindings** (`src/keymap.rs`):
  - `UndoClose`, `ToggleActivity`, `PrevPrompt`, `NextPrompt`, `NavigateBack` and `NavigateForward` are added to `actions!` and to `command_table!`.
  - Their bindings come from `chord_for(Mac, …)` as for the other commands, in the `Workspace` context: cmd-shift-t, cmd-., cmd-up, cmd-down, cmd-alt-[ and cmd-alt-]. The shell's action loop (`all_commands()`) registers them, so each goes `shortcut` → `core.run_shortcut` → A0's dispatch, which is gated by `Features`.
  - New constant `keymap::ACTIVITY = "Activity"` (the key context G7 uses).
- **New module stubs** (`lib.rs` has `pub mod` for each). Each has module docs naming the task that fills it:
  - `tab_status.rs` (G1): `contrast_pairs` only.
  - `activity_view.rs` (G7): `render(model, state, theme, on_action, fill) -> AnyElement`, which draws today's sidebar for now, plus `contrast_pairs`.
  - `title_tools.rs` (G8): `render(&Layout, &Act, &mut Recorder) -> Vec<AnyElement>`, which returns nothing for now, plus `contrast_pairs`.
  - `notify_mac.rs` (G3): `Clicks` (empty, `Default`) and `deliver_clicks(&mut Clicks, &SharedCore, &mut Window, &mut App) -> bool`. The bool means "changed", and the pump redraws when it is true.
  - `sound.rs` (G3): `Player` (empty, `Default`) and `play_pending(&mut Player, &SharedCore)`.
  - `app_icon.rs` (G2): `Badge` (empty, `Default`), `set_badge(count: u32)` and `sync_badge(&mut Badge, &SharedCore)`, all no-ops.
- **Contrast** (`palette.rs`):
  - The pairs list now pulls in `tab_status::`, `activity_view::` and `title_tools::contrast_pairs`; all three are empty.
  - Also added A0's flagged pairs, which A0 said A2 owns: "pane header error" (`error` on `pane`), "pane header error unfocused" (`error` on `pane_inactive`), "badge on error" (`ink_on(error)` on `error`). All pass 4.5:1 in Dark and Light.
- **Shell mount points**:
  - `shell/mod.rs`:
    - `core.set_features(Features::GPUI)` right after `WorkspaceCore::new`.
    - `core.activity_mode()` is read inside the layout `with_mut` step; the sidebar slot then draws `activity_view::render(...)` or `sidebar(...)`.
    - `title_tools::render(layout, act, rec)` is added to `title_cell`'s elements.
  - `shell/pump.rs`:
    - `Pump` gets three fields: `clicks`, `sounds` and `badge`.
    - After the core step and `sync_icon`, each turn calls `deliver_clicks`, `play_pending` and `sync_badge`, each reaching the core in its own step (the SharedCore rule).
- **Settings pages**: an empty `rex_rows(...)` is called in three places:
  - `notifications.rs`: `rex_rows(p, cx)` after the Agents card (G4).
  - `interface.rs`: `rex_rows(p, cx)` at the end (G4).
  - `accounts.rs`: `rex_rows(rows, card, tool, &store)` inside each tool's card, before "Add account" (G9).

## Tests

- **New:**
  - `keymap::tests::every_palette_command_has_an_action`: each `PALETTE` command round-trips `action_for` → `command_of`, and each one with a Mac chord is bound to that chord.
  - `tests/shell.rs::shell_sets_gpui_features`: in the Harness, `core.features == Features::GPUI`.
- **Red step:** both new tests failed before the implementation. The keymap test hit `unreachable` on `UndoClose`; the shell test found the features were `NONE`.
- **Changed:** `every_binding_parses_back_to_core`. For a `GPUI_ONLY` command it now asserts that `command_for_on` returns `None` (egui's path is unchanged) and that the binding equals `chord_for`'s chord.
- **Still passing:** `contrast_pairs_meet_4_5`, with the three new Error rows.
- **GPUI Gate:** `cargo fmt --check` ok; `cargo clippy --all-targets -- -D warnings` clean; `cargo test --no-fail-fast` 364 passed, 0 failed (A0 had 361, plus the two new tests; the difference of one is not explained).
- **Main Gate:** not run, since no main-workspace crate changed (the rules ask for it only if the core API changes).

## Deviations

1. **Pump hooks are in `shell/pump.rs`, not `shell/mod.rs`.** The pump's turn lives there, and G3's brief already names `shell/{mod.rs, pump.rs}`.
2. **Dock badge hook.** The pump calls `app_icon::sync_badge(&mut Badge, &SharedCore)`, not `set_badge(...)` directly. The badge count has no core accessor until N2, and G2 needs per-turn state to set the badge only on a change. `set_badge(count)` exists as G2's API.
3. **Stub state types.** `notify_mac::Clicks`, `sound::Player` and `app_icon::Badge` are added as `Pump` fields so that G2 and G3 can keep state without new mount points. G3 and G2 fill in the structs.
4. **`activity_view::render` draws the full sidebar element**, not just the list. G7 keeps the head and footer itself, presumably by reusing the sidebar's parts.
5. **Extra contrast pairs** for A0's Error header and badge (A0 asked A2 for them).

## Concerns

- **Holding ⇧⌘T.** Resolved in the follow-up: `UndoClose` and `ToggleActivity` are now fire-once.
- **G8 must rework the title cell's drag regions.** They still span the whole cell to the right of the toggle, so G8 must cut out the plates (its brief has `drag_region_excludes_title_tools`).
- **Not yet reviewed against the final A0.** This is built on A0's unreviewed tip; if A0's `Features`, `PALETTE` or `activity_mode` change, merge and rerun the gate.

## Owner hand checks

- gpui: nothing visible changes. The sidebar, title cell and settings pages look as before. ⌘↑ / ⌘↓ / ⇧⌘T / ⌘. / ⌥⌘[ / ⌥⌘] do nothing until the filling tasks land (as before: `is_app_chord` already kept every ⌘ chord from the terminal).
- egui: untouched.

## Follow-up (after approval)

Commit: `3aba492` app-gpui: Rex-adopt scaffold follow-ups (fire-once, click wake, launcher contrast hook).

1. **Fire-once.** `shell::fires_once` now includes `UndoClose` (a held ⇧⌘T would reopen pane after pane) and `ToggleActivity` (a held ⌘. would flicker the sidebar). The held-key test loop in `tests/launcher.rs` checks both.
2. **Click wake path for G3.** `notify_mac::Clicks` now holds the pump's waker:
   - `Clicks::new(waker)` and `Clicks::waker() -> Option<&Waker>`.
   - `Shell::new` builds the pump's `Clicks` from the core waker (`waker_in(..., pump::on_wake)`). When G3's delegate queues a click and calls `waker().wake()`, a pump turn runs `deliver_clicks` even while the app is idle.
   - Test: `notify_mac::tests::clicks_wake_the_pump`.
3. **G6 contrast hook.** `launcher::contrast_pairs(theme)` is empty and is called from `palette::contrast_pairs`, so G6 does not need to edit `palette.rs`.
4. **Report corrected.** The "bindings intercept keys from the terminal" concern was wrong: `is_app_chord` already treated every ⌘ chord as the app's, so these chords never reached the terminal. That concern is removed and the owner hand-check line rewritten.

GPUI Gate: fmt ok; clippy `--all-targets -D warnings` clean; `cargo test --no-fail-fast` 365 passed, 0 failed.
