# Task X1h report: parity rows P47–P58 and README features (doc only)

**Status:** DONE. Commit `c9d8d65` on `rx-x1h` (base `39d9200`), worktree `D:/bai tap/22nd-rx-x1h`.
Not pushed. `gpui-port` was not touched.

## Files
- `docs/handoff/gpui-parity.md`
  - Intro: P1–P46's "every test passed" now covers only those rows. A new bullet for P47–P58 says
    they were written on Windows at 39d9200, lists the crate markers (core, term, daemon, client,
    notify, accounts, agent, design; no marker means app-gpui), and says the Result reads
    **Mac run** until X1's Mac gate. It also points to `docs/handoff/KNOWN-GAPS.md` (X1e) for the
    Rex-adopt gaps.
  - Corrections: P58 (G8) replaces the last sentence of "UX1 title cell". The eye / ⌘ / `+` are
    now at the right edge of the sidebar's title cell, not in the title-row tab bar.
  - Table rows P47–P58 (12 rows):
    - P47 OSC 7501 states and messages (T)
    - P48 agent hooks (T + H)
    - P49 Error mark and progress pie (T)
    - P50 Dock badge (T; notes the G15 fix in X1g)
    - P51 notification click (T + H, bundled)
    - P52 notification matrix, terminal notifications (OSC 9 / 777) and sounds (T + H for sounds)
    - P53 Undo Close (T; notes G14 / X1c, undo notices in the warning colour)
    - P54 rebuild after `pkill 22nd-daemon` and after a reboot (T + H)
    - P55 palette (T)
    - P56 prompt jumps and back / forward (T + H for prompt jumps in zsh)
    - P57 Activity (T)
    - P58 title tools (T)
  - Count: 58 rows. 18 rows wait on the owner (P48, P51, P52, P54 and P56 added).
  - New hand-check steps: H-P48, H-P51 (which also covers the real Dock badge), H-P52, H-P54,
    H-P56, under a "Rex-adopt hand checks" heading that says to use the bundle.
- `README.md`: a line "The macOS build (gpui) also has:" followed by 6 bullets:
  - agent status on tabs (hooks, OSC 7501, Error mark and pie, Codex opt-in)
  - Activity ⌘.
  - notifications that open their pane, Dock badge and sounds, terminal notifications
  - Undo Close ⇧⌘T
  - layout rebuild
  - palette, prompt jumps and back / forward

## Verification
- `git diff --check`: clean.
- Every test name in P47–P58 was checked by script against a list of every `#[test]` /
  `#[gpui::test]` function under `crates/`. All exist except the five flow tests marked
  "(X1g, run on the Mac)": `blocked_report_reaches_tab_badge_and_notification`,
  `undo_close_round_trip_keeps_session`, `rebuild_after_epoch_change_keeps_splits`,
  `palette_toggle_setting_then_activity_then_back` and `no_keys_reach_ptys_from_new_chords`.
- The sixth flow test, `idle_renders_stay_flat`, already exists in `tests/flows.rs` (and in
  `tests/smoke.rs`). P49 names it with "(X1g adds a Working record and a visible pie, run on the
  Mac)".
- A second script checked that each test's crate marker matches the crate the test lives in. No
  mismatches.
- UI texts quoted in the rows and hand checks were taken from the code:
  - "Program activity", Working / Blocked / Error / Done × Tab / Notify / Dock / Sound
  - "Terminal notifications" Off / Agent tabs / All tabs
  - "Undo close" (0 / 10 / 30 / 60 / 300 s, default 30)
  - Ping / Basso / Glass
  - "Nothing needs you"
  - "Status hooks" Installed / Outdated / Missing / Not 22nd's
  - the `rebuild_message` text
  - "Closed … — ⇧⌘T to undo"
  - "Toggle status on tabs"
  - `REBUILD_CAP` 32

## Unsure / for the controller
- **Result column says "Mac run", not "pass".** No test was run on Windows: gpui and the
  Unix-only term and daemon tests cannot run here, and the brief's gate is only `git diff
  --check`. Whoever runs X1's Mac gate should change these rows to pass or fail.
- **`docs/handoff/KNOWN-GAPS.md` is not on this base.** It is on `rx-x1e`, which merges after
  X1a–X1d. The doc points to it as "(X1e)", so the link is dangling until that merge.
- **H-P52's Error step** uses `printf '\e]7501;state=error:app=claude\e\\'` in a shell pane.
  `app=claude` is there so that `phase_facts` gives the record an agent kind (a phase with no
  kind is dropped). This was checked in the code, not tried by hand.
- **H-P54** says 22nd "reconnects to a fresh daemon" after `pkill`. This follows R6's own hand
  check; it was not observed.
- **README:** title tools (G8) are left out of the features list, because they are a placement
  change rather than a feature. The shortcuts table was not changed: it lists the egui and shared
  chords, and the brief named only the features list. The new chords appear in the feature
  bullets.
- **Line endings:** this Windows checkout uses CRLF with `core.autocrlf=true`. Git normalises to LF
  on commit, so this is not an issue.

## Fix round 1 (commit `c903006`, new commit on `rx-x1h`, no amend)

1. **Important: H-P48 date check.**
   - The intro to the Rex-adopt hand checks now says: before opening 22nd, quit every other
     Claude Code session and note the dates of the three files.
   - New step 2, right after Install / Repair (step 1) and before any Claude session: compare the
     dates. All three must be unchanged. The step says why it comes now: Claude Code rewrites
     `~/.claude.json` itself every time it starts.
   - The old later step is now step 6. It compares only `~/.claude/settings.json` and
     `~/.codex/config.toml`, and says to skip `~/.claude.json` because Claude updates it itself.
   - I record the dates before 22nd opens, not right after step 1. That way the comparison also
     catches anything Install / Repair writes. Quitting other Claude sessions keeps them from
     touching `~/.claude.json` in between.
2. **Minor: flow test count.** The intro bullet now says "the five flow tests marked (X1g, run on
   the Mac)", and adds that the sixth X1g flow test, `idle_renders_stay_flat`, already exists and
   X1g extends it.

`git diff --check` is clean.
