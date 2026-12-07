### Task G11: cross-flow tests, screenshot and idle probes, budget measurement (M-L)

**Files:**
- Create: `crates/app-gpui/tests/flows.rs`, `crates/app-gpui/scripts/{shots.sh, idle.sh}`
- Modify: `scripts/measure-rss.sh` (`--app egui|gpui`, default `egui`; with `gpui` it builds through `crates/app-gpui/scripts/cargo.sh build --release`, copies the daemon next to `22nd-gpui` and starts that binary; everything else is unchanged)
- Test: `flows.rs`

**Interfaces:**
- Consumes: everything from G1–G10; the Harness.
- Produces:
  - `scripts/shots.sh`: launches `22nd-gpui` under a temp `TWENTY2ND_HOME` with 3 repos and 3 shells, in Dark and in Light. It captures `screencapture -x -l<window id>` for: workspace, launcher open, find open, Settings Interface, CHANGES, Glass on. The window id is printed by `22nd-gpui` when `TWENTY2ND_GPUI_PRINT_WINDOW=1`. Output goes to `.superpowers/sdd/gpui/shots/p2-*.png` for the owner.
  - `scripts/idle.sh`: launches as above, waits 60 s, then samples `ps -o %cpu,rss` for the app and the daemon over 20 s. With `TWENTY2ND_GPUI_STATS=1` it also reads the render counter (printed by the app on stderr every 10 s); the counter must stay flat.

- [ ] **Step 1: Write the failing flow tests** (decision 6's flows, end to end in one app):
  - `launcher_then_find_then_settings_keep_keys_apart` (⌘T, type, Esc; ⌘F, type, Esc; ⌘,, type, ⌘W → no bytes in any PTY);
  - `drag_tab_then_close_confirm_targets_the_moved_tab`;
  - `telex_in_launcher_find_and_terminal` (the IME steps in each target → exact text in each, nothing elsewhere);
  - `idle_renders_stay_flat` (all overlays closed, three shells, `render_count` flat over 10 s of Harness time).
- [ ] **Step 2: Run** `scripts/cargo.sh test --test flows`. Expected: FAIL until any gap they expose is fixed in the owning module.
- [ ] **Step 3: Implement** the scripts and the `measure-rss.sh` option. Fix any flow failure in its module, and name it in the report.
- [ ] **Step 4: Run:**
  - the tests (PASS), the GPUI Gate and the Main Gate;
  - `scripts/measure-rss.sh --idle 60 --app egui` and `--app gpui`, back to back on a quiet machine, with both rows in the report. Pass: gpui app + daemon RSS ≤ 150 MB, and gpui CPU ≤ egui CPU + 0.5 pp;
  - `scripts/shots.sh`.
- [ ] **Step 5: Commit** `app-gpui: cross-flow tests, shot and idle scripts, gpui budgets`.

