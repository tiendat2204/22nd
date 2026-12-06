### Task 10: Phase-3 check

- [ ] **Step 1:** all Global-Constraints commands clean.
- [ ] **Step 2:** `scripts/measure-rss.sh --idle 10` — ≤ 150 MB and idle CPU within 0.5 pp of phase 2 (RSS 120.0 MB, idle CPU 0.40 % app / 0.10 % daemon); `TWENTY2ND_OPEN_SETTINGS=1 scripts/measure-rss.sh --no-build --idle 10` — app RSS ≤ phase-3 closed + 10 MB, idle CPU not continuous; one run with cursor blink on and one with improve contrast on a busy terminal (a loop printing every 50 ms), compared with phase 2's busy numbers.
- [ ] **Step 3:** screenshots, Dark and Light (`TWENTY2ND_SCHEME`), Settings open (`TWENTY2ND_OPEN_SETTINGS=1`) on each page (Accounts, General, Interface, Terminal, Shortcuts, Notifications) next to mockup v5's Settings views; plus the main window with tab bar Left and Below, Compact panes, Hidden header, Large UI text. List differences for the owner.
- [ ] **Step 4:** a `settings.json` written by this build is read back unchanged after a relaunch; a hand-broken one shows defaults and leaves `settings.json.bad`.
- [ ] **Step 5:** commit fixes only; push only on the owner's go-ahead.

## Parallel batches (for the controller)

- **Batch A** (independent, separate worktrees): Task 1 (spike) and Task 2 (settings model). Shared files: `main.rs` (one `mod` line each; Task 2 also changes `start_view`), `workspace_view.rs` (Task 1: a field + one call at the end of `ui`; Task 2: settings field, prefs at the top of `ui`, Harness). Merge 2 → 1.
- **Batch B** (after A): Task 3 (window chrome; needs 1 + 2) in parallel with Tasks 4, 5, 6 (need only Task 2's `Prefs`). Conflict risk: `workspace_view.rs` is edited by all four in different regions (3: `run`/`popover_ui`/accounts-screen return; 4: `panes`/`pane_header`; 5: `groups_ui`/`group_bar`/`tab_drop`; 6: one `set_look` line inside `panes` next to Task 4's `set_pane` line — expect a hunk conflict, keep both calls); `terminal_view.rs` by 4 (`set_pane` padding) and 6 (font, contrast, cursor) — take 4 first. Task 3 alone owns `shortcuts.rs` (both new font commands live there). Merge 3 → 4 → 6 → 5.
- **Batch C** (after Task 3 is merged): Tasks 7, 8, 9 in parallel; each owns its page file(s). Conflict risk: `workspace_view.rs` for 7 (gear badge, status model, login focus) and 8 (`new` signature, Harness) — different regions. Merge 9 → 8 → 7.
- Then Task 10.
