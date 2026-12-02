//! Worktree list, create and delete. Owned by Track C.

use std::path::{Path, PathBuf};

use twenty2nd_client::workspace::{BranchSource, DeletePreview, WorkspaceError, Worktree};

use crate::cmd;
use crate::status::status;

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

fn sanitize(branch: &str) -> String {
    branch
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `<repo parent>/<repo name>-<sanitized branch>`, with `-2`, `-3`, ... when taken.
pub fn child_path(repo_root: &Path, branch: &str) -> PathBuf {
    let parent = repo_root.parent().unwrap_or(repo_root);
    let name = repo_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repo".to_owned());
    let base = format!("{name}-{}", sanitize(branch));
    let mut path = parent.join(&base);
    let mut n = 2;
    while path.symlink_metadata().is_ok() {
        path = parent.join(format!("{base}-{n}"));
        n += 1;
    }
    path
}

fn refs(repo: &Path, namespace: &str) -> Result<Vec<String>, WorkspaceError> {
    let out = cmd::run(repo, &["for-each-ref", "--format=%(refname)", namespace])?;
    Ok(out.lines().map(str::to_owned).collect())
}

/// Local branches plus remote-only ones (reported by short name), sorted, unique.
pub fn branches(repo: &Path) -> Result<Vec<String>, WorkspaceError> {
    let mut names: Vec<String> = refs(repo, "refs/heads")?
        .iter()
        .filter_map(|r| r.strip_prefix("refs/heads/").map(str::to_owned))
        .collect();
    for r in refs(repo, "refs/remotes")? {
        let Some(rest) = r.strip_prefix("refs/remotes/") else {
            continue;
        };
        let Some((_, name)) = rest.split_once('/') else {
            continue;
        };
        if name == "HEAD" {
            continue;
        }
        names.push(name.to_owned());
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn local_exists(repo: &Path, name: &str) -> bool {
    cmd::git(
        repo,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .status()
    .map(|s| s.success())
    .unwrap_or(false)
}

fn remote_ref(repo: &Path, name: &str) -> Result<Option<String>, WorkspaceError> {
    let suffix = format!("/{name}");
    for r in refs(repo, "refs/remotes")? {
        if let Some(rest) = r.strip_prefix("refs/remotes/") {
            if rest.ends_with(&suffix) && rest.len() > suffix.len() {
                return Ok(Some(rest.to_owned()));
            }
        }
    }
    Ok(None)
}

pub fn create(repo: &Path, source: &BranchSource) -> Result<Worktree, WorkspaceError> {
    let (name, base) = match source {
        BranchSource::New { name, base } => (name, base.as_deref()),
        BranchSource::Existing { name } => (name, None),
    };
    let path = child_path(repo, name);
    let p = path.to_string_lossy().into_owned();
    match source {
        BranchSource::New { .. } => {
            cmd::run(
                repo,
                &["worktree", "add", "-b", name, &p, base.unwrap_or("HEAD")],
            )?;
        }
        BranchSource::Existing { .. } => {
            if local_exists(repo, name) {
                cmd::run(repo, &["worktree", "add", &p, name])?;
            } else if let Some(remote) = remote_ref(repo, name)? {
                cmd::run(
                    repo,
                    &["worktree", "add", "--track", "-b", name, &p, &remote],
                )?;
            } else {
                // Let git produce its own error message.
                cmd::run(repo, &["worktree", "add", &p, name])?;
            }
        }
    }
    let canon = std::fs::canonicalize(&path).unwrap_or(path);
    list(repo)?
        .into_iter()
        .find(|w| w.path == canon)
        .ok_or(WorkspaceError::NotFound(canon))
}

/// What deleting `wt` would lose: uncommitted files and commits only on its branch.
pub fn delete_preview(wt: &Path) -> Result<DeletePreview, WorkspaceError> {
    let st = status(wt)?;
    let unpushed_commits = match &st.branch {
        None => 0,
        Some(b) => {
            let full = format!("refs/heads/{b}");
            // With --branches the pattern is relative to refs/heads/.
            let exclude = format!("--exclude={b}");
            let out = cmd::run(
                wt,
                &[
                    "rev-list",
                    "--count",
                    &full,
                    "--not",
                    &exclude,
                    "--branches",
                    "--remotes",
                ],
            )?;
            out.trim().parse().unwrap_or(0)
        }
    };
    Ok(DeletePreview {
        path: wt.to_owned(),
        branch: st.branch,
        dirty_files: st.dirty_files,
        unpushed_commits,
    })
}

/// Remove the worktree (even dirty or locked) and then its branch.
pub fn delete(repo: &Path, wt: &Path) -> Result<(), WorkspaceError> {
    let canon = std::fs::canonicalize(wt).unwrap_or_else(|_| wt.to_owned());
    let entry = list(repo)?
        .into_iter()
        .find(|w| w.path == canon || w.path == wt)
        .ok_or_else(|| WorkspaceError::NotFound(wt.to_owned()))?;
    if entry.is_main {
        return Err(WorkspaceError::MainWorktree(wt.to_owned()));
    }
    let p = entry.path.to_string_lossy().into_owned();
    if let Err(e) = cmd::run(repo, &["worktree", "remove", "--force", "--force", &p]) {
        if entry.path.exists() {
            return Err(e);
        }
    }
    if entry.path.exists() {
        std::fs::remove_dir_all(&entry.path)?;
    }
    cmd::run(repo, &["worktree", "prune"])?;
    if let Some(b) = &entry.branch {
        cmd::run(repo, &["branch", "-D", b])?;
    }
    Ok(())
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
