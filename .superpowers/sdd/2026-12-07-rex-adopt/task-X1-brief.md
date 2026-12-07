### Task X1: cross-flow tests, parity rows, known gaps, budgets (M)

**Files:** Modify `crates/app-gpui/tests/flows.rs`, `docs/handoff/gpui-parity.md` (rows P47–P58), `crates/app-gpui/KNOWN-GAPS.md`, `README.md` (features list).
- [ ] **Step 1: Flow tests:** `blocked_report_reaches_tab_badge_and_notification` (FakeBackend report → tab title, badge 1, one notification), `undo_close_round_trip_keeps_session`, `rebuild_after_epoch_change_keeps_splits`, `palette_toggle_setting_then_activity_then_back` (⌘T "status on tabs" Enter, ⌘., Enter on a row, ⌥⌘[ returns), `no_keys_reach_ptys_from_new_chords`, `idle_renders_stay_flat` with a Working record and a progress pie visible.
- [ ] **Step 2:** Parity rows (T / H): OSC 7501 states and messages, hooks (H: live Claude permission prompt shows "Allow …?" on the tab), Error mark, progress pie, Dock badge, notification click (H, bundled), matrix, sounds (H), Undo Close, rebuild after `pkill 22nd-daemon` (H) and after reboot (H), palette, prompt jumps (H in zsh), back / forward, Activity, title tools. KNOWN-GAPS: bash / fish shell marks missing, Codex blocked state only through the detector, records lost on daemon upgrade until the next report, no program resume, login tabs (`spawn::login_in_new_tab`) skip `feature_env` / `codex_hook_env` (no shell marks or hooks while logging an account in).
- [ ] **Step 3: Run** the GPUI Gate, the Main Gate, `scripts/measure-rss.sh --idle 60 --app gpui` (budgets), `scripts/shots.sh`.
- [ ] **Step 4: Commit** `app-gpui: Rex-adopt flows, parity rows and budgets`.

---
