#![cfg(unix)]
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use twenty2nd_accounts::link::{is_private, relink, sync_links, SyncReport};
use twenty2nd_accounts::{AccountError, Tool};

/// Temp tree: `<tmp>/shared` (fake `~/.claude`) and `<tmp>/account` (account dir).
struct Fixture {
    _tmp: TempDir,
    shared: PathBuf,
    account: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let shared = tmp.path().join("shared");
    let account = tmp.path().join("account");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&account).unwrap();
    for f in [
        "CLAUDE.md",
        "RTK.md",
        "settings.json",
        ".claude.json",
        "policy-limits.json.stamp.json",
        "x.lock",
        "a.tmp.1",
    ] {
        fs::write(shared.join(f), format!("shared {f}")).unwrap();
    }
    for d in ["skills", "projects", "sessions"] {
        fs::create_dir(shared.join(d)).unwrap();
        fs::write(shared.join(d).join("inner.txt"), d).unwrap();
    }
    Fixture {
        _tmp: tmp,
        shared,
        account,
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Every path under `root` (not following links) with its kind and content.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            if meta.file_type().is_symlink() {
                out.insert(rel, format!("link {:?}", fs::read_link(&path).unwrap()));
            } else if meta.is_dir() {
                out.insert(rel, "dir".into());
                stack.push(path);
            } else {
                out.insert(rel, format!("file {}", fs::read_to_string(&path).unwrap()));
            }
        }
    }
    out
}

#[test]
fn links_everything_but_private() {
    let f = fixture();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(
        report.linked,
        names(&["CLAUDE.md", "RTK.md", "projects", "settings.json", "skills"])
    );
    assert_eq!(report.unchanged, 0);
    assert!(report.pruned.is_empty());
    assert!(report.diverged.is_empty());
    assert!(!report.shared_missing);
    for name in &report.linked {
        let link = f.account.join(name);
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        let target = fs::read_link(&link).unwrap();
        assert!(target.is_absolute());
        assert_eq!(target, f.shared.join(name));
    }
    for private in [
        ".claude.json",
        "sessions",
        "policy-limits.json.stamp.json",
        "x.lock",
        "a.tmp.1",
    ] {
        assert!(
            fs::symlink_metadata(f.account.join(private)).is_err(),
            "{private} must not be linked"
        );
    }
    // Reading through a link reaches the shared content.
    assert_eq!(
        fs::read_to_string(f.account.join("CLAUDE.md")).unwrap(),
        "shared CLAUDE.md"
    );
}

#[test]
fn private_lists_match_spec() {
    let claude_private = [
        ".claude.json",
        ".claude.json.backup",
        ".credentials.json",
        ".anthropic",
        "config.json",
        "backups",
        "cache",
        "daemon",
        "daemon.log",
        "downloads",
        "ide",
        "sessions",
        "state",
        "statsig",
        "telemetry",
        "mcp-needs-auth-cache.json",
        "stats-cache.json",
        ".last-cleanup",
        ".last-update-result.json",
        ".DS_Store",
        // prefixes
        "policy-limits.json",
        "policy-limits.json.stamp.json",
        "remote-settings.json",
        "remote-settings.json.etag",
        // suffix
        "settings.json.lock",
        "x.lock",
        // contains .tmp
        "settings.json.tmp.123",
        "a.tmp",
    ];
    for name in claude_private {
        assert!(is_private(Tool::Claude, name), "claude {name} is private");
    }
    let codex_private = [
        "auth.json",
        "installation_id",
        "models_cache.json",
        "version.json",
        "log",
        "tmp",
        ".tmp",
        "app-server-control",
        "app-server-daemon",
        "ipc",
        "session_index.jsonl",
        ".personality_migration",
        ".sandbox_migration",
        "chrome-native-hosts-v2.json",
        ".DS_Store",
        // prefix
        ".codex-global-state.json",
        ".codex-global-state.json.bak",
        // suffixes
        "state_5.sqlite",
        "state_5.sqlite-wal",
        "state_5.sqlite-shm",
        "x.lock",
        // contains .tmp
        "config.toml.tmp.9",
    ];
    for name in codex_private {
        assert!(is_private(Tool::Codex, name), "codex {name} is private");
    }
    for name in [
        "CLAUDE.md",
        "RTK.md",
        "settings.json",
        "skills",
        "plugins",
        "hooks",
        "projects",
        "history.jsonl",
        "plans",
        "todos",
    ] {
        assert!(!is_private(Tool::Claude, name), "claude {name} is shared");
    }
    for name in [
        "CLAUDE.md",
        "config.toml",
        "AGENTS.md",
        "memories",
        "sessions",
        "hooks.json",
        "skills",
        "rules",
        "plugins",
        "history.jsonl",
    ] {
        assert!(!is_private(Tool::Codex, name), "codex {name} is shared");
    }
    assert!(is_private(Tool::Claude, "sessions"));
    assert!(!is_private(Tool::Codex, "sessions"));
}

