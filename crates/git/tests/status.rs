mod common;
use common::*;
use std::fs;
use twenty2nd_git::status::status;
use twenty2nd_git::worktree;

#[test]
fn list_main_and_child() {
    let t = tmp();
    let repo = t.path().join("my repo");
    init_repo(&repo);
    let child = t.path().join("child");
    sh(
        &repo,
        &["worktree", "add", "-q", "-b", "c", child.to_str().unwrap()],
    );
    let l = worktree::list(&repo).unwrap();
    assert_eq!(l.len(), 2);
    assert!(l[0].is_main);
    assert_eq!(l[0].path, canon(&repo));
    assert_eq!(l[0].branch.as_deref(), Some("main"));
    assert!(!l[1].is_main);
    assert_eq!(l[1].path, canon(&child));
    assert_eq!(l[1].branch.as_deref(), Some("c"));
    assert_eq!(l[1].head.len(), 40);
}

#[test]
fn status_counts_dirty_and_untracked() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    fs::write(repo.join("a.txt"), "changed").unwrap();
    fs::create_dir(repo.join("new dir")).unwrap();
    fs::write(repo.join("new dir/x"), "1").unwrap();
    fs::write(repo.join("new dir/y"), "2").unwrap();
    let st = status(&repo).unwrap();
    assert_eq!(st.dirty_files, 3);
    assert_eq!(st.branch.as_deref(), Some("main"));
}

#[test]
fn status_ahead_behind() {
    let t = tmp();
    let repo = repo_with_remote(t.path());
    // Another clone pushes 2 commits; we commit 1 locally.
    let other = t.path().join("other");
    sh(
        t.path(),
        &[
            "clone",
            "-q",
            t.path().join("remote.git").to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    sh(&other, &["config", "user.name", "t"]);
    sh(&other, &["config", "user.email", "t@t"]);
    commit_file(&other, "o1", "1");
    commit_file(&other, "o2", "2");
    sh(&other, &["push", "-q"]);
    commit_file(&repo, "l1", "1");
    sh(&repo, &["fetch", "-q"]);
    let st = status(&repo).unwrap();
    assert!(st.has_upstream);
    assert_eq!((st.ahead, st.behind), (1, 2));
    assert_eq!(st.dirty_files, 0);
}

#[test]
fn status_detached_head() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    sh(&repo, &["checkout", "-q", "--detach"]);
    let st = status(&repo).unwrap();
    assert_eq!(st.branch, None);
}

#[test]
fn status_no_upstream() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let st = status(&repo).unwrap();
    assert!(!st.has_upstream);
    assert_eq!((st.ahead, st.behind), (0, 0));
}
