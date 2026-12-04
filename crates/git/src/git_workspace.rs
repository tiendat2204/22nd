//! `GitWorkspace`: `Workspace` over git and the repo registry. Owned by Track C.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use twenty2nd_client::workspace::{
    BranchSource, DeleteExpect, DeletePreview, DiffStat, Repo, RepoKind, Workspace, WorkspaceError,
    Worktree, WorktreeStatus,
};

use crate::pathnorm::same_path;
use crate::registry::Registry;
use crate::{diffstat, status, worktree};

pub struct GitWorkspace {
    registry: Mutex<Registry>,
}

fn guard(m: &Mutex<Registry>) -> MutexGuard<'_, Registry> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl GitWorkspace {
    pub fn open(repos_file: PathBuf) -> GitWorkspace {
        GitWorkspace {
            registry: Mutex::new(Registry::load(&repos_file)),
        }
    }

    fn kind_of(&self, repo: &Path) -> Option<RepoKind> {
        guard(&self.registry)
            .repos()
            .iter()
            .find(|r| same_path(&r.root, repo))
            .map(|r| r.kind)
    }

    /// `Some` when `path` is the root of a registered Folder repo.
    fn kind_containing(&self, path: &Path) -> Option<RepoKind> {
        guard(&self.registry)
            .repos()
            .iter()
            .find(|r| r.kind == RepoKind::Folder && same_path(&r.root, path))
            .map(|r| r.kind)
    }

    fn git_repo(&self, repo: &Path) -> Result<(), WorkspaceError> {
        match self.kind_of(repo) {
            Some(RepoKind::Folder) => Err(WorkspaceError::FolderRepo(repo.to_owned())),
            _ => Ok(()),
        }
    }
}

impl Workspace for GitWorkspace {
    fn repos(&self) -> Vec<Repo> {
        guard(&self.registry).repos().to_vec()
    }

    fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError> {
        let mut reg = guard(&self.registry);
        let repo = reg.add(path)?;
        reg.save()?;
        Ok(repo)
    }

    fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError> {
        let mut reg = guard(&self.registry);
        reg.remove(root)?;
        reg.save()?;
        Ok(())
    }

    fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
        if self.kind_of(repo) == Some(RepoKind::Folder) {
            return Ok(vec![Worktree {
                path: repo.to_owned(),
                branch: None,
                head: String::new(),
                is_main: true,
                locked: false,
                prunable: false,
            }]);
        }
        worktree::list(repo)
    }

    fn status(&self, wt: &Path) -> Result<WorktreeStatus, WorkspaceError> {
        if self.kind_containing(wt).is_some() {
            return Err(WorkspaceError::FolderRepo(wt.to_owned()));
        }
        status::status(wt)
    }

    fn diffstat(&self, wt: &Path) -> Result<DiffStat, WorkspaceError> {
        if self.kind_containing(wt).is_some() {
            return Ok(DiffStat::default());
        }
        diffstat::diffstat(wt)
    }

    fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError> {
        self.git_repo(repo)?;
        worktree::branches(repo)
    }

    fn create_worktree(
        &self,
        repo: &Path,
        source: &BranchSource,
    ) -> Result<Worktree, WorkspaceError> {
        self.git_repo(repo)?;
        worktree::create(repo, source)
    }

    fn delete_preview(&self, wt: &Path) -> Result<DeletePreview, WorkspaceError> {
        if self.kind_containing(wt).is_some() {
            return Err(WorkspaceError::FolderRepo(wt.to_owned()));
        }
        worktree::delete_preview(wt)
    }

    fn delete_worktree(
        &self,
        repo: &Path,
        wt: &Path,
        expect: &DeleteExpect,
    ) -> Result<(), WorkspaceError> {
        self.git_repo(repo)?;
        worktree::delete(repo, wt, expect)
    }
}
