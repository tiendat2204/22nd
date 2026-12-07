### Task X1g: app-gpui flow tests and G15 (macOS, written on Windows) (M)

**Files:** `crates/app-gpui/tests/flows.rs`; for G15 the Dock badge code in `crates/app-gpui/src` (find it: G2 report)
and its test file.

Read `../mac-from-windows.md` first: nothing gpui runs here; cross-clippy is the only check.

- Step 1 of `task-X1-brief.md`: add the six flow tests `blocked_report_reaches_tab_badge_and_notification`,
  `undo_close_round_trip_keeps_session`, `rebuild_after_epoch_change_keeps_splits`,
  `palette_toggle_setting_then_activity_then_back`, `no_keys_reach_ptys_from_new_chords`, `idle_renders_stay_flat`
  (details in that brief). Model them on the existing tests in `flows.rs` and the helpers they use (FakeBackend etc.):
  reuse helpers, do not invent APIs. Where a test would need a helper that does not exist, add the smallest one in the
  test support code and say so.
- G15 (progress.md:93, G2 review): the Dock badge can be shown before its sink is attached, and there is no test for the
  Error/Done rows. Read `task-G2-report.md` and the review note. Fix the ordering so nothing is shown before the sink is
  attached (or the first value is replayed once it is), and add the missing Error/Done row test.
- SharedCore rule: core only through `with`/`with_mut`, never `view.update`/`entity.read` inside them.
- Check: app-gpui cross-clippy (see mac-from-windows.md) must be clean; host `cargo fmt --all -- --check` clean (run fmt
  inside crates/app-gpui too: `cargo fmt -- --check`).
- Report "Run on the Mac": the GPUI gate (fmt, clippy `--all-targets -D warnings`, `cargo test` in crates/app-gpui) and
  each new test by name.
- Commit: `app-gpui: Rex-adopt flow tests; Dock badge waits for its sink (X1g)`.
