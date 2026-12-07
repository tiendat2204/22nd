# Whole-branch review: gpui-port vs main (2026-12-07, Windows)

The owner approved merging `gpui-port` into `main` after this review. The diff is `git diff main...gpui-port` (merge
base 9e50beb, 218 commits). Every task was already reviewed on its own when it merged. This review looks for what
per-task reviews miss: **bugs at the seams between tasks**, regressions against `main`, broken binding rules, dead or
duplicated code left by merges, and anything that would make `main` worse than it is today.

You are READ-ONLY. Do not edit, commit, or build into shared target dirs other than your own. You may run
`git diff`, `git log`, `git show`, grep, and read files. You may run cargo in the main checkout
(`D:/bai tap/22nd`, branch gpui-port) with `CARGO_TARGET_DIR="D:/bai tap/22nd-targets/review-<your area>"` and
`CARGO_INCREMENTAL=0` if a test run settles a question (Git Bash: `export PATH="/c/Users/Admin/.cargo/bin:$PATH"`).
macOS-only code (app-gpui, `--features ghostty`) cannot run here; read it. See `.superpowers/sdd/mac-from-windows.md`.

## Binding rules to check against

- egui (`Features::NONE`) behaviour unchanged vs main.
- SharedCore (gpui): core only via `with`/`with_mut`; never `view.update`/`entity.read` inside them.
- Protocol (`PROTOCOL_VERSION`) stays 7, append-only (new variants last, nothing renamed or reordered).
  `HANDOFF_VERSION` is 4 now, with v3 accepted and served (GE8).
- Never write to `~/.claude`, `~/.codex`, `~/.claude.json`; never log/print/store tokens; tests use temp
  `TWENTY2ND_HOME`/`HOME` and no network.
- No GPL (Zed) code copied. Ghostty MIT notice kept.

## Known and accepted (do not re-report)

`docs/handoff/KNOWN-GAPS.md` (G01–G30), `crates/app-gpui/KNOWN-GAPS.md`, the 12 Windows-only test failures (G30),
the GE10 kitty keyboard report drop, the deliberate DECRQSS Mac failure, GE11 not yet merged (default engine is still
alacritty on gpui-port).

## Report

Write `.superpowers/sdd/branch-review/review-<area>.md`. Findings only, most severe first. Each: severity
(Critical = data loss / crash / security / broken rule; Important = wrong behaviour a user would hit; Minor), file:line,
what is wrong, a concrete failure scenario, and a suggested fix in one or two lines. Verify each finding by reading the
code paths involved; drop anything you cannot back with a scenario. End with a verdict: "Ready to merge" or
"Needs fixes" (only Critical/Important block). Keep it short. Reply to the controller with the verdict and the
Critical/Important list.
