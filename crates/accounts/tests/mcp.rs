use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use twenty2nd_accounts::mcp::sync_mcp_servers;
use twenty2nd_accounts::AccountError;

/// `<tmp>/home/.claude.json` (fake owner file) and `<tmp>/acct/.claude.json`.
struct Fixture {
    _tmp: TempDir,
    home: PathBuf,
    account: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("home")).unwrap();
    fs::create_dir(tmp.path().join("acct")).unwrap();
    Fixture {
        home: tmp.path().join("home/.claude.json"),
        account: tmp.path().join("acct/.claude.json"),
        _tmp: tmp,
    }
}

fn home_servers() -> Value {
    json!({
        "github": {"type": "stdio", "command": "gh-mcp", "args": ["--x"]},
        "docs": {"type": "http", "url": "https://example.invalid/mcp"}
    })
}

fn write_json(path: &PathBuf, v: &Value) {
    fs::write(path, serde_json::to_string_pretty(v).unwrap()).unwrap();
}

fn read_json(path: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn mcp_copied_into_new_account_file() {
    let f = fixture();
    write_json(
        &f.home,
        &json!({"oauthAccount": {"e": "owner"}, "mcpServers": home_servers(), "numStartups": 3}),
    );
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    // Only mcpServers is copied: nothing else from the owner's file.
    assert_eq!(read_json(&f.account), json!({"mcpServers": home_servers()}));
}

#[test]
fn mcp_replaces_only_that_key() {
    let f = fixture();
    write_json(&f.home, &json!({"mcpServers": home_servers()}));
    write_json(
        &f.account,
        &json!({"oauthAccount": {"e": "x"}, "mcpServers": {"old": {}}, "projects": {}}),
    );
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_eq!(
        read_json(&f.account),
        json!({"oauthAccount": {"e": "x"}, "mcpServers": home_servers(), "projects": {}})
    );
}

#[test]
fn mcp_removed_when_home_has_none() {
    let f = fixture();
    write_json(&f.home, &json!({"numStartups": 1}));
    write_json(
        &f.account,
        &json!({"oauthAccount": {"e": "x"}, "mcpServers": {"old": {}}}),
    );
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_eq!(read_json(&f.account), json!({"oauthAccount": {"e": "x"}}));

    // Home file missing: same, and a second run changes nothing.
    fs::remove_file(&f.home).unwrap();
    assert!(!sync_mcp_servers(&f.home, &f.account).unwrap());
    write_json(
        &f.account,
        &json!({"oauthAccount": {"e": "x"}, "mcpServers": {"old": {}}}),
    );
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_eq!(read_json(&f.account), json!({"oauthAccount": {"e": "x"}}));

    // Neither file has servers and the account file is missing: not created.
    let other = f.account.with_file_name("none.json");
    assert!(!sync_mcp_servers(&f.home, &other).unwrap());
    assert!(!other.exists());
}

#[test]
fn mcp_unchanged_returns_false_and_keeps_mtime() {
    let f = fixture();
    write_json(&f.home, &json!({"mcpServers": home_servers()}));
    write_json(
        &f.account,
        &json!({"oauthAccount": {"e": "x"}, "mcpServers": home_servers()}),
    );
    let old = SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&f.account)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let bytes = fs::read(&f.account).unwrap();
    assert!(!sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_eq!(fs::metadata(&f.account).unwrap().modified().unwrap(), old);
    assert_eq!(fs::read(&f.account).unwrap(), bytes);
}

#[test]
fn mcp_corrupt_home_leaves_account_untouched() {
    let f = fixture();
    fs::write(&f.home, "{ not json").unwrap();
    let original = r#"{"oauthAccount":{"e":"x"},"mcpServers":{"old":{}}}"#;
    fs::write(&f.account, original).unwrap();
    match sync_mcp_servers(&f.home, &f.account) {
        Err(AccountError::Io(msg)) => assert_eq!(msg, "~/.claude.json is not valid JSON"),
        other => panic!("expected Io error, got {other:?}"),
    }
    assert_eq!(fs::read_to_string(&f.account).unwrap(), original);

    // A missing account file is not created either.
    let other = f.account.with_file_name("none.json");
    assert!(sync_mcp_servers(&f.home, &other).is_err());
    assert!(!other.exists());
}

#[test]
fn mcp_corrupt_account_file_is_not_overwritten() {
    let f = fixture();
    write_json(&f.home, &json!({"mcpServers": home_servers()}));
    fs::write(&f.account, "garbage").unwrap();
    assert!(sync_mcp_servers(&f.home, &f.account).is_err());
    assert_eq!(fs::read_to_string(&f.account).unwrap(), "garbage");
}

/// Unix: mode 0600. Windows has no mode bits (`mode_of` is `None`), so nothing to assert.
fn assert_private(path: &std::path::Path) {
    if let Some(mode) = twenty2nd_os::perms::mode_of(&fs::metadata(path).unwrap()) {
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn mcp_file_is_private() {
    let f = fixture();
    write_json(&f.home, &json!({"mcpServers": home_servers()}));
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_private(&f.account);

    // An existing, world-readable account file ends up 0600 after an update.
    write_json(&f.account, &json!({"oauthAccount": {"e": "x"}}));
    twenty2nd_os::perms::set_mode(&f.account, 0o644).unwrap();
    assert!(sync_mcp_servers(&f.home, &f.account).unwrap());
    assert_private(&f.account);
    // No temp file left behind.
    let leftovers: Vec<_> = fs::read_dir(f.account.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec![std::ffi::OsString::from(".claude.json")]);
}
