# Task X1d report: an epoch reset test that fails without the reset (G04)

Worktree `D:/bai tap/22nd-rx-x1d`, branch `rx-x1d`, base `95ced4c` (gpui-port). Commit: `9ae8a62`
(`core: epoch reset test fails without the reset (X1d)`). Test-only: no production code changed.

## What changed and why

- `crates/core/src/workspace/tests/program.rs`: new helper `program_step(r, t)` and new test
  `new_epoch_with_reused_ids_and_no_gap_forgets_old_records`. The rig was not changed.
- Why the old test missed it: in a full `tick`, `check_epoch` → `on_new_epoch` clears `infos` before
  `poll_program` runs. That leaves a step with no views, so `views` empties and a missing reset never shows.
- What the new test does: it calls `poll_program` and `update_pane_statuses` directly, so no epoch check and
  no sessions poll run in between.
  - Epoch 1: `a` reports Working, then Done, so it is a latched Done. `b` reports Working, so its `since` is 1.0.
  - Then `backend.set_epoch(Some(2))` and `core.set_epoch(Some(2))` run with `infos` kept, which stands for
    the new epoch's sessions coming back under the same ids. `a` reports Done again.
  - Expected: `a` is `Idle`, because a Done first seen in a new epoch counts as seen. `phase_counts` is
    `[0,0,0,1]`. `attention(b).since` is 5.0, the new epoch's run start, not the old one's 1.0.
- The brief's line reference `program.rs:39` is now `program.rs:112`
  (`if self.program.epoch != self.epoch { self.program = ProgramTrack { .. } }`).

## Tests

- New test with the reset in place: passes.
- Mutation proof: I changed the line to `if false && self.program.epoch != self.epoch {` and ran
  `cargo test -p twenty2nd-core --lib workspace::tests::program`. Result: 19 passed, 1 failed.
  - The failure was the new test, at `tests/program.rs:434` (`left: Done, right: Idle`): the old `views`
    entry made the new Done look like a continuation, so it stayed latched.
  - `done_first_seen_at_attach_or_new_epoch_counts_as_seen` still passed, which confirms the S8 gap.
  - I restored the line with `git checkout`. It was never committed.

## Gate (on 9ae8a62)

- `cargo fmt --all -- --check`: ok.
- `cargo clippy -p twenty2nd-core --all-targets -- -D warnings`: clean.
- `cargo test -p twenty2nd-core`: `test result: FAILED. 742 passed; 8 failed; 0 ignored; 0 measured; 0 filtered out`.
  - The same 8 fail at base `95ced4c` without my change (`741 passed; 8 failed`), so I did not cause them.
    All 8 come from the Windows environment:
    - `settings_fixture_round_trips_bytes`, `layout_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`:
      the fixtures have CRLF line endings because `core.autocrlf=true`.
    - `daemon_exe_is_sibling`: the daemon file is named with `.exe` on Windows.
    - `shell_spec_adds_shim_env`, `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
      `plan_covers_every_leaf_in_order`: Unix-only shim and path logic.
    - `lock_refuses_second_holder`: on the handoff's known-flake list. Here it failed in all three runs.
  - A rerun with `--no-fail-fast` gives the same lib result. The only other target is the doc-tests:
    `test result: ok. 0 passed; 0 failed`.

## Left over

- None for this task. It does not touch app-gpui (test-only, in core). The 7 Windows test failures that
  were already at base, other than `lock_refuses_second_holder`, are worth a KNOWN-GAPS line.
