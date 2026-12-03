mod common;
use common::*;
use std::fs;
use twenty2nd_git::diffstat::diffstat;

#[test]
fn diffstat_real_repo() {
    let t = tmp();
    let repo = t.path().join("my repo");
    init_repo(&repo);
    commit_file(&repo, "m.txt", "a\nb\nc\n");
    fs::write(repo.join("m.txt"), "a\nB\nC\n").unwrap();
    let d = diffstat(&repo).unwrap();
    assert_eq!((d.files, d.insertions, d.deletions), (1, 2, 2));
}

#[test]
fn diffstat_clean_is_default() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    assert_eq!(diffstat(&repo).unwrap(), Default::default());
}

#[test]
fn diffstat_repo_without_head() {
    let t = tmp();
    let repo = t.path().join("empty");
    fs::create_dir(&repo).unwrap();
    sh(&repo, &["init", "-q"]);
    assert_eq!(diffstat(&repo).unwrap(), Default::default());
}

#[test]
fn diffstat_binary_rename_and_unicode_paths() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, "tệp tin.txt", "một\nhai\nba\nbốn\n");
    fs::write(repo.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
    sh(&repo, &["add", "bin.dat"]);
    sh(&repo, &["commit", "-q", "-m", "bin"]);
    fs::write(repo.join("bin.dat"), [0u8, 9, 9, 9, 9]).unwrap();
    sh(&repo, &["mv", "tệp tin.txt", "đổi tên.txt"]);
    let d = diffstat(&repo).unwrap();
    assert_eq!(d.files, 2);
    assert_eq!((d.insertions, d.deletions), (0, 0));
}

#[test]
fn diffstat_staged_counts_and_untracked_ignored() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, "x.txt", "1\n");
    fs::write(repo.join("x.txt"), "1\n2\n").unwrap();
    sh(&repo, &["add", "x.txt"]);
    fs::write(repo.join("new.txt"), "u\n").unwrap();
    let d = diffstat(&repo).unwrap();
    assert_eq!((d.files, d.insertions, d.deletions), (1, 1, 0));
}
