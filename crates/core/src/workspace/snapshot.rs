//! Repos, worktrees and their status as last read from the `Workspace` (the sidebar's data),
//! and the path helpers built on it.

use std::path::{Path, PathBuf};

use twenty2nd_client::{Repo, RepoKind, Workspace, Worktree, WorktreeStatus};

use crate::models::sidebar;

/// Repos, worktrees and their status as last read from the `Workspace`.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub loaded: bool,
    pub repos: Vec<RepoSnap>,
}

#[derive(Debug, Clone)]
pub struct RepoSnap {
    pub repo: Repo,
    pub worktrees: Vec<WorktreeSnap>,
    pub error: Option<String>,
    /// Main language from marker files (read on the job thread).
    pub lang: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct WorktreeSnap {
    pub worktree: Worktree,
    pub status: Option<WorktreeStatus>,
}

/// Read everything the sidebar shows. Runs on the job thread (git may block).
pub fn load_snapshot(ws: &dyn Workspace) -> Snapshot {
    let repos = ws
        .repos()
        .into_iter()
        .map(|repo| match ws.worktrees(&repo.root) {
            Ok(wts) => RepoSnap {
                lang: sidebar::repo_language(&repo.root),
                worktrees: wts
                    .into_iter()
                    .map(|w| WorktreeSnap {
                        status: (repo.kind == RepoKind::Git)
                            .then(|| ws.status(&w.path).ok())
                            .flatten(),
                        worktree: w,
                    })
                    .collect(),
                repo,
                error: None,
            },
            Err(e) => RepoSnap {
                lang: None,
                worktrees: Vec::new(),
                error: Some(e.to_string()),
                repo,
            },
        })
        .collect();
    Snapshot {
        loaded: true,
        repos,
    }
}

impl Snapshot {
    /// The repo and worktree at `path`, if known.
    pub fn find(&self, path: &Path) -> Option<(&RepoSnap, &WorktreeSnap)> {
        self.repos.iter().find_map(|r| {
            r.worktrees
                .iter()
                .find(|w| w.worktree.path == path)
                .map(|w| (r, w))
        })
    }
}

/// Session tag for a worktree path.
pub fn tag_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path` with `$HOME` replaced by `~`.
pub fn tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) {
        if let Ok(rest) = path.strip_prefix(home) {
            return if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            };
        }
    }
    path.display().to_string()
}

/// Deepest directory containing every path's parent.
pub fn common_parent<'a>(paths: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut common: Option<PathBuf> = None;
    for p in paths {
        let parent = p.parent().unwrap_or(p).to_path_buf();
        common = Some(match common {
            None => parent,
            Some(c) => {
                let mut out = PathBuf::new();
                for (a, b) in c.components().zip(parent.components()) {
                    if a != b {
                        break;
                    }
                    out.push(a.as_os_str());
                }
                out
            }
        });
    }
    common.filter(|c| !c.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_client::MemoryWorkspace;

    #[test]
    fn tilde_shortens_home() {
        let home = Path::new("/Users/me");
        assert_eq!(tilde(Path::new("/Users/me/code/x"), Some(home)), "~/code/x");
        assert_eq!(tilde(Path::new("/Users/me"), Some(home)), "~");
        assert_eq!(tilde(Path::new("/opt/x"), Some(home)), "/opt/x");
    }

    #[test]
    fn common_parent_of_repos() {
        let a = PathBuf::from("/c/code/api");
        let b = PathBuf::from("/c/code/web");
        let c = PathBuf::from("/c/other/x");
        assert_eq!(
            common_parent([a.as_path(), b.as_path()].into_iter()),
            Some(PathBuf::from("/c/code"))
        );
        assert_eq!(
            common_parent([a.as_path(), c.as_path()].into_iter()),
            Some(PathBuf::from("/c"))
        );
        assert_eq!(common_parent(std::iter::empty()), None);
    }

    #[test]
    fn snapshot_reads_demo_workspace() {
        let ws = MemoryWorkspace::demo();
        let s = load_snapshot(&ws);
        assert!(s.loaded);
        assert_eq!(s.repos.len(), 2);
        let dirty: u32 = s
            .repos
            .iter()
            .flat_map(|r| &r.worktrees)
            .filter_map(|w| w.status.as_ref())
            .map(|st| st.dirty_files)
            .sum();
        assert_eq!(dirty, 3);
        let child = &s.repos[0].worktrees[1].worktree.path;
        assert!(s.find(child).is_some());
    }
}
