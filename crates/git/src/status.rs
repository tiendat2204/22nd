//! Worktree status (porcelain v2). Owned by Track C.

use std::path::Path;

use twenty2nd_client::workspace::{WorkspaceError, WorktreeStatus};

use crate::cmd;

pub fn status(wt: &Path) -> Result<WorktreeStatus, WorkspaceError> {
    let out = cmd::run(
        wt,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    Ok(parse_status(&out))
}

/// What `git status` says deleting the worktree loses: [`WorktreeStatus`] (nested repos not
/// counted as dirty files), ignored paths, and the paths of nested repos.
pub struct Losses {
    pub status: WorktreeStatus,
    /// Ignored files, and ignored directories once each (trailing `/`), nested repos excluded.
    pub ignored: Vec<String>,
    /// Untracked or ignored directories that hold a repo of their own (no trailing `/`).
    pub nested: Vec<String>,
}

/// `git status` with ignored paths (`--ignored=matching`: an ignored directory is one entry).
pub fn losses(wt: &Path) -> Result<Losses, WorkspaceError> {
    let out = cmd::run(
        wt,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )?;
    Ok(parse_losses(&out, |dir| wt.join(dir).join(".git").exists()))
}

/// Split `git status -z --ignored=matching` output; `is_repo(dir)` tells a nested repo from
/// a plain directory (git lists a nested repo as one untracked or ignored `dir/` entry).
pub fn parse_losses(out: &str, is_repo: impl Fn(&str) -> bool) -> Losses {
    let mut status = parse_status(out);
    let mut ignored = Vec::new();
    let mut nested = Vec::new();
    let mut skip_next = false;
    for rec in out.split('\0') {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if rec.starts_with("2 ") {
            skip_next = true;
            continue;
        }
        let (untracked, path) = match (rec.strip_prefix("? "), rec.strip_prefix("! ")) {
            (Some(p), _) => (true, p),
            (_, Some(p)) => (false, p),
            _ => continue,
        };
        match path.strip_suffix('/').filter(|dir| is_repo(dir)) {
            Some(dir) => {
                nested.push(dir.to_owned());
                if untracked {
                    status.dirty_files = status.dirty_files.saturating_sub(1);
                }
            }
            None if !untracked => ignored.push(path.to_owned()),
            None => {}
        }
    }
    Losses {
        status,
        ignored,
        nested,
    }
}

/// Parse `git status --porcelain=v2 --branch -z` output (NUL separated).
pub fn parse_status(out: &str) -> WorktreeStatus {
    let mut st = WorktreeStatus::default();
    // In -z mode a rename/copy entry ("2 ...") is followed by one extra
    // NUL-separated field holding the original path; skip it.
    let mut skip_next = false;
    for rec in out.split('\0') {
        if skip_next {
            skip_next = false;
            continue;
        }
        if rec.is_empty() {
            continue;
        }
        if let Some(h) = rec.strip_prefix("# ") {
            if let Some(b) = h.strip_prefix("branch.head ") {
                st.branch = if b == "(detached)" {
                    None
                } else {
                    Some(b.to_owned())
                };
            } else if h.starts_with("branch.upstream ") {
                st.has_upstream = true;
            } else if let Some(ab) = h.strip_prefix("branch.ab ") {
                let mut it = ab.split_whitespace();
                st.ahead = it
                    .next()
                    .and_then(|s| s.strip_prefix('+'))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                st.behind = it
                    .next()
                    .and_then(|s| s.strip_prefix('-'))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                st.has_upstream = true;
            }
            continue;
        }
        match rec.as_bytes().first() {
            Some(b'1') | Some(b'u') | Some(b'?') => st.dirty_files += 1,
            Some(b'2') => {
                st.dirty_files += 1;
                skip_next = true;
            }
            _ => {}
        }
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_status_headers_and_entries() {
        let s = [
            "# branch.oid abc",
            "# branch.head dev",
            "# branch.upstream origin/dev",
            "# branch.ab +1 -2",
            "1 .M N... 100644 100644 100644 a b src/a.rs",
            "2 R. N... 100644 100644 100644 a b R100 new.rs",
            "old.rs",
            "? untracked file.txt",
            "",
        ]
        .join("\0");
        let st = parse_status(&s);
        assert_eq!(st.branch.as_deref(), Some("dev"));
        assert_eq!(st.dirty_files, 3);
        assert_eq!(st.ahead, 1);
        assert_eq!(st.behind, 2);
        assert!(st.has_upstream);
    }
}
