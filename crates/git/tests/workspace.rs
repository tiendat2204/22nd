mod common;
use common::*;
use std::fs;
use twenty2nd_client::workspace::{BranchSource, RepoKind, Workspace, WorkspaceError};
use twenty2nd_git::git_workspace::GitWorkspace;

#[test]
fn workspace_end_to_end() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let file = t.path().join("data/repos.json");
    let ws = GitWorkspace::open(file.clone());
    let r = ws.add_repo(&repo.join("src")).unwrap();
    assert_eq!(r.root, canon(&repo));
    let child = ws
        .create_worktree(
            &r.root,
            &BranchSource::New {
                name: "t".into(),
                base: None,
            },
        )
        .unwrap();
    let st = ws.status(&child.path).unwrap();
    assert_eq!((st.dirty_files, st.branch.as_deref()), (0, Some("t")));
    let p = ws.delete_preview(&child.path).unwrap();
    assert_eq!((p.dirty_files, p.unpushed_commits), (0, 0));
    assert!(ws.branches(&r.root).unwrap().contains(&"t".to_owned()));
    ws.delete_worktree(&r.root, &child.path, &p.expect())
        .unwrap();
    assert_eq!(ws.worktrees(&r.root).unwrap().len(), 1);

    let again = GitWorkspace::open(file);
    assert_eq!(again.repos(), vec![r.clone()]);
    again.remove_repo(&r.root).unwrap();
    assert!(GitWorkspace::open(t.path().join("data/repos.json"))
        .repos()
        .is_empty());
    assert!(repo.exists());
}

#[test]
fn folder_repo_has_single_worktree_and_no_status() {
    let t = tmp();
    let dir = t.path().join("notes");
    fs::create_dir_all(&dir).unwrap();
    let ws = GitWorkspace::open(t.path().join("repos.json"));
    let r = ws.add_repo(&dir).unwrap();
    assert_eq!(r.kind, RepoKind::Folder);
    let w = ws.worktrees(&r.root).unwrap();
    assert_eq!(w.len(), 1);
    assert!(w[0].is_main && w[0].branch.is_none() && w[0].head.is_empty());
    assert!(matches!(
        ws.status(&r.root),
        Err(WorkspaceError::FolderRepo(_))
    ));
    assert!(matches!(
        ws.create_worktree(
            &r.root,
            &BranchSource::New {
                name: "x".into(),
                base: None
            }
        ),
        Err(WorkspaceError::FolderRepo(_))
    ));
    assert!(matches!(
        ws.delete_preview(&r.root),
        Err(WorkspaceError::FolderRepo(_))
    ));
    assert!(matches!(
        ws.delete_worktree(
            &r.root,
            &r.root,
            &twenty2nd_client::workspace::DeleteExpect {
                branch: None,
                head: String::new(),
            }
        ),
        Err(WorkspaceError::FolderRepo(_))
    ));
}
