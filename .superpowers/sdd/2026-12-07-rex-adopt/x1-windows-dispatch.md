# X1 on Windows: dispatch rules (2026-12-07)

The owner approved splitting X1's Windows-buildable part into five parallel tasks, X1a–X1e. Each task has a worktree,
a branch, an implementer, a read-only reviewer, at most 5 fix rounds, then a `git merge --no-ff` into `gpui-port`.
The rest of X1 (app-gpui flow tests, parity rows needing gpui, RSS budgets, screenshots, G15) waits for the Mac.

Read first: `dispatch-rules.md` (this folder), `docs/handoff/2026-12-07-session-handoff.md` ("Rules followed"), your
task brief, and `x1-gaps-triage.md`.

## Windows specifics (they override the macOS paths in dispatch-rules.md)

- Shell: Git Bash. Put cargo on PATH with `export PATH="/c/Users/Admin/.cargo/bin:$PATH"`. Toolchain: stable MSVC
  (from `rust-toolchain.toml`).
- Build in your own worktree with its own target dir: `export CARGO_TARGET_DIR="D:/bai tap/22nd-targets/<task>"` and
  `CARGO_INCREMENTAL=0`. No release builds. Build only the crates you need (`-p`).
- `crates/app-gpui` and the `ghostty` feature do not build on Windows. If your change could affect app-gpui, grep it,
  keep it compiling by reading, and write "needs macOS gate" in your report.
- Daemon and the accounts hooks/shim/zsh modules are Unix-only and are not tested here.

## Rules (binding, short form)

- egui (`Features::NONE`) behaviour stays the same; egui gets compile-only changes.
- Never write to `~/.claude`, `~/.codex` or `~/.claude.json`. Never log, print or store credentials or tokens.
  Tests use a temp `TWENTY2ND_HOME`/`HOME` and no network.
- No GPL (Zed) code. Rex is a black box only. Protocol stays 7 (append-only); `HANDOFF_VERSION` stays 3.
- New Command/setting/field/message/variant on a shared append point: STOP and report, unless your brief allows it.
- TDD: write the failing test first, see it fail, then fix. Keep the change as small as it can be.
- Commit on your branch only (never on gpui-port, never push). Message style as in git log, ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Gate for your task (run before you report)

- `cargo fmt --all -- --check`
- `cargo clippy -p <your crates> --all-targets -- -D warnings`
- `cargo test -p <your crates>`. Known flakes (see handoff) pass when rerun on their own; say if one flaked.

## Report

Write `.superpowers/sdd/2026-12-07-rex-adopt/task-<ID>-report.md` in the MAIN checkout (`D:/bai tap/22nd`), not in the
worktree. Cover: branch, base, commits; what changed and why; tests (name, failed before / passes after); gate output
(the `test result:` lines); anything left over ("needs macOS gate", KNOWN-GAPS). Keep it short.
