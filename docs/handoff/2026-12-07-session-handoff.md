# Session handoff — 2026-12-07

This file is the starting point for whoever continues the work, on any machine. It covers
where the work stands, what comes next, and the rules the work has followed. Read the
task-level detail under `.superpowers/sdd/` (force-added to git for this handoff). Each task
directory there has a `progress.md` ledger, one `task-<ID>-brief.md` per task, and one
`task-<ID>-report.md` per finished task, including its fix rounds.

## Mac run of 2026-12-08: results

The first Mac run of batches E, F and G and of the Ghostty tests. macOS (Darwin 27), aarch64, from `main` at 7efe7bd
(batches E–G merged). Two test lanes ran: the main workspace and the gpui suite. Three agents did the hand checks in
the background, each on its own debug instance with its own `TWENTY2ND_HOME`, driven with `orca computer`.

- Sources, in `.superpowers/sdd/rex-parity-3/`: `mac-run-core.md` (main lane, with its Fixes section),
  `mac-run-gpui.md` (gpui lane), `mac-hand-G1-G5-G6.md`, `mac-hand-G2-G3-G4.md`, `mac-hand-G7-G8.md`,
  `task-parked-delete-report.md` (with its two follow-ups), and `progress.md` ("Mac run 2026-12-08").
- Gaps left: `docs/handoff/KNOWN-GAPS.md`, "Mac run of 2026-12-08: gaps left" (G130–G137). Parity rows for batches E,
  F and G (G85, G117) are now P60–P72 in `docs/handoff/gpui-parity.md`.

### What ran and what passed

