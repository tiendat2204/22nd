//! Add repo through the folder picker (`Features::folder_picker`): the command and the
//! sidebar ask for the picker, Add repo by path… opens the band, and picked folders are added
//! (or refused with the band's error).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use twenty2nd_client::workspace::{
    BranchSource, DeleteExpect, DeletePreview, Repo, Workspace, WorkspaceError, Worktree,
    WorktreeStatus,
};
use twenty2nd_client::MemoryWorkspace;

use super::rig::{memory_ws, Rig};
use crate::commands::Command;
use crate::features::Features;
use crate::models::sidebar::SidebarAction;
use crate::workspace::dialogs_flow::Dialog;

const PICKER: Features = Features {
    folder_picker: true,
    ..Features::NONE
};

/// The memory workspace, except that a path under `/bad` is not found (as git's registry
/// says of a missing folder).
struct Refusing(Arc<MemoryWorkspace>);

impl Workspace for Refusing {
    fn repos(&self) -> Vec<Repo> {
        self.0.repos()
    }
    fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError> {
        if path.starts_with("/bad") {
            return Err(WorkspaceError::NotFound(path.to_owned()));
        }
        self.0.add_repo(path)
    }
    fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError> {
        self.0.remove_repo(root)
    }
    fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
        self.0.worktrees(repo)
    }
    fn status(&self, wt: &Path) -> Result<WorktreeStatus, WorkspaceError> {
        self.0.status(wt)
    }
    fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError> {
        self.0.branches(repo)
    }
    fn create_worktree(&self, repo: &Path, s: &BranchSource) -> Result<Worktree, WorkspaceError> {
        self.0.create_worktree(repo, s)
    }
    fn delete_preview(&self, wt: &Path) -> Result<DeletePreview, WorkspaceError> {
        self.0.delete_preview(wt)
    }
    fn delete_worktree(
        &self,
        repo: &Path,
        wt: &Path,
        expect: &DeleteExpect,
    ) -> Result<(), WorkspaceError> {
        self.0.delete_worktree(repo, wt, expect)
    }
}

fn rig() -> (Rig, Arc<MemoryWorkspace>) {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.core.set_features(PICKER);
    r.core.ws = Arc::new(Refusing(Arc::clone(&ws)));
    (r, ws)
}

fn has_repo(ws: &MemoryWorkspace, root: &str) -> bool {
    ws.repos().iter().any(|r| r.root == Path::new(root))
}

#[test]
fn add_repo_asks_for_the_picker_and_opens_no_band() {
    let (mut r, _) = rig();
    let fx = r.run(Command::AddRepo);
    assert!(fx.pick_folders);
    assert!(r.core.dialog.is_none());
    let fx = r.core.sidebar_action(SidebarAction::AddRepo);
    assert!(fx.pick_folders);
    assert!(r.core.dialog.is_none());
}

#[test]
fn add_repo_by_path_opens_the_band() {
    let (mut r, _) = rig();
    let fx = r.run(Command::AddRepoByPath);
    assert!(!fx.pick_folders);
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
}

#[test]
fn without_the_flag_add_repo_opens_the_band_and_by_path_does_nothing() {
    let mut r = Rig::new();
    let fx = r.run(Command::AddRepo);
    assert!(!fx.pick_folders);
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
    r.core.dialog = None;
    r.run(Command::AddRepoByPath);
    assert!(r.core.dialog.is_none());
}

#[test]
fn picked_folders_are_added_and_the_last_is_selected() {
    let (mut r, ws) = rig();
    r.core
        .add_picked_repos(vec![PathBuf::from("/r/lib"), PathBuf::from("/r/web")]);
    assert!(r.core.adding_picked());
    r.until(|c| !c.adding_picked());
    r.until(|c| c.layout.selected.as_deref() == Some(Path::new("/r/web")));
    assert!(has_repo(&ws, "/r/lib") && has_repo(&ws, "/r/web"));
    assert!(r.core.dialog.is_none());
    assert_eq!(r.core.message, None);
}

#[test]
fn a_refused_folder_opens_the_band_with_its_path_and_error() {
    let (mut r, ws) = rig();
    let before = ws.repos().len();
    r.core.add_picked_repos(vec![PathBuf::from("/bad/x")]);
    r.until(|c| !c.adding_picked());
    let Some(Dialog::AddRepo { input, error, .. }) = &r.core.dialog else {
        panic!("the band opens")
    };
    assert_eq!(input, "/bad/x");
    assert_eq!(error.as_deref(), Some("not found: /bad/x"));
    assert_eq!(ws.repos().len(), before);
}

#[test]
fn further_refusals_are_warnings_and_the_good_ones_still_add() {
    let (mut r, ws) = rig();
    r.core.add_picked_repos(vec![
        PathBuf::from("/bad/a"),
        PathBuf::from("/r/ok"),
        PathBuf::from("/bad/b"),
    ]);
    r.until(|c| !c.adding_picked());
    assert!(matches!(&r.core.dialog, Some(Dialog::AddRepo { input, .. }) if input == "/bad/a"));
    assert_eq!(
        r.core.message.as_deref(),
        Some("Could not add /bad/b: not found: /bad/b")
    );
    assert!(has_repo(&ws, "/r/ok"));
}

#[test]
fn nothing_picked_adds_nothing() {
    let (mut r, ws) = rig();
    let before = ws.repos().len();
    r.core.add_picked_repos(Vec::new());
    assert!(!r.core.adding_picked());
    r.tick();
    assert_eq!(ws.repos().len(), before);
    assert!(r.core.dialog.is_none());
}
