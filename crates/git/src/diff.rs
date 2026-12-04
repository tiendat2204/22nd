//! Changed files and a read-only per-file diff of a worktree.
//!
//! Known limitation: git output is decoded as UTF-8 (lossy), so paths that are not valid UTF-8
//! cannot be round-tripped.

use std::path::Path;

use serde::{Deserialize, Serialize};
use twenty2nd_client::workspace::WorkspaceError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed { from: String },
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub status: FileStatus,
    pub insertions: u32,
    pub deletions: u32,
    pub binary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub hunks: Vec<Hunk>,
    pub binary: bool,
    pub truncated: bool,
}

pub const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DIFF_LINES: usize = 20_000;

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use crate::cmd;

/// (insertions, deletions, binary) per path.
type Numstat = HashMap<String, (u32, u32, bool)>;

fn parse_numstat(out: &str, into: &mut Numstat) {
    let mut recs = out.split('\0');
    while let Some(rec) = recs.next() {
        let mut f = rec.splitn(3, '\t');
        let (Some(i), Some(d), Some(path)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        // Renames/copies: empty path, then the old and new path as separate records.
        let path = if path.is_empty() {
            let _old = recs.next();
            recs.next().unwrap_or("")
        } else {
            path
        };
        let binary = i == "-" || d == "-";
        let e = into.entry(path.to_owned()).or_default();
        e.0 += i.parse::<u32>().unwrap_or(0);
        e.1 += d.parse::<u32>().unwrap_or(0);
        e.2 |= binary;
    }
}

/// Untracked files read per `changed_files` call, and bytes read in total.
const MAX_UNTRACKED_FILES: usize = 2000;
const MAX_UNTRACKED_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
struct Budget {
    files: usize,
    bytes: u64,
}

/// Line count of an untracked regular file. Symlinks (not followed), FIFOs, sockets and devices
/// are never opened; past the budget a file is listed with zero counts.
fn untracked_stat(wt: &Path, rel: &str, budget: &mut Budget) -> (u32, u32, bool) {
    let path = wt.join(rel);
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return (0, 0, false);
    };
    if !meta.file_type().is_file()
        || budget.files >= MAX_UNTRACKED_FILES
        || budget.bytes >= MAX_UNTRACKED_BYTES
    {
        return (0, 0, false);
    }
    budget.files += 1;
    let Ok(f) = std::fs::File::open(&path) else {
        return (0, 0, false);
    };
    let limit = (MAX_DIFF_BYTES as u64 * 4).min(MAX_UNTRACKED_BYTES - budget.bytes);
    let mut buf = Vec::new();
    if f.take(limit).read_to_end(&mut buf).is_err() {
        return (0, 0, false);
    }
    budget.bytes += buf.len() as u64;
    if buf.iter().take(8000).any(|&b| b == 0) {
        return (0, 0, true);
    }
    let mut n = buf.iter().filter(|&&b| b == b'\n').count();
    if buf.last().is_some_and(|&b| b != b'\n') {
        n += 1;
    }
    (n as u32, 0, false)
}

