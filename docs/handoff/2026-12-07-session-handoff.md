# Session handoff — 2026-12-07

This file is the starting point for whoever continues the work, on any machine. It covers
where the work stands, what comes next, and the rules the work has followed. Read the
task-level detail under `.superpowers/sdd/` (force-added to git for this handoff). Each task
directory there has a `progress.md` ledger, one `task-<ID>-brief.md` per task, and one
`task-<ID>-report.md` per finished task, including its fix rounds.

## Night of 2026-12-07: Rex parity batch (read first on the Mac)

Owner: "check còn task gì cho macOS để như Rex thì làm luôn; mai chỉ review + test". The Mac day is for running and
checking only. Each task was built on Windows, reviewed, fixed and merged into `gpui-port` with `--no-ff`. Nothing
gpui, daemon or macOS-only in it has run: those parts are only cross-clippy'd for `aarch64-apple-darwin`.

- Sources: `.superpowers/sdd/rex-parity-2/`: `progress.md` (ledger), `f-batch.md` and `common.md` (designs and
  rules), and a `task-<ID>-report.md` and `task-<ID>-review.md` per task.
- Gaps left: `docs/handoff/KNOWN-GAPS.md`, "Rex parity batch (E1–E7, F1–F7): gaps left" (G44–G85).
- Windows gate at f3cf7b6 (controller): fmt and workspace clippy clean; core 851 passed, 8 failed (the known G30
  set); proto, agent and client pass; macOS cross-clippy clean for app-gpui, daemon, client and agent.
- This list comes on top of the older one below ("Windows session, 2026-12-07 evening"), which is still owed. Build
  the libghostty prefix first if it is missing, and run each shared gate once.

### What landed (merge commits, oldest first)

| Task | Merge | What |
|---|---|---|
| E3 | 229f30a | Balance Splits and Split Pane Best Fit (palette-only) |
| F4 | 1db53ea | Rebindable shortcuts: `keybindings.json` in the 22nd home, "Reload keybindings", effective chords in the palette and menu |
| E7 | 05b371c | Login tab env (G17), ZWJ emoji kept in titles (G01), debounced phases fire later (G10), the switch of the last-known agent (G43), G38 comment |
| E7b | fccf7dc | Fix round 2: held phases settle before the poll and keep their agent kind |
| E5 | 13c85d6 | Copy on selection (off by default) |
| E4 | 7946017 | Files dropped on a pane type backslash-escaped paths; control-char names refused; the drop closes the launcher |
| E6 | 152490a | Copy Debug Info: a path-free report on the clipboard |
| E1 | 978b175 | A program's OSC 7501 title names the tab and the pane header while its record is live |
| E2 | 0d6e59a | Mute Tab and Mark Tab Unread (palette-only) |
| F2 | e73cfe6 | Tabs listed under the selected worktree in the sidebar (`sidebar_tabs`, on by default) |
| F6 | 0576e5f | Ports chip in the pane header (`DaemonMsg::Ports`, variant 15; clients skip undecodable frames) |
| F7 | b12de9e | Full macOS menu bar (22nd, File, Edit, View, Window, Help); ⌘H, ⌥⌘H, ⌘M reserved |
| F1 | f3cf7b6 | Program resume: Claude Code and Codex panes resume their conversation after a daemon restart (`DaemonMsg::Resume`, variant 16) |
| F3 | TODO(controller) | Copy mode (⇧⌘C): placeholder, fill in after F3 merges |
| F5 | TODO(controller) | Quick Terminal: placeholder, fill in after F5 merges |

- Protocol stays 7 and `HANDOFF_VERSION` stays 4. `DaemonMsg` gained `Ports` (15) and `Resume` (16) at the end.
- New settings keys, not written at their default: `copy_on_select` (off), `resume_agents` (on), `sidebar_tabs` (on).
- New optional data: `keybindings.json` in the 22nd home (F4) and `pane_resume` in `layout.json` (F1).
- New palette-only commands (no chord): Balance splits, Split pane best fit, Reload keybindings, Copy debug info,
  Mute tab, Mark tab as unread, Show or hide tabs in sidebar.

### Upgrade notes (before you start anything)

- **F6: quit every 22nd app built before F6 before you start the new build.** This covers egui, a `main` build and an
  older gpui-port build. An old app cannot decode `DaemonMsg::Ports`, so it reconnects every 200 ms, re-attaching
  and redrawing, until it is quit. Builds from F6 on skip unknown variants (G77).
