use std::path::PathBuf;

use twenty2nd_accounts::{Account, AccountError, AccountId, Layout, SharedDirs, Tool};

#[test]
fn account_id_rules() {
    let ok = ["work", "a-2", &"a".repeat(32), "0x"];
    for s in ok {
        let id = AccountId::parse(s).unwrap_or_else(|e| panic!("{s:?} should parse: {e}"));
        assert_eq!(id.as_str(), s);
    }
    let bad = ["", "-a", "A", "a/b", "..", "a b", "../x", &"a".repeat(33)];
    for s in bad {
        match AccountId::parse(s) {
            Err(AccountError::InvalidId(got)) => assert_eq!(got, s),
            other => panic!("{s:?} should be InvalidId, got {other:?}"),
        }
    }
}

#[test]
fn account_serde_round_trip() {
    let account = Account {
        id: AccountId::parse("work").unwrap(),
        tool: Tool::Claude,
        label: "Work".to_string(),
        created_unix: 1_764_633_600,
    };
    let json = serde_json::to_string(&account).unwrap();
    assert!(json.contains(r#""tool":"claude""#), "{json}");
    assert!(json.contains(r#""id":"work""#), "{json}");
    let back: Account = serde_json::from_str(&json).unwrap();
    assert_eq!(back, account);

    let codex: Tool = serde_json::from_str(r#""codex""#).unwrap();
    assert_eq!(codex, Tool::Codex);

    let bad = r#"{"id":"../x","tool":"claude","label":"X","created_unix":1}"#;
    assert!(serde_json::from_str::<Account>(bad).is_err());
}

#[test]
fn tool_constants() {
    assert_eq!(Tool::ALL, [Tool::Claude, Tool::Codex]);

    assert_eq!(Tool::Claude.name(), "claude");
    assert_eq!(Tool::Claude.config_env(), "CLAUDE_CONFIG_DIR");
    assert_eq!(Tool::Claude.override_env(), "TWENTY2ND_CLAUDE_ACCOUNT");
    assert_eq!(
        Tool::Claude.auth_env_unset(),
        [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN"
        ]
    );
    assert_eq!(Tool::Claude.login_args(), ["auth", "login"]);
    assert_eq!(Tool::Claude.logout_args(), ["auth", "logout"]);
    assert_eq!(Tool::Claude.status_args(), ["auth", "status", "--json"]);
    assert_eq!(Tool::Claude.shared_display(), "~/.claude");

    assert_eq!(Tool::Codex.name(), "codex");
    assert_eq!(Tool::Codex.config_env(), "CODEX_HOME");
    assert_eq!(Tool::Codex.override_env(), "TWENTY2ND_CODEX_ACCOUNT");
    assert!(Tool::Codex.auth_env_unset().is_empty());
    assert_eq!(Tool::Codex.login_args(), ["login"]);
    assert_eq!(Tool::Codex.logout_args(), ["logout"]);
    assert_eq!(Tool::Codex.status_args(), ["login", "status"]);
    assert_eq!(Tool::Codex.shared_display(), "~/.codex");
}

#[test]
fn layout_paths() {
    let layout = Layout {
        root: PathBuf::from("/r"),
    };
    let work = AccountId::parse("work").unwrap();
    assert_eq!(layout.accounts_dir(), PathBuf::from("/r/accounts"));
    assert_eq!(
        layout.registry_file(),
        PathBuf::from("/r/accounts/accounts.json")
    );
    assert_eq!(
        layout.selected_file(Tool::Claude),
        PathBuf::from("/r/accounts/selected-claude")
    );
    assert_eq!(
        layout.selected_file(Tool::Codex),
        PathBuf::from("/r/accounts/selected-codex")
    );
    assert_eq!(
        layout.tool_dir(Tool::Codex),
        PathBuf::from("/r/accounts/codex")
    );
    assert_eq!(
        layout.account_dir(Tool::Claude, &work),
        PathBuf::from("/r/accounts/claude/work")
    );
    assert_eq!(layout.bin_dir(), PathBuf::from("/r/bin"));
    assert_eq!(layout.shim(Tool::Codex), PathBuf::from("/r/bin/codex"));
    assert_eq!(layout.shim(Tool::Claude), PathBuf::from("/r/bin/claude"));
    assert_eq!(layout.zsh_dir(), PathBuf::from("/r/shell/zsh"));

    let shared = SharedDirs::from_home(std::path::Path::new("/h"));
    assert_eq!(shared.claude, PathBuf::from("/h/.claude"));
    assert_eq!(shared.codex, PathBuf::from("/h/.codex"));
    assert_eq!(shared.claude_json, PathBuf::from("/h/.claude.json"));
    assert_eq!(shared.dir(Tool::Claude), std::path::Path::new("/h/.claude"));
    assert_eq!(shared.dir(Tool::Codex), std::path::Path::new("/h/.codex"));
}

#[test]
#[cfg(unix)]
fn layout_keeps_root_verbatim() {
    let layout = Layout {
        root: PathBuf::from("/tmp/a b/../c"),
    };
    let work = AccountId::parse("work").unwrap();
    let dir = layout.account_dir(Tool::Claude, &work);
    let s = dir.to_str().unwrap();
    assert!(s.starts_with("/tmp/a b/../c/"), "{s}");
    assert_eq!(s, "/tmp/a b/../c/accounts/claude/work");
}

#[test]
fn unsupported_error_text() {
    let e = AccountError::Unsupported("accounts on Windows arrive in W3");
    assert_eq!(e.to_string(), "accounts on Windows arrive in W3");
}
