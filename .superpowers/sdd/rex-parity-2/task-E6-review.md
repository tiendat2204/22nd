# Task E6 review: Copy Debug Info (rx-e6, 49e9bfd + merge 4eaadb8)

Reviewed: `git diff 7946017...rx-e6` (11 files, +425/-12), checked against `git show 49e9bfd`, `common.md` and
`task-E6-report.md`. I read app-gpui but did not run it. I did not run cargo: reading the code settled every
question, so the author's post-merge gate lines are taken as reported.

## Critical

None.

## Important

None.

## Minor

1. **Theme ids are shown verbatim, and the `~` guard is only a substring replace.**
   - Where: `crates/core/src/diagnostics.rs:92-93` and `:177-186`.
   - Theme ids are the only free text in the report. `settings.json` keeps them "as written"
     (`prefs/settings.rs:202-207`). An imported theme's id is `imported-<slug of the file stem>`
     (`theme_store.rs:248-254`).
   - Scenario A: the owner imports `Jane Doe Work.itermcolors`. The report shows
     `dark_theme: imported-jane-doe-work`.
   - Scenario B: the owner hand-edits `"dark_theme": "/Volumes/Work/jdoe/themes/x"`, a path outside `$HOME`. It is
     copied whole.
   - Scenario C: the owner writes `/users/jdoe/...` in lower case, which APFS accepts. The replace is case-sensitive,
     so it is not redacted.
   - Scenario D: `HOME=/Users/al` turns `/Users/alice/x` into `~ice/x`, because the replace has no boundary check.
   - Scenario E: an id that contains `\n` adds fake lines to the report.
   - The sources are self-authored or unlikely, so this does not block. It is still the one place where the
     "no paths" promise depends on the guard.
   - Fix: print a theme id only if it is a built-in id or matches `imported-[a-z0-9-]+`. Otherwise print `custom`.
     An imported id can also be reduced to `imported`. The home guard then has nothing to catch.

2. **`copy_on_select` (E5, merged in 4eaadb8) is missing from the report.**
   - Where: `crates/core/src/diagnostics.rs:86-132`.
   - The report says "each `Settings` field, listed by hand", and the merge brought in a field the list does not have.
   - Scenario: a user files "dragging doesn't copy". The pasted report has no `copy_on_select` line, so triage cannot
     tell whether the setting is off.
   - Fix: add `copy_on_select: on/off`. Destructure `Settings { version, scheme, …, last_update_check: _, extra }`
     with no `..`, so that a new field breaks the build here.

3. **Debug info cannot be copied while the daemon is reconnecting.**
   - Where: `crates/core/src/workspace/commands.rs:266-275` and `:286-288`.
   - While `epoch_pending` is set, `open_launcher` returns early, so the palette never opens. `run_shortcut` also drops
     every command outside its `sessionless` list.
   - Scenario: the daemon drops and the status line reads "Reconnecting…". The user binds `copy_debug_info` in
     `keybindings.json` (F4 made it rebindable) and presses the chord. Nothing happens, at the moment a report is most
     useful.
   - This also makes `DaemonState::Reconnecting` in the report almost unreachable.
   - Fix: add `Command::CopyDebugInfo` to the `sessionless` `matches!` in `run_shortcut`. The report names no session.

4. **No test covers `WorkspaceCore`'s home wiring into the redaction.**
   - Where: `crates/core/src/workspace/tests/commands.rs:923-959`, and `diagnostics.rs:208`.
   - The core test sets `core.home` but puts nothing under it in the report. The leak test calls `report()` directly.
   - Scenario: a refactor passes `home: None` in `debug_info()`. A theme id under the home dir then leaks, and every
     test stays green.
   - Fix: in the core test, set `dark_theme` to `<core.home>/themes/x` in `r.core.settings`, then assert
     `dark_theme: ~/themes/x` and that the temp dir is absent.

## What was checked and holds

- **Every other field is private.**
  - These carry only versions, states or counts: app version (`update_check::RUNNING`), `PROTOCOL_VERSION`,
    `HANDOFF_VERSION`, engine kind, `std::env::consts::{OS, ARCH}`, the daemon state from `daemon_row()`, epoch,
    session, repo and worktree counts, `Features` `{:?}` (booleans only), and the settings enums, booleans and
    numbers.
  - `ConnectionState::Lost(reason)` prints only `lost`, and the reason is never read (`:68-72`).
  - `extra` is counted, never shown (`:132`). `last_update_check` (its tag and time) is left out.
  - `NotifyConfig` is printed in full: four switches, `osc_notify` and the matrix. None of it is free text.
  - Nothing reads env values except `$HOME`, which is only used to redact. `engine_for_new_sessions` reads
    `TWENTY2ND_ENGINE`, but prints only the engine kind.
  - `Effects` is never logged anywhere: grep finds no `{fx:?}` and no `log::` or `tracing::` call.
