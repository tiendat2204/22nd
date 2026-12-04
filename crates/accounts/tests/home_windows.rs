#![cfg(windows)]

use twenty2nd_accounts::{AccountError, AccountsHome, SharedDirs};

#[test]
fn install_is_unsupported_and_writes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    let shared = SharedDirs {
        claude: t.path().join(".claude"),
        codex: t.path().join(".codex"),
        claude_json: t.path().join(".claude.json"),
    };
    let home = AccountsHome::new(root.clone(), shared);
    assert!(matches!(home.install(), Err(AccountError::Unsupported(_))));
    assert!(!root.exists());
    assert!(std::fs::read_dir(t.path()).unwrap().next().is_none());
}
