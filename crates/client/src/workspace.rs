//! Repos and worktrees the sidebar shows, behind a trait so the UI can run on a fake.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoKind {
    Git,
    /// A plain folder: one worktree, no status, no child worktrees.
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub name: String,
    /// The main worktree, canonical.
    pub root: PathBuf,
    pub kind: RepoKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None` when detached.
    pub branch: Option<String>,
    pub head: String,
    pub is_main: bool,
    pub locked: bool,
    pub prunable: bool,
}

/// Tracked changes against `HEAD`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffStat {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreeStatus {
    pub branch: Option<String>,
    pub dirty_files: u32,
    pub ahead: u32,
    pub behind: u32,
    pub has_upstream: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchSource {
    /// New branch from `base` (default `HEAD`).
    New { name: String, base: Option<String> },
    /// Existing local branch, or a remote-only one (tracked).
    Existing { name: String },
}

/// Everything removing a worktree deletes besides its own tracked work: the directory goes
/// with all it holds, so the dialog must say so.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeletePreview {
    pub path: PathBuf,
    pub branch: Option<String>,
    /// Uncommitted tracked changes and untracked files (nested repos not included).
    pub dirty_files: u32,
    /// Commits reachable only from this worktree's branch.
    pub unpushed_commits: u32,
    /// Commit checked out when the preview was taken.
    pub head: String,
    /// Gitignored files (`.env`), not counting what is inside ignored folders.
    pub ignored_files: u32,
    /// Gitignored folders (`target/`, `node_modules/`), deleted with everything in them.
    /// Only the folders are counted: their contents are never walked (they can be huge), so
    /// a delete re-check notices a new ignored folder but not growth inside one.
    pub ignored_folders: u32,
    /// A few of them, by path relative to the worktree, for the dialog.
    pub ignored_examples: Vec<String>,
    /// Git repos nested inside the worktree (not submodules), deleted with it.
    pub nested_repos: Vec<NestedRepo>,
}

/// A git repo inside a worktree, with the work of its own that deleting it loses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NestedRepo {
    /// Relative to the worktree.
    pub path: PathBuf,
    pub dirty_files: u32,
    /// Commits of its `HEAD` that no remote-tracking branch has.
    pub unpushed_commits: u32,
}

impl DeletePreview {
    /// What the user confirms by deleting after seeing this preview.
    pub fn expect(&self) -> DeleteExpect {
        DeleteExpect {
            branch: self.branch.clone(),
            head: self.head.clone(),
        }
    }
}

/// The worktree state a delete was confirmed for. The delete is refused, and nothing is
/// removed, when the worktree no longer matches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteExpect {
    /// `None` when detached.
    pub branch: Option<String>,
    pub head: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    NotFound(PathBuf),
    BareRepo(PathBuf),
    MainWorktree(PathBuf),
    FolderRepo(PathBuf),
    /// `stderr` is already redacted.
    Git {
        command: String,
        stderr: String,
    },
    Io(String),
    /// The worktree's branch or HEAD changed after the delete preview: nothing was deleted.
    ChangedSinceConfirmed(PathBuf),
    /// The worktree's branch is also checked out in another worktree (possible with
    /// `worktree add --force`): deleting it would pull it out from under that worktree, so
    /// nothing was deleted.
    BranchCheckedOutElsewhere {
        branch: String,
        worktree: PathBuf,
    },
    /// A git command did not finish in time and was killed (`command` is redacted).
    TimedOut {
        command: String,
        after_secs: u64,
    },
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkspaceError::NotFound(p) => write!(f, "not found: {}", p.display()),
            WorkspaceError::BareRepo(p) => {
                write!(f, "bare repositories are not supported: {}", p.display())
            }
            WorkspaceError::MainWorktree(p) => {
                write!(f, "the main worktree cannot be deleted: {}", p.display())
            }
            WorkspaceError::FolderRepo(p) => {
                write!(f, "not a git repository: {}", p.display())
            }
            WorkspaceError::Git { command, stderr } => {
                write!(f, "{command} failed: {}", stderr.trim())
            }
            WorkspaceError::Io(e) => write!(f, "{e}"),
            WorkspaceError::ChangedSinceConfirmed(p) => write!(
                f,
                "{} changed since you confirmed (branch or commit); nothing was deleted",
                p.display()
            ),
            WorkspaceError::BranchCheckedOutElsewhere { branch, worktree } => write!(
                f,
                "branch {branch} is also checked out in {}; nothing was deleted",
                worktree.display()
            ),
            WorkspaceError::TimedOut {
                command,
                after_secs,
            } => write!(
                f,
                "{command} did not finish within {after_secs} s and was stopped"
            ),
        }
    }
}

impl std::error::Error for WorkspaceError {}

impl From<std::io::Error> for WorkspaceError {
    fn from(e: std::io::Error) -> Self {
        WorkspaceError::Io(e.to_string())
    }
}

/// Repos and their worktrees. Calls may run git and block: call off the UI thread.
pub trait Workspace: Send + Sync {
    fn repos(&self) -> Vec<Repo>;
    fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError>;
    /// Unregister only; nothing on disk changes.
    fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError>;
    fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError>;
    fn status(&self, worktree: &Path) -> Result<WorktreeStatus, WorkspaceError>;
    /// Diff stat against `HEAD`; implementors without git keep the zero default.
    fn diffstat(&self, _worktree: &Path) -> Result<DiffStat, WorkspaceError> {
        Ok(DiffStat::default())
    }
    /// Local branches plus remote-only ones, by short name.
    fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError>;
    fn create_worktree(
        &self,
        repo: &Path,
        source: &BranchSource,
    ) -> Result<Worktree, WorkspaceError>;
    /// What deleting `worktree` would lose. `Err(BranchCheckedOutElsewhere)` when another
    /// worktree has its branch checked out: it cannot be deleted, and the caller learns so
    /// before stopping anything.
    fn delete_preview(&self, worktree: &Path) -> Result<DeletePreview, WorkspaceError>;
    /// Delete `worktree` and its branch, but only while its branch and HEAD still match
    /// `expect` (from `delete_preview`); otherwise `ChangedSinceConfirmed` and nothing changes.
    /// Also refused (`BranchCheckedOutElsewhere`, nothing changes) when another worktree has
    /// checked out its branch since the preview.
    fn delete_worktree(
        &self,
        repo: &Path,
        worktree: &Path,
        expect: &DeleteExpect,
    ) -> Result<(), WorkspaceError>;
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct State {
    repos: Vec<(Repo, Vec<Worktree>)>,
    /// Per-worktree status; missing means clean.
    status: BTreeMap<PathBuf, WorktreeStatus>,
    /// Per-worktree commits only on its branch; missing means 0.
    unpushed: BTreeMap<PathBuf, u32>,
}

impl State {
    fn repo(&self, root: &Path) -> Result<&(Repo, Vec<Worktree>), WorkspaceError> {
        self.repos
            .iter()
            .find(|(r, _)| r.root == root)
            .ok_or_else(|| WorkspaceError::NotFound(root.to_owned()))
    }

    fn repo_mut(&mut self, root: &Path) -> Result<&mut (Repo, Vec<Worktree>), WorkspaceError> {
        self.repos
            .iter_mut()
            .find(|(r, _)| r.root == root)
            .ok_or_else(|| WorkspaceError::NotFound(root.to_owned()))
    }

    fn worktree(&self, path: &Path) -> Result<(&Repo, &Worktree), WorkspaceError> {
        self.repos
            .iter()
            .find_map(|(r, wts)| wts.iter().find(|w| w.path == path).map(|w| (r, w)))
            .ok_or_else(|| WorkspaceError::NotFound(path.to_owned()))
    }

    fn path_taken(&self, path: &Path) -> bool {
        self.repos
            .iter()
            .any(|(r, wts)| r.root == path || wts.iter().any(|w| w.path == path))
    }
}

fn git_error(command: String, stderr: String) -> WorkspaceError {
    WorkspaceError::Git { command, stderr }
}

/// In-memory `Workspace` for UI development and tests. Nothing touches git or the disk
/// (except `demo`, which creates its empty directories so shells can start in them).
pub struct MemoryWorkspace {
    state: Mutex<State>,
}

impl MemoryWorkspace {
    pub fn new(repos: Vec<(Repo, Vec<Worktree>)>) -> Self {
        MemoryWorkspace {
            state: Mutex::new(State {
                repos,
                ..State::default()
            }),
        }
    }

    /// Two repos and three worktrees (one dirty, ahead/behind its upstream) under
    /// `$TMPDIR/22nd-demo`.
    pub fn demo() -> Self {
        let base = std::env::temp_dir().join("22nd-demo");
        let app = base.join("app");
        let child = base.join("app-feat-sidebar");
        let notes = base.join("notes");
        for dir in [&app, &child, &notes] {
            let _ = std::fs::create_dir_all(dir);
        }
        let wt = |path: &Path, branch: &str, is_main: bool| Worktree {
            path: path.to_owned(),
            branch: Some(branch.to_owned()),
            head: "0000000".to_owned(),
            is_main,
            locked: false,
            prunable: false,
        };
        let ws = MemoryWorkspace::new(vec![
            (
                Repo {
                    name: "app".into(),
                    root: app.clone(),
                    kind: RepoKind::Git,
                },
                vec![wt(&app, "main", true), wt(&child, "feat/sidebar", false)],
            ),
            (
                Repo {
                    name: "notes".into(),
                    root: notes.clone(),
                    kind: RepoKind::Git,
                },
                vec![wt(&notes, "main", true)],
            ),
        ]);
        ws.set_status(
            &child,
            WorktreeStatus {
                branch: Some("feat/sidebar".into()),
                dirty_files: 3,
                ahead: 1,
                behind: 2,
                has_upstream: true,
            },
        );
        ws.set_unpushed(&child, 1);
        ws
    }

    /// Set the status reported for `worktree`.
    pub fn set_status(&self, worktree: &Path, status: WorktreeStatus) {
        lock(&self.state).status.insert(worktree.to_owned(), status);
    }

    /// Set the commits-only-on-this-branch count reported by `delete_preview`.
    pub fn set_unpushed(&self, worktree: &Path, commits: u32) {
        lock(&self.state)
            .unpushed
            .insert(worktree.to_owned(), commits);
    }

    /// Check out `branch` (or detach when `None`) at `head` in `worktree`, as an agent might.
    pub fn checkout(&self, worktree: &Path, branch: Option<&str>, head: &str) {
        let mut state = lock(&self.state);
        if let Some(w) = state
            .repos
            .iter_mut()
            .flat_map(|(_, wts)| wts.iter_mut())
            .find(|w| w.path == worktree)
        {
            w.branch = branch.map(str::to_owned);
            w.head = head.to_owned();
        }
    }
}

/// `Err(BranchCheckedOutElsewhere)` when a worktree other than `wt` has its branch checked out.
fn shared_branch(all: &[Worktree], wt: &Worktree) -> Result<(), WorkspaceError> {
    let Some(branch) = &wt.branch else {
        return Ok(());
    };
    match all
        .iter()
        .find(|w| w.path != wt.path && w.branch.as_ref() == Some(branch))
    {
        Some(w) => Err(WorkspaceError::BranchCheckedOutElsewhere {
            branch: branch.clone(),
            worktree: w.path.clone(),
        }),
        None => Ok(()),
    }
}

/// `<parent of root>/<repo name>-<sanitized branch>`, with `-2`, `-3`, … while taken.
fn child_path(state: &State, repo: &Repo, branch: &str) -> PathBuf {
    let sanitized: String = branch
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let parent = repo.root.parent().unwrap_or(Path::new("/"));
    let stem = format!("{}-{sanitized}", repo.name);
    let mut path = parent.join(&stem);
    let mut n = 2;
    while state.path_taken(&path) {
        path = parent.join(format!("{stem}-{n}"));
        n += 1;
    }
    path
}

impl Workspace for MemoryWorkspace {
    fn repos(&self) -> Vec<Repo> {
        lock(&self.state)
            .repos
            .iter()
            .map(|(r, _)| r.clone())
            .collect()
    }

    /// A known root or worktree path returns its repo; anything else becomes a new `Git` repo
    /// with one `main` worktree.
    fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError> {
        let mut state = lock(&self.state);
        if let Ok((repo, _)) = state.repo(path) {
            return Ok(repo.clone());
        }
        if let Ok((repo, _)) = state.worktree(path) {
            return Ok(repo.clone());
        }
        let repo = Repo {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            root: path.to_owned(),
            kind: RepoKind::Git,
        };
        let main = Worktree {
            path: path.to_owned(),
            branch: Some("main".into()),
            head: "0000000".into(),
            is_main: true,
            locked: false,
            prunable: false,
        };
        state.repos.push((repo.clone(), vec![main]));
        Ok(repo)
    }

    fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError> {
        let mut state = lock(&self.state);
        let before = state.repos.len();
        state.repos.retain(|(r, _)| r.root != root);
        if state.repos.len() == before {
            return Err(WorkspaceError::NotFound(root.to_owned()));
        }
        Ok(())
    }

    fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
        Ok(lock(&self.state).repo(repo)?.1.clone())
    }

    fn status(&self, worktree: &Path) -> Result<WorktreeStatus, WorkspaceError> {
        let state = lock(&self.state);
        let (repo, wt) = state.worktree(worktree)?;
        if repo.kind == RepoKind::Folder {
            return Err(WorkspaceError::FolderRepo(repo.root.clone()));
        }
        Ok(state
            .status
            .get(worktree)
            .cloned()
            .unwrap_or_else(|| WorktreeStatus {
                branch: wt.branch.clone(),
                ..WorktreeStatus::default()
            }))
    }

    fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError> {
        let state = lock(&self.state);
        let mut names: Vec<String> = state
            .repo(repo)?
            .1
            .iter()
            .filter_map(|w| w.branch.clone())
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    fn create_worktree(
        &self,
        repo: &Path,
        source: &BranchSource,
    ) -> Result<Worktree, WorkspaceError> {
        let mut state = lock(&self.state);
        let (r, wts) = state.repo(repo)?;
        if r.kind == RepoKind::Folder {
            return Err(WorkspaceError::FolderRepo(r.root.clone()));
        }
        let checked_out = |name: &str| wts.iter().any(|w| w.branch.as_deref() == Some(name));
        let name = match source {
            BranchSource::New { name, .. } => {
                if checked_out(name) {
                    return Err(git_error(
                        format!("git worktree add -b {name}"),
                        format!("fatal: a branch named '{name}' already exists"),
                    ));
                }
                name
            }
            BranchSource::Existing { name } => {
                if checked_out(name) {
                    return Err(git_error(
                        format!("git worktree add {name}"),
                        format!("fatal: '{name}' is already checked out"),
                    ));
                }
                name
            }
        };
        let path = child_path(&state, r, name);
        let wt = Worktree {
            path,
            branch: Some(name.clone()),
            head: "0000000".into(),
            is_main: false,
            locked: false,
            prunable: false,
        };
        state.repo_mut(repo)?.1.push(wt.clone());
        Ok(wt)
    }

    fn delete_preview(&self, worktree: &Path) -> Result<DeletePreview, WorkspaceError> {
        let state = lock(&self.state);
        let (repo, wt) = state.worktree(worktree)?;
        if repo.kind == RepoKind::Folder {
            return Err(WorkspaceError::FolderRepo(repo.root.clone()));
        }
        let (_, siblings) = state.repo(&repo.root)?;
        shared_branch(siblings, wt)?;
        Ok(DeletePreview {
            path: wt.path.clone(),
            branch: wt.branch.clone(),
            dirty_files: state.status.get(worktree).map_or(0, |s| s.dirty_files),
            unpushed_commits: state.unpushed.get(worktree).copied().unwrap_or(0),
            head: wt.head.clone(),
            ..DeletePreview::default()
        })
    }

    fn delete_worktree(
        &self,
        repo: &Path,
        worktree: &Path,
        expect: &DeleteExpect,
    ) -> Result<(), WorkspaceError> {
        let mut state = lock(&self.state);
        let (r, wts) = state.repo_mut(repo)?;
        if r.kind == RepoKind::Folder {
            return Err(WorkspaceError::FolderRepo(r.root.clone()));
        }
        let i = wts
            .iter()
            .position(|w| w.path == worktree)
            .ok_or_else(|| WorkspaceError::NotFound(worktree.to_owned()))?;
        if wts[i].is_main {
            return Err(WorkspaceError::MainWorktree(worktree.to_owned()));
        }
        if wts[i].branch != expect.branch || wts[i].head != expect.head {
            return Err(WorkspaceError::ChangedSinceConfirmed(worktree.to_owned()));
        }
        shared_branch(wts, &wts[i])?;
        wts.remove(i);
        state.status.remove(worktree);
        state.unpushed.remove(worktree);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wt(path: &str, branch: &str, is_main: bool) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            branch: Some(branch.to_owned()),
            head: "1".to_owned(),
            is_main,
            locked: false,
            prunable: false,
        }
    }

    /// Hardening R3: like git, the memory workspace refuses in the preview to delete a
    /// worktree whose branch another worktree has checked out.
    #[test]
    fn preview_refuses_branch_checked_out_elsewhere() {
        let ws = MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: PathBuf::from("/r/app"),
                kind: RepoKind::Git,
            },
            vec![
                wt("/r/app", "main", true),
                wt("/r/app-x", "x", false),
                wt("/r/app-y", "y", false),
            ],
        )]);
        assert!(ws.delete_preview(Path::new("/r/app-x")).is_ok());
        ws.checkout(Path::new("/r/app-y"), Some("x"), "1");
        assert_eq!(
            ws.delete_preview(Path::new("/r/app-x")),
            Err(WorkspaceError::BranchCheckedOutElsewhere {
                branch: "x".into(),
                worktree: PathBuf::from("/r/app-y"),
            })
        );
    }
}