| Run | Result |
|---|---|
| `cargo test --workspace --no-fail-fast` | Green apart from 3 tests (daemon stall bound, 2 core paste tests; fixed, below). 21 more targets were reported failed but never ran: the shared target's pruner removed their binaries mid-run. All 21 pass on a rerun |
| G30, the 8 core tests that fail on Windows | 8/8 pass on the Mac, so G30 is Windows-only |
| G6 core filters (step 3 of batch G's list) | 25 passed |
| Ghostty, `cargo test -p twenty2nd-term --features ghostty` | 5 failed, 330 passed (all fixed, below). Clippy `--features ghostty -D warnings` clean |
| The same with `TWENTY2ND_ENGINE=alacritty` (Ghostty gate line 3) | 3 failed, 332 passed: the 3 engine-level tests above |
| Targeted reruns E1, E3, E7, F1 and F6 (core, daemon, agent, client, notify, term) | All pass |
| gpui suite, `crates/app-gpui/scripts/cargo.sh test --no-fail-fast` | 18 failures in 7 targets, all deterministic (3/3 alone): 3 code bugs, 4 test assumptions. Every other target, E1–G8 alike, passes. One new flake: `dock_badge_follows_a_matrix_change_at_once` failed once under load and passed 3/3 alone |
| After the fixes | term with Ghostty: 391 passed on both engines; term default features: 302; proto, daemon, client and core all pass (core lib 1128, daemon e2e 42, handoff 28, client 35); egui light 423; clippy native and Windows clean. gpui: whole suite green in the lane's scratch worktree apart from the flake |
| `scripts/measure-rss.sh --idle 60 --app gpui` | Skipped: it opens a window and sends ⌘T through System Events, which needs the foreground |
| Hand checks | **G1/G5/G6: 16 PASS, 0 FAIL, 11 SKIPPED. G2/G3/G4: 30 PASS, 0 FAIL, 15 SKIPPED. G7/G8: 15 PASS, 0 FAIL, 3 SKIPPED.** In all 61 PASS, 0 FAIL, 29 SKIPPED. A stand-in that passed while its real entry point (the palette or a system panel) could not be driven counts as SKIPPED |

### Failures, causes and fixes

| Failure | Cause | Fix |
|---|---|---|
| daemon `registry::tests::stalled_client_memory_is_bounded` | The test's bound was out of date: F1 adds a Report per exiting session | Bound per kind per session: Dirty, Info, Report (df7af11, 6182962) |
| core `terminal::paste` `an_odd_extension_becomes_img`, `the_sweep_removes_pasted_images_older_than_24_hours_only` | The fixtures used a 0755 tempdir, which the paste-dir check rightly refuses | A 0700 subdir for the G2 tests (cea094c). From the Codex review: also refuse a group-writable, non-sticky parent (8c2b0b0) |
| term `query_replies_match_alacritty` | Expected (GE10 "capture on the Mac"): Ghostty answers DECRQSS-SGR with `ESC P 1 $ r 0 m ESC \`, alacritty answers nothing | Pinned the captured bytes (f010537) |
| term `snapshot_matches_alacritty_on_corpus` | SGR 21 differs: Ghostty draws a double underline, alacritty cancels bold | The corpus uses `4:2` (f010537). The difference stays (G133) |
| term `ghostty_alt_screen_long_history_round_trip` | libghostty-vt trims history in whole pages: 5000 lines kept 4793 | Bound relaxed to 4/5 and the module doc corrected (f010537); G134 |
| term `session::unix::tests::prompt::alt_screen_shrink_then_exit_then_jump`, `alt_screen_grow_then_exit_then_jump` | **Real gap on the shipping engine.** Ghostty's `resize` on the alternate screen called `lose_count()`, so resizing the window or a split while vim, htop or Claude was open dropped every prompt mark and ⌘↑/⌘↓ stopped working | The engine records the primary history size on entry, pins its oldest row, and counts the change on leaving (alacritty's P3 rule); the marks go only when that cannot be measured (f010537). Review lows in G131, G132 |
| Codex #1 on the run (no test failed) | Deleting a worktree after an app restart missed sessions parked by the earlier app run (`List` hides parked sessions); they ran in the deleted directory until their TTL (≤ 600 s) | `ClientMsg::ListParked` / `DaemonMsg::ParkedList`, and the delete stops those sessions too (750926e); a second list after it, and the switch-off for an old daemon keyed by pid and epoch (97ee4fe, 186fe3f). The daemon now skips client frames it cannot decode and answers `UNKNOWN_REQUEST` when it can find the req; a proto test enforces that appended `ClientMsg`s carry `req` first. Protocol stays 7, handoff 4. Lows in G135. **Superseded (fix-tagged):** the delete now uses `ClientMsg::ListTagged` (19) / `DaemonMsg::TaggedList` (18), every session of the tag in one answer; 18/17 stay as the legacy parked-only `ListParked`/`ParkedList`. A daemon that cannot answer it aborts the delete ("quit and reopen 22nd to update the daemon"); there is no `List`-only fallback |
| gpui F6 `header ports_chip_shows_first_port_and_count` | **Code bug:** the pump's `Seen` fingerprint left out ports, so the chip showed or went only on the next unrelated redraw | `Seen` includes each session's ports (f10a189) |
| gpui D2 `notify stale_click_for_a_worktree_with_no_tabs_opens_one_shell` | **Code bug:** after the last tab of the selected worktree closes, nothing takes the focus, so every chord is dead until a click | The shell takes the focus back when nothing has it (c7299e1) |
| gpui F5 `--test quick` (all 6) | **Code bug, debug builds only:** `quick_mac::native()` hit a `debug_assert!` off the main thread before its `None` fallback | Check `MainThreadMarker` instead (93e36ef) |
| gpui E4 `dnd a_drop_closes_the_launcher_as_an_outside_press` | Test: gpui's hover is false while the last input was a key; the harness dropped without a mouse move | The harness moves the pointer first, as a real drag does (f1089b1) |
| gpui G1 `flows text_edit_keys_reach_the_focused_pty` | Test: a 4th column is too narrow, "pane too small to split" | Bind `split_down` (f1089b1) |
| gpui F1/G3/G8 `resume_agents_toggle_writes_settings`, `links_open_apps_dropdown_writes_settings`, `autobalance_splits_toggle_writes_settings` | Test: the row is below the test window's visible area | Search for the row first (f1089b1) |
| gpui G5 `keymap::tests::every_binding_parses_back_to_core` | Test: ⌃Tab / ⌃⇧Tab have no ⌘, so `mac_command` gives None | Skip the default alternatives (f1089b1) |
| gpui G8 `settings_window search_filters_rows_and_jumps_to_first_hit` | Test: "Autobalance splits" puts a "split" hit on Interface, which comes before Shortcuts | Expect Interface (f1089b1) |

The main-lane fixes above are merged into `gpui-port`, and so are the four gpui-lane commits (f10a189, c7299e1,
93e36ef, f1089b1; merge bcc7680).

### Hand checks: findings

- **F1 (not a bug): "the first ⌘← after Reload Keybindings is swallowed".** The first press did split; the
  screenshot was a stale frame (see the next item), and the second press was refused as "pane too small to split".
  Regression test `a_chord_bound_by_a_chord_run_reload_works_at_once` (flows.rs) pins it.
- **Stale frames.** With the alacritty engine in an inactive window, every frame was one input late (G5 F2). A
  non-key window kept the old theme until its next input (G7). A fully covered window stopped repainting while still
  taking input. The state was right each time (`layout.json`, the clipboard, later frames). Verified in code: intended
  gpui idle behaviour. A covered or non-key window stops its display link and draws a pending dirty frame only at the
  start of the next input (gpui `window.rs`, gpui_macos display link; `shell/pump.rs` docs). Not a bug.
- vim: ⌘← sends ^A (normal mode increments a number, insert mode re-inserts the last insert) and ⌥→ sends ESC f
  (leaves insert mode and arms an `f` motion) (G136).
- G4's wide character at the wrap: Ghostty selects across the wrap, alacritty stops at the row end (G106, expected).
- Edit → Select All (⌘A) does nothing in a terminal pane: it is the text field's `SelectAll` (G5 check 8).
- ⌃⌘F: the View menu's Enter Full Screen shows 🌐F (fn + F), not ⌃⌘F; it was only read, not pressed.
- The gpui lane adds three hand checks (`mac-run-gpui.md`): drop a Finder file without moving the pointer over the
  window first (E4); a `python3 -m http.server` in an idle pane shows its chip at once and drops it when stopped (F6);
  in a worktree with no tabs left, ⌘T and ⌥⌘↓ work (D2).
- Method notes for the next hand-check run are in G137.

### Skipped, and why

- **Typing into the palette needs the foreground.** The launcher focuses its field only in an active window and closes
  on an activation change, so background keys closed it with no text. That skipped all of G6 (7 checks), G1's
  "Reload Keybindings" row, G5's ⌘K "select all in pane", G7's imported-theme palette row and G8's "balance splits"
  row. Stand-ins through `keybindings.json` chords passed for the last four.
- **⌃⌘F full screen:** it would take over the owner's screen.
- **The fn chords (⌘fn↑/↓/←/→):** `orca computer` cannot add the fn modifier. The PageUp, PageDown, Home and End key
  codes passed.
- **Held-⌘ hover:** background input has no hover or held modifier, so G3's underline, pointer and colour checks
  (3.1, 3.3, 3.15–3.17) did not run; a ⌘-click still showed the underline extent.
- **Opening the browser, Finder or Mail:** G3's web-link opens, Enter on the Ask band, Always, and Quick Terminal's
  link check would open apps on the owner's screen.
- **The system Open panel:** G7's Import… panel is out of process and took no background input; a theme file placed
  in `$H/themes/` stood in and passed.
- **fish is not installed:** G1's fish line and G2's `x\';open -a Calculator;#` check.
- Also skipped: a root-owned paste dir (needs sudo), word and line drags after a double- or triple-click (`orca`'s drag
  is one press), the system double-click speed, and a kill from a second client (G8).

### Still to check in the foreground

1. **G6, Rename Tab / Rename Pane:** all 7 checks.
2. Optional: the F1 sequence once more in the foreground, through the palette's Reload Keybindings row (the
   code and a test say it works; the hand check saw a stale frame).

