#![allow(dead_code)]
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use twenty2nd_git::cmd;

/// Git run by these tests, through the helpers below or the library, must not read the
/// owner's global or system config (hooks, signing, templates, fsmonitor) nor
/// `~/.config/git`: point the whole test process at an empty `HOME` and no global or system
/// config, once, before the first git runs (every test that runs git calls `tmp` or `sh`
/// first; Rust's env lock orders this against `Command::spawn` elsewhere).
pub fn isolate_git() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("git-test-home");
        fs::create_dir_all(&home).unwrap();
        std::env::set_var("HOME", &home);
        std::env::set_var("GIT_CONFIG_GLOBAL", twenty2nd_git::program::null_device());
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::remove_var("XDG_CONFIG_HOME");
    });
}

pub fn tmp() -> TempDir {
    isolate_git();
    // macOS keeps /tmp (short paths); Windows has no /tmp, so its temp dir.
    #[cfg(not(windows))]
    let root = std::path::PathBuf::from("/tmp");
    #[cfg(windows)]
    let root = std::env::temp_dir();
    tempfile::Builder::new()
        .prefix("t22-")
        .tempdir_in(root)
        .unwrap()
}

pub fn sh(cwd: &Path, args: &[&str]) -> String {
    isolate_git();
    let out = cmd::git(cwd, args)
        .env("GIT_CONFIG_GLOBAL", twenty2nd_git::program::null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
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

/// What the crate reports for `p`: canonical, never a `\\?\` path on Windows.
pub fn canon(p: &Path) -> PathBuf {
    twenty2nd_git::pathnorm::canonicalize(p).unwrap()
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
