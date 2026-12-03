mod common;
use common::*;
use std::fs;
use twenty2nd_client::workspace::{BranchSource, WorkspaceError};
use twenty2nd_git::worktree;

fn child(repo: &std::path::Path, name: &str) -> std::path::PathBuf {
    worktree::create(
        repo,
        &BranchSource::New {
            name: name.into(),
            base: None,
        },
    )
    .unwrap()
    .path
}

#[test]
fn delete_preview_counts_dirty() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    fs::write(w.join("a.txt"), "m").unwrap();
    fs::write(w.join("b.txt"), "m").unwrap();
    fs::write(w.join("new.txt"), "n").unwrap();
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!(p.dirty_files, 3);
    assert_eq!(p.branch.as_deref(), Some("x"));
    assert_eq!(p.unpushed_commits, 0);
}

#[test]
fn delete_preview_counts_unpushed() {
    let t = tmp();
    let repo = repo_with_remote(t.path());
    let w = child(&repo, "x");
    commit_file(&w, "c1", "1");
    commit_file(&w, "c2", "2");
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!(p.unpushed_commits, 2);
    assert_eq!(p.dirty_files, 0);
}

#[test]
fn delete_dirty_worktree_removes_dir_and_branch() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    fs::write(w.join("a.txt"), "dirty").unwrap();
    fs::write(w.join("untracked"), "u").unwrap();
    commit_file(&w, "c", "1");
    fs::write(w.join("a.txt"), "dirty2").unwrap();
    worktree::delete(&repo, &w, &worktree::delete_preview(&w).unwrap().expect()).unwrap();
    assert!(!w.exists());
    assert!(sh(&repo, &["branch", "--list", "x"]).trim().is_empty());
    assert_eq!(worktree::list(&repo).unwrap().len(), 1);
}

#[test]
fn delete_main_worktree_is_refused() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let main = canon(&repo);
    assert!(matches!(
        worktree::delete(
            &repo,
            &main,
            &worktree::delete_preview(&main).unwrap().expect()
        ),
        Err(WorkspaceError::MainWorktree(_))
    ));
    assert!(repo.exists());
}

#[test]
fn delete_detached_worktree_skips_branch() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = t.path().join("det");
    sh(
        &repo,
        &["worktree", "add", "-q", "--detach", w.to_str().unwrap()],
    );
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!((p.branch, p.unpushed_commits), (None, 0));
    worktree::delete(&repo, &w, &worktree::delete_preview(&w).unwrap().expect()).unwrap();
    assert!(!w.exists());
    assert!(sh(&repo, &["branch", "--list", "main"]).contains("main"));
}

#[test]
fn delete_locked_worktree() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    sh(&repo, &["worktree", "lock", w.to_str().unwrap()]);
    worktree::delete(&repo, &w, &worktree::delete_preview(&w).unwrap().expect()).unwrap();
    assert!(!w.exists());
    assert!(sh(&repo, &["branch", "--list", "x"]).trim().is_empty());
}

#[test]
fn preview_counts_detached_commits() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = t.path().join("det");
    sh(
        &repo,
        &["worktree", "add", "-q", "--detach", w.to_str().unwrap()],
    );
    commit_file(&w, "d1", "1");
    commit_file(&w, "d2", "2");
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!(p.branch, None);
    assert_eq!(p.unpushed_commits, 2);
}

#[test]
fn delete_does_not_prune_other_worktrees() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let a = child(&repo, "a");
    let b = child(&repo, "b");
    let moved = t.path().join("b-moved");
    fs::rename(&b, &moved).unwrap();
    worktree::delete(&repo, &a, &worktree::delete_preview(&a).unwrap().expect()).unwrap();
    fs::rename(&moved, &b).unwrap();
    let l = worktree::list(&repo).unwrap();
    assert!(l.iter().any(|w| w.path == b), "{l:?}");
    assert!(!l.iter().any(|w| w.prunable));
}

#[test]
fn delete_refuses_when_branch_changed_after_preview() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    // Another branch with a commit nobody else has.
    sh(&w, &["switch", "-q", "-c", "precious"]);
    commit_file(&w, "unique", "1");
    sh(&w, &["switch", "-q", "x"]);
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!(p.branch.as_deref(), Some("x"));
    // An agent switches the worktree while the dialog is open.
    sh(&w, &["switch", "-q", "precious"]);
    assert!(matches!(
        worktree::delete(&repo, &w, &p.expect()),
        Err(WorkspaceError::ChangedSinceConfirmed(_))
    ));
    assert!(w.exists());
    assert!(sh(&repo, &["branch", "--list", "precious"]).contains("precious"));
    assert!(sh(&repo, &["branch", "--list", "x"]).contains('x'));
}

#[test]
fn delete_refuses_when_head_moved_after_preview() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    let p = worktree::delete_preview(&w).unwrap();
    commit_file(&w, "late", "1");
    assert!(matches!(
        worktree::delete(&repo, &w, &p.expect()),
        Err(WorkspaceError::ChangedSinceConfirmed(_))
    ));
    assert!(w.exists());
    // A fresh preview confirms the new state and deletes.
    let p = worktree::delete_preview(&w).unwrap();
    worktree::delete(&repo, &w, &p.expect()).unwrap();
    assert!(!w.exists());
}