## Night of 2026-12-08: Rex parity batch G (read first on the Mac)

Owner, going to sleep: "cứ dựa theo rex mà làm đi"; "research xem rex còn gì áp dụng được nữa không (uiux)"; "research
xong thì tự phân tích làm nhé". A research round picked G1–G9. The controller built G1–G8 and skipped G9 (right-click
menus: Rex's docs do not describe them, so it is the owner's call). As the night before, each task was built on
Windows, reviewed, fixed and merged into `gpui-port` with `--no-ff`. Core tests ran on Windows; no gpui code has run,
it is only cross-clippy'd for `aarch64-apple-darwin`. F3 (copy mode) and F5 (Quick Terminal) from batch F also landed
overnight, with their Codex fix rounds: they are in the 2026-12-07 night section below (rows, tests, hand checks).

- Sources: `.superpowers/sdd/rex-parity-3/`: `progress.md` (ledger), `g-batch.md` (controller calls), `research.md`
  (§3 built differently from Rex, §4 needs the Mac, §5 designs), and a `task-G<n>-report.md` (fix rounds at the end)
  and `task-G<n>-review.md` per task. Rules: `../rex-parity-2/common.md`.
- Gaps left: `docs/handoff/KNOWN-GAPS.md`, F3/F5 entries G86–G97 and "Rex parity batch G: gaps left" (G98–G129).
  Note that task names G1–G8 are not gap ids G01–G08.
- Windows gate after G8 at 9da6fca (controller): fmt and workspace clippy clean; core 1066 passed, 8 failed (the
  known G30 set); egui 373 passed, 2 failed (the two known); gpui and daemon/client/agent cross-clippy clean.
- Run the 2026-12-07 night list below first: its steps 1–6 (pull, quit old apps, main gate, GPUI gate) already run
  every batch G test. The steps here add the batch G reruns and hand checks.

### What landed (merge commits, oldest first)

