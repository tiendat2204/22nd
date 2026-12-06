# Task 2 report: Ghostty and iTerm theme parsers

Status: DONE. Branch ui-p4-t2 (worktree 22nd-p4-t2). Files: crates/ui/src/theme_import.rs, crates/ui/src/lib.rs, crates/ui/tests/theme_import.rs.

## TDD
RED: with an empty theme_import module, `cargo test -p twenty2nd-ui --test theme_import` failed to compile (E0425/E0422: cannot find MAX_BYTES, ImportedColors, parse_ghostty, parse ...).
GREEN: after implementing, 13 passed (the brief's tests plus missing-component, malformed-input-never-panics, error Display).

## Verification
- clippy x3 (workspace all-targets, workspace, windows-msvc all-targets) clean; fmt clean.
- cargo test --workspace: 1378 passed, 8 ignored. TWENTY2ND_SCHEME=light cargo test -p twenty2nd: 616 passed. No flaky reruns needed.

## Notes
- Hand-written bounded tokenizer (depth cap 8, no recursion on unbounded input beyond that; deep nesting is skipped iteratively). Non-finite or `<string>` components skip the entry. No new crates, no file writes.
- `to_ghostty` replaces newlines in the name with spaces so the first-line name cannot inject keys.
- A U+FEFF BOM is also stripped at line start in parse_ghostty (parse() strips it first).
- Self-review: color order of itermcolors entries (first matching key wins, not last).
