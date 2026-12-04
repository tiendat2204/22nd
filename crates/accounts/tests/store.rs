#![cfg(unix)]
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
    assert_eq!(load_registry(&l).unwrap(), reg);
}

#[test]
fn missing_registry_is_empty() {
    let (_t, l) = layout();
    let r = load_registry(&l).unwrap();
    assert_eq!(r.version, 1);
    assert!(r.accounts.is_empty());
}

#[test]
fn corrupt_registry_is_backed_up() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.registry_file(), "garbage{").unwrap();
    assert!(load_registry(&l).unwrap().accounts.is_empty());
    assert!(l.accounts_dir().join("accounts.json.bad").exists());
    assert!(!l.registry_file().exists());
}

#[test]
fn unknown_version_is_backed_up() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.registry_file(), r#"{"version":9,"accounts":[]}"#).unwrap();
    assert!(load_registry(&l).unwrap().accounts.is_empty());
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

#[test]
fn reserved_system_id_is_rejected_on_load_and_select() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(
        l.registry_file(),
        r#"{"version":1,"accounts":[{"id":"system","tool":"claude","label":"X","created_unix":1},{"id":"work","tool":"claude","label":"W","created_unix":1}]}"#,
    )
    .unwrap();
    let reg = load_registry(&l).unwrap();
    assert_eq!(reg.accounts.len(), 1);
    assert_eq!(reg.accounts[0].id.as_str(), "work");

    std::fs::write(l.selected_file(Tool::Claude), "system\n").unwrap();
    assert_eq!(read_selection(&l, Tool::Claude), Selection::System);
    let sys = Selection::Account(AccountId::parse("system").unwrap());
    assert!(write_selection(&l, Tool::Claude, &sys).is_err());
}

#[test]
fn create_account_dir_is_private() {
    let (_t, l) = layout();
    let id = AccountId::parse("work").unwrap();
    let p = create_account_dir(&l, Tool::Claude, &id).unwrap();
    assert_eq!(p, l.account_dir(Tool::Claude, &id));
    for d in [&p, &l.tool_dir(Tool::Claude), &l.accounts_dir()] {
        assert_eq!(
            std::fs::metadata(d).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn create_twice_errors() {
    let (_t, l) = layout();
    let id = AccountId::parse("work").unwrap();
    create_account_dir(&l, Tool::Claude, &id).unwrap();
    assert_eq!(
        create_account_dir(&l, Tool::Claude, &id),
        Err(AccountError::Io("exists".into()))
    );
}

fn snapshot(root: &std::path::Path) -> Vec<(String, u64, std::time::SystemTime)> {
    let mut out = vec![];
    fn walk(
        p: &std::path::Path,
        root: &std::path::Path,
        out: &mut Vec<(String, u64, std::time::SystemTime)>,
    ) {
        for e in std::fs::read_dir(p).unwrap() {
            let e = e.unwrap();
            let m = e.metadata().unwrap();
            out.push((
                e.path().strip_prefix(root).unwrap().display().to_string(),
                m.len(),
                m.modified().unwrap(),
            ));
            if m.is_dir() {
                walk(&e.path(), root, out);
            }
        }
    }
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn remove_keeps_shared_targets() {
    let (t, l) = layout();
    let shared = t.path().join("shared");
    std::fs::create_dir_all(shared.join("skills/a")).unwrap();
    std::fs::write(shared.join("CLAUDE.md"), "memo").unwrap();
    std::fs::write(shared.join("skills/a/x.md"), "skill").unwrap();
    let id = AccountId::parse("work").unwrap();
    let dir = create_account_dir(&l, Tool::Claude, &id).unwrap();
    std::os::unix::fs::symlink(shared.join("CLAUDE.md"), dir.join("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink(shared.join("skills"), dir.join("skills")).unwrap();
    std::os::unix::fs::symlink(t.path().join("nowhere"), dir.join("dangling")).unwrap();
    std::fs::write(dir.join(".claude.json"), "{}").unwrap();
    std::fs::create_dir_all(dir.join("sessions/s")).unwrap();
    std::fs::write(dir.join("sessions/s/f"), "1").unwrap();
    let before = snapshot(&shared);
    remove_account_dir(&l, Tool::Claude, &id).unwrap();
    assert!(!dir.exists());
    assert_eq!(snapshot(&shared), before);
}

#[test]
fn remove_refuses_symlinked_account_dir() {
    let (t, l) = layout();
    let other = t.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("keep"), "1").unwrap();
    std::fs::create_dir_all(l.tool_dir(Tool::Claude)).unwrap();
    let id = AccountId::parse("evil").unwrap();
    std::os::unix::fs::symlink(&other, l.account_dir(Tool::Claude, &id)).unwrap();
    assert!(matches!(
        remove_account_dir(&l, Tool::Claude, &id),
        Err(AccountError::UnsafePath(_))
    ));
    assert!(other.join("keep").exists());
}

#[test]
fn remove_refuses_symlinked_tool_dir() {
    let (t, l) = layout();
    let other = t.path().join("other");
    std::fs::create_dir_all(other.join("work")).unwrap();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::os::unix::fs::symlink(&other, l.tool_dir(Tool::Claude)).unwrap();
    let id = AccountId::parse("work").unwrap();
    assert!(matches!(
        remove_account_dir(&l, Tool::Claude, &id),
        Err(AccountError::UnsafePath(_))
    ));
    assert!(other.join("work").exists());
}

#[test]
fn ids_cannot_escape_accounts_dir() {
    assert!(AccountId::parse("../x").is_err());
    assert!(AccountId::parse("a/b").is_err());
}

#[test]
fn remove_missing_is_ok() {
    let (_t, l) = layout();
    let id = AccountId::parse("nope").unwrap();
    remove_account_dir(&l, Tool::Claude, &id).unwrap();
}

#[test]
fn invalid_utf8_registry_is_backed_up() {
    let (_t, l) = layout();
    std::fs::create_dir_all(l.accounts_dir()).unwrap();
    std::fs::write(l.registry_file(), [0xff, 0xfe, 0x80, b'{']).unwrap();
    assert!(load_registry(&l).unwrap().accounts.is_empty());
    assert_eq!(
        std::fs::read(l.accounts_dir().join("accounts.json.bad")).unwrap(),
        [0xff, 0xfe, 0x80, b'{']
    );
    assert!(!l.registry_file().exists());
}

#[test]
fn store_files_still_0600() {
    let (_t, l) = layout();
    save_registry(&l, &Registry::default()).unwrap();
    let f = std::fs::metadata(l.registry_file()).unwrap();
    assert_eq!(twenty2nd_os::perms::mode_of(&f).unwrap() & 0o777, 0o600);
}

#[test]
fn account_dir_still_0700() {
    let (_t, l) = layout();
    let id = AccountId::parse("work").unwrap();
    let p = create_account_dir(&l, Tool::Claude, &id).unwrap();
    for d in [&p, &l.tool_dir(Tool::Claude), &l.accounts_dir()] {
        let m = std::fs::metadata(d).unwrap();
        assert_eq!(twenty2nd_os::perms::mode_of(&m).unwrap() & 0o777, 0o700);
    }
}
