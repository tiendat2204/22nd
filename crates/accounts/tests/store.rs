use std::os::unix::fs::PermissionsExt;
use twenty2nd_accounts::store::*;
use twenty2nd_accounts::*;

fn layout() -> (tempfile::TempDir, Layout) {
    let t = tempfile::tempdir_in("/tmp").unwrap();
    let l = Layout::new(t.path().join("root"));
    (t, l)
}

fn acct(id: &str, tool: Tool) -> Account {
    Account {
        id: AccountId::parse(id).unwrap(),
        tool,
        label: id.into(),
        created_unix: 1,
    }
}

#[test]
fn registry_round_trip() {
    let (_t, l) = layout();
    let reg = Registry {
        version: 1,
        accounts: vec![acct("work", Tool::Claude), acct("home", Tool::Codex)],
    };
    save_registry(&l, &reg).unwrap();
    assert_eq!(load_registry(&l), reg);
}

#[test]
fn missing_registry_is_empty() {
    let (_t, l) = layout();
    let r = load_registry(&l);
    assert_eq!(r.version, 1);
    assert!(r.accounts.is_empty());
}

#[test]
fn corrupt_registry_is_backed_up() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.registry_file(), "garbage{").unwrap();
    assert!(load_registry(&l).accounts.is_empty());
    assert!(l.accounts_dir().join("accounts.json.bad").exists());
    assert!(!l.registry_file().exists());
}

#[test]
fn unknown_version_is_backed_up() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.registry_file(), r#"{"version":9,"accounts":[]}"#).unwrap();
    assert!(load_registry(&l).accounts.is_empty());
    assert!(l.accounts_dir().join("accounts.json.bad").exists());
}

#[test]
fn registry_file_is_private() {
    let (_t, l) = layout();
    save_registry(&l, &Registry::default()).unwrap();
    let f = std::fs::metadata(l.registry_file()).unwrap();
    let d = std::fs::metadata(l.accounts_dir()).unwrap();
    assert_eq!(f.permissions().mode() & 0o777, 0o600);
    assert_eq!(d.permissions().mode() & 0o777, 0o700);
}

#[test]
fn make_id_cases() {
    assert_eq!(make_id("Work", &[]).as_str(), "work");
    assert_eq!(make_id("Tài khoản 2!", &[]).as_str(), "t-i-kho-n-2");
    assert_eq!(make_id("!!!", &[]).as_str(), "account");
    assert_eq!(make_id("system", &[]).as_str(), "system-2");
    let mut ex = vec![acct("work", Tool::Claude)];
    assert_eq!(make_id("Work", &ex).as_str(), "work-2");
    ex.push(acct("work-2", Tool::Codex));
    assert_eq!(make_id("Work", &ex).as_str(), "work-3");
    let long = "a".repeat(60);
    assert!(make_id(&long, &[]).as_str().len() <= 24);
}

#[test]
fn validate_label_cases() {
    assert_eq!(validate_label(" Work ").unwrap(), "Work");
    assert!(matches!(
        validate_label("   "),
        Err(AccountError::InvalidLabel(_))
    ));
    assert!(validate_label(&"x".repeat(40)).is_ok());
    assert!(validate_label(&"x".repeat(41)).is_err());
    assert!(validate_label("a\nb").is_err());
}

#[test]
fn selection_round_trip() {
    let (_t, l) = layout();
    assert_eq!(read_selection(&l, Tool::Claude), Selection::System);
    write_selection(&l, Tool::Claude, &Selection::System).unwrap();
    assert_eq!(
        std::fs::read_to_string(l.selected_file(Tool::Claude)).unwrap(),
        ""
    );
    assert_eq!(read_selection(&l, Tool::Claude), Selection::System);
    let sel = Selection::Account(AccountId::parse("work").unwrap());
    write_selection(&l, Tool::Claude, &sel).unwrap();
    assert_eq!(
        std::fs::read_to_string(l.selected_file(Tool::Claude)).unwrap(),
        "work\n"
    );
    assert_eq!(read_selection(&l, Tool::Claude), sel);
    assert_eq!(read_selection(&l, Tool::Codex), Selection::System);
}

#[test]
fn selection_invalid_content_is_system() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.selected_file(Tool::Claude), "../x\n").unwrap();
    assert_eq!(read_selection(&l, Tool::Claude), Selection::System);
}

#[test]
fn selection_write_is_atomic() {
    let (_t, l) = layout();
    let sel = Selection::Account(AccountId::parse("work").unwrap());
    write_selection(&l, Tool::Claude, &sel).unwrap();
    let left: Vec<_> = std::fs::read_dir(l.accounts_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
