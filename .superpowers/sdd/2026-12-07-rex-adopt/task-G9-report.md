# Task G9 report: agent hook status on the Accounts page

Worktree `/Users/admin/WebstormProjects/22nd-rx-g9`, branch `rx-g9` (base `a86a29d`). Commit `0d88cfe app-gpui: agent hook status rows`. Not pushed.

## What was done

### `crates/app-gpui/src/settings_window/pages/accounts.rs`
- **"Status hooks" row.** Every tool's card ends with this row, drawn just before "Add account". It sits under the label `Claude status hooks` or `Codex status hooks` and is titled "Status hooks".
  - Its sub line shows the state: `Installed`, `Outdated`, `Missing` or `Not 22nd's`. When the last install failed, the error follows the state (`Outdated · <error>`).
  - Its button follows the state:

    | State | Button |
    |---|---|
    | Missing | Install |
    | Outdated | Repair |
    | Not 22nd's | Repair |
    | Installed | none |

  - While an install runs, the button is greyed.
- **Status read.** The status comes from `hooks::hook_status(layout, exe)`, which only reads. Results are cached in a page-owned `HookState` and read again at most every 2 s (`HOOK_STATUS_TTL`), and right after an install.
  - The layout is copied out in the existing `with_accounts` snapshot, as `panel.source().home().layout()`.
  - The exe is `22nd-daemon` beside the app, the same rule as `start_agent_hooks` (`daemon_exe()` filtered to an existing file).
  - With no hook program or no accounts home, no hook rows are drawn.
- **Install / Repair.** The click runs `hooks::install_hooks(layout, exe)` on gpui's background executor, one install at a time. That function writes only `<root>/agent-hooks`. When it finishes, the page reads the status again and calls `settings_window::refresh`. The token is never read or shown, and neither file holds it.
- **Codex opt-in.** Only Codex's card has the toggle `Send Codex turns to 22nd`, with the sub line "Replaces a notify program set in your Codex config while 22nd runs it".
  - Switching it on first replaces the toggle with a confirmation row: "Turn on the Codex hook?" with the same note and two buttons, `Turn on` and `Cancel`.
  - `Turn on` sets `Settings::codex_hook = true` through the `SettingsStore`. The shell's core then saves it (`settings_changed`), and `codex_hook_env` picks it up at the next spawn.
  - Switching it off happens at once, with no confirmation.
- New public items: `HooksDrawn` (with `sub()`), `HookState`, `hooks_plan`, `CODEX_HOOK_NOTE`, `HOOK_STATUS_TTL`, `SectionDrawn::hooks`, `AccountsPage::{set_hook_exe, cancel_confirm}`.
- The scaffold's `rex_rows` now has a body and takes the extra parameters it needs.

### Small glue outside `accounts.rs`
- **`settings_window/mod.rs`:**
  - Esc takes back the Codex question first, before a band, the search or the window.
  - Changing page drops the question.
  - New `SettingsView::set_hook_exe`, which tests use to point the page at a stand-in hook program.
- **Core:**
  - New `accounts::screen::HOOK_LABELS`, holding the three new labels.
  - `settings_nav::extra_labels(Page::Accounts)` now returns them. This is the gpui-only label mechanism A0 set up.
  - `LABELS` and `Page::labels` are unchanged, so egui's search index and tests are untouched. `git diff a86a29d -- crates/app crates/ui` is empty.
- **`tests/settings_window.rs`:** `every_drawn_label_is_searchable` now accepts `labels ∪ extra_labels`. G4 needs the same change.

