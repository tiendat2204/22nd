mod common;
use common::*;
use std::fs;
use std::path::Path;
use twenty2nd_client::workspace::{RepoKind, WorkspaceError};
use twenty2nd_git::cmd;
use twenty2nd_git::registry::Registry;

#[test]
fn git_env_disables_optional_locks_and_prompts() {
    let c = cmd::git(Path::new("/tmp"), &["status"]);
    let envs: Vec<_> = c
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .collect();
    let has = |k: &str, v: &str| envs.iter().any(|(a, b)| a == k && b.as_deref() == Some(v));
    assert!(has("GIT_OPTIONAL_LOCKS", "0"));
    assert!(has("GIT_TERMINAL_PROMPT", "0"));
    assert!(has("LC_ALL", "C"));
    assert!(has("GIT_PAGER", "cat"));
}

/// Final review M3: git run by these tests (the helpers and the library alike) never reads
/// the owner's global or system config: no hooks, signing, templates or fsmonitor from it.
#[test]
fn tests_never_read_the_owners_git_config() {
    let t = tmp();
    let repo = t.path().join("r");
    init_repo(&repo);
    let out = cmd::git(
        &repo,
        &["config", "--list", "--show-origin", "--show-scope"],
    )
    .output()
    .unwrap();
    assert!(out.status.success());
    let list = String::from_utf8_lossy(&out.stdout);
    for line in list.lines() {
        assert!(
            line.starts_with("local\t"),
            "config outside the test repo: {line}"
        );
    }
    #[cfg(unix)]
    {
        let home = std::env::var("HOME").unwrap();
        assert!(
            !home.is_empty() && dirs_home() != Some(home.clone()),
            "HOME must be a test dir, not the owner's: {home}"
        );
    }
}

/// The owner's home as the account database has it (not `$HOME`).
#[cfg(unix)]
fn dirs_home() -> Option<String> {
    // SAFETY: getpwuid returns a pointer into static storage or null; read at once.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_dir.is_null() {
            return None;
        }
        Some(
            std::ffi::CStr::from_ptr((*pw).pw_dir)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

#[test]
fn git_error_redacts_url_credentials() {
    assert_eq!(
        cmd::redact("fatal: https://u:tok@h/r"),
        "fatal: https://***@h/r"
    );
    assert_eq!(cmd::redact("ssh://tok@h:22/r x"), "ssh://***@h:22/r x");
    assert_eq!(cmd::redact("https://h/r no creds"), "https://h/r no creds");
}

#[test]
fn add_repo_normalizes_subdir_and_child_worktree() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let child = t.path().join("repo-child");
    sh(
        &repo,
        &["worktree", "add", "-q", "-b", "c", child.to_str().unwrap()],
    );
    let mut reg = Registry::load(&t.path().join("repos.json"));
    let a = reg.add(&repo.join("src")).unwrap();
    let b = reg.add(&child).unwrap();
    let c = reg.add(&repo).unwrap();
    assert_eq!(a.root, canon(&repo));
    assert_eq!(b.root, canon(&repo));
    assert_eq!(c.root, canon(&repo));
    assert_eq!(a.kind, RepoKind::Git);
    assert_eq!(a.name, "repo");
    assert_eq!(reg.repos().len(), 1);
}

#[test]
fn paths_with_spaces_and_vietnamese() {
    let t = tmp();
    let repo = t.path().join("Dự án 1");
    init_repo(&repo);
    let file = t.path().join("repos.json");
    let mut reg = Registry::load(&file);
    let r = reg.add(&repo).unwrap();
    assert_eq!(r.name, "Dự án 1");
    reg.save().unwrap();
    let again = Registry::load(&file);
    assert_eq!(again.repos(), reg.repos());
    assert_eq!(again.repos()[0].root, canon(&repo));
}

#[test]
fn add_bare_repo_is_refused() {
    let t = tmp();
    let bare = t.path().join("b.git");
    fs::create_dir_all(&bare).unwrap();
    sh(&bare, &["init", "-q", "--bare"]);
    let mut reg = Registry::load(&t.path().join("repos.json"));
    assert!(matches!(reg.add(&bare), Err(WorkspaceError::BareRepo(_))));
    assert!(reg.repos().is_empty());
}

#[test]
fn add_folder_is_folder_kind() {
    let t = tmp();
    let dir = t.path().join("notes");
    fs::create_dir_all(&dir).unwrap();
    let mut reg = Registry::load(&t.path().join("repos.json"));
    let r = reg.add(&dir).unwrap();
    assert_eq!(r.kind, RepoKind::Folder);
    assert_eq!(r.root, canon(&dir));
    assert_eq!(r.name, "notes");
}

#[test]
fn add_missing_path_is_not_found() {
    let t = tmp();
    let mut reg = Registry::load(&t.path().join("repos.json"));
    assert!(matches!(
        reg.add(&t.path().join("nope")),
        Err(WorkspaceError::NotFound(_))
    ));
}

#[test]
fn registry_round_trip() {
    let t = tmp();
    let repo = t.path().join("r");
    init_repo(&repo);
    let notes = t.path().join("n");
    fs::create_dir_all(&notes).unwrap();
    let file = t.path().join("sub/repos.json");
    let mut reg = Registry::load(&file);
    reg.add(&repo).unwrap();
    reg.add(&notes).unwrap();
    reg.save().unwrap();
    assert!(fs::read_to_string(&file)
        .unwrap()
        .contains("\"version\": 1"));
    let mut again = Registry::load(&file);
    assert_eq!(again.repos(), reg.repos());
    again.remove(&canon(&notes)).unwrap();
    assert_eq!(again.repos().len(), 1);
    assert!(matches!(
        again.remove(&canon(&notes)),
        Err(WorkspaceError::NotFound(_))
    ));
}

#[test]
fn corrupt_registry_is_backed_up() {
    let t = tmp();
    let file = t.path().join("repos.json");
    fs::write(&file, "{not json").unwrap();
    let reg = Registry::load(&file);
    assert!(reg.repos().is_empty());
    assert!(!file.exists());
    assert_eq!(
        fs::read_to_string(t.path().join("repos.json.bad")).unwrap(),
        "{not json"
    );
}

#[cfg(unix)]
#[test]
fn unreadable_registry_is_not_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    let file = t.path().join("repos.json");
    fs::write(&file, r#"{"version":1,"repos":[]}"#).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let mut reg = Registry::load(&file);
    let notes = t.path().join("n");
    fs::create_dir_all(&notes).unwrap();
    reg.add(&notes).unwrap();
    assert!(reg.save().is_err());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        r#"{"version":1,"repos":[]}"#
    );
}
