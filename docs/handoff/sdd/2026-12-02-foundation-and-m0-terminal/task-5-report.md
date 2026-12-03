# Task 5 report
Changed: crates/app/src/main.rs (cwd=$HOME, exit_message + DIM overlay, unit test), crates/app/src/terminal_view.rs (exited() accessor), README.md status, docs/m0-report.md.
Login shell was already used by Task 4; cwd and exit message were missing.
fmt, clippy -D warnings, workspace tests all pass.
RSS 80.6 MB (3 s), 78.2 MB (10 s); CPU 0.8% / 0.4%; stderr empty; zsh child gone after kill.
Screenshot: .superpowers/sdd/2026-12-02-foundation-and-m0-terminal/m0-window.png (worked; coloured prompt in ~, not in repo docs).
Verdict: PENDING OWNER CHECK (items 2,3,4,7,8 and visual 5,6,9).
Concerns: ~80 MB for one bare window is over half the 150 MB budget; not pushed per R10.

## Fix round 1
F1: docs/m0-report.md verdict now requires owner confirmation of items 2, 3, 6 (glance at 1); item 6 is PENDING OWNER with `flood_does_not_block` as supporting evidence only; item 6 has its own how-to line (5/6/9 split).
F2: added `shell_cwd(Option<OsString>) -> PathBuf` in main.rs; falls back to "/" when HOME unset or empty. Test: `tests::shell_cwd_uses_home_or_root` (Some path, None, empty).
Commands: `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings` (clean); `cargo test --workspace` (14 + 11 + 15 passed, 0 failed).
