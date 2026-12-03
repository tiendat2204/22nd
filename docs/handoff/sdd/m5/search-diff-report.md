# M5 search + diff (branch m5-search, worktree 22nd-m5-search)

## A) twenty2nd-term: crates/term/src/search.rs
- `Session::search(&self, query: &str, opts: SearchOpts) -> Vec<Match>`
- `SearchOpts { case_sensitive: bool, regex: bool }` (regex reserved, literal for now; Default derive)
- `Match { line: i32, col_start: u16, col_end: u16, end_line: i32 }`; lines absolute (0 = first live row, history negative), col_end exclusive on end_line (differs from line for matches across a soft wrap; end_line added beyond the spec).
- `Session::scroll_to(&self, line: i32)`: no-op if visible, else centres the line, clamped to history.
- Soft-wrapped rows (WRAPLINE) joined; trailing blanks trimmed; wide-char spacers skipped (wide char = 2 cols); combining marks searched with their cell; case folding per char (single-char lowercase). Cap 1000 (MAX_MATCHES), non-overlapping, in order. 5000-line history searched well under 500 ms (asserted).
- Limitation: no Unicode normalisation (NFC query vs NFD cell content won't match).
- Re-exported: `twenty2nd_term::{Match, SearchOpts}`.

## B) twenty2nd-git: crates/git/src/diff.rs (`pub mod diff`)
- `changed_files(wt) -> Result<Vec<ChangedFile>, WorkspaceError>`; sorted by path. Uses status --porcelain=v2 -z --untracked-files=all + diff --numstat -z -M HEAD (no HEAD: cached + worktree). Untracked line counts read from disk.
- `ChangedFile { path, status: FileStatus, insertions, deletions, binary }`; `FileStatus::{Added, Modified, Deleted, Renamed{from}, Untracked}`.
- `file_diff(wt, path, staged) -> Result<FileDiff, WorkspaceError>`; `FileDiff { hunks, binary, truncated }`, `Hunk { old_start, new_start, lines }`, `Line { kind: LineKind::{Context,Add,Del}, text }`. Untracked files diff via --no-index. `--literal-pathspecs` so `[*]` in names are safe.
- Caps: MAX_DIFF_BYTES = 2 MiB (reads stop and git is killed), MAX_DIFF_LINES = 20_000 -> truncated.
- All types derive Serialize/Deserialize. Uses cmd::git (not modified).

## Verification
TDD red then green; fmt clean; clippy -D warnings clean; term+git tests 124 pass.

## Fix round 1
1. Search scans newest-first in 256-row chunks; cells are copied under the lock, folding/matching runs unlocked; logical lines are never split (test with chunk sizes 1..9).
2. NFD via `unicode-normalization` (already in Cargo.lock): query and each cell (base + marks) decomposed with canonical ordering; matches starting on a combining mark are rejected. Tests: NFC<->NFD, mark order, case.
3. Cap keeps the 1000 matches nearest the live screen, returned top-to-bottom. `Match` docs say lines are relative to the live screen and stale after output.
4. `regex` crate is not in Cargo.lock (only regex-automata), so the `regex` flag was removed: `SearchOpts { case_sensitive }`.
5. `untracked_stat`: symlink_metadata, regular files only, 2000 files / 64 MiB budget. Tests: symlink to outside file, FIFO.
6. `--no-textconv` on every diff/numstat call.
7. `capped`: 10 s timeout kills git; stderr captured (4 KiB) into the error. cmd.rs untouched.
8. `\r` kept (split on `\n`); unborn HEAD diffed against the empty tree (no double count); staged rename uses -M with the old path in the pathspec; non-UTF-8 paths documented as a limitation.
