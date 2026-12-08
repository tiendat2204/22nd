# Mac run: gpui test lane (main 7efe7bd, 2026-12-08)

Command: `GPUI_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target crates/app-gpui/scripts/cargo.sh test --no-fail-fast`.
Tests run on gpui's headless TestAppContext over a temp data root. No real windows, no real data root.

**Result: 18 failures in 7 targets, all deterministic** (each rerun alone 3 times: 3/3 fail). No known flakes among them.
7 distinct causes: 3 code bugs, 4 test assumptions. Every fix below was applied in a scratch worktree
(not this checkout) and the whole suite then passed. The one exception, `dock_badge_follows_a_matrix_change_at_once`, failed once
under load and passed 3/3 alone; it is a new flake, not on the Gates list. Verified diff (no debug lines):
`/private/tmp/claude-501/-Users-admin-WebstormProjects-22nd/0ae970be-1151-467b-94e0-643ca567d600/scratchpad/gpui-fixes.diff`.

| Task | Failing test(s) | Result | Cause | Kind |
|---|---|---|---|---|
| E1 | (`--test header` other tests, `--test groups`) | pass | none | none |
| E2 | `tab_status` | pass | none | none |
| E3 | flows `palette_only_pane_commands_type_nothing` | pass | none | none |
| E4 | dnd `a_drop_closes_the_launcher_as_an_outside_press` | **fail** | gpui's `Hitbox::is_hovered` returns false while `last_input_was_keyboard()`. Modality is updated only from `KeyDown`/`MouseMove`/`MouseDown` (gpui window.rs:6552), not from `FileDrop`. After `cmd-t` the pane's `on_drop` never fires (`tests/dnd.rs:655`). The harness `drop_files` (`tests/support/mod.rs:1078`) goes straight from keys to a drop. | test assumption (see the hand check) |
| E5 | terminal_input `drag_copies`, settings `copy_on_selection_toggle_writes_settings` | pass | none | none |
| E6 | flows `copy_debug_info_fills_the_clipboard` | pass | none | none |
| E7 | gpui part: accounts_screen | pass | none (core/notify/term commands belong to the main lane) | none |
| F1 | settings `resume_agents_toggle_writes_settings` | **fail** | The toggle is below the test window's visible area, so the click misses (`tests/settings_window.rs:561`) | test assumption |
| F2 | sidebar (3 new), `tab_status sidebar_tab_rows_share_the_capsules_status` | pass | none | none |
| F3 | copy_mode (17), lib `copy_keys_from_key_presses` / `plan_copy_cursor_is_a_block_at_its_cell` | pass | none | none |
| F4 | launcher `rebound_close_pane_fires_once_held`, `held_launcher_and_agent_keys_fire_once` | pass | none | none |
| F5 | quick: all 6 | **fail** | `quick_mac::native()` (`src/quick_mac.rs:196`) calls `on_main()`, and its `debug_assert!` (`:95`) panics on libtest's worker thread. The fallback that is meant to return `None` off the main thread never runs | code bug (debug builds/tests only) |
| F6 | header `ports_chip_shows_first_port_and_count` | **fail** | The pump's `Seen` fingerprint (`src/shell/pump.rs:39`) does not include ports. A `DaemonMsg::Ports` wakes the pump, but `changed` stays false, so the chip only shows (or goes) on the next unrelated redraw. The test fails at `tests/header.rs:281` | **code bug (real app)** |
| F7 | `--lib menu`, `--test menu` | pass | none | none |
| G1 | flows `text_edit_keys_reach_the_focused_pty` | **fail** | The rebinding works (nothing is typed). But `split_right` on the 3rd of three side-by-side panes is refused with "pane too small to split" at the harness window size, so `wait_sessions(4)` times out (`tests/flows.rs:1076`) | test assumption |
| G2, G4 | terminal_input, copy_mode | pass | none | none |
| G3 | settings `links_open_apps_dropdown_writes_settings` | **fail** | Same as F1: the Links dropdown is off screen in the test window (no `links-that-open-apps-dd-opt-2` in the frame). The handoff predicted this | test assumption |
| G5 | lib `keymap::tests::every_binding_parses_back_to_core` | **fail** | G5 added ⌃Tab/⌃⇧Tab to `default_alternatives` (core keybindings.rs:288). `mac_command` returns None for any chord without ⌘ (commands.rs:376), so the test's `command_for_on` check fails at `src/keymap.rs:418`. The app is fine (flows `ctrl_tab_steps_tabs_and_types_nothing` passes) | test assumption |
| G6, G7 | launcher rename/theme, themes_page | pass | none | none |
| G8 | settings `autobalance_splits_toggle_writes_settings` | **fail** | Same as F1 (toggle off screen, `tests/settings_window.rs:574`) | test assumption |
| G8 | settings `search_filters_rows_and_jumps_to_first_hit` | **fail** | G8's "Autobalance splits" row puts a "split" hit on Interface, which comes before Shortcuts in page order. The test still expects Shortcuts (`tests/settings_window.rs:253`) | test assumption |
| D2 (owner decision, not E–G) | notify `stale_click_for_a_worktree_with_no_tabs_opens_one_shell` | **fail** | After the selected worktree's last tab closes, the focused TerminalView is dropped and nothing re-homes the focus: `window.focused()` is None. Shell actions and Workspace-context chords then never dispatch (the root node is not an ancestor of the shell div). `NextWorktree` does nothing (`tests/notify.rs:158`), and in the probe ⌘T did not open the launcher either, with the window active too | **code bug (real app)**: every chord is dead in an empty worktree until a click |