| Task | Merge | What |
|---|---|---|
| G1 | 2a737a4 | macOS text-editing keys in a pane: ⌘← types ^A, ⌘→ ^E, ⌘⌫ ^U, ⌥← ESC b, ⌥→ ESC f. A chord bound to a command (default or `keybindings.json`) wins; copy mode owns the keys while on (`Features::text_edit_keys`) |
| G1b | b014cd5 | Review minors: escaped control bytes in the flows test; docs say G1's ⌘ chords are typed |
| G4 | c16c138 | Double-click selects a word (paths, URLs, `user@host` whole), triple-click the logical line (soft wraps joined); a drag extends by word or line; copy on select copies on release. Closes G55 once the Mac run passes |
| G7 | 7549ba3 | The palette lists every theme as "Theme: <name> (dark)" or "(light)", "current" on the one in use; Enter applies it as the Themes page does. `dark` or `light` alone still picks "Colour scheme" |
| G2 | c61bb9e | ⌘V with Finder files on the clipboard types their escaped paths (E4's escaping and refusals). An image-only clipboard (a screenshot) is saved to `$TMPDIR/22nd-paste/paste-<ms>.<ext>` (dir 0700 and ours, file 0600, 50 MB cap, swept after 24 h at launch) and its path is typed |
| G5 | 8d42163 | ⌘PgUp / ⌘PgDn scroll a page, ⌘Home / ⌘End to the top and bottom, ⌘0 resets the text size to 14, ⌃⌘F toggles full screen, ⌃Tab / ⌃⇧Tab next and previous tab, palette "Select all in pane" (visible screen). These leave copy mode first. View → Reset Font Size (`Features::standard_chords`) |
| G6 | 620cb18 | Rename Tab and Rename Pane through a one-line palette prompt. Labels live in `layout.json`, win over the program title, OSC title and session name, clear when empty, cap at 64 characters, and survive restart, rebuild and Undo Close |
| G3 | 1b9b425 | Clickable URLs: with ⌘ held, `http(s)://`, `file://` and `mailto:` URLs underline and show a pointing hand; ⌘-click opens the underlined one. Web links always open; file and mailto follow `links_open_apps` (Ask shows a band with the decoded path and warns on `.app`, `.command`, `.terminal`, `.tool`, `.sh`; Never shows a warning). A plain click still selects |
| G3b | 692c45a | Codex R2 #2: a file link's `?query` or `#fragment` is not part of the path the Ask band names and checks, so `file:///tmp/setup.command#notes.txt` still warns that it may run code |
| G8 | 9da6fca | Autobalance splits (Settings → Interface, off by default): a split or a closed pane evens the tab's panes, and dividers you dragged stay where they are on screen, nested ones and through Undo Close too. Balance Splits evens everything and clears the drag marks (`Features::autobalance_splits`) |

- Protocol stays 7 and `HANDOFF_VERSION` stays 4. No new `DaemonMsg`.
- New settings keys: none from G1, G2, G4–G7. G3: `links_open_apps`, `"ask"`, `"always"` or `"never"`, default Ask
  and not written at Ask; it governs `file://` and `mailto:` links, and web links always open (Settings → Terminal →
  Links). G8: `autobalance_splits`, default off and not written while off (Settings → Interface).
- New data: optional `label` on tabs and on pane leaves in `layout.json` (G6, not written when unset); optional
  `user_sized` on splits in `layout.json` (G8, a dragged divider, written only when true); the temp dir
  `$TMPDIR/22nd-paste/` (G2), never under the 22nd home.
- New chords (Mac): ⌘PgUp, ⌘PgDn, ⌘Home, ⌘End, ⌘0, ⌃⌘F (G5); ⌃Tab and ⌃⇧Tab as twins of Next and Previous tab
  (G5; the hints stay ⇧⌘] and ⇧⌘[); ⌘←, ⌘→, ⌘⌫, ⌥← and ⌥→ now type bytes (G1). All are rebindable in
  `keybindings.json`, and a binding on a G1 chord stops it typing.
- New commands: Scroll page up, Scroll page down, Scroll to top, Scroll to bottom, Reset font size, Toggle full screen
  (with chords). New palette-only commands: Select all in pane (G5), Rename tab, Rename pane (G6). `PALETTE_ONLY` is
  now 11. G7's theme rows are settings rows, not commands, and so are the new palette rows "Links that open apps:
  Ask / Always / Never" (G3) and "Toggle autobalance splits" (G8).
- `Features` flags added: `text_edit_keys` (G1), `standard_chords` (G5), `autobalance_splits` (G8). The count test is
  at 18, with F3's `copy_mode` and F5's `quick_terminal`. G3 has no flag: egui never makes its dialog.

### Upgrade notes

- G6: an app built before G6 (egui or gpui, `main` or an older gpui-port) ignores the `label` keys and drops them the
  next time it saves `layout.json` (inference: the layout structs do not deny unknown keys). Once you rename
  something, run only new builds.
- G8: the same goes for `user_sized` (same inference): an older build drops it on save, and the dragged dividers lose
  their mark.
- G1: ⌘← now sends ^A to every program. In vim normal mode that increments the number under the cursor; with a C-a
  tmux or screen prefix it starts a prefix sequence. The only way out today is to bind the chord in
  `keybindings.json` (G98).

### Run on the Mac, in order

1. The 2026-12-07 night list below, steps 1–6.
2. `cargo test -p twenty2nd-core terminal::paste`. The `cfg(unix)` tests run for real here:
   `the_dir_is_0700_and_the_file_0600`, `a_symlinked_dir_is_refused`, `the_sweep_never_follows_a_symlink`,
   `the_sweep_skips_a_dir_that_is_too_open`, `a_world_writable_parent_needs_the_sticky_bit` (G2).
3. `cargo test -p twenty2nd-core -- labels rename prompt_mode display_title layout_fixture_round_trips_bytes
   layout_pane_cwd_is_optional` (G6). The two fixture tests fail only on Windows CRLF checkouts (G30); here they
   prove labels add no key to an unlabeled layout.
4. **Targeted reruns**, to tie a failure to a task. In `crates/app-gpui`, run each as `scripts/cargo.sh test …`.

   | Task | Commands |
   |---|---|
   | G1 | gpui `--test flows text_edit_keys_reach_the_focused_pty`; then `--test terminal_input` and `--test find` (the view's key path changed) |
   | G2 | gpui `--test terminal_input -- a_finder_copy_pastes_its_escaped_paths_not_the_names a_pasted_refused_name_types_the_rest_and_tells_the_owner a_pasted_image_types_its_temp_path_unless_the_session_ended paste_uses_bracketed_mode mac_bracketed_paste_keeps_crlf_as_m4`; gpui `--test copy_mode copy_mode_keys_never_reach_the_session` |
   | G4 | gpui `--test terminal_input -- double_click_selects_a_word triple_click_selects_the_line drag_after_a_double_click_extends_by_words a_word_drag_whose_selection_was_dropped_rebuilds_it_by_words drag_`; gpui `--test copy_mode a_double_click_in_copy_mode_leaves_it_and_selects_the_word` |
   | G5 | gpui `--test flows -- no_keys_reach_ptys_from_new_chords ctrl_tab_steps_tabs_and_types_nothing`; gpui `--test copy_mode select_all_in_pane_leaves_copy_mode_and_cmd_c_copies_the_screen`; gpui `--test menu`; gpui `--lib menu`; gpui `--test launcher held_launcher_and_agent_keys_fire_once` |
   | G6 | gpui `--test launcher rename_tab_and_pane_through_the_prompt`; gpui `--test flows no_keys_reach_ptys_from_new_chords` |
   | G7 | gpui `--test launcher enter_on_theme_row_applies_and_repaints`; gpui `--test themes_page` (`SettingAction` lost `Copy`) |
   | G3 | gpui `--test terminal_input cmd_` (`cmd_hover_marks_a_link_only_while_cmd_is_held`, `cmd_click_opens_a_web_link_and_a_plain_click_still_selects`, `cmd_click_on_a_wrapped_link_opens_the_whole_url`, `cmd_click_on_an_app_link_follows_links_open_apps`, `cmd_click_opens_the_underlined_link_not_a_newer_screens`), then the whole `--test terminal_input` (`TerminalEvent` lost `Copy`); gpui `--test band open_link_band_opens_on_enter_and_not_on_esc`; gpui `--test settings_window links_open_apps_dropdown_writes_settings` (if the Links section is below the window's visible area, scroll first or make the test window taller); gpui `--lib band::tests::an_open_link_band_asks_with_the_url_and_enter_opens` |
   | G8 | gpui `--test settings_window autobalance_splits_toggle_writes_settings`. Its core tests (`panes.rs`, `tests/groups.rs`, `tests/undo_close.rs`) ran on Windows |

5. The hand checks below. Then add parity rows for the batch (G117).

### Hand checks

Use a bundled gpui build. G3's link checks and G4 and G5's scroll checks: once on Ghostty (the bundle default) and
once with `TWENTY2ND_ENGINE=alacritty`.

G1, text-editing keys
- [ ] zsh: type a long line. ⌘← and ⌘→ go to the line start and end, ⌥← and ⌥→ move by word. ⌘⌫ kills the **whole
      line** (zsh binds ^U to `kill-whole-line`; iTerm does the same; owner call). fish: the same moves, and ⌘⌫ deletes
      to the line start. bash too, if at hand.
- [ ] Claude Code and Codex prompts: the moves and ⌘⌫ work on the current line of a multi-line prompt; ⌥⌫ still
      deletes a word.
- [ ] ⌥⌘← / ⌥⌘→ still switch the group, and ⇧⌘← does nothing. With `[{"command":"split_right","keys":"cmd-left"}]` in
      `keybindings.json` and Reload keybindings, ⌘← splits and types nothing.
- [ ] In copy mode (⇧⌘X), ⌘←, ⌘→, ⌘⌫, ⌥← and ⌥→ type nothing into the shell; ⌥← / ⌥→ move the copy cursor. No test
      pins this (G99).
- [ ] In vim, note what ⌘← (^A) and ⌥→ (ESC f) do, and whether ESC b/f or CSI 1;3D/1;3C suits ⌥← / ⌥→ better (G98,
      G100).

G2, paste files and images
- [ ] Finder: select a file, ⌘C, then ⌘V in zsh. It types `/Users/…/name.ext ` (escaped, one trailing space). Two
      files: both, space-separated. In the Claude Code prompt, an image file pastes as an attached image.
- [ ] Screenshot: ⌃⇧⌘4, drag a region, ⌘V in the Claude prompt. It types `/var/folders/…/T/22nd-paste/paste-<ms>.png `
      and Claude reads it as an image. `ls -l "$TMPDIR/22nd-paste"` shows `drwx------` and `-rw-------`. Note the file
      extension (`.png` or `.tiff`, G101). Claude's own ⌃V image paste still works.
- [ ] A file named `it's a "test" $x.png`: zsh gets `it\'s\ a\ \"test\"\ \$x.png`, and `ls` on the pasted path finds
      it. In fish 4, paste a file named `x\';open -a Calculator;#`: one inert word, and Calculator does not open.
- [ ] In copy mode, ⌘V with a file or an image on the clipboard types nothing and writes no file. In an exited pane, a
      screenshot ⌘V writes no file.
- [ ] Plain text ⌘V is unchanged. A browser "Copy Image" that also carries a string pastes the string (G102).
- [ ] `chmod 755 "$TMPDIR/22nd-paste"`, paste a screenshot: the Warning "Could not paste the image: its temp file
      could not be written." and no file. `chmod 700` and paste again: it works. Optionally, a dir owned by root
      (`sudo mkdir -m 700 …` and `sudo chown root …`) is refused the same way (G105).
- [ ] `touch -t <a date 2 days ago> "$TMPDIR/22nd-paste/paste-1.png"`, relaunch: the file is gone.

G4, double- and triple-click
- [ ] `echo '~/src/a-b_c.rs:12 https://example.com/a?b=1&c=%20#frag'` (quoted, so zsh does not glob or background
      it). Double-click inside the path: exactly `~/src/a-b_c.rs:12` highlights, and ⌘C, ⌘V pastes it. Double-click
      the URL: all of it highlights.
- [ ] Copy on selection on: a double-click copies at once. A single click clears the highlight and leaves the
      clipboard alone.
- [ ] Triple-click any row of a soft-wrapped line: all its rows highlight, and the paste is one line. A fourth click
      keeps the same line.
- [ ] Double-click and drag right, then left: the highlight grows and shrinks by whole words and keeps the first word.
      After a triple-click it grows by lines.
- [ ] `(src/main.rs:12)`: the parentheses are not selected. `echo 中文字 test`: both halves of each character
      highlight, and the paste is `中文字`. `see /tmp/foo.` takes the trailing `.` (expected, G107).
- [ ] A plain drag still selects by character; ⌘F works after a double-click; in vim a double-click sends no bytes.
- [ ] Ghostty only: 79 `x` then `中` in an 80-column pane. A double-click selects across the wrap; alacritty stops at
      the row end (G106).
- [ ] While an agent streams output, double-click a word and drag up several lines; release with copy on select on.
      The paste matches the highlight, with no line repeated or shifted.
- [ ] The double-click speed follows System Settings.

G5, scrollback and standard chords
- [ ] `seq 1 3000`: ⌘PgUp goes up one screen, ⌘PgDn back down, ⌘Home to the oldest line kept, ⌘End to the prompt. On
      a laptop keyboard: ⌘fn↑, ⌘fn↓, ⌘fn←, ⌘fn→. Typing after a scroll jumps back to live.
- [ ] ⌘= three times, then ⌘0: the text is 14 pt again, Settings → Terminal shows 14, and it stays 14 after a restart.
- [ ] ⌃Tab and ⌃⇧Tab step through the tabs and wrap. In `cat -v`, ⌃Tab types nothing.
- [ ] ⌃⌘F enters and leaves full screen; a held ⌃⌘F flips once. View shows exactly one Enter/Exit Full Screen (macOS's
      own; its title follows the state). Look at the traffic lights, the title-row drag region and the Glass sidebar
      in full screen.
- [ ] View shows Reset Font Size with ⌘0, and it works.
- [ ] Copy mode: ⇧⌘X, `k`, then ⌘PgUp: the COPY mark goes and the view scrolls a page. The same with ⌘Home, ⌘End and
      ⌘PgDn. ⇧⌘X, then ⌘K "select all in pane": copy mode leaves, the screen's text rows highlight, and ⌘C copies
      them. ⌘0 or ⌃⌘F in copy mode ends it when the grid resizes (expected).
- [ ] With the find bar open, ⌘PgUp several times: the counter does not flicker to pending.
- [ ] Select All with copy on selection on copies nothing until ⌘C (owner question).

G6, Rename Tab / Rename Pane
- [ ] ⌘K, "rename tab", Enter: the palette becomes a one-line field titled RENAME TAB, with the automatic title as its
      placeholder. Check that it reads well anchored under the focused group.
- [ ] Type "auth", Enter: the capsule and the sidebar tab row say "auth". ⌘K `claude` still finds that tab (its row
      shows "auth").
- [ ] ⌘K, "rename pane", "server", Enter: the pane header says "server".
- [ ] Quit and relaunch, and once `pkill 22nd-daemon`: both labels stay.
- [ ] ⌘K "rename tab", ⌫, Enter: the capsule falls back to the pane or program title.
- [ ] Paste a 100-character name: the field shows all of it (G111), Enter keeps 64, and the capsule and header
      ellipsize it without overflowing.
- [ ] Close the tab, then ⇧⌘T: the labels come back. The notice still names the session ("Reopened zsh", G112).

G7, theme rows
- [ ] ⌘K `theme`: rows "Theme: … (dark)" show, and the theme in use reads "current" (at most 6 rows show, G114).
- [ ] `dark theme moss`, Enter: the window repaints in Moss at once (scheme Dark, or Auto on a dark system).
      `light theme paper`, Enter, then the scheme to Light: Paper shows.
- [ ] ⌘K `light`, Enter: the colour scheme switches to Light; `dark`, Enter: back to Dark.
- [ ] Settings → Themes: the rings sit on Moss and Paper.
- [ ] Import a `.theme` file: "Theme: <its name> (dark)" or "(light)" appears in the palette, and picking it works.
- [ ] Quit and relaunch: Moss and Paper are still chosen.

G3, clickable URLs
- [ ] `echo "see https://example.com/a?b=1 and (https://en.wikipedia.org/wiki/Rust_(programming_language))."`. The
      pointer over a URL changes nothing. Hold ⌘: the URL underlines and the pointer becomes a hand. Release ⌘ with the
      pointer still: the underline goes. The Wikipedia link underlines up to `language)`, without the final `).`.
- [ ] With ⌘ held, move off the URL onto plain text: the arrow or I-beam comes back at once.
- [ ] ⌘-click each URL: the browser opens the exact URL, the pane takes focus, nothing is typed, no highlight is left.
- [ ] A plain click, double-click and drag on a URL behave as before G3 (G4's double-click takes the whole URL, copy
      on select works). Nothing opens.
- [ ] Narrow the pane so a URL wraps. ⌘ over either row underlines both, and ⌘-click opens the whole URL.
- [ ] `echo file:///tmp/` and `echo mailto:me@example.com`, ⌘-click each: the OPEN LINK band reads "Open /tmp/ in its
      app?" or "Open mailto:me@example.com in your mail app?". Esc opens nothing. ⌘-click again and Enter: Finder
      opens /tmp, or the mail app opens.
- [ ] Settings → Terminal → Links → "Links that open apps" to Never: a ⌘-click on the file link shows the warning
      notice. Always: it opens with no band. Web links open in every case. ⌘K `links that open` lists the three rows.
- [ ] `vim` with `:set mouse=a`, or `htop`: a plain click selects (22nd sends no mouse events), and ⌘-click on a URL
      there still opens it.
- [ ] Look at the underline colour (`term_fg`) on Glass and in an inactive, dimmed pane (G122).
- [ ] `echo https://example.com` with the pointer resting where the URL will print; Enter, then hold ⌘ without moving
      the mouse: the URL underlines.
- [ ] Split right and keep the keyboard in the left pane. Rest the pointer on a URL in the right pane, press ⌘: it
      underlines. Release ⌘: the underline and the hand go.
- [ ] `touch "/tmp/a b.command"`, `echo file:///tmp/a%20b.command`, ⌘-click: the band reads "Open /tmp/a b.command in
      its app? Link: file:///tmp/a%20b.command It may run code." With `#notes.txt` added to the link, the band still
      names `/tmp/a b.command` and still warns (G3b).
- [ ] Click the pane, then quickly ⌘-click a URL in it: it opens. A ⌘ double-click opens it once.
- [ ] Quick Terminal: a ⌘-click on a web link opens it; on `file:///tmp/` with Ask, nothing happens (expected, G118).

G8, autobalance splits
- [ ] Settings → Interface: "Autobalance splits" is off. On: `settings.json` gains `"autobalance_splits": true`. Off:
      the key goes. The palette's "Toggle autobalance splits" flips it too.
- [ ] On: ⌘D three times in one tab gives 4 equal columns. Off: half, quarter, eighth, eighth.
- [ ] On: drag the first divider to about 25%, focus the last pane, ⌘D: the dragged divider stays and the other panes
      share the rest evenly. Quit and relaunch: it is still kept (`"user_sized": true` in `layout.json`).
- [ ] ⌘W on one pane: the rest even out, and the dragged divider stays.
- [ ] ⌘K "balance splits", Enter: everything is even, the dragged divider too. The next ⌘D moves it as well.
- [ ] Undo Close on: close a pane, ⇧⌘T: the tab is evened again.
- [ ] Nested drag: ⌘D twice (A | B | C), drag the B|C divider. Focus A and ⌘D: the B|C divider does not move. Split C:
      it still does not move. Close a pane on either side: still put.
- [ ] Kill a pane's session from another client: its tab is evened again.
- [ ] Autobalance and Undo Close on: A | B | C, drag B|C, close A, then ⇧⌘T: the B|C divider stays where it was.
      (Closing C instead, then ⇧⌘T, evens B|C: the mark is lost, G126.)

### Owner decisions pending (details in KNOWN-GAPS, "For the owner to decide")

- G9: right-click menus on tab capsules and pane headers (skipped; Rex's docs do not describe them).
- F3: copy mode on ⇧⌘X or Rex's ⇧⌘C.
- G1: ⌘⌫ sends ^U, which kills the whole line in zsh; and an opt-out for the five chords (G98).
- G5: should Select All in Pane copy when `copy_on_select` is on?
- G6: labels in Activity and notification titles (G112). G7: a "Change Theme…" picker (G114).
- G8: Autobalance is off by default, and Balance Splits clears the drag marks (both inferences; Rex's docs are silent).
  A drag is marked even while the setting is off (G127).
- Built differently from Rex, left as is: ⌘B sidebar, ⇧⌘W close tab, ⌥⌘ arrows, ⌘T launcher, resume drops flags
  such as `--model`.

## Night of 2026-12-07: Rex parity batch (read on the Mac after batch G's notes above)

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
| F5 | db69eff | Quick Terminal: a global hotkey (`quick_terminal_hotkey`, off until set) shows a top-pinned, non-activating panel on the screen under the mouse, with one kept-alive shell in `$HOME` that is in no tab, sidebar row, Activity, badge or `layout.json` |
| F5b | 76aaa22 | Codex fix: a failed attach of the quick shell is retried on each settled sessions list (the panel no longer stays on "connecting…") |
| F5c | cc41218 | Codex fix: a new daemon lineage gets a new quick terminal view (no empty screen with keys refused) |
| F3 | 4d05990 | Copy mode, **⇧⌘X** (not Rex's ⇧⌘C, which is Show Changes in 22nd): vim motions over screen and scrollback, `v`/`V` select, `y`/Enter/⌘C yank, `/`/`?` hand off to find; a yank it cannot finish copies nothing and warns "Copy cancelled…"; at most 10,000 lines |
| F3b | 487e8d0 | Codex fixes: keys typed before a scroll lands queue and replay (`g V G y` typed fast yanks everything); an exited pane can be copied |

- Protocol stays 7 and `HANDOFF_VERSION` stays 4. `DaemonMsg` gained `Ports` (15) and `Resume` (16) at the end.
- New settings keys, not written at their default: `copy_on_select` (off), `resume_agents` (on), `sidebar_tabs` (on),
  `quick_terminal_hotkey` (empty = off; `settings.json` only, no Settings row, read at launch).
- New optional data: `keybindings.json` in the 22nd home (F4) and `pane_resume` in `layout.json` (F1).
- New chord: ⇧⌘X Copy mode (F3). Rebind with `{"command":"copy_mode","keys":"cmd-shift-c"}` to get Rex's chord;
  Show Changes then loses ⇧⌘C with a "moved from toggle_changes" warning.
- New palette-only commands (no chord): Balance splits, Split pane best fit, Reload keybindings, Copy debug info,
  Mute tab, Mark tab as unread, Show or hide tabs in sidebar, Show or hide Quick Terminal (F5). Batch G adds three
  more (section above).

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
   | shared (E2, E3, E6, F2, F4, F7) | gpui `--lib keymap`; gpui `--test flows no_keys_reach_ptys_from_new_chords` (the guard lists the palette-only commands, 11 after batch G, and presses ⇧⌘X and G5's chords) |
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
   | F3 | gpui `--test copy_mode` (all of it: `shift_cmd_x_enters_copy_mode_and_marks_the_header`, `copy_mode_keys_never_reach_the_session`, `a_yank_it_cannot_finish_copies_nothing_and_warns`, `shift_cmd_x_from_the_find_field_gives_the_keys_to_copy_mode`, `an_ended_pane_can_be_copied`, plus the G2, G4 and G5 additions); gpui `--lib -- copy_keys_from_key_presses plan_copy_cursor_is_a_block_at_its_cell`; gpui `--test launcher` (fire-once list). Core `cargo test -p twenty2nd-core copy_mode` (71 + 4) already passed on Windows |
   | F5 | gpui `--test quick` (6: `the_palette_toggles_a_window_with_the_quick_shell`, `keys_typed_there_reach_the_quick_shell_only`, `a_new_daemon_lineage_gets_a_new_terminal_view`, `focus_loss_hides_it_and_the_next_toggle_shows_it`, `the_hotkey_follows_the_setting`, `the_main_window_never_shows_it`); gpui `--lib keymap`. Core `cargo test -p twenty2nd-core quick` already passed on Windows. The real panel and the Carbon hotkey (`quick_mac.rs`) have no test: hand checks only |

8. `scripts/measure-rss.sh --idle 60 --app gpui`: idle CPU with a client attached should not move (F6 polls ports
   every 2 s).
9. The hand checks below. Then set the Result of parity rows P54a (F1) and P59 (F2) in `docs/handoff/gpui-parity.md`,
   and add the missing rows (G85, G117).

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
      the palette's "Close pane" row shows ⇧⌘X, and the status line warns about `unknown command "nope"`. Since F3
      took ⇧⌘X for copy mode, the warning should also say `cmd-shift-x moved from copy_mode to close_pane`, and copy
      mode has no chord until the file is deleted.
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

F3, copy mode. Do these once on Ghostty (the bundle default since GE11) and once with `TWENTY2ND_ENGINE=alacritty`.
- [ ] Basic: run `seq 1 300` and press ⇧⌘X. The header shows `COPY` and a block sits at the shell's cursor. `k` a few
      times, then ⌃U: the view scrolls back and the block stays in view. `g` goes to line 1, `G` to the prompt.
- [ ] Yank: `g`, `w`, `v`, `j` ×3, `e`, `y`. Copy mode ends and the mark goes; ⌘V in another pane pastes exactly the
      selection. Then ⇧⌘X, `V`, `g`, `G`, `y`: after a short scroll, the paste holds every line from 1 to the prompt.
      Type `g V G y` again fast, before the view moves: the paste still holds every line (F3b).
- [ ] Output arriving: run `while true; do date; sleep 0.3; done`, then ⇧⌘X, `k` ×5, `v`, `k` ×2, and wait a few
      seconds. The block and the selection stay on the same timestamps; `y` pastes those lines.
- [ ] Trimmed history: quit the app and the daemon, start with `TWENTY2ND_SCROLLBACK_LINES=200`, run
      `while true; do date; sleep 0.05; done`. ⇧⌘X, `g`: within about 1 s the block sits on the top line and moves down
      with it. `V G y` while output flows: expect a Warning "Copy cancelled: …", and ⌘V pastes the old clipboard (or,
      if every line was read in time, the full text). Never a paste with blank lines in it. A rare false "N lines were
      not available" on Ghostty is known (G86).
- [ ] Exited pane: in a pane whose shell has exited (exit line shown), ⇧⌘X stays on; `k`, `V`, `j`, `y` copies its
      last lines (F3b).
- [ ] Leaving: Esc, `q`, a click in the pane, ⌘[ to another pane, a window resize and `/` (the find bar opens with its
      field focused) each end copy mode. While it is on, letters, Enter and ⌘V never reach the shell, and a Japanese
      IME shows no composition.
- [ ] ⌘F, type a query, ⇧⌘X, `k`: the block moves (the keys left the find field).
- [ ] Owner: keep ⇧⌘X, or take Rex's ⇧⌘C (KNOWN-GAPS "For the owner to decide").

F5, Quick Terminal. With 22nd closed, put `"quick_terminal_hotkey": "ctrl-\`"` in `settings.json` in the 22nd home,
then launch the bundle.
- [ ] Show and hide: with another app in front, ⌃` drops a panel at the top of the screen under the mouse: full width,
      about 40 % of the usable height, under the menu bar, no traffic lights. The other app stays active (its menu bar
      stays), and typing goes to the quick shell (`pwd` shows `$HOME`). ⌃` again hides it.
- [ ] Focus loss: show it, click another app or the 22nd main window: it hides. The next ⌃` shows it.
- [ ] It survives a hide: run `sleep 1000`, hide, show: the same shell and scrollback. The main window has no new tab,
      and the sidebar, Activity and the Dock badge show nothing. `claude` in it neither notifies nor badges.
- [ ] Size: the bottom prompt line is fully visible and `stty size` matches the panel. On a second display of another
      width, toggle twice: it opens there, full width, and `stty size` follows. With the mouse on that display's menu
      bar it still opens there. Try a display placed above or left of the main one too.
- [ ] It shows over a full-screen app and on another Space.
- [ ] Exit: type `exit`: the exit line shows and the panel stays. The next ⌃` replaces it in place with a fresh shell.
      `pkill 22nd-daemon`: the next ⌃` shows a working fresh shell, not an empty screen that refuses keys (F5c), and no
      stray `22nd:quick` tab appears.
- [ ] Launch race: leave `top` running in it, quit 22nd, relaunch, press ⌃` at once. "starting…" shows briefly, then
      the same `top`. `ps -o pid,tty,command -t <the panel's tty>` from another terminal shows only the old shell and
      `top`: no second shell, and the old one was not killed.
- [ ] ⌘H, then ⌃`: the panel shows over the frontmost app and takes keys, and that app stays active. Note whether the
      22nd main window comes back too (G93; the alternative is `setCanHide:NO`). ⌃` again hides; the next press shows
      it, never a dead press.
- [ ] Reactivation: with 22nd active, show the panel, ⌘Tab away (it hides), ⌘Tab back: it stays hidden.
- [ ] Window menu: show, then hide, then Window → Bring All to Front: the panel stays hidden. With the panel shown and
      key, ⌘M and Window → Zoom do not touch it.
- [ ] Conflict: let another app register ⌃` first, then launch 22nd. The status line says `Quick Terminal hotkey
      "ctrl-`": another app already uses this hotkey`, and the press goes to the other app only. Try the reverse order
      too. With a chord macOS keeps (⌘Space, ⌃↑), note which one wins.
- [ ] Off: quit, set the value to `""`, relaunch. ⌃` reaches the frontmost app; ⌘K "Show or hide Quick Terminal"
      still works.
- [ ] Non-US layout (G92): with AZERTY or another layout, note which physical key fires the hotkey. The ANSI key
      position is expected.

### Owner decisions pending (details in KNOWN-GAPS, "For the owner to decide")

- E3: bind ⌘↩ to Split Pane Best Fit (Rex's chord)?
- E3: should Best Fit fall back to the other direction when the longer side cannot split?
- E3: should Balance Splits also even out group splits?
- E7: `kind.or(last)` for the per-agent notification switch (G58).
- F4: refuse or warn on ctrl/alt chords that take terminal keys (G73).
- F3: copy mode on ⇧⌘X, or move Show Changes off ⇧⌘C (an egui change) so copy mode takes Rex's chord.
- F5: after Mac check "⌘H, then ⌃`", keep `unhideWithoutActivation` or switch to `setCanHide:NO` (G93).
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
