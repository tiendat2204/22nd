# Task G4 report: Settings rows for the activity matrix, terminal notifications and Undo Close

Status: DONE. Branch `rx-g4` (worktree `/Users/admin/WebstormProjects/22nd-rx-g4`, base 7213972), commit `1181067` "app-gpui: activity matrix and undo-close settings". Not pushed.

## What
- **Notifications page** (`pages/notifications.rs`, `rex_rows`): after today's Agents card:
  - Section "Program activity" with a grid card: a header row (Tab / Notify / Dock / Sound) and one row per state (Working, Blocked, Error, Done) with four switches. Selectors: `row-program-activity` (header), `{state}-{channel}-toggle` (e.g. `blocked-sound-toggle`).
  - Every switch writes through the notify hook (`NotifyGlue::update_config`), so the change is applied at once and saved to `notify.json`. Dock is `Channels::badge`.
  - **No switch is greyed out.** Sound stays live with Notify off (N2 fix round 1: a sound-only row plays with no banner).
  - The grid is one search unit: a query that matches its title, a state or a channel shows the whole grid. All of its labels are recorded each pass.
  - "Terminal notifications" dropdown (Off / Agent tabs / All tabs) in its own card, writing `NotifyConfig::osc_notify` the same way.
- **Interface page** (`pages/interface.rs`, `rex_rows`): "Undo close" dropdown (Off / 10 s / 30 s / 1 min / 5 min) after the Panes card.
  - It writes `undo_close_secs` through `SettingsStore`. The shell's store observer then calls `WorkspaceCore::settings_changed`, the same path every other settings.json row uses.
  - A hand-edited value (e.g. 45, or 600) is shown as its own sorted entry ("45 s", "10 min") instead of falling back to "Off". This matches the precedent of `warning_options` and `dimming_options`.
  - Sub line: "How long ⇧⌘T can reopen a closed tab or pane" (from `hint(platform, UndoClose)`).
- **Core `settings_nav.rs`:**
  - Constants `PROGRAM_ACTIVITY`, `ACTIVITY_STATES`, `ACTIVITY_CHANNELS`, `TERMINAL_NOTIFICATIONS`, `UNDO_CLOSE`, `NOTIFICATIONS_EXTRA_LABELS`, `INTERFACE_EXTRA_LABELS`, `UNDO_CLOSE_STEPS`.
  - `undo_close_options(current)`.
  - `extra_labels` filled for Notifications and Interface.
  - New `hit_with_extra(page, q)` (labels plus extra_labels).
  - `Nav::set_query` and `Nav::hits` now use `hit_with_extra`. `Nav` is used only by gpui; egui calls `Page::hit` directly, which is unchanged.
- **Core `notify.rs`:** `NotifyGlue::config(&self) -> &NotifyConfig`, an accessor placed next to `chip()`.
- **gpui hooks:**
  - `SettingsHooks::notify_config` is a new reader. Its default is `NotifyConfig::default()`. The shell fills it in `install_hooks` with `c.with(|c| c.notify.config().clone())`, a read inside `with`.
  - `hooks::notify_config(cx)`.
  - `hooks::edit_notify(edit, cx)`; `set_notify` now goes through it.

## Tests
- Core (`settings_nav` tests):
  - `egui_labels_unchanged`: `Page::labels` equals today's literal arrays for every page, and egui's `hit` finds none of the new rows.
  - `extra_labels_are_the_gpui_rows`.
  - `nav_search_finds_the_gpui_rows`.
  - `undo_close_options_offer_the_steps_and_a_hand_edit`.
  - Red run first (compile errors for the missing items), then 16/16 green.
- gpui (`tests/settings_window.rs`):
  - `matrix_grid_writes_notify_json`: real glue with a root through the shell's own hooks. Sound on with Notify off works, and `notify.json` on disk matches.
  - `osc_dropdown_writes_notify_json`.
  - `undo_close_dropdown_writes_settings`: `settings_changed_at` is set, `settings.json` holds 0, and the hand-edited 45 is listed.
  - `search_finds_program_activity_rows`.
  - `every_drawn_label_is_searchable` now accepts `labels ∪ extra_labels`. This is the same line change as G9's, and G9's import change too, so those hunks merge identically.
- GPUI Gate:
  - fmt ok; clippy `--all-targets -D warnings` clean.
  - `cargo test --no-fail-fast`: 24 result lines, 370 passed, 0 failed.
  - The first full run gave only 11 result lines while the disk was down to 565 MB free; the rerun was complete and green.
- Main Gate:
  - fmt ok; clippy ×3 clean.
  - `cargo test --workspace --no-fail-fast`: 77 result lines, 2182 passed, 1 failed. The one failure was the known path artefact `header_names_the_alacritty_version_in_cargo_lock`. Doctests also failed with "can't find crate", from shared-target churn. After touching the listed files and rerunning: term lib 158/158 ok, `--workspace --doc` 13 results ok.
  - Light scheme: 423 passed.
  - check-standalone ok.
  - `git diff 7213972 -- crates/app crates/ui` is empty, and Cargo.lock is unchanged.

