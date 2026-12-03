//! Changed files and a read-only per-file diff of a worktree.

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
use std::process::Stdio;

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

fn untracked_stat(wt: &Path, rel: &str) -> (u32, u32, bool) {
    let Ok(f) = std::fs::File::open(wt.join(rel)) else {
        return (0, 0, false);
    };
    let mut buf = Vec::new();
    if f.take(MAX_DIFF_BYTES as u64 * 4)
        .read_to_end(&mut buf)
        .is_err()
    {
        return (0, 0, false);
    }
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
    if cmd::run(wt, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        parse_numstat(
            &cmd::run(wt, &["diff", "--numstat", "-z", "-M", "HEAD"])?,
            &mut stats,
        );
    } else {
        // No commits yet: staged plus unstaged changes against the empty tree.
        for extra in [&["--cached"][..], &[][..]] {
            let mut args = vec!["diff", "--numstat", "-z", "-M"];
            args.extend_from_slice(extra);
            parse_numstat(&cmd::run(wt, &args)?, &mut stats);
        }
    }

    let mut files = Vec::new();
    let mut recs = status.split('\0');
    while let Some(rec) = recs.next() {
        let status = if let Some(path) = rec.strip_prefix("? ") {
            let (ins, del, binary) = untracked_stat(wt, path);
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
    for line in text.lines() {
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

/// Run git, reading at most `MAX_DIFF_BYTES`; `(output, truncated)`. Exit status 1 is accepted
/// (`diff --no-index` reports differences that way).
fn capped(wt: &Path, args: &[&str]) -> Result<(String, bool), WorkspaceError> {
    let mut child = cmd::git(wt, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut buf = Vec::new();
    let mut out = child.stdout.take().expect("piped");
    out.by_ref()
        .take(MAX_DIFF_BYTES as u64 + 1)
        .read_to_end(&mut buf)?;
    let truncated = buf.len() > MAX_DIFF_BYTES;
    if truncated {
        let _ = child.kill();
        buf.truncate(MAX_DIFF_BYTES);
        // Drop the partial last line.
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            buf.truncate(i + 1);
        }
    }
    drop(out);
    let st = child.wait()?;
    if !truncated && !matches!(st.code(), Some(0 | 1)) {
        return Err(WorkspaceError::Git {
            command: cmd::redact(&format!("git {}", args.join(" "))),
            stderr: format!("exited with {st}"),
        });
    }
    Ok((String::from_utf8_lossy(&buf).into_owned(), truncated))
}

/// Read-only diff of one file: `staged` compares index to `HEAD`, otherwise working tree to
/// index (untracked files diff against nothing, so all lines are additions).
pub fn file_diff(wt: &Path, path: &str, staged: bool) -> Result<FileDiff, WorkspaceError> {
    let base = [
        "--literal-pathspecs",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "-U3",
    ];
    let mut args: Vec<&str> = base.to_vec();
    if staged {
        args.push("--cached");
    }
    args.extend(["--", path]);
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

    fn git(d: &Path, args: &[&str]) {
        let st = Command::new("git")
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

    fn repo() -> tempfile::TempDir {
        let d = tempfile::Builder::new()
            .prefix("22nd-diff-")
            .tempdir_in("/tmp")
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
}