- **Redaction mechanics.**
  - A trailing `/` or `\` is trimmed, so `/h/me/` works; the test covers it.
  - A root or blank home is skipped. A non-UTF-8 home is skipped, but then it cannot appear in UTF-8 settings text
    either.
  - Windows separators are not a concern: app-gpui is macOS-only and egui never runs the command.
  - The remaining gaps (case, boundary) are Minor 1.
- **egui unchanged.**
  - No file under `crates/app` changed, and `crates/proto` is untouched (protocol stays 7).
  - `Features::NONE.enables(CopyDebugInfo)` is false (`features.rs:78`). The gate is checked first in `run_inner`, so
    the command does not even close CHANGES; `gpui_commands_do_nothing_without_features` covers this through
    `GPUI_ONLY`.
  - `PALETTE` is `LISTED` followed by `GPUI_ONLY`; `listed_is_unchanged` still pins 23.
  - Every `Effects` literal uses `..Default::default()`. `Effects` was not `Copy`, so adding a `String` field changes
    no derive.
- **Merge correctness.**
  - `features.rs:74-78` keeps every arm: BalanceSplits and SplitBestFit on `full_palette`, ReloadKeybindings on
    `keybindings`, CopyDebugInfo on `full_palette`.
  - `Effects` keeps `keybindings` and adds `copy_text`. `merge` folds both, the later `copy_text` winning
    (`commands.rs:92-95`).
  - The CHANGES exemption lists ReloadKeybindings and CopyDebugInfo.
  - In `shell/effects.rs`, the keybindings rebind and the copy are separate blocks.
  - `keymap.rs` appends the action, and its `command_table!` row follows ReloadKeybindings. As a result,
    `every_action_command_has_an_id` (table order == `IDS` order) holds. `copy_debug_info` is last in `IDS`
    (`keybindings.rs:75`) and in its golden list (`:539`).
  - `PALETTE_ONLY` in `commands.rs:1329-1334` has 4 entries, and its test checks that none has a chord or a hint on
    either platform.
  - The chordless `matches!` in `flows.rs:913-920` lists all four commands, and `continue`s past them.
  - The original feature's `palette_only` helper and its `let Some … else continue` in flows were replaced by
    gpui-port's (E3/F4) stricter versions. Nothing was lost.
- **SharedCore.**
  - `effects::apply` writes the clipboard outside any core borrow, then calls `shell.core.with_mut(|c| c.set_info(…))`.
    There is no `view.update` or `entity.read` inside it, which matches the `keybindings` block above it.
  - `apply` is reached from the action path (`shell/mod.rs:898`), the launcher event (`:484`), intents (`:801`) and
    the pump (`pump.rs:193`). It is never called inside a `with`/`with_mut`.
- **`set_info` made `pub` is safe.**
  - Both fields it writes, `message` and `info_message`, are already `pub` (`core.rs:124-128`), and gpui already
    writes them directly (`shell/mod.rs:715-718`), so this adds no capability.
  - It keeps the two in step, which is the invariant `models.rs:416` relies on to pick `Notice::Info`.
  - `clear_undo_hint` matches only the "Closed … — ⇧⌘T to undo" text, so it never clears "Debug info copied".
- **Tests.**
  - The diagnostics unit tests are pure: no I/O, fake home, token and email.
  - The core test runs in the `Rig` temp dir. It asserts the exact effect (only `copy_text`), versions, counts and
    `full_palette: true`, that the rig's paths and names are absent, and that CHANGES is untouched.
  - The flows test uses the harness temp root and `ShellServices::offline()`. It asserts the clipboard text, the Info
    notice in both fields, and that no PTY write happens.
  - No network, and nothing writes to `~/.claude`, `~/.codex` or `~/.claude.json`. No GPL code was added.

## Verdict

Ready to merge. No Critical or Important findings. Minor 2 (the missing `copy_on_select` line) and Minor 3 (one
`matches!` arm) are cheap to fold in.
