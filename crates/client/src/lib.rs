//! What the 22nd app codes against: the `Backend` that owns terminal sessions (in-process or
//! the daemon) and the `Workspace` of repos and worktrees (in-memory fake or git).

pub mod backend;
#[cfg(unix)]
pub mod daemon;
#[cfg(unix)]
pub mod hook;
pub mod in_process;
pub mod reports;
pub mod workspace;

pub use backend::{
    Backend, ConnectionState, NoSuchSession, SearchPoll, SearchResult, TaggedError, Wakeup,
};
pub use in_process::InProcessBackend;
pub use reports::ReportCache;
pub use workspace::{
    BranchSource, DeletePreview, MemoryWorkspace, NestedRepo, Repo, RepoKind, Workspace,
    WorkspaceError, Worktree, WorktreeStatus,
};
