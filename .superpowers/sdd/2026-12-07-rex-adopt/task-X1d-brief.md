### Task X1d: epoch-reset test that fails without the reset (G04, S–M)

**Files:** `crates/core/src/workspace/tests/program.rs` (and the test rig only if it needs a small helper:
`crates/core/src/workspace/tests/rig.rs`).

- Gap (S8 review, progress.md:69): the epoch-reset test (tests/program.rs:364) still passes with the reset at
  core/src/workspace/program.rs:39 turned off, because the rig's gap tick hides it.
- Want: a test that fails when the reset is removed. For example, session ids come back in the new epoch with no gap tick
  between, and the old epoch's program records must not show on the new sessions.
- Prove it: temporarily turn the reset off, see the test fail, restore. Say so in the report.
- Do not change production code. Do not touch models.rs, status.rs or undo_close.rs (X1c works there).
- Gate: fmt; clippy and test for `-p twenty2nd-core`.
- Commit: `core: epoch reset test fails without the reset (X1d)`.
