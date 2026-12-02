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
