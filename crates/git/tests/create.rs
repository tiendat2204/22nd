mod common;
use common::*;
use std::fs;
use std::path::Path;
use twenty2nd_client::workspace::{BranchSource, WorkspaceError};
use twenty2nd_git::worktree;

#[test]
fn child_path_is_sibling_and_sanitized() {
    let t = tmp();
    let repo = t.path().join("app");
    fs::create_dir(&repo).unwrap();
    let p = worktree::child_path(&repo, "feat/x y");
    assert_eq!(p, t.path().join("app-feat-x-y"));
    fs::create_dir(&p).unwrap();
    assert_eq!(
        worktree::child_path(&repo, "feat/x y"),
        t.path().join("app-feat-x-y-2")
    );
    assert_eq!(
        worktree::child_path(Path::new("/w/app"), "feat/x y"),
        Path::new("/w/app-feat-x-y")
    );
}

#[test]
fn create_new_branch_places_sibling() {
    let t = tmp();
    let repo = t.path().join("Dự án");
    init_repo(&repo);
    let w = worktree::create(
        &repo,
        &BranchSource::New {
            name: "x".into(),
            base: None,
        },
    )
    .unwrap();
    assert!(w.path.is_dir());
    assert_eq!(w.path, canon(&t.path().join("Dự án-x")));
    assert_eq!(w.branch.as_deref(), Some("x"));
    assert!(!w.is_main);
    assert!(sh(&repo, &["branch", "--list", "x"]).contains('x'));
}

#[test]
fn create_new_branch_from_base() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    sh(&repo, &["tag", "base1"]);
    commit_file(&repo, "later", "1");
    let w = worktree::create(
        &repo,
        &BranchSource::New {
            name: "nb".into(),
            base: Some("base1".into()),
        },
    )
    .unwrap();
    assert!(!w.path.join("later").exists());
    assert!(w.path.join("a.txt").exists());
}

#[test]
fn create_from_existing_local_branch() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    sh(&repo, &["branch", "feat/l"]);
    let w = worktree::create(
        &repo,
        &BranchSource::Existing {
            name: "feat/l".into(),
        },
    )
    .unwrap();
    assert_eq!(w.branch.as_deref(), Some("feat/l"));
    assert_eq!(w.path, canon(&t.path().join("repo-feat-l")));
}

#[test]
fn create_from_remote_only_branch_tracks() {
    let t = tmp();
    let repo = repo_with_remote(t.path());
    sh(&repo, &["branch", "r"]);
    sh(&repo, &["push", "-q", "origin", "r"]);
    sh(&repo, &["branch", "-D", "r"]);
    sh(&repo, &["fetch", "-q"]);
    let w = worktree::create(&repo, &BranchSource::Existing { name: "r".into() }).unwrap();
    assert_eq!(w.branch.as_deref(), Some("r"));
    let up = sh(&w.path, &["rev-parse", "--abbrev-ref", "r@{upstream}"]);
    assert_eq!(up.trim(), "origin/r");
}

#[test]
fn create_with_branch_checked_out_elsewhere_errors() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let err = worktree::create(
        &repo,
        &BranchSource::Existing {
            name: "main".into(),
        },
    )
    .unwrap_err();
    match err {
        WorkspaceError::Git { stderr, .. } => assert!(stderr.contains("already"), "{stderr}"),
        e => panic!("{e:?}"),
    }
}

#[test]
fn branches_lists_local_and_remote() {
    let t = tmp();
    let repo = repo_with_remote(t.path());
    sh(&repo, &["branch", "loc"]);
    sh(&repo, &["branch", "r"]);
    sh(&repo, &["push", "-q", "origin", "r", "loc"]);
    sh(&repo, &["branch", "-D", "r"]);
    sh(&repo, &["remote", "set-head", "origin", "main"]);
    let b = worktree::branches(&repo).unwrap();
    assert_eq!(b, vec!["loc", "main", "r"]);
}
