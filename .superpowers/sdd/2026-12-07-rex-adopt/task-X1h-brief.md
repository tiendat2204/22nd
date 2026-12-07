### Task X1h: parity rows P47–P58 and README features (doc only)

**Files:** `docs/handoff/gpui-parity.md` (rows P47–P58), `README.md` (features list).

- Step 2 of `task-X1-brief.md`: add parity rows P47–P58 in the file's existing format, T (tested) or H (hand check):
  OSC 7501 states and messages, hooks (H: a live Claude permission prompt shows "Allow …?" on the tab), Error mark,
  progress pie, Dock badge, notification click (H, bundled), matrix, sounds (H), Undo Close, rebuild after
  `pkill 22nd-daemon` (H) and after reboot (H), palette, prompt jumps (H in zsh), back / forward, Activity, title tools.
  Group so the row count lands on P47–P58 (12 rows), merging related items into one row where the file does that.
- For every T row, name the test(s) that cover it, found in the code (`crates/app-gpui/tests/*.rs`, core, term). If a
  test is planned in X1g but not yet merged (the six flow tests in task-X1-brief.md Step 1), name it and mark
  "(X1g, run on the Mac)". Never name a test that does not exist or is not planned.
- README: add the Rex-adopt features to the features list, short, in the README's existing style. Only shipped behaviour.
- KNOWN-GAPS lives in `docs/handoff/KNOWN-GAPS.md` (X1e): do not write gaps here.
- Plain, short sentences. No code changes. Gate: `git diff --check`.
- Commit: `docs: gpui parity rows P47-P58 and README features (X1h)`.