#[test]
fn second_sync_is_noop() {
    let f = fixture();
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    let before = snapshot(&f.account);
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert!(report.linked.is_empty());
    assert_eq!(report.unchanged, 5);
    assert_eq!(
        report,
        SyncReport {
            unchanged: 5,
            ..SyncReport::default()
        }
    );
    assert_eq!(snapshot(&f.account), before);
}

#[test]
fn new_shared_entry_is_linked_on_next_sync() {
    let f = fixture();
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    fs::create_dir(f.shared.join("agents")).unwrap();
    fs::write(f.shared.join("keybindings.json"), "{}").unwrap();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(report.linked, names(&["agents", "keybindings.json"]));
    assert_eq!(report.unchanged, 5);
    assert_eq!(
        fs::read_link(f.account.join("keybindings.json")).unwrap(),
        f.shared.join("keybindings.json")
    );
}

#[test]
fn dangling_link_is_pruned() {
    let f = fixture();
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    fs::remove_file(f.shared.join("RTK.md")).unwrap();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(report.pruned, names(&["RTK.md"]));
    assert_eq!(report.unchanged, 4);
    assert!(fs::symlink_metadata(f.account.join("RTK.md")).is_err());
}

#[test]
fn link_to_other_shared_entry_is_repointed() {
    let f = fixture();
    symlink(f.shared.join("RTK.md"), f.account.join("CLAUDE.md")).unwrap();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert!(report.linked.contains(&"CLAUDE.md".to_string()));
    assert_eq!(
        fs::read_link(f.account.join("CLAUDE.md")).unwrap(),
        f.shared.join("CLAUDE.md")
    );
}

#[test]
fn foreign_symlink_is_reported_not_replaced() {
    let f = fixture();
    let elsewhere = f.account.parent().unwrap().join("elsewhere.md");
    fs::write(&elsewhere, "mine").unwrap();
    symlink(&elsewhere, f.account.join("CLAUDE.md")).unwrap();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(report.diverged, names(&["CLAUDE.md"]));
    assert_eq!(
        fs::read_link(f.account.join("CLAUDE.md")).unwrap(),
        elsewhere
    );
}

#[test]
fn regular_file_in_place_of_link_is_reported_not_replaced() {
    let f = fixture();
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    // The tool saved settings.json via temp + rename over the link.
    let tmp = f.account.join("settings.json.tmp.1");
    fs::write(&tmp, "local").unwrap();
    fs::rename(&tmp, f.account.join("settings.json")).unwrap();
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(report.diverged, names(&["settings.json"]));
    assert!(report.linked.is_empty());
    assert_eq!(report.unchanged, 4);
    let meta = fs::symlink_metadata(f.account.join("settings.json")).unwrap();
    assert!(meta.is_file());
    assert_eq!(
        fs::read_to_string(f.account.join("settings.json")).unwrap(),
        "local"
    );
    assert_eq!(
        fs::read_to_string(f.shared.join("settings.json")).unwrap(),
        "shared settings.json"
    );
}

#[test]
fn missing_shared_dir_changes_nothing() {
    let f = fixture();
    fs::write(f.account.join(".claude.json"), "{}").unwrap();
    let gone = f.shared.parent().unwrap().join("no-such-dir");
    let before = snapshot(&f.account);
    let report = sync_links(Tool::Claude, &gone, &f.account).unwrap();
    assert_eq!(
        report,
        SyncReport {
            shared_missing: true,
            ..SyncReport::default()
        }
    );
    assert_eq!(snapshot(&f.account), before);

    // A shared path that is a regular file counts as missing too.
    let file = f.shared.join("CLAUDE.md");
    let report = sync_links(Tool::Claude, &file, &f.account).unwrap();
    assert!(report.shared_missing);
    assert_eq!(snapshot(&f.account), before);
}

#[test]
fn shared_tree_is_never_modified() {
    let f = fixture();
    let before = snapshot(&f.shared);
    for _ in 0..3 {
        sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    }
    // Writing through the account dir never happens in sync; only the tree shape
    // and contents of shared matter here.
    assert_eq!(snapshot(&f.shared), before);
}

#[test]
fn relink_backs_up_then_links() {
    let f = fixture();
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    fs::remove_file(f.account.join("settings.json")).unwrap();
    fs::write(f.account.join("settings.json"), "local").unwrap();
    let shared_before = snapshot(&f.shared);

    let backup = relink(Tool::Claude, &f.shared, &f.account, "settings.json", 100).unwrap();
    assert_eq!(backup, f.account.join("settings.json.22nd-100.bak"));
    assert_eq!(fs::read_to_string(&backup).unwrap(), "local");
    let link = f.account.join("settings.json");
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::read_link(&link).unwrap(),
        f.shared.join("settings.json")
    );
    assert_eq!(snapshot(&f.shared), shared_before);

    // The next sync sees it as unchanged; the backup is not linked or pruned.
    let report = sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert_eq!(report.unchanged, 5);
    assert!(report.diverged.is_empty());
    assert!(backup.exists());

    // A real dir is backed up whole.
    fs::remove_file(f.account.join("skills")).unwrap();
    fs::create_dir(f.account.join("skills")).unwrap();
    fs::write(f.account.join("skills/mine.md"), "mine").unwrap();
    let backup = relink(Tool::Claude, &f.shared, &f.account, "skills", 101).unwrap();
    assert_eq!(fs::read_to_string(backup.join("mine.md")).unwrap(), "mine");
    assert_eq!(snapshot(&f.shared), shared_before);
}