## Deviations
- **Files outside the brief's list:** `settings_window/hooks.rs` and `shell/mod.rs` (the new `notify_config` reader), and `core/src/notify.rs` (the `config()` accessor). The page has to read the matrix and `osc_notify`, and `NotifyChip` carries neither. I added a hook field and a method rather than extending the core struct `NotifyChip`. No Command, setting, message or variant was added.
- **`edit_notify` defers its Settings refresh** (`cx.defer`). A dropdown's pick arrives inside the SettingsView's update, and a synchronous refresh panicked with a reentrant update. `set_notify` (the switches) is deferred the same way; this has no visible effect.
- **Extra searchable labels:** the four channel titles (Tab, Notify, Dock, Sound) besides the states. Because of "Tab", a search for "tab" also shows the grid on Notifications, but Interface still wins the jump since it comes first in the list.

## Merge notes (G9)
- `extra_labels` is now one arm per page with content, plus `Page::Accounts | Page::General | Page::Themes | Page::Terminal | Page::Shortcuts => &[]`. To union with G9: add G9's `Page::Accounts => crate::accounts::screen::HOOK_LABELS,` arm and remove `Page::Accounts` from the catch-all. This is a trivial conflict in that one match.
- `tests/settings_window.rs`: G9's two changed lines are byte-identical here.

## Concerns
- Disk was nearly full (565 MB) during the GPUI run and later rose to 17 GB. Shared targets were not deleted.
- The grid is live whether or not the global "Notifications" switch is on. N1's policy decides what that switch gates.

## Owner hand checks
- gpui Settings → Notifications:
  - The grid's columns line up under Tab / Notify / Dock / Sound.
  - Turn Blocked → Notify off and Sound on, then make Claude block in a background tab: you get a Ping and no banner.
  - Search "sound" from Accounts: it jumps to Notifications and shows the whole grid.
- Terminal notifications = Off: `printf '\e]9;hi\a'` in an agent tab shows nothing. All tabs: a plain shell tab shows it.
- Interface → Undo close = Off: closing a pane kills it, and ⇧⌘T says "Nothing to undo". 10 s: the pane can be reopened for about 10 s.
- egui Settings: no new rows, and its search is unchanged.

## Fix round 1
**Merge:** `git merge gpui-port` was a fast-forward to b62f8ce, because gpui-port already contained `1181067`. Fix commit: `53483fb`.

1. **MEDIUM: egui's nav searched the gpui-only rows.** My first-round claim that `Nav` was gpui-only was wrong: egui uses it too (`crates/app/src/settings_window/mod.rs`).
   - `Nav` now has a private `extra` flag, with `Nav::default()` set to `extra: false`, which is egui's behaviour, `Page::hit` only.
   - The new `Nav::with_extra_labels()` sets `extra: true` and searches `labels ∪ extra_labels` through `hit_with_extra`.
   - The gpui `Host` builds its nav with `with_extra_labels()`. No other gpui code calls `Page::hit`.
   - New core test `egui_nav_ignores_the_gpui_rows`: `Nav::default().set_query(q)` for "undo", "sound", "blocked", "program activity" and "terminal notif" leaves the page on Accounts with no hits. `nav_search_finds_the_gpui_rows` now uses `with_extra_labels()`.
   - **G9:** its `extra_labels(Page::Accounts)` arm is read only through `hit_with_extra`, so after the merge it reaches the same gpui-only entry. Its test change (`labels ∪ extra_labels` in `every_drawn_label_is_searchable`) is unaffected.
2. **LOW: grid hits.** The grid used to add one hit per matching label. It now restores `rows.hits` after asking about every label (all are still recorded) and adds one hit per drawn row: the header and the 4 state rows, so 5. `search_finds_program_activity_rows` asserts 5 for "program activity" and 2 + 5 + 1 for "o", which matches six grid labels.
3. **Optional UX, done.** The Terminal notifications sub-line now reads "Notifications programs send (OSC 9 and 777); their sound follows Blocked". I checked it against `Policy::wants_sound_for`: a Notice has no phase and uses Blocked's sound switch.

**Gates (on the merged tree):**
- Focused: core `settings_nav` 17/17, gpui `settings_window` 27/27.
- GPUI Gate:
  - fmt ok; clippy clean.
  - Full `cargo test`: 18 results, 317 passed, 0 failed. Nine targets failed with "extern location … does not exist", a shared-target rebuild by other worktrees, not this code.
  - Those 8 test targets rerun: 97 passed, 0 failed. Doctests rerun: ok.
  - Total: 27 result lines, 414 passed, 0 failed.
- Main Gate:
  - fmt ok; clippy ×3 clean.
  - `cargo test --workspace`: 81 results, 2166 passed, 0 failed. Five targets did not build because of the same shared-target churn (daemon handoff/panic/search, ui themes_color32/widgets). After touching and rerunning: daemon 30 passed, ui 16 passed.
  - Light scheme: 423 passed. check-standalone ok.
  - `git diff b62f8ce -- crates/app crates/ui` is empty; Cargo.lock is unchanged.