- E2: mute lives in memory, so a daemon restart or a rebuild brings every tab back unmuted (G47).
- F1: resume needs agent hooks on, and a pane whose shell reported its directory (OSC 7). The zsh wrapper does this;
  bash does not (G67).

### Run on the Mac, in order

1. `git fetch && git checkout gpui-port && git pull`, then quit every running 22nd app (upgrade notes).
2. `cargo test -p twenty2nd-agent ports`. This checks F6's hand-declared `proc_pidfdinfo` struct (792 bytes)
   against the real kernel, including `own_listener_is_found_and_a_connection_is_not`. If it fails, fix it first: the
   daemon's port poll reads the same struct.
3. `cargo test -p twenty2nd-daemon`. Covers F1 (a `Resume` frame after every `Report`, hook `sid`, a pty-printed
   `sid` ignored, the unknown-slot ticker) and F6 (the port poll, `listening_port_reaches_attached_clients`).
4. `cargo test -p twenty2nd-client`. Covers F6 (`unknown_variant_is_skipped_and_the_connection_stays`,
   `daemon_client_keeps_ports_of_known_sessions`).
5. **Main gate** (the list under Gates). `cargo test --workspace` covers the batch's core, proto, agent, notify, term
   and egui tests. The 8 G30 core tests should pass on the Mac.
6. **GPUI gate, full suite**, from the repo root:
   - `crates/app-gpui/scripts/cargo.sh fmt --all -- --check`
   - `crates/app-gpui/scripts/cargo.sh clippy --all-targets -- -D warnings`
   - `crates/app-gpui/scripts/cargo.sh test`

   Tab rows are on by default (F2) and the keymap now also binds ⌘H, ⌥⌘H and ⌘M (F7), so an older shell test can
   move. Outside the known flakes under Gates, treat a failure as the batch's.
7. **Targeted reruns**, to tie a failure to a task. In `crates/app-gpui`, run each as `scripts/cargo.sh test …`.
   Filters after `--` (libtest takes several).

   | Task | Commands |
   |---|---|
   | shared (E2, E3, E6, F2, F4, F7) | gpui `--lib keymap`; gpui `--test flows no_keys_reach_ptys_from_new_chords` (the guard lists the 7 palette-only commands) |
   | E1 | `cargo test -p twenty2nd-core -- program_title display_title`; gpui `--test header`, `--test groups` |
   | E2 | gpui `--test tab_status muted_tab_capsule_is_marked_and_keeps_its_status` |
   | E3 | `cargo test -p twenty2nd-core -- panes best_fit balance`; gpui `--test flows palette_only_pane_commands_type_nothing` |
   | E4 | gpui `--test terminal_input -- dropped_files a_drop_beside files_dropped`; gpui `--test dnd -- files_dropped_on_a_body a_tab_dropped_on_a_body a_drop_closes_the_launcher a_refused_name` |
   | E5 | gpui `--test terminal_input drag_copies`; gpui `--test settings_window copy_on_selection_toggle_writes_settings` (if the click misses because the page scrolls, add `set_query(&mut h, &v, "copy on")` before it: E5 review M4) |
   | E6 | gpui `--test flows copy_debug_info_fills_the_clipboard` |
   | E7 | `cargo test -p twenty2nd-core accounts`; `cargo test -p twenty2nd login_flow_spawns_shell_and_types_command`; `cargo test -p twenty2nd-notify`; `cargo test -p twenty2nd-term` |
   | F1 | `cargo test -p twenty2nd-daemon -- hook_sid_sets_and_clears_the_conversation pty_scanned_sid_never_sets_the_conversation`; `cargo test -p twenty2nd-agent unknown_slot_says_none_once_the_foreground_changes`; gpui `--test settings_window resume_agents_toggle_writes_settings` |
   | F2 | gpui `--test sidebar` (3 new: `tab_rows_sit_under_the_selected_worktree`, `tab_row_click_focuses_the_tab`, `long_tab_titles_stop_before_the_mark`); gpui `--test tab_status sidebar_tab_rows_share_the_capsules_status` |
   | F4 | gpui `--test launcher -- rebound_close_pane_fires_once_held held_launcher_and_agent_keys_fire_once` |
   | F6 | `cargo test -p twenty2nd-daemon poll_finds_a_child_listener_and_broadcasts_changes_once`; `cargo test -p twenty2nd-daemon --test daemon listening_port_reaches_attached_clients`; `cargo test -p twenty2nd-client -- daemon_client_keeps_ports_of_known_sessions unknown_variant_is_skipped_and_the_connection_stays`; gpui `--test header ports_chip_shows_first_port_and_count` |
   | F7 | gpui `--lib menu`; gpui `--test menu` |
   | F3 | TODO(controller): F3 tests go here after it merges |
   | F5 | TODO(controller): F5 tests go here after it merges |

