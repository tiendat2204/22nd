# Task E1 review: agent-named tabs (rx-e1, 0b9a5b6)

Reviewed: `git diff 9e9c6dd...rx-e1` (7 files, +136/-17), against `common.md`, survey item 21 (and section (b) item 1),
`docs/research/2026-12-07-rex-adopt.md:50` and `task-E1-report.md`. app-gpui was read, not run. I did not run cargo
(nothing needed a run to settle); the author's gate lines are taken as reported.

## Critical

None.

## Important

None.

## Minor

1. **A finished program's title outlives it and hides later titles**
   - Where: `crates/core/src/workspace/program.rs:261-266` (`program_title`) together with `Records::on_prompt`, which
     keeps Done and Error roots (`crates/term/src/program.rs:177-185`).
   - The report says this is deliberate ("the tab keeps saying what finished"). The mark goes, but the label stays:
     - A Done root goes to `Idle` once seen.
     - Its title still beats the shell's or agent's OSC title until a new root report, a 7501 clear, or RIS.
   - Scenario (a): a tool sends `state=done:title=Deploy staging` and exits. The user focuses the tab, so the mark goes.
     They then work in that shell for hours, and the capsule and header still read "Deploy staging" instead of the
     cwd title.
   - Scenario (b): the user then starts `claude` in that pane.
     - Until the first hook report (`UserPromptSubmit`), the hook store is empty.
     - The daemon's `merge` (`crates/daemon/src/report.rs:70`) therefore returns the terminal's Done view, and the tab
       reads "Deploy staging" in place of Claude's OSC title.
     - The same happens again after Claude's `SessionEnd`, which sends a clear.
   - Scenario (c): a tool sent `state=error:title=Build failed` earlier.
     - Error (urgency 3) beats Claude's hook Working (2) and Done (1) in `merge`.
     - The tab says "Build failed" while Claude works.
     - The Error mark was already stuck like this before E1. E1 adds the misleading label on top.
   - Fix: in `program_title`, return `None` when `self.program.done_seen.contains(&id)`. A seen Done then falls back to
     the OSC title. Ask the owner whether an Error title should also stay only until seen.
2. **A descendant's title can name the tab after the root is gone**
   - Where: `Records::view` (`crates/term/src/program.rs:237-272`) as consumed by `program_title`.
   - The research plan says "take the *root* record's `title`".
   - When there is no root, `view` picks the most urgent descendant, and a Done or Error descendant survives the prompt.
     That descendant's own title then becomes the tab label, and it does not go away on its own.
   - The report only covers the transient blocked-descendant case. That case is also not fully covered by "the capsule
     shows the blocked message anyway": a blocked descendant with a title and no `msg` puts its title on the capsule
     (`tab_bar.rs:237` falls back to `info.title`).
   - Scenario: an orchestrator reports a root `working title=Refactor auth` and a child `id=lint state=done
     title=Run lint`. The user presses ⌃C and the prompt returns (133;A), which drops the root. The tab and header now
     read "Run lint" indefinitely.
   - Fix: the `done_seen` gate from Minor 1 clears the Done case once the tab is seen. The exact fix (a root-only title)
     needs the root title on the wire, which is a proto change. Note it in KNOWN-GAPS (controller).
3. **The flag-off assertion does not test the flag guard** (`crates/core/src/workspace/tests/program.rs:477-482`)
   - Before `set_features(Features::NONE)`, the last report was `program: None`, so `views` holds nothing for `b`.
   - After that, `poll_program` returns early with the flag off and never stores the new titled report.
   - So the test stays green if the `features.program_status` check in `program_title` (`program.rs:262`) is deleted.
     That check is the "views from before the flag went off" case the report calls out.
   - Scenario: a later refactor drops the guard, the flag can be turned off at run time, and a stale program title
     shows in a flag-off core. No test catches it.
   - Fix: report a titled view, tick with the flag on, call `set_features(Features::NONE)` without ticking, and assert
     that `pane_title(b)` and `tab_info(..).title` are the OSC title.
4. **Change Session and Activity still show the session name** (a parity follow-up, not a regression)
   - Where: `launcher_input` (`crates/core/src/workspace/models.rs`, `label: info.name`), Activity
     (`models/activity.rs:161`, `tab_label(i, &self.name_of(session), …)`) and phase notifications
     (`workspace/program.rs:177`, `name_of`).
   - Scenario: two Claude tabs named "Fix login bug" and "Refactor tabs". In ⌘K and in the Activity list both read
     "claude", and typing "login" in ⌘K does not find the tab.
   - This is the same gap that already existed with Claude's own OSC title, and the survey scoped E1 to the tab and the
     header.
   - Fix (follow-up): show `pane_title` as the launcher tab's label or detail, behind `full_palette`, and in the
     Activity row.