/// Files that differ from `HEAD` (staged or not) plus untracked files, sorted by path.
pub fn changed_files(wt: &Path) -> Result<Vec<ChangedFile>, WorkspaceError> {
    let status = cmd::run(
        wt,
        &["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    )?;
    let mut stats = Numstat::new();
    // On an unborn HEAD, diff against the empty tree (once, so nothing is counted twice).
    let base = if cmd::run(wt, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        "HEAD".to_owned()
    } else {
        cmd::run(wt, &["hash-object", "-t", "tree", "/dev/null"])?
            .trim()
            .to_owned()
    };
    parse_numstat(
        &cmd::run(
            wt,
            &[
                "diff",
                "--numstat",
                "-z",
                "-M",
                "--no-ext-diff",
                "--no-textconv",
                &base,
            ],
        )?,
        &mut stats,
    );

    let mut files = Vec::new();
    let mut budget = Budget::default();
    let mut recs = status.split('\0');
    while let Some(rec) = recs.next() {
        let status = if let Some(path) = rec.strip_prefix("? ") {
            let (ins, del, binary) = untracked_stat(wt, path, &mut budget);
            files.push(ChangedFile {
                path: path.to_owned(),
                status: FileStatus::Untracked,
                insertions: ins,
                deletions: del,
                binary,
            });
            continue;
        } else if rec.starts_with("1 ") {
            let mut f = rec.splitn(9, ' ');
            let xy = f.nth(1).unwrap_or("..");
            (xy.to_owned(), f.nth(6).unwrap_or("").to_owned(), None)
        } else if rec.starts_with("2 ") {
            let mut f = rec.splitn(10, ' ');
            let xy = f.nth(1).unwrap_or("..");
            let path = f.nth(7).unwrap_or("").to_owned();
            (
                xy.to_owned(),
                path,
                Some(recs.next().unwrap_or("").to_owned()),
            )
        } else if rec.starts_with("u ") {
            let mut f = rec.splitn(11, ' ');
            f.next();
            ("UU".to_owned(), f.nth(9).unwrap_or("").to_owned(), None)
        } else {
            continue;
        };
        let (xy, path, from) = status;
        let kind = if let Some(from) = from {
            if xy.contains('C') && !xy.contains('R') {
                FileStatus::Added
            } else {
                FileStatus::Renamed { from }
            }
        } else if xy.contains('D') {
            FileStatus::Deleted
        } else if xy.contains('A') {
            FileStatus::Added
        } else {
            FileStatus::Modified
        };
        let (insertions, deletions, binary) = stats.get(&path).copied().unwrap_or_default();
        files.push(ChangedFile {
            path,
            status: kind,
            insertions,
            deletions,
            binary,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn parse_start(range: &str) -> u32 {
    range
        .trim_start_matches(['-', '+'])
        .split(',')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Parse unified diff text. Stops (truncated) after `MAX_DIFF_LINES` hunk lines.
fn parse_unified(text: &str, mut truncated: bool) -> FileDiff {
    let mut d = FileDiff::default();
    let mut total = 0usize;
    // Split on '\\n' only: a '\\r' belongs to the line's text.
    for line in text.split('\n') {
        if let Some(rest) = line.strip_prefix("@@ ") {
            let mut it = rest.split_whitespace();
            d.hunks.push(Hunk {
                old_start: parse_start(it.next().unwrap_or("")),
                new_start: parse_start(it.next().unwrap_or("")),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(h) = d.hunks.last_mut() else {
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                d.binary = true;
            }
            continue;
        };
        let (kind, text) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Add, &line[1..]),
            Some(b'-') => (LineKind::Del, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            _ => continue, // "\ No newline at end of file"
        };
        if total >= MAX_DIFF_LINES {
            truncated = true;
            break;
        }
        total += 1;
        h.lines.push(Line {
            kind,
            text: text.to_owned(),
        });
    }
    d.truncated = truncated;
    d
}

const GIT_TIMEOUT: Duration = Duration::from_secs(10);

/// Run git, reading at most `MAX_DIFF_BYTES`; `(output, truncated)`. Killed after
/// `GIT_TIMEOUT`. Exit status 1 is accepted (`diff --no-index` reports differences that way).
fn capped(wt: &Path, args: &[&str]) -> Result<(String, bool), WorkspaceError> {
    capped_within(wt, args, GIT_TIMEOUT)
}

/// [`capped`] with an explicit bound; the process group, kill and reader handling are
/// [`cmd::run_capture`]'s.
fn capped_within(
    wt: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<(String, bool), WorkspaceError> {
    let describe = || cmd::redact(&format!("git {}", args.join(" ")));
    let c = match cmd::run_capture(wt, args, timeout, MAX_DIFF_BYTES) {
        Ok(c) => c,
        Err(WorkspaceError::TimedOut { .. }) => {
            return Err(WorkspaceError::Git {
                command: describe(),
                stderr: "timed out".into(),
            })
        }
        Err(e) => return Err(e),
    };
    let mut buf = c.stdout;
    if c.truncated {
        // Drop the partial last line.
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            buf.truncate(i + 1);
        }
    } else if !matches!(c.status.code(), Some(0 | 1)) {
        return Err(WorkspaceError::Git {
            command: describe(),
            stderr: cmd::redact(&String::from_utf8_lossy(
                &c.stderr[..c.stderr.len().min(4096)],
            )),
        });
    }
    Ok((String::from_utf8_lossy(&buf).into_owned(), c.truncated))
}

/// Read-only diff of one file: `staged` compares index to `HEAD`, otherwise working tree to
/// index (untracked files diff against nothing, so all lines are additions).
pub fn file_diff(wt: &Path, path: &str, staged: bool) -> Result<FileDiff, WorkspaceError> {
    let base = [
        "--literal-pathspecs",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "-U3",
    ];
    let mut args: Vec<&str> = base.to_vec();
    // An unmerged path only has a combined (`diff --cc`) diff, which the hunk parser can't
    // read: show the working file (with its conflict markers) against HEAD instead.
    let unmerged = !cmd::run(wt, &["--literal-pathspecs", "ls-files", "-u", "--", path])?
        .trim()
        .is_empty();
    if unmerged {
        if staged {
            // The HEAD comparison below is the whole picture; don't show it twice.
            return Ok(FileDiff::default());
        }
        args.push("HEAD");
    } else if staged {
        args.push("--cached");
    }
    // A staged rename is only recognised when the old path is in the pathspec too.
    let from = if staged {
        changed_files(wt)?.into_iter().find_map(|f| match f.status {
            FileStatus::Renamed { from } if f.path == path => Some(from),
            _ => None,
        })
    } else {
        None
    };
    args.push("--");
    args.push(path);
    if let Some(from) = from.as_deref() {
        args.push(from);
    }
    let (text, truncated) = capped(wt, &args)?;
    if text.is_empty() && !staged {
        let others = cmd::run(
            wt,
            &[
                "--literal-pathspecs",
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                path,
            ],
        )?;
        if !others.is_empty() {
            let args = [
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "-U3",
                "--no-index",
                "--",
                "/dev/null",
                path,
            ];
            let (text, truncated) = capped(wt, &args)?;
            return Ok(parse_unified(&text, truncated));
        }
    }
    Ok(parse_unified(&text, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    use crate::cmd::isolate;
    use std::time::Instant;

    fn git(d: &Path, args: &[&str]) {
        let mut c = Command::new("git");
        isolate(&mut c);
        let st = c
            .current_dir(d)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?}");
    }

    /// macOS keeps `/tmp` (short paths); Windows has no `/tmp`, so its temp dir.
    fn tmp_root() -> std::path::PathBuf {
        if cfg!(windows) {
            std::env::temp_dir()
        } else {
            std::path::PathBuf::from("/tmp")
        }
    }

    fn repo() -> tempfile::TempDir {
        let d = tempfile::Builder::new()
            .prefix("22nd-diff-")
            .tempdir_in(tmp_root())
            .expect("tmp");
        git(d.path(), &["init", "-q", "-b", "main"]);
        d
    }

    fn put(d: &Path, rel: &str, s: &str) {
        let p = d.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    fn find<'a>(v: &'a [ChangedFile], p: &str) -> &'a ChangedFile {
        v.iter()
            .find(|f| f.path == p)
            .unwrap_or_else(|| panic!("{p} missing in {v:?}"))
    }

    /// Final review M3: neither this helper nor the library's own git calls read the owner's
    /// global or system config while testing.
    #[test]
    fn tests_never_read_the_owners_git_config() {
        let d = repo();
        for c in [
            {
                let mut c = Command::new("git");
                isolate(&mut c);
                c
            },
            cmd::git(d.path(), &[]),
        ] {
            let mut c = c;
            let out = c
                .current_dir(d.path())
                .args(["config", "--list", "--show-scope"])
                .output()
                .unwrap();
            assert!(out.status.success());
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                assert!(
                    line.starts_with("local\t"),
                    "config outside the repo: {line}"
                );
            }
        }
    }

    /// Final review S16: a git that hangs is killed with its whole process group (hooks,
    /// aliases, filters it started), and a grandchild holding stdout after git finished does
    /// not turn a good result into "timed out".
    #[cfg(unix)]
    #[test]
    fn capped_kills_the_group_and_survives_held_pipes() {
        let d = repo();
        let w = d.path();
        let marker = w.join("still-running");
        let alias = format!("alias.hang=!sleep 3; touch {}", marker.display());
        let start = Instant::now();
        let r = capped_within(w, &["-c", &alias, "hang"], Duration::from_millis(300));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        match r {
            Err(WorkspaceError::Git { stderr, .. }) => assert_eq!(stderr, "timed out"),
            other => panic!("expected a timeout, got {other:?}"),
        }

        let alias = "alias.bg=!(sleep 4) & echo hi";
        let start = Instant::now();
        let (text, truncated) =
            capped_within(w, &["-c", alias, "bg"], Duration::from_secs(1)).unwrap();
        assert_eq!((text.trim(), truncated), ("hi", false));
        assert!(
            start.elapsed() < Duration::from_millis(3500),
            "{:?}",
            start.elapsed()
        );

        std::thread::sleep(Duration::from_millis(3000));
        assert!(!marker.exists(), "the hung git's children were not killed");
    }

    /// Output over the cap is cut at a line end and reported truncated; git is stopped.
    #[test]
    fn capped_truncates_large_output() {
        let d = repo();
        let alias = "alias.big=!yes 0123456789abcdef";
        let start = Instant::now();
        let (text, truncated) =
            capped_within(d.path(), &["-c", alias, "big"], Duration::from_secs(5)).unwrap();
        assert!(truncated);
        assert!(text.len() <= MAX_DIFF_BYTES && text.len() > MAX_DIFF_BYTES - 100);
        assert!(text.ends_with('\n'));
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn conflicted_file_shows_its_markers() {
        let d = repo();
        let w = d.path();
        put(w, "a.txt", "base\n");
        git(w, &["add", "."]);
        git(w, &["commit", "-qm", "base"]);
        git(w, &["checkout", "-qb", "other"]);
        put(w, "a.txt", "theirs\n");
        git(w, &["commit", "-qam", "theirs"]);
        git(w, &["checkout", "-q", "main"]);
        put(w, "a.txt", "ours\n");
        git(w, &["commit", "-qam", "ours"]);
        let mut c = Command::new("git");
        isolate(&mut c);
        let st = c
            .current_dir(w)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "merge",
                "-q",
                "other",
            ])
            .status()
            .unwrap();
        assert!(!st.success(), "merge must conflict");
        let diff = file_diff(w, "a.txt", false).unwrap();
        let text: Vec<&str> = diff
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter().map(|l| l.text.as_str()))
            .collect();
        assert!(text.iter().any(|t| t.starts_with("<<<<<<<")), "{text:?}");
        assert!(
            file_diff(w, "a.txt", true).unwrap().hunks.is_empty(),
            "the conflict is shown once, not again as staged"
        );
    }

    #[test]
    fn changed_files_all_statuses() {
        let d = repo();
        let p = d.path();
        put(p, "mod.txt", "a\nb\nc\n");
        put(p, "del.txt", "x\ny\n");
        put(p, "old name.txt", "one\ntwo\nthree\nfour\nfive\n");
        put(p, "bin.dat", "x");
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);

        put(p, "mod.txt", "a\nB\nc\nd\n");
        std::fs::remove_file(p.join("del.txt")).unwrap();
        git(p, &["mv", "old name.txt", "tên mới.txt"]);
        put(p, "added.txt", "1\n2\n");
        git(p, &["add", "added.txt"]);
        put(p, "thư mục/untracked file.txt", "u1\nu2\nu3\n");
        std::fs::write(p.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();

        let v = changed_files(p).unwrap();
        let m = find(&v, "mod.txt");
        assert_eq!(
            (m.status.clone(), m.insertions, m.deletions),
            (FileStatus::Modified, 2, 1)
        );
        let x = find(&v, "del.txt");
        assert_eq!(
            (x.status.clone(), x.insertions, x.deletions),
            (FileStatus::Deleted, 0, 2)
        );
        let r = find(&v, "tên mới.txt");
        assert_eq!(
            r.status,
            FileStatus::Renamed {
                from: "old name.txt".into()
            }
        );
        assert_eq!((r.insertions, r.deletions), (0, 0));
        let a = find(&v, "added.txt");
        assert_eq!((a.status.clone(), a.insertions), (FileStatus::Added, 2));
        let u = find(&v, "thư mục/untracked file.txt");
        assert_eq!(
            (u.status.clone(), u.insertions, u.binary),
            (FileStatus::Untracked, 3, false)
        );
        let b = find(&v, "bin.dat");
        assert!(b.binary);
        assert_eq!(v.len(), 6);
    }

    #[test]
    fn changed_files_empty_and_no_head() {
        let d = repo();
        assert!(changed_files(d.path()).unwrap().is_empty());
        put(d.path(), "a.txt", "1\n");
        git(d.path(), &["add", "a.txt"]);
        let v = changed_files(d.path()).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(
            (v[0].status.clone(), v[0].insertions),
            (FileStatus::Added, 1)
        );
    }

    #[test]
    fn file_diff_unstaged_and_staged() {
        let d = repo();
        let p = d.path();
        put(p, "Tiếng Việt.txt", "a\nb\nc\n");
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);
        put(p, "Tiếng Việt.txt", "a\nB\nc\n");
        let w = file_diff(p, "Tiếng Việt.txt", false).unwrap();
        assert!(!w.binary && !w.truncated);
        assert_eq!(w.hunks.len(), 1);
        let h = &w.hunks[0];
        assert_eq!((h.old_start, h.new_start), (1, 1));
        let kinds: Vec<_> = h.lines.iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(
            kinds,
            vec![
                (LineKind::Context, "a"),
                (LineKind::Del, "b"),
                (LineKind::Add, "B"),
                (LineKind::Context, "c")
            ]
        );
        assert!(file_diff(p, "Tiếng Việt.txt", true)
            .unwrap()
            .hunks
            .is_empty());
        git(p, &["add", "-A"]);
        assert_eq!(file_diff(p, "Tiếng Việt.txt", true).unwrap().hunks.len(), 1);
        assert!(file_diff(p, "Tiếng Việt.txt", false)
            .unwrap()
            .hunks
            .is_empty());
    }

    #[test]
    fn file_diff_untracked_binary_and_glob_chars() {
        let d = repo();
        let p = d.path();
        put(p, "base.txt", "x\n");
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);
        put(p, "new [1] *.txt", "l1\nl2\n");
        let w = file_diff(p, "new [1] *.txt", false).unwrap();
        assert_eq!(w.hunks.len(), 1);
        assert_eq!(
            w.hunks[0]
                .lines
                .iter()
                .filter(|l| l.kind == LineKind::Add)
                .count(),
            2
        );
        std::fs::write(p.join("b.bin"), [0u8, 159, 146, 150]).unwrap();
        git(p, &["add", "b.bin"]);
        let b = file_diff(p, "b.bin", true).unwrap();
        assert!(b.binary && b.hunks.is_empty());
        let nb = file_diff(p, "base.txt", false).unwrap();
        assert!(nb.hunks.is_empty());
    }

    #[test]
    fn file_diff_truncates_big_diffs() {
        let d = repo();
        let p = d.path();
        put(p, "base.txt", "x\n");
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);
        let big: String = (0..30_000).map(|i| format!("line {i}\n")).collect();
        put(p, "big.txt", &big);
        let w = file_diff(p, "big.txt", false).unwrap();
        assert!(w.truncated);
        let n: usize = w.hunks.iter().map(|h| h.lines.len()).sum();
        assert!(n <= MAX_DIFF_LINES && n > 1000);
        let wide: String = (0..20)
            .map(|_| format!("{}\n", "z".repeat(200_000)))
            .collect();
        put(p, "wide.txt", &wide);
        let w = file_diff(p, "wide.txt", false).unwrap();
        assert!(w.truncated);
    }

    #[cfg(unix)]
    #[test]
    fn untracked_skips_fifo_and_symlink() {
        let d = repo();
        let p = d.path();
        put(p, "base.txt", "x\n");
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);
        let outside = tempfile::Builder::new()
            .prefix("22nd-out-")
            .tempdir_in("/tmp")
            .unwrap();
        put(outside.path(), "secret.txt", "s1\ns2\ns3\n");
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), p.join("link.txt")).unwrap();
        assert!(Command::new("mkfifo")
            .arg(p.join("pipe"))
            .status()
            .unwrap()
            .success());
        let v = changed_files(p).unwrap(); // must not block on the FIFO
        let l = find(&v, "link.txt");
        assert_eq!((l.insertions, l.binary), (0, false));
        assert!(v.iter().all(|f| f.path != "pipe"));
    }

    #[test]
    fn unborn_head_counts_once() {
        let d = repo();
        put(d.path(), "a.txt", "1\n");
        git(d.path(), &["add", "a.txt"]);
        put(d.path(), "a.txt", "1\n2\n");
        let v = changed_files(d.path()).unwrap();
        assert_eq!((v[0].insertions, v[0].deletions), (2, 0));
    }

    #[test]
    fn staged_rename_diff_and_crlf() {
        let d = repo();
        let p = d.path();
        let body: String = (0..20).map(|i| format!("line {i}\r\n")).collect();
        put(p, "old.txt", &body);
        git(p, &["add", "-A"]);
        git(p, &["commit", "-qm", "init"]);
        git(p, &["mv", "old.txt", "new.txt"]);
        put(p, "new.txt", &body.replace("line 5\r\n", "five\r\n"));
        git(p, &["add", "-A"]);
        let w = file_diff(p, "new.txt", true).unwrap();
        let add: Vec<_> = w
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == LineKind::Add)
            .collect();
        assert_eq!(add.len(), 1);
        assert_eq!(add[0].text, "five\r");
    }
}