8. `scripts/measure-rss.sh --idle 60 --app gpui`: idle CPU with a client attached should not move (F6 polls ports
   every 2 s).
9. The hand checks below. Then set the Result of parity rows P54a (F1) and P59 (F2) in `docs/handoff/gpui-parity.md`.

### Hand checks

Use a bundled gpui build with agent hooks on unless a check says otherwise.

E1, agent-named tabs
- [ ] In a pane, `printf '\e]7501;state=working:title=%s\e\\' "$(printf 'Fix login bug' | base64)"`: the tab capsule
      and the pane header read "Fix login bug". Press Enter at the prompt: both go back to the shell or OSC title.
      If the printf form is off, check it against the `parses_spec_examples` test.
- [ ] Send the same with `state=done`: the Done mark shows, and the label falls back to the shell or OSC title.

E2, Mute Tab / Mark Tab Unread
- [ ] ⌘K → "Mute tab": a small struck bell shows before the capsule's title and **reads as "muted", not "waiting"**
      (if not, G46 has the `bell-off` fallback). The status mark stays. ⌘K now offers "Unmute tab". A Blocked agent in
      that tab gives no banner, no sound and no Dock badge.
- [ ] ⌘K → "Mark tab as unread" on a tab whose Done you have seen: the Done mark comes back and stays until you leave
      the tab and return.

E3, Balance Splits / Split Best Fit
- [ ] Split a few panes and drag the dividers off-centre. ⌘K → "Balance splits": the panes even out, keeping their
      order and focus.
- [ ] ⌘K → "Split pane best fit": a wide pane splits side by side and a tall one stacked, in the same folder as ⌘D.

E4, file drops
- [ ] Drop a `Screen Shot … .png` from Finder on an unfocused Claude Code pane in a split. It types
      `…/Screen\ Shot\ ….png ` (one trailing space), Claude shows the image, and that pane takes the keys.
- [ ] Drag a tab onto a pane's body: nothing is typed.
- [ ] With ⌘T's launcher open in the other group, drop a file on a pane: the launcher closes and the paths go into the
      drop pane.
