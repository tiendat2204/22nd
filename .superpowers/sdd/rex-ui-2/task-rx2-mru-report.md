# Task rx2-mru: close fallback uses a most-recently-used tab list (G18 fix)

**Bug:** the last-tab / lost-selection fallback (`rex_tabs::jump_back`) used `FocusHistory::back`, which
ignores forward history and skips a tab whose exact recorded pane went.

**Fix (core only, behind `Features::rex_tabs`):**
- `focus_history.rs`: `TabMru` / `TabVisit` (cap `MRU_CAP` = 64) in `FocusTrack::tabs`. Tabs have no id, so
  an entry is the worktree + the tab's pane ids; `refresh` follows each entry to the tab holding any of its
  panes (closed tabs pruned, merged tabs deduped), `visit` moves the focused tab to the front. Recorded in
  `track_focus` (every tick) and `land_on` (Navigate Back/Forward, fallback); skipped while the epoch is pending.
- `rex_tabs.rs`: `jump_back` picks the newest MRU entry still open (worktree filter as before) and lands on that
  tab's focused pane. Deleted-worktree and rebuild fallbacks go through the same path (`fall_back`).
- Back/forward cursor behaviour unchanged; egui (no `rex_tabs`, no `tick`) unchanged.

**Tests:** `tests/rex_tabs.rs`: A→B→C, back, close B lands on C; split tab whose recorded pane went lands on B's
surviving pane; ⇧⌘T after the MRU fallback restores; without `rex_tabs` unchanged (the first three failed before
the fix). Unit tests for `TabMru` in `focus_history.rs`. No old tests changed.

**Files:** crates/core/src/workspace/{focus_history.rs, rex_tabs.rs, tests/rex_tabs.rs}. Spec row: G18.
