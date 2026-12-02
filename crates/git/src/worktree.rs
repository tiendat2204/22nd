//! Worktree list, create and delete. Owned by Track C.

use std::path::{Path, PathBuf};

use twenty2nd_client::workspace::{WorkspaceError, Worktree};

use crate::cmd;

pub fn list(repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
    let out = cmd::run(repo, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(parse_list(&out))
}

/// Parse `git worktree list --porcelain -z`. Entries are blocks of NUL
/// terminated fields; a block ends with an empty field. First entry is main.
pub fn parse_list(out: &str) -> Vec<Worktree> {
    let mut list: Vec<Worktree> = Vec::new();
    let mut cur: Option<Worktree> = None;
    for field in out.split('\0') {
        if field.is_empty() {
            if let Some(w) = cur.take() {
                list.push(w);
            }
            continue;
        }
        if let Some(p) = field.strip_prefix("worktree ") {
            if let Some(w) = cur.take() {
                list.push(w);
            }
            cur = Some(Worktree {
                path: PathBuf::from(p),
                branch: None,
                head: String::new(),
                is_main: false,
                locked: false,
                prunable: false,
            });
        } else if let Some(w) = cur.as_mut() {
            if let Some(h) = field.strip_prefix("HEAD ") {
                w.head = h.to_owned();
            } else if let Some(b) = field.strip_prefix("branch ") {
                w.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
            } else if field == "locked" || field.starts_with("locked ") {
                w.locked = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                w.prunable = true;
            }
        }
    }
    if let Some(w) = cur.take() {
        list.push(w);
    }
    if let Some(first) = list.first_mut() {
        first.is_main = true;
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_list_main_child_detached_locked() {
        let s = "worktree /w/app\0HEAD aaa\0branch refs/heads/main\0\0\
                 worktree /w/app-x y\0HEAD bbb\0branch refs/heads/feat/x\0\0\
                 worktree /w/app-det\0HEAD ccc\0detached\0locked because\0\0";
        let l = parse_list(s);
        assert_eq!(l.len(), 3);
        assert!(l[0].is_main);
        assert_eq!(l[0].branch.as_deref(), Some("main"));
        assert_eq!(l[0].head, "aaa");
        assert!(!l[1].is_main);
        assert_eq!(l[1].path, PathBuf::from("/w/app-x y"));
        assert_eq!(l[1].branch.as_deref(), Some("feat/x"));
        assert_eq!(l[2].branch, None);
        assert!(l[2].locked);
        assert!(!l[1].locked && !l[1].prunable);
    }
}
