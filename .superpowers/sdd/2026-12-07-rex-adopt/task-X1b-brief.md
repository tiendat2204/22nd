### Task X1b: bare OSC 9;4;4 keeps the previous percentage (G02, S)

**Files:** `crates/term/src/osc.rs` only.

- Gap (S2, progress.md:11): a bare `OSC 9;4;4` (paused, no percentage) becomes `Paused(0)` (osc.rs:238). ConEmu and
  Ghostty keep the previous value.
- Want: the scanner remembers the last 9;4 percentage it emitted. A bare `9;4;4` gives `Paused(last)`, or `Paused(0)`
  when nothing came before. `9;4;0` (remove) and RIS clear what it remembers. `9;4;4;N` with an explicit N is unchanged.
- Scanner-only. Do NOT change the progress type in program.rs:89-99: proto re-exports it onto the wire
  (proto/src/msg.rs:41), and X1a works in program.rs.
- Tests: flip `osc9_4_pause_without_pr_is_paused_0` (osc.rs:917-929) to the new behaviour, and add tests that `9;4;0` and
  RIS clear the remembered value, and that a value split across chunks still works.
- Gate: fmt, clippy and test for `-p twenty2nd-term`.
- Commit: `term: bare OSC 9;4;4 keeps the last percentage (X1b)`.
