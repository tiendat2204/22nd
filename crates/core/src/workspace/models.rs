//! What the frontend draws, built from the workspace: the sidebar and status-line models, a
//! tab's bar cell, the launcher's input, the pane header's fit and texts.

use std::path::Path;

use crate::workspace::core::WorkspaceCore;

/// A path's last component (the whole path when it has none).
pub fn dir_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl WorkspaceCore {
    /// `(repo name, branch, dirty)` for a worktree's pane headers.
    pub fn header_parts(&self, wt: &Path) -> (String, Option<String>, bool) {
        match self.snapshot.find(wt) {
            Some((r, w)) => (
                r.repo.name.clone(),
                w.worktree.branch.clone(),
                w.status.as_ref().is_some_and(|s| s.dirty_files > 0),
            ),
            None => (dir_name(wt), None, false),
        }
    }
}