## Patches (verified in a scratch worktree; full suite green apart from one flake)

1. **F6** `crates/app-gpui/src/shell/pump.rs`: add `ports: Vec<(SessionId, Vec<u16>)>` to `Seen`, filled in `Seen::of` before `terminals` is moved:
   `let ports = terminals.iter().map(|&id| (id, core.pane_ports(id))).collect();`
2. **D2 / focus** `crates/app-gpui/src/shell/mod.rs`, in the focus sync after `if let Some(view) = focused.and_then(...) { ... }`:
   `} else if keyboard && window.focused(cx).is_none() { window.focus(&self.focus, cx); }`
3. **F5** `crates/app-gpui/src/quick_mac.rs` `native()`: replace `if !on_main() {` with `if MainThreadMarker::new().is_none() {`. The test platform is off the main thread and has no AppKit view, so return None without the debug assert.
4. **G5** `crates/app-gpui/src/keymap.rs` `every_binding_parses_back_to_core`, arm `(Some(c), _)`: skip the `command_for_on` assert when `twenty2nd_core::keybindings::default_alternatives(c).contains(&(key, m))`.
5. **E4** `tests/support/mod.rs` `drop_files`: `vcx.simulate_mouse_move(position, None, gpui::Modifiers::none());` before `FileDropEvent::Entered`. A real drag arrives with the pointer.
6. **G1** `tests/flows.rs:1069`: bind `"split_down"` instead of `"split_right"` to `cmd-left` (a 4th column is too narrow).
7. **F1/G3/G8 toggles** `tests/settings_window.rs`: `let sv = view(&mut h); set_query(&mut h, &sv, "<resume|autobalance|links>");` before the first `click_on`.
8. **G8 search** `tests/settings_window.rs:253`: expect `Page::Interface`, then `h.update_entity(&v, |v, w, cx| v.go(Page::Shortcuts, w, cx));` before the row checks.

## Hand checks this adds
- E4: type in a pane, then drop a Finder file on it without first moving the pointer over the window (for example, ⌘Tab to Finder with Finder on top). If gpui gets no mouseMoved, the drop is ignored. Same gpui hover rule.
- F6: start `python3 -m http.server` in a pane that is otherwise idle. Without patch 1 the chip appears only on the next redraw; stopping the server leaves a stale chip.
- D2: close every tab of the selected worktree, then press ⌘T or ⌥⌘↓. Without patch 2 nothing happens.

## Fixes landed (branch `mac-gpui`, base gpui-port 73878de; not pushed)

| Commit | Cause | What | Test that guards it (red without the fix, checked by reverting only the fix) |
|---|---|---|---|
| f10a189 | F6 | Patch 1: `Seen` carries each drawn session's ports | header `ports_chip_shows_first_port_and_count`: 3/3 fail without, 5/5 pass with |
| c7299e1 | D2 | Patch 2: with no pane to focus and nothing claiming the keys, the shell takes the focus | notify `stale_click_for_a_worktree_with_no_tabs_opens_one_shell`: 3/3 fail without |
| 93e36ef | F5 | Patch 3, written `MainThreadMarker::new()?;` (clippy `question_mark`). Off the main thread `native()` returns None (no-op); on it, it proceeds as before. Other `on_main()` callers keep the debug assert | `--test quick`, all 6: 3/3 fail without (panic at `quick_mac.rs:95`) |
| f1089b1 | G5, E4, G1, F1/G3/G8, G8 search | Patches 4–8. G1 also changes the rebound command's assert message to `split_down` | the failing tests in the table above |

- **F6 test change.** The diff alone did not turn this test green here: no `Ports` message wakes the pump under
  the fake backend, so the old test passed only when a pump timer happened to fire during `settle()` (that is
  timing, and it explains the pass in the scratch run under suite load). Now the test waits until both infos are in,
  wakes until a wake draws nothing new, then sets the ports and wakes the pump through `h.core(..)`. `core_mut`
  would not do, because it calls `cx.notify()` and redraws anyway. The test now takes about 12 s, waiting for the
  titles in its narrow-pane part.
- `git apply --3way` could not 3-way merge because the diff has no blob ids. It applied cleanly with `-p0`.
- **Gate** (repo root, shared target): fmt clean; clippy `--all-targets -D warnings` clean; `test --no-fail-fast`:
  28 targets, 502 passed, 0 failed. The auto-pruner deleted the header, notify and quick test binaries during the
  run ("never executed"). Rerun alone 3×: header 7/7, notify 11/11, quick 6/6 each time. Total 526 passed, 0 failed.
- `dock_badge_follows_a_matrix_change_at_once` passed in the full run and did not fail again, so its earlier failure
  is still unexplained. It stays off the flake list; if it fails again, investigate it.
