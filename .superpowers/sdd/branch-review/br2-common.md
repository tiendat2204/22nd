# BR2 (branch-review minors G31–G37): common rules

Base: branch `rx-br1` tip a1aa5c6 (BR1 under review; it will merge into gpui-port before you). Your worktree and
branch are given in your prompt. Commit only on your branch, never push, never touch gpui-port.

Read: `docs/handoff/KNOWN-GAPS.md` (in your worktree) entries G31–G37 for your items, the branch-review reports in
`D:/bai tap/22nd/.superpowers/sdd/branch-review/`, the rules `D:/bai tap/22nd/.superpowers/sdd/2026-12-07-rex-adopt/x1-windows-dispatch.md`
and `D:/bai tap/22nd/.superpowers/sdd/mac-from-windows.md` (binding).

- Do NOT edit `docs/handoff/KNOWN-GAPS.md`: the controller moves fixed entries. Say in the report which G-ids you fixed.
- TDD: failing test first where it can run here (core, term on alacritty); macOS-only code (app-gpui) is written +
  cross-clippy'd, tests written, listed under "Run on the Mac".
- egui (`Features::NONE`) behaviour unchanged; SharedCore rule (gpui): core only via `with`/`with_mut`, never
  `view.update`/`entity.read` inside them. No new Command/setting/protocol variant.
- Smallest change. Commit style per `git log`, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Env: Git Bash `export PATH="/c/Users/Admin/.cargo/bin:$PATH"`, `CARGO_INCREMENTAL=0`, host target dir
  `D:/bai tap/22nd-targets/<task>`; cross dirs as in mac-from-windows.md (shared; lock waits are fine).
- Gate: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p <crates>`
  (G30 Windows failures are known), plus the cross-clippy for what you touched.
- Report: `D:/bai tap/22nd/.superpowers/sdd/branch-review/task-<ID>-report.md` — commits, fixes + red/green tests,
  gate lines, Run on the Mac. Reply with a short summary.