#[test]
fn delete_refuses_detached_worktree_whose_head_moved() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = t.path().join("det");
    sh(
        &repo,
        &["worktree", "add", "-q", "--detach", w.to_str().unwrap()],
    );
    let p = worktree::delete_preview(&w).unwrap();
    assert_eq!(p.branch, None);
    commit_file(&w, "late", "1");
    assert!(matches!(
        worktree::delete(&repo, &w, &p.expect()),
        Err(WorkspaceError::ChangedSinceConfirmed(_))
    ));
    assert!(w.exists());
}

#[test]
fn branch_deleted_only_at_the_confirmed_commit() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    let confirmed = sh(&w, &["rev-parse", "HEAD"]).trim().to_owned();
    // A commit lands on the branch after the check.
    commit_file(&w, "late", "1");
    // Detach so no worktree has `x` checked out (that alone would refuse the delete).
    sh(&w, &["switch", "-q", "--detach"]);
    assert!(matches!(
        worktree::delete_branch_at(&repo, "x", &confirmed),
        Err(WorkspaceError::ChangedSinceConfirmed(_))
    ));
    assert!(sh(&repo, &["branch", "--list", "x"]).contains('x'));
    let now = sh(&w, &["rev-parse", "HEAD"]).trim().to_owned();
    worktree::delete_branch_at(&repo, "x", &now).unwrap();
    assert!(sh(&repo, &["branch", "--list", "x"]).trim().is_empty());
}

#[test]
fn delete_refuses_branch_checked_out_in_another_worktree() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    commit_file(&w, "only-on-x", "1");
    let p = worktree::delete_preview(&w).unwrap();
    // After the preview, a second worktree checks out the same branch (as
    // `worktree add --force` allows): the delete itself re-checks.
    let other = t.path().join("other");
    sh(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "--force",
            other.to_str().unwrap(),
            "x",
        ],
    );
    match worktree::delete(&repo, &w, &p.expect()) {
        Err(WorkspaceError::BranchCheckedOutElsewhere { branch, worktree }) => {
            assert_eq!(branch, "x");
            assert_eq!(worktree, canon(&other));
        }
        r => panic!("expected BranchCheckedOutElsewhere, got {r:?}"),
    }
    // Nothing was removed: both worktrees and the branch survive.
    assert!(w.exists());
    assert!(other.exists());
    assert!(sh(&repo, &["branch", "--list", "x"]).contains('x'));
    assert_eq!(worktree::list(&repo).unwrap().len(), 3);
}

#[test]
fn preview_refuses_branch_checked_out_in_another_worktree() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let w = child(&repo, "x");
    let other = t.path().join("other");
    sh(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "--force",
            other.to_str().unwrap(),
            "x",
        ],
    );
    // Visible in the preview, before the app stops any terminal: from either worktree.
    for (wt, elsewhere) in [(&w, canon(&other)), (&other, canon(&w))] {
        match worktree::delete_preview(wt) {
            Err(WorkspaceError::BranchCheckedOutElsewhere { branch, worktree }) => {
                assert_eq!(branch, "x");
                assert_eq!(worktree, elsewhere);
            }
            r => panic!("expected BranchCheckedOutElsewhere, got {r:?}"),
        }
    }
    // A detached second worktree is no conflict.
    sh(&other, &["switch", "-q", "--detach"]);
    assert_eq!(
        worktree::delete_preview(&w).unwrap().branch.as_deref(),
        Some("x")
    );
}

/// Final review I1: removal deletes everything in the worktree, so the preview must also
/// count ignored files (`.env`, build output) and nested repos with work of their own.
#[test]
fn delete_preview_counts_ignored_files_and_nested_repos() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, ".gitignore", ".env\ntarget/\n");
    let w = child(&repo, "x");
    fs::write(w.join(".env"), "SECRET=1").unwrap();
    fs::create_dir_all(w.join("target/debug")).unwrap();
    fs::write(w.join("target/debug/a"), "a").unwrap();
    fs::write(w.join("target/debug/b"), "b").unwrap();
    // A nested repo (an agent's scratch clone) with an uncommitted file and a local commit.
    let nested = w.join("scratch");
    init_repo(&nested);
    fs::write(nested.join("wip.txt"), "w").unwrap();
    // A clean nested repo inside an untracked directory.
    init_repo(&w.join("vendor/clean"));
    fs::write(w.join("new.txt"), "n").unwrap();

    let p = worktree::delete_preview(&w).unwrap();
    // `new.txt` only: nested repos are reported on their own, not as one untracked file.
    assert_eq!(p.dirty_files, 1);
    // `.env` is a file; `target/` is one folder (its contents are not walked).
    assert_eq!((p.ignored_files, p.ignored_folders), (1, 1));
    assert!(p.ignored_examples.contains(&".env".to_owned()));
    let nested: Vec<_> = p
        .nested_repos
        .iter()
        .map(|n| {
            (
                n.path.to_string_lossy().into_owned(),
                n.dirty_files,
                n.unpushed_commits,
            )
        })
        .collect();
    assert_eq!(
        nested,
        vec![
            ("scratch".to_owned(), 1, 1),
            ("vendor/clean".to_owned(), 0, 1)
        ]
    );
}