#[test]
fn relink_never_overwrites_an_existing_backup() {
    let f = fixture();
    fs::write(f.account.join("settings.json"), "local").unwrap();
    fs::write(f.account.join("settings.json.22nd-100.bak"), "older").unwrap();
    assert!(relink(Tool::Claude, &f.shared, &f.account, "settings.json", 100).is_err());
    assert_eq!(
        fs::read_to_string(f.account.join("settings.json")).unwrap(),
        "local"
    );
    assert_eq!(
        fs::read_to_string(f.account.join("settings.json.22nd-100.bak")).unwrap(),
        "older"
    );
}

#[test]
fn relink_rejects_path_names() {
    let f = fixture();
    fs::write(f.account.join("settings.json"), "local").unwrap();
    for bad in ["../x", "a/b", "", ".", "..", "/etc/passwd"] {
        assert!(
            relink(Tool::Claude, &f.shared, &f.account, bad, 100).is_err(),
            "{bad:?} must be refused"
        );
    }
    // Not present in shared.
    fs::write(f.account.join("mine.md"), "x").unwrap();
    assert!(relink(Tool::Claude, &f.shared, &f.account, "mine.md", 100).is_err());
    assert_eq!(fs::read_to_string(f.account.join("mine.md")).unwrap(), "x");
    // Already linked.
    sync_links(Tool::Claude, &f.shared, &f.account).unwrap();
    assert!(relink(Tool::Claude, &f.shared, &f.account, "CLAUDE.md", 100).is_err());
    assert!(!f.account.join("CLAUDE.md.22nd-100.bak").exists());
}

#[test]
fn relink_refuses_private_names() {
    let tmp = tempfile::tempdir().unwrap();
    let shared = tmp.path().join("shared");
    let account = tmp.path().join("account");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&account).unwrap();
    let cases = [
        (Tool::Codex, "auth.json"),
        (Tool::Claude, ".claude.json"),
        (Tool::Claude, ".credentials.json"),
    ];
    for (tool, name) in cases {
        // Present on both sides: only the private list stops the re-link.
        fs::write(shared.join(name), "owner").unwrap();
        fs::write(account.join(name), "account").unwrap();
        match relink(tool, &shared, &account, name, 100) {
            Err(AccountError::UnsafePath(p)) => assert_eq!(p, PathBuf::from(name)),
            other => panic!("{tool:?} {name}: expected UnsafePath, got {other:?}"),
        }
        let meta = fs::symlink_metadata(account.join(name)).unwrap();
        assert!(meta.is_file(), "{name} must stay a regular file");
        assert_eq!(fs::read_to_string(account.join(name)).unwrap(), "account");
        assert!(!account.join(format!("{name}.22nd-100.bak")).exists());
        assert_eq!(fs::read_to_string(shared.join(name)).unwrap(), "owner");
    }
}

#[test]
fn private_names_match_case_insensitively() {
    use twenty2nd_accounts::link::{is_private, relink, sync_links};
    for (tool, name) in [
        (Tool::Codex, "Auth.json"),
        (Tool::Codex, "AUTH.JSON"),
        (Tool::Codex, "Logs.SQLITE"),
        (Tool::Codex, ".Codex-Global-State.json.bak"),
        (Tool::Claude, ".Credentials.json"),
        (Tool::Claude, ".CLAUDE.json"),
        (Tool::Claude, "Policy-Limits.json.x"),
        (Tool::Claude, "A.LOCK"),
    ] {
        assert!(is_private(tool, name), "{name}");
    }
    assert!(!is_private(Tool::Codex, "AGENTS.md"));
    let d = tempfile::tempdir().unwrap();
    let shared = d.path().join("shared");
    let acct = d.path().join("acct");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::create_dir_all(&acct).unwrap();
    std::fs::write(shared.join("Auth.json"), "x").unwrap();
    let rep = sync_links(Tool::Codex, &shared, &acct).unwrap();
    assert!(rep.linked.is_empty());
    assert!(std::fs::symlink_metadata(acct.join("Auth.json")).is_err());
    assert!(relink(Tool::Codex, &shared, &acct, "AUTH.JSON", 1).is_err());
}

#[test]
fn relink_requires_exact_directory_entry() {
    let f = fixture();
    fs::write(f.account.join("settings.json"), "local").unwrap();
    // On case-insensitive filesystems these resolve to the real entry; a byte-exact
    // match against read_dir must still refuse them.
    for alias in ["SETTINGS.JSON", "Settings.json", "settings.jſon"] {
        assert!(
            relink(Tool::Claude, &f.shared, &f.account, alias, 100).is_err(),
            "{alias:?} must be refused"
        );
    }
    assert_eq!(
        fs::read_to_string(f.account.join("settings.json")).unwrap(),
        "local"
    );
    assert!(relink(Tool::Claude, &f.shared, &f.account, "settings.json", 100).is_ok());
}
