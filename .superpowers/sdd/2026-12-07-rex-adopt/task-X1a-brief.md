### Task X1a: no stale child Error after a prompt (G03, S)

**Files:** `crates/term/src/program.rs` only.

- Gap (S8 review, progress.md:69): `on_prompt` drops the live root record but keeps the child Error records
  (program.rs:173-176). With no root, `view()` (around program.rs:242) shows the old child Error until the root reports
  again. The test at program.rs:1175-1178 hides this by applying an Idle root straight away.
- Want: after a prompt, a child Error that is not newer than the root that was dropped no longer shows. A child Error
  that arrives after the prompt still shows. Pick the smallest rule that does that (drop such records in `on_prompt`, or
  ignore them in `view()`'s no-root branch) and say why in the report.
- Tests: new `prompt_clears_stale_child_error` (Working root, older child Error, prompt, `view()` shows no Error) and a
  test that a child Error after the prompt still shows. The existing test at 1175 must still pass.
- Gate: fmt, clippy and test for `-p twenty2nd-term`. Must not touch osc.rs (X1b works there).
- Commit: `term: a prompt clears a stale child Error (X1a)`.