## What was checked and holds

- **Sanitising**: `program_label` (`crates/core/src/models/tabs.rs:56-60`) runs `term::program::sanitize` again on the
  daemon's text.
  - Refused: C0, C1, DEL, `\n`, U+2028 and U+2029.
  - Stripped: bidi overrides and isolates (U+202A–202E, U+2066–2069), LRM, RLM and ALM, ZW* characters, BOM, tag
    characters and Hangul fillers.
  - After stripping, the text is trimmed, and nothing left means `None`, so the next source is used.
  - Tests cover ESC, newline, U+2028, U+202E, U+200B and a blank title.
- **Length**:
  - The parser already caps the decoded title at 192 *bytes* (`program.rs:343`). The core cap is 192 *chars* (`ellipsize`,
    char-based, so it cannot split a UTF-8 boundary), so it never fires on wire data. It is defence in depth. The doc
    comment says "the parser's own bound … in chars", which is slightly off, with no effect.
  - On screen, every place is width-bound:
    - Capsule: `measured` (200 chars), then `fit_width`.
    - Header: `fit_width` to the room left.
    - Drag ghost: `max_w` plus ellipsis.
  - `header_fit` caps the title it wants at `HEADER_TITLE_MIN`, so a long title cannot push out the split and close
    buttons.
- **Lifecycle**: the label follows the folded `ProgramView` exactly.
  - Prompt (133;A) and exit drop live roots, and the title goes with them. Done and Error remain (see Minor 1).
  - RIS clears all records, and a 7501 `clear` drops the root.
  - A new root report without a title replaces the stored title, because records store the last report as is.
  - A new daemon epoch resets `ProgramTrack` (`program.rs:117`).
  - `views` is rebuilt every tick, so a session whose report has no program loses its title at once.
  - Unpark folds the report again, so the title comes back after ⇧⌘T, which is correct.
- **egui unchanged**:
  - `program_title` returns `None` unless `Features::program_status` is on, and egui never turns it on.
  - `pane_title` is therefore `display_title(infos.get(&id), None, shell)`, the same as the old
    `display_title(info, shell)`.
  - The egui header's old `info` was `self.core.infos.get(&session)`, the same source.
  - `tab_info` is unchanged for egui by the same reasoning.
  - Dropping the `display_title` re-export from `crates/app/src/tabs.rs` only affects compilation, and nothing in
    `crates/app` uses it.
- **SharedCore**: `plan_header` takes `&WorkspaceCore` and only adds a `core.pane_title(session)` call. There is no
  new `view.update` or `entity.read`, and gpui adds no logic of its own.
- **Protocol 7**: no proto, daemon or term file changed; only the existing public `sanitize` is used. **No GPL.**
- **Tests**:
  - `program_title_names_the_tab_and_header` checks behaviour: the header and the focused tab's capsule, the other
    pane untouched, a blank title falling back, and the view going away clearing the label.
  - It runs on the `Rig`'s temp homes, and no new env or home use was added.
  - The flag-off half is weak (Minor 3).

## Merge with the current gpui-port (7946017 + c90f802: E3, E4, E5, E7, E7b, F4)

- `git merge-tree --write-tree gpui-port rx-e1` merges cleanly (tree f0bf985).
- **Overlapping files**:
  - `workspace/models.rs`: F4 added a keymap notice near line 425, and E7b reordered the `tick` phase facts near line
    515. E1 changes `tab_info`, around lines 164-180, so the hunks are apart.
  - `workspace/tests/program.rs`: E7 appended a test inside `mod notices`, and E1 inserts before that module.
  - `app/src/workspace_view.rs`: gpui-port only touched test call sites around line 3802.
- **Callers**: gpui-port has no new `display_title` call sites (git grep: only the three E1 rewrites), so the new
  3-arg signature breaks nothing.
- **E7's `sanitize` (keeps a ZWJ between two emoji)**: `program_label` re-runs it, and it is idempotent. The E1 tests
  use U+200B and U+202E, which are still stripped.
- **E7's last-known agent and the agent switch**: they read `app` and `AgentKind`, never `title`. `phase_facts` and
  notification labels use `name_of`, so a program title never reaches a notification, the badge or the Activity list.
- **Existing tests**: no gpui-port test sets `ProgramView.title` and then reads a tab or header title. `flows.rs`
  `report()` sends `title: None`, and `blocked_carries_kind_and_msg` only reads `attention().title`.
- **After the merge** (Mac): run `cargo test -p twenty2nd-core program_title display_title` plus the app-gpui
  `header`, `groups` and `flows` tests.

## Verdict

**Ready to merge.** No Critical or Important findings. Minor 1 and 2 are lifecycle choices for the owner; the
`done_seen` gate is a one-line fix if the owner wants it. Minor 3 is a test hardening that can ride with the merge.