## Tests
- Unit test `hook_row_shows_status`: words and button for each state; the opt-in exists only for Codex; the confirmation flag; the busy flag; the error in the sub line.
- `tests/accounts_screen.rs`:
  - `repair_rewrites_outdated_file`: files installed for another exe show Outdated with Repair; a click on `claude-status-hooks-btn-0` brings back Installed, and `hook_status` is Current with the new exe in the file. The fake `$HOME` is unchanged byte for byte, using a canary `~/.claude/settings.json`, and no `~/.claude.json` appears.
  - `codex_toggle_needs_confirmation`: the toggle alone does not save; Cancel keeps the setting off; Esc takes the question back without clearing the search or closing the window; `Turn on` saves `codex_hook` and sets `settings_changed_at`; switching off happens at once.
  - `no_hook_program_no_hook_rows`
  - New rig helpers: `rig_tools(.., codex)` and `screen_on`.
- TDD: the unit test was run first and failed to compile (red), then went green.
- GPUI Gate: fmt ok; clippy `--all-targets -D warnings` clean; `cargo test`: 369 passed, 0 failed (`accounts_screen` 20/20).
- Main Gate, run because core changed: fmt ok; all three clippy runs clean; `cargo test --workspace --no-fail-fast`: 2107 passed, 0 failed; light scheme 423 passed; check-standalone ok.

## Deviations
- The brief named only `accounts.rs`. To keep the new rows searchable without changing egui's index, I also touched core: `HOOK_LABELS` and the Accounts arm of `extra_labels`. I also touched `settings_window/mod.rs` for Esc and the test hook. No Command, setting or message variant was added.
- The confirmation is a row in the card, not a docked band. Bands are driven by `AccountsPanel` dialogs, and a page-local question did not need one. Esc still treats it as the innermost thing.
- Both tools show the same status, because `hook_status` covers both files together.

## Concerns
- **Merge with G4:** G4 fills the other arms of `extra_labels` and makes gpui's nav search use `labels + extra_labels`. Until that lands, searching "status hooks" from another page does not jump to Accounts. On the Accounts page itself the rows filter correctly, though the left column may say "No results". The conflict with G4 is a one-line merge in `extra_labels` plus the `every_drawn_label_is_searchable` assertion.
- The rows assume `Features::agent_hooks` is on, which it always is in gpui. The page does not read `Features`.
- In a dev run the hook program is `target/debug/22nd-daemon`, so the rows reflect that exe; this matches the core's install at start (see S9).

## Owner hand checks
- Open Settings → Accounts with Claude (and Codex) installed. Each card shows "Status hooks · Installed" after the startup install.
- Change one byte in `<data root>/agent-hooks/claude-settings.json`. The row shows Outdated or "Not 22nd's" within about 2 s of a redraw. Repair brings back Installed.
- Turn on the Codex toggle: the question appears; Esc or Cancel keeps it off; `Turn on` saves `"codex_hook": true` in settings.json. A new tab's `codex` then gets `-c notify=…`, which needs S7 for the token.
- Check that `~/.claude`, `~/.codex` and `~/.claude.json` mtimes are unchanged after using Install / Repair.

## Review follow-up

The review items below are fixed in a new commit (see `git log -1` on `rx-g9`).

- **Item 2 (Esc order).** Esc now closes an open band before it takes back the Codex question (`cancel_band || cancel_confirm`).
  - New test `esc_closes_a_band_before_the_codex_question`. It fails with the old order.
  - The band in this test is opened through the panel, because the search hides the Remove button.
- **Item 3.** `codex_toggle_needs_confirmation` now checks that `settings_changed_at` is still `None` at three points: on the first draw, after the toggle, after Cancel and after Esc.
- **Item 4.** The same test checks that `<root>/agent-hooks` does not exist after a Missing row has been drawn.
- **Item 6.** `HooksDrawn::status` is now `Option`, and `hooks_plan` returns `Option`.
  - With no hook program but `codex_hook` on, Codex keeps its toggle so it can be turned off. No status row is drawn in that case.
  - New test `codex_opt_in_stays_offable_without_a_hook_program`, and the unit test is extended.
- **GPUI gate:** fmt ok, clippy clean, `cargo test` 371 passed and 0 failed.