- [ ] Injection names. In zsh: `touch $'/tmp/x\\\';open -a Calculator;#' '/tmp/a!b'`.
  - fish 4: type `ls `, drop the `x\';open…` file. Highlighting shows one argument; Enter lists the file and
    Calculator does not open. (This also confirms how fish reads `\!` and `` \` ``.)
  - zsh: the same, with the same result.
  - `/bin/tcsh`: `ls ` and drop `/tmp/a!b`: it lists the file, with no "Event not found".

E5, copy on selection
- [ ] Settings → Terminal → Selection → turn on "Copy on selection". Drag over text, then ⌘V in another pane: the text
      pastes, and the selection is still shown.
- [ ] Click once in the pane, then ⌘V: it pastes the same text (the click copied nothing).
- [ ] Start a drag and release it outside the pane: the clamped text is copied once (untested, G54).
- [ ] Turn the setting off: a drag no longer copies. If Rex is at hand, check it also writes the general clipboard.

E6, Copy Debug Info
- [ ] ⌘K, type "debug", pick "Copy debug info". The status line shows "Debug info copied" as dim Info, not a warning.
      Paste into an editor: versions, `daemon: running, connected`, `copy_on_select:`, no `/Users/…` path, and no repo
      or worktree name.

E7, login env and ZWJ
- [ ] Accounts → Log in. In the login tab, `env | grep TWENTY2ND_` shows `TWENTY2ND_SHELL_MARKS=1` and
      `TWENTY2ND_AGENT_HOOKS`, and prompt jumps work there (G17).
- [ ] In a background pane, `printf '\e]7501;state=done:title=%s\a' "$(printf '👩‍💻 x' | base64)"`: the tab title
      shows one 👩‍💻 glyph (G01). The OS banner may still split it (G61).

F1, program resume
- [ ] Basic. Start Claude in a pane after `cd`-ing into a subdirectory, and send one prompt. Do the same with Codex
      (Codex hook opted in). Run `pkill 22nd-daemon`. Each pane comes back in that directory, the status line says
      "(resuming N agents)", and the pane types `/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='…' '…/claude' --resume <uuid>`
      (or `/usr/bin/env 'claude' --resume <uuid>` before the accounts load) and continues the conversation. Quitting
      the agent leaves a shell there. A second `pkill` with no new prompt gives a plain shell (one attempt).
- [ ] Codex: `codex resume <thread-id>` accepts the id from the notify payload (unverified on Windows).
- [ ] Run `pkill 22nd-daemon` while Claude runs a Bash tool: it still resumes, so a tool run does not drop the record.
- [ ] tmux: add `[ -z "$TMUX" ] && exec tmux new -A -s main` to `~/.zshrc`, record a Claude pane, `pkill 22nd-daemon`.
      Nothing is typed into tmux, and after 10 s the pane is a plain tmux shell. Remove the line and it resumes again.
- [ ] fish abbreviation: in a fish pane, `abbr -a claude 'claude --dangerously-skip-permissions'`, with no account
      selection loaded. Record a conversation, `pkill 22nd-daemon`. The line reads `/usr/bin/env 'claude' --resume <uuid>`
      with no `--dangerously-skip-permissions`, and Claude's permission prompts still appear.
- [ ] Takeover: start Codex and send a prompt; update or replace the daemon so it takes over; quit Codex; `pkill
      22nd-daemon`. The pane comes back as a plain shell, and no `codex resume` is typed.
- [ ] Settings → Interface → "Resume agents" off, then `pkill 22nd-daemon`: nothing resumes.

F2, tabs in the sidebar
- [ ] Look: select a worktree with two or three tabs, one running Claude. The tabs show under its row with the same
      title and mark as the capsules. The glyph sits under the branch text, the rows keep the row grid, and the active
      tab has the selected fill.
- [ ] The spinner and the pie update; the watched tab's row stays still like its capsule.
- [ ] Clicking a tab row focuses that tab, also from another worktree's selection and with CHANGES open.
- [ ] A long title is cut before the mark, with the full title in a tooltip; a blocked tab's row shows its message
      as the tooltip.
- [ ] Mute Tab shows the struck bell on both the capsule and the sidebar row.
- [ ] ⌘K → "Show or hide tabs in sidebar" toggles the rows, and the choice survives a restart.

F4, rebindable shortcuts
- [ ] Put `[{"command":"close_pane","keys":"cmd-shift-x"},{"command":"nope","keys":"cmd-y"}]` in `keybindings.json`
      next to `settings.json` in the 22nd home, then ⌘K → "Reload keybindings". ⇧⌘X closes a pane, ⌘W does nothing,
      the palette's "Close pane" row shows ⇧⌘X, and the status line warns about `unknown command "nope"`.
- [ ] Hold ⇧⌘X in a 3-pane tab: exactly one pane closes.
- [ ] Delete the file and reload: ⌘W is back and the warning is gone.

F6, ports chip
- [ ] In a gpui pane, `python3 -m http.server 8000`. Within 2 s the header shows `:8000`. Clicking it opens
      `http://localhost:8000` in the browser and does not focus the pane. Ctrl-C the server: the chip goes.
- [ ] Two servers in one pane (`python3 -m http.server 8001 &` as well): the chip reads `:8000 +1` and its tooltip
      lists both.
- [ ] With an old (pre-F6) app quit, nothing reconnect-loops (G77).

F7, macOS menu bar
- [ ] **Held ⌘W first:** hold ⌘W in a 3-pane tab with the menu bar present. Exactly one pane must close. Then, in a
      scratch build with Close Pane on `action_for(ClosePane)`, hold ⌘W again: if exactly one closes, switch Close
      Pane, Close Tab and Activity to their command actions so they show ⌘W, ⇧⌘W and ⌘. (G83; steps in
      `task-F7-report.md` fix round 1).
- [ ] Every item works: About shows the prompt; Settings… opens Settings; Hide, Hide Others and Show All work from the
      menu and from ⌘H and ⌥⌘H; Quit asks first while agents run; New Terminal Tab opens a shell; Close Pane and Close
      Tab close one each; Find… opens the find bar; the sidebar and Activity toggle; the text gets bigger and smaller;
      Minimize (menu and ⌘M), Zoom and Bring All to Front (main and Settings windows) work; Help opens the README; the
      Window menu lists the windows.
- [ ] Chords shown: Settings ⌘,, Hide ⌘H, Hide Others ⌥⌘H, Quit ⌘Q, Copy ⌘C, Paste ⌘V, Select All ⌘A, Find ⌘F,
      Sidebar ⌘B, Bigger ⌘=, Smaller ⌘-, Minimize ⌘M. Close Pane, Close Tab and Activity show none (until the check
      above says otherwise).
- [ ] Copy and paste in a terminal: ⌘C copies a selection; ⌘V pastes into the PTY once, not twice; Edit → Copy (with a
      drag selection, the same text as ⌘C) and Edit → Paste with the mouse do the same.
- [ ] In the ⌘K field, ⌘A, ⌘C, ⌘V and Edit → Select All work. In the Add Repo folder picker, ⌘V pastes a path.
- [ ] Rebind: `[{"command":"toggle_sidebar","keys":"cmd-alt-b"}]` and Reload keybindings. View → Show or Hide
      Sidebar shows ⌥⌘B, and ⌥⌘B toggles the sidebar. A `cmd-h` entry gives a "reserved" warning instead.
- [ ] AppKit's own items (Dictation, Emoji & Symbols, Enter Full Screen) do not get in the way.

F3, copy mode
- [ ] TODO(controller): F3 hand checks go here after it merges.

F5, Quick Terminal
- [ ] TODO(controller): F5 hand checks go here after it merges.

### Owner decisions pending (details in KNOWN-GAPS, "For the owner to decide")

- E3: bind ⌘↩ to Split Pane Best Fit (Rex's chord)?
- E3: should Best Fit fall back to the other direction when the longer side cannot split?
- E3: should Balance Splits also even out group splits?
- E7: `kind.or(last)` for the per-agent notification switch (G58).
- F4: refuse or warn on ctrl/alt chords that take terminal keys (G73).
- Controller calls to revisit if wanted: E1 title only while the record is live; E2 a moved pane takes its new tab's
  mute; every new command palette-only; the batch F defaults in `f-batch.md`.

## Windows session, 2026-12-07 evening: read this next on the Mac

The owner chose to have macOS work written on a Windows machine and tested on the Mac the next day.
Everything below is merged into `gpui-port` (tip after this note), reviewed task by task, pushed to `origin/gpui-port` with the owner's OK (2026-12-07). On the Mac: `git fetch && git checkout gpui-port && git pull`.
Nothing gpui or ghostty has run yet: it is written and cross-checked only.

**Later the same evening: GE11, whole-branch review, merge to main** (owner: "làm đi")
- **GE11 merged without the planned A/B** (owner override). A macOS daemon built with `--features ghostty` (the bundle
  and every dev/RSS script, through `scripts/ghostty/daemon-build.sh`) runs new sessions on libghostty-vt;
  `TWENTY2ND_ENGINE=alacritty` is the fallback (build and run). Windows, in-process sessions and default builds stay
  on alacritty. `bundle.sh` needs the prefix and ships `Resources/licenses/LICENSE-libghostty-vt.txt`. CI: the bundle
  test moved into the `ghostty` job; gate line 3 now runs `TWENTY2ND_ENGINE=alacritty` (line 2 already runs Ghostty).
  README has the Finder-app fallback recipe. Report and review: `.superpowers/sdd/2026-12-07-ghostty-engine/task-GE11-*`.
- **Whole-branch review** of `main...gpui-port` in four areas (term/ghostty, core, app-gpui, daemon/proto/egui/CI): all
  "Ready to merge", no Critical/Important. Protocol append-only and handoff 4↔3 both ways were traced against
  main/v0.1.0. The minors were fixed in BR1 (term M1 live count during a hold, M3 signed search shift), BR2a (G33/G34
  undo close), BR2b (G35–G37 gpui), BR2c (G31/G32 prompt marks, adopt count); what is left is G38–G42 in
  KNOWN-GAPS. Reports: `.superpowers/sdd/branch-review/`.
- `gpui-port` was then merged into `main` (local; push of `main` only with the owner's OK).
- **Owner decisions** ("phân tích và làm"; `.superpowers/sdd/owner-decisions/`, KNOWN-GAPS "Owner decisions"):
  C3 kept (a stale click acts like a sidebar click, D2); `osc_notify` defaults to `All` (D1; an existing
  `notify.json` that says `"agents"` keeps Agents); kitty keyboard not now (own design after the Mac run).

**Added to the Mac run** (on top of the list below; each report's "Run on the Mac" names every test)
- GE11: `default_engine_is_ghostty_when_built_with_it`; `scripts/tests/bundle-test.sh` and
  `scripts/tests/bundle-upgrade.sh` with the prefix (A = alacritty bundle, B = Ghostty bundle); `run.sh` both modes;
  `measure-rss.sh` prints `engine:` — compare Ghostty with `TWENTY2ND_ENGINE=alacritty`.
- Ghostty gate line 2 now runs everything on Ghostty by default; line 3 is the alacritty fallback.
- BR1/BR2c: the Ghostty hold tests (`shown_count_holds_still_during_a_synchronized_update`,
  `search::tests::ghostty::*`, `session::tests::ghostty::*` from `prompt_hold_conformance!`).
- BR2b: `--test flows dock_badge_follows_a_matrix_change_at_once`, `--test activity
  cmd_period_leaves_the_mode_while_changes_holds_the_keys` and `running_row_with_progress_draws_the_pie`.
- libghostty behaviours still unconfirmed (GE6 reviewer): pins don't follow IL/DL; a trimmed pin has no value;
  scrollback 0 erases the top row in place; setting the scrollback limit to 0 after init really disables it. A
  failure shows up in the count tests or as a `scroll_epoch()` change.
- D1/D2: `--test settings_window osc_dropdown_writes_notify_json`, `--test notify
  stale_click_for_a_worktree_with_no_tabs_opens_one_shell`.
- Hand checks for the flip: vim, htop, `claude`, CJK and emoji, `ls --color` in the bundle; take over the daemon
  from the previous release; RSS per terminal.

**What was checked on Windows**
- Host: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- `cargo test --workspace` has 12 failures. All 12 are Windows-only and fail the same way at base 95ced4c (see G30 in
  `docs/handoff/KNOWN-GAPS.md`).
- Cross-clippy for `aarch64-apple-darwin` (type-checks, never links) is clean for all three of:
  - the workspace, `--all-targets`;
  - `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty`, against the
    real 1.0.2 headers;
  - `crates/app-gpui --all-targets`.
- How the cross-checks work: `.superpowers/sdd/mac-from-windows.md`.

**Merged (in order)**
- Rex-adopt X1:
  - X1h: parity rows P47–P58 and README.
  - X1g: six flow tests, and G15 (the Dock badge waits for its sink).
  - X1a: a prompt hides a stale child Error.
  - X1b: a bare OSC 9;4;4 keeps the last percentage.
  - X1d: an epoch-reset test that fails without the reset.
  - X1c: undo notices are `Notice::Info`.
  - X1e: `docs/handoff/KNOWN-GAPS.md`.
- Ghostty:
  - GE5: snapshot.
  - GE6: history, rows-scrolled count, hold-aware count, joined with GE5's write path.
  - GE7: state v2 envelope, seeding GE6's count.
  - GE9: `TWENTY2ND_ENGINE`.
  - GE8: handoff 4, still serving and taking v3.
  - GE10: replies match alacritty, and the kitty keyboard report is dropped.
- No `todo!()` is left in `GhosttyEngine`. `HANDOFF_VERSION` is 4, protocol is 7.

**Run on the Mac, in this order** (each task report's "Run on the Mac" section lists every test by name)
1. Build the libghostty prefix if it is missing (`scripts/ghostty/build-libghostty-vt.sh`).
2. **Main gate** (the full list under Gates). Watch especially:
   - `crates/term/tests/handoff.rs` (GE7);
   - `cargo test -p twenty2nd-daemon`, including handoff (GE8: v3/v4 pairings, and
     `upgrade_across_protocol_versions_keeps_sessions`).
3. **GPUI gate** in `crates/app-gpui`:
   - X1g's flow tests and three `app_icon` unit tests;
   - the changed `idle_renders_stay_flat`;
   - the `glass` tests;
   - a look at the status line after ⇧⌘T (X1c: dim text, no triangle).
4. **Ghostty gate lines 1–2** (`--features ghostty`): GE5 render, GE6 history and search, GE7 state, GE9's end-to-end
   test, GE10 replies.
   - Expect exactly one deliberate failure: GE10's DECRQSS row prints Ghostty's actual bytes. Pin them in
     `crates/term/src/engine/replies_tests.rs`.
   - Uncertain values. If one of these fails, the message shows the real bytes or count; check the code before
     calling it an engine bug:
     - GE10 rows: the origin-mode DSR 6, `?2027`, the XTVERSION framing, and DA1;
     - GE6/GE9 ranges: history kept after a page trim (4000–5000 rows);
     - the `caps_results_and_is_fast_on_big_history` 500 ms budget.
5. **Ghostty gate line 3** (`TWENTY2ND_ENGINE=ghostty`, whole session/contract/api_parity/daemon tests). The reviewers
   expect failures in tests that assume exact line numbers after a resize reflow, and in the sync-hold, alt-screen and
   reply timing tests. Those go back to GE5/GE6/GE7.
6. RSS budgets (`scripts/measure-rss.sh --idle 60 --app gpui`) and `crates/app-gpui/scripts/shots.sh` (still owed from
   X1).
7. Hand checks:
   - **v0.1.0 takeover:** take over a real `v0.1.0` daemon. Expect `refused handoff 4 … asking for 3`, with the screen
     and child kept.
   - **Owner A/B:** run with `TWENTY2ND_ENGINE=ghostty` and open vim, htop, `claude`, CJK and emoji, and
     `ls --color`. Try Esc, Enter, Ctrl-C and Alt-keys in fish 4, neovim and Claude Code.
   - **The rest:** the list in KNOWN-GAPS.md.

**Still to do after the Mac run**
- **GE11** (flip the macOS default to Ghostty): only after the owner's A/B passes.
- **Kitty keyboard:** it stays unannounced on both engines (GE10). Real kitty key encoding would be a separate feature.
  This is the owner's call.
- **Release order:** never release a GE7 build without GE8 (both are merged now).
- **Whole-branch review of `gpui-port`:** then merge into main, with the owner's OK.
- **Windows (later, macOS first):** G30.

## Branches

| Branch | Tip | State |
|---|---|---|
| `main` | 9e50beb | Phase 2 (gpui port) is done, and macOS bundles the gpui frontend by default. |
| `gpui-port` | this commit | The integration branch. It holds Rex-adopt batches 0–3 and Ghostty engine tasks GE1–GE4. Each task was reviewed and merged, but the branch as a whole has **not** had a final review and is **not** merged into main. |

## Plans

- Rex-adopt: `docs/superpowers/plans/2026-12-07-rex-adopt.md`. It has 38 tasks in batches 0–4.
  - Done: every task in batches 0–3, plus FU1 (the follow-ups from G3 and N3).
  - Left: **X1** (batch 4). X1 fixes the cheap KNOWN-GAPS, writes `docs/handoff/KNOWN-GAPS.md`, and runs the parity and idle-render checks. Its inputs are the lines tagged `X1:` in `.superpowers/sdd/2026-12-07-rex-adopt/progress.md` and every "KNOWN-GAPS" section in the task reports.
  - After X1: run a whole-branch review of `gpui-port`, then merge it into main **once the owner says OK**.
- Ghostty engine: `docs/superpowers/plans/2026-12-07-ghostty-engine.md`. It has 11 tasks. The spike behind it is `docs/research/2026-12-07-ghostty-vt-spike.md`.
  - Done: GE1 (offline libghostty-vt build and the `ghostty-vt-sys` crate), GE2 (the `TermEngine` trait and the alacritty backend), GE3 (the ghostty backend core) and GE4 (sessions, search and the port moved onto the trait).
  - Left:
    - GE5: snapshot. Its brief has controller amendments: turn kitty graphics off, cache the held screen, fix the CELL_PX comment.
    - GE6: history and the rows-scrolled pin. It must bump `scroll_epoch` when the pin is lost.
    - GE7: the engine-tagged state payload. Then GE8–GE11.
  - GE9 (`TWENTY2ND_ENGINE=ghostty`) must not merge until GE5, GE6 and GE7 have removed every `todo!()` in `GhosttyEngine`.
- Owner decisions on Ghostty:
  - Ghostty runs on **macOS only**. Windows keeps alacritty, and the Windows build never needs Zig or a DLL.
  - The engine flip is a runtime default, not a cargo default. `bundle.sh` builds with `--features ghostty`.

## Building libghostty (macOS only)

Run `scripts/ghostty/build-libghostty-vt.sh` once. It installs into
`~/.cache/22nd-ghostty/vt-1.0.2`, about 18 MB. It needs Zig 0.17.x, which it downloads and
checks against a pinned checksum, then deletes. The default build, the main gate, Windows and
`scripts/check-standalone.sh` never need it. To build with Ghostty, run
`cargo test -p twenty2nd-term --features ghostty`.

## Gates

Before reporting a task as done, run these.

- **Main:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - the same clippy run with `--target x86_64-pc-windows-msvc`
  - `cargo test --workspace`
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`
  - `scripts/check-standalone.sh`
- **gpui** (in `crates/app-gpui`): fmt, clippy `--all-targets -D warnings`, and `cargo test`.
- **Ghostty:** `cargo clippy -p twenty2nd-term --all-targets --features ghostty -- -D warnings` and `cargo test -p twenty2nd-term --features ghostty`.

These tests are known to flake under load and pass when rerun on their own:

- `exited_zoomed_session_clears_zoom`
- `detail_follows_foreground_change`
- `popover_keeps_keys_from_the_terminal_and_idles`
- `delete_band_focuses_cancel`
- `run_to_wait_notifies_once_unread_dot_clears_on_select`
- `glass_fills_only_sidebar_and_title`
- term `echo_appears` and session timeouts
- `alt_screen_round_trip` ("open pty")
- `header_names_the_alacritty_version_in_cargo_lock`
- `lock_refuses_second_holder`

## Rules followed (binding)

- Never write to `~/.claude`, `~/.codex` or `~/.claude.json`. Hook files go only under `<data root>/agent-hooks`.
- Never log, print or store credentials or tokens. The hook token lives only in the session env that the daemon issues.
- Tests never touch the real data root (they use a temp `TWENTY2ND_HOME`/`HOME`) or the network.
- Never copy GPL code (Zed's terminal, terminal_view, workspace or editor). Rex is closed source: observe it as a black box only, and never decompile it or inspect its binaries. Ghostty and libghostty-vt are MIT; keep the notice.
- SharedCore rule (gpui): reach core only through `with` / `with_mut`, and never call `view.update` / `entity.read` inside them.
- egui (`Features::NONE`) behaviour stays the same; it only gets changes needed to compile.
- Protocol is 7, and changes to it are append-only. `HANDOFF_VERSION` is 3 until GE8, which moves it to 4 and still accepts a v3 takeover.
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Push or merge to main only with the owner's OK.
- Workflow: one worktree and branch per task, then an implementer, then a reviewer, then a fix round (at most 5). Merge with `--no-ff` into `gpui-port`. Write each decision into the ledger.

## Decisions taken while the owner was away (the owner may revisit)

- Undo Close keeps a parked agent running for the undo window, as Rex does. The confirm text says "⇧⌘T within Ns to reopen".
- In Activity mode (⌘.), Enter or a click jumps to the session and hands the keys to that terminal.
- A sidebar Running mark goes still when the watched pane is the only Running session, like tabs. This saves idle CPU.
- An OSC notice within 5 s of a Waiting, Blocked or Bell banner from the same session is dropped. Error and Done are never suppressed.
- `osc_notify` defaults to "agents only", per the plan. Rex notifies for OSC 9 from any program. To match Rex, change one line of the default to `All`.

## Owner hand checks still pending

These go into KNOWN-GAPS.md during X1.

- Real p10k / oh-my-zsh instant prompt, and venv activate.
- Claude hook events H1–H6. Does Claude accept `PostToolUseFailure` / `StopFailure` / `Elicitation` in `--settings`?
- Glass over white and over black desktops. Traffic lights on macOS 15 and 26.
- Held ⌘T, physical drag, Telex input.
- Notification permission prompt, click routing, sounds (Ping/Basso/Glass).
- A TUI that uses synchronized updates (?2026): no stall, no tearing.
- Hovering the worktree trash shows only "Delete worktree…".
- Confirm the libghostty minisign key once against ghostty.org.

## Disk (macOS dev machine)

Shared targets:

- main workspace: `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target`
- app-gpui: `/Users/admin/WebstormProjects/22nd-gpui-target`

Parallel worktree builds pile up per-hash directories under `debug/build/<crate>/`, and twenty2nd-gpui grew past 20 GB. Prune by keeping the newest N hash directories per crate, and never while builds are running.
