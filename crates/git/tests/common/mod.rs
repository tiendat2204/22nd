#![allow(dead_code)]
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use twenty2nd_git::cmd;

pub fn tmp() -> TempDir {
    tempfile::Builder::new()
        .prefix("t22-")
        .tempdir_in("/tmp")
        .unwrap()
}

pub fn sh(cwd: &Path, args: &[&str]) -> String {
    let out = cmd::git(cwd, args).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    sh(dir, &["init", "-q", "-b", "main"]);
    sh(dir, &["config", "user.name", "t"]);
    sh(dir, &["config", "user.email", "t@t"]);
    fs::write(dir.join("a.txt"), "a").unwrap();
    fs::write(dir.join("b.txt"), "b").unwrap();
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/s.txt"), "s").unwrap();
    sh(dir, &["add", "."]);
    sh(dir, &["commit", "-q", "-m", "init"]);
}

pub fn commit_file(dir: &Path, name: &str, body: &str) {
    fs::write(dir.join(name), body).unwrap();
    sh(dir, &["add", "."]);
    sh(dir, &["commit", "-q", "-m", name]);
}

pub fn canon(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap()
}

/// Repo at `<t>/repo` with a bare remote `<t>/remote.git` as `origin`, main pushed.
pub fn repo_with_remote(t: &Path) -> PathBuf {
    let repo = t.join("repo");
    init_repo(&repo);
    let remote = t.join("remote.git");
    fs::create_dir_all(&remote).unwrap();
    sh(&remote, &["init", "-q", "--bare", "-b", "main"]);
    sh(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    sh(&repo, &["push", "-q", "-u", "origin", "main"]);
    repo
}
