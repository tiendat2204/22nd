#![cfg(unix)]
//! F1: `AccountsHome` facade. Temp root and shared dirs, fake tools only.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use twenty2nd_accounts::{
    AccountError, AccountId, AccountStatus, AccountsHome, Selection, SharedDirs, Tool,
};

struct Env {
    _tmp: TempDir,
    tmp: PathBuf,
    root: PathBuf,
    shared: SharedDirs,
    fakebin: PathBuf,
}

fn setup() -> Env {
    let t = tempfile::Builder::new()
        .prefix("22nd-f1-")
        .tempdir_in("/tmp")
        .unwrap();
    let tmp = t.path().to_path_buf();
    let home = tmp.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::write(home.join(".claude/CLAUDE.md"), "# notes\n").unwrap();
    fs::write(home.join(".claude/settings.json"), "{}\n").unwrap();
    fs::write(home.join(".codex/AGENTS.md"), "# agents\n").unwrap();
    fs::write(
        home.join(".claude.json"),
        r#"{"mcpServers":{"demo":{"command":"x"}},"other":1}"#,
    )
    .unwrap();
    let fakebin = tmp.join("fakebin");
    fs::create_dir_all(&fakebin).unwrap();
    Env {
        root: tmp.join("root"),
        shared: SharedDirs::from_home(&home),
        fakebin,
        tmp,
        _tmp: t,
    }
}

impl Env {
    fn home(&self) -> AccountsHome {
        let h = AccountsHome::new(self.root.clone(), self.shared.clone());
        h.install().unwrap();
        h
    }
    fn fake(&self, name: &str, body: &str) {
        let p = self.fakebin.join(name);
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn path(&self) -> OsString {
        format!("{}:/usr/bin:/bin", self.fakebin.display()).into()
    }
}

fn id(s: &str) -> AccountId {
    AccountId::parse(s).unwrap()
}

#[test]
fn add_creates_links_selects_and_persists() {
    let e = setup();
    let h = e.home();
    let a = h.add(Tool::Claude, "Work", 1_764_633_600).unwrap();
    assert_eq!(a.id, id("work"));
    let dir = h.layout().account_dir(Tool::Claude, &a.id);
    assert!(fs::symlink_metadata(dir.join("CLAUDE.md"))
        .unwrap()
        .file_type()
        .is_symlink());
    let cj: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(cj["mcpServers"]["demo"]["command"], "x");
    assert_eq!(h.selection(Tool::Claude), Selection::Account(id("work")));
    let again = AccountsHome::new(e.root.clone(), e.shared.clone());
    assert_eq!(again.accounts(Tool::Claude).unwrap(), vec![a]);
    assert!(again.accounts(Tool::Codex).unwrap().is_empty());
}

#[test]
fn select_unknown_is_not_found() {
    let e = setup();
    let h = e.home();
    let r = h.select(Tool::Claude, &Selection::Account(id("ghost")));
    assert!(matches!(r, Err(AccountError::NotFound(_))));
    assert_eq!(h.selection(Tool::Claude), Selection::System);
}

#[test]
fn remove_selected_resets_to_system_and_signs_out() {
    let e = setup();
    let h = e.home();
    let rec = e.tmp.join("rec");
    e.fake(
        "claude",
        &format!("echo \"$*|$CLAUDE_CONFIG_DIR\" >> '{}'", rec.display()),
    );
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let dir = h.layout().account_dir(Tool::Claude, &a.id);
    let out = h.remove(Tool::Claude, &a.id, &e.path()).unwrap();
    assert!(out.signed_out);
    assert_eq!(
        fs::read_to_string(rec).unwrap().trim(),
        format!("auth logout|{}", dir.display())
    );
    assert!(fs::symlink_metadata(&dir).is_err());
    assert_eq!(h.selection(Tool::Claude), Selection::System);
    assert!(h.accounts(Tool::Claude).unwrap().is_empty());
    assert!(e.shared.claude.join("CLAUDE.md").exists());
}

#[test]
fn remove_still_removes_when_sign_out_fails() {
    let e = setup();
    let h = e.home();
    e.fake("claude", "exit 1");
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let out = h.remove(Tool::Claude, &a.id, &e.path()).unwrap();
    assert!(!out.signed_out);
    assert!(fs::symlink_metadata(h.layout().account_dir(Tool::Claude, &a.id)).is_err());
    assert!(h.accounts(Tool::Claude).unwrap().is_empty());
}

#[test]
fn sync_all_reports_diverged() {
    let e = setup();
    let h = e.home();
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let f = h
        .layout()
        .account_dir(Tool::Claude, &a.id)
        .join("CLAUDE.md");
    fs::remove_file(&f).unwrap();
    fs::write(&f, "mine").unwrap();
    let all = h.sync_all().unwrap();
    assert_eq!(all.len(), 1);
    let (tool, aid, rep) = &all[0];
    assert_eq!((*tool, aid), (Tool::Claude, &a.id));
    assert_eq!(
        rep.as_ref().unwrap().diverged,
        vec!["CLAUDE.md".to_string()]
    );
    let backup = h.relink(Tool::Claude, &a.id, "CLAUDE.md", 5).unwrap();
    assert!(backup.exists());
    assert!(h.relink(Tool::Claude, &a.id, ".claude.json", 5).is_err());
}

#[test]
fn login_command_text() {
    let e = setup();
    let h = e.home();
    assert_eq!(
        h.login_command(Tool::Claude, &id("work")),
        "TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login"
    );
    assert_eq!(
        h.login_command(Tool::Codex, &id("work")),
        "TWENTY2ND_CODEX_ACCOUNT=work codex login"
    );
}

#[test]
fn shell_env_for_zsh_and_bash() {
    let e = setup();
    let h = e.home();
    let bin = h.layout().bin_dir().display().to_string();
    let get = |env: &twenty2nd_accounts::ShellEnv, k: &str| {
        env.set.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    };
    let z = h.shell_env("/bin/zsh", "/usr/bin:/bin".as_ref(), Some("/u".as_ref()));
    assert!(get(&z, "PATH").unwrap().starts_with(&format!("{bin}:")));
    assert_eq!(get(&z, "TWENTY2ND_SHIM_DIR").unwrap(), bin);
    assert_eq!(
        get(&z, "ZDOTDIR").unwrap(),
        h.layout().zsh_dir().display().to_string()
    );
    assert_eq!(get(&z, "TWENTY2ND_USER_ZDOTDIR").unwrap(), "/u");
    assert!(!z.remove.contains(&"TWENTY2ND_USER_ZDOTDIR".to_string()));
    let z2 = h.shell_env("/bin/zsh", "/usr/bin".as_ref(), None);
    assert!(z2.remove.contains(&"TWENTY2ND_USER_ZDOTDIR".to_string()));
    let b = h.shell_env("/bin/bash", "/usr/bin:/bin".as_ref(), None);
    assert!(get(&b, "ZDOTDIR").is_none());
    assert!(get(&b, "PATH").unwrap().starts_with(&format!("{bin}:")));
    for env in [&z, &b] {
        for v in [
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "TWENTY2ND_CLAUDE_ACCOUNT",
            "TWENTY2ND_CODEX_ACCOUNT",
        ] {
            assert!(env.remove.contains(&v.to_string()), "{v}");
        }
    }
}

#[test]
fn path_with_shims_dedups() {
    let e = setup();
    let h = e.home();
    let bin = h.layout().bin_dir().display().to_string();
    let got = h.path_with_shims(format!("{bin}:/a:{bin}").as_str().as_ref());
    assert_eq!(got, OsString::from(format!("{bin}:/a")));
}

#[test]
fn status_via_shim() {
    let e = setup();
    let h = e.home();
    e.fake(
        "claude",
        "if [ -f \"$CLAUDE_CONFIG_DIR/.fake-signed-in\" ]; then echo '{\"loggedIn\":true,\"email\":\"a@example.test\"}'; else echo '{\"loggedIn\":false}'; fi",
    );
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    assert_eq!(
        h.status(Tool::Claude, &a.id, &e.path()),
        AccountStatus::SignedOut
    );
    let dir: &Path = &h.layout().account_dir(Tool::Claude, &a.id);
    fs::write(dir.join(".fake-signed-in"), "").unwrap();
    assert_eq!(
        h.status(Tool::Claude, &a.id, &e.path()),
        AccountStatus::SignedIn {
            email: Some("a@example.test".into()),
            org: None,
            plan: None
        }
    );
}

#[test]
fn add_rolls_back_when_linking_fails() {
    let e = setup();
    let h = e.home();
    fs::write(&e.shared.claude_json, "not json").unwrap();
    let r = h.add(Tool::Claude, "Work", 1);
    assert!(r.is_err());
    assert!(h.accounts(Tool::Claude).unwrap().is_empty());
    assert!(fs::symlink_metadata(h.layout().tool_dir(Tool::Claude).join("work")).is_err());
    assert_eq!(h.selection(Tool::Claude), Selection::System);
    fs::write(&e.shared.claude_json, "{}").unwrap();
    assert_eq!(h.add(Tool::Claude, "Work", 2).unwrap().id, id("work"));
}

#[test]
fn remove_twice_second_time_not_found() {
    let e = setup();
    let h = e.home();
    e.fake("claude", "exit 0");
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    h.remove(Tool::Claude, &a.id, &e.path()).unwrap();
    let r = h.remove(Tool::Claude, &a.id, &e.path());
    assert!(matches!(r, Err(AccountError::NotFound(_))));
}

#[test]
fn remove_keeps_registry_entry_when_dir_delete_fails() {
    let e = setup();
    let h = e.home();
    e.fake("claude", "exit 0");
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let dir = h.layout().account_dir(Tool::Claude, &a.id);
    let other = e.tmp.join("other");
    fs::create_dir_all(&other).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&other, &dir).unwrap();
    assert!(h.remove(Tool::Claude, &a.id, &e.path()).is_err());
    assert_eq!(h.accounts(Tool::Claude).unwrap().len(), 1);
    assert!(other.exists());
}

fn symlink_tool_dir_to_copy(h: &AccountsHome, e: &Env, tool: Tool, acct: &AccountId) -> PathBuf {
    let other = e.tmp.join("other-profile");
    fs::create_dir_all(other.join(acct.as_str())).unwrap();
    let tdir = h.layout().tool_dir(tool);
    fs::remove_dir_all(&tdir).unwrap();
    std::os::unix::fs::symlink(&other, &tdir).unwrap();
    other
}

#[test]
fn slow_remove_cannot_delete_readded_account() {
    let e = setup();
    let h = e.home();
    e.fake("claude", "sleep 1");
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let path = e.path();
    let added = std::thread::scope(|s| {
        let t = s.spawn(|| h.remove(Tool::Claude, &a.id, &path));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let added = h.add(Tool::Claude, "Work", 2);
        t.join().unwrap().unwrap();
        added
    });
    let added = added.unwrap();
    assert_eq!(added.id, id("work"));
    assert_eq!(h.accounts(Tool::Claude).unwrap(), vec![added.clone()]);
    assert!(h.layout().account_dir(Tool::Claude, &added.id).is_dir());
}

#[test]
fn remove_refuses_symlinked_tool_dir_before_logout() {
    let e = setup();
    let h = e.home();
    let marker = e.tmp.join("logout-ran");
    e.fake("claude", &format!("touch '{}'", marker.display()));
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let other = symlink_tool_dir_to_copy(&h, &e, Tool::Claude, &a.id);
    assert!(h.remove(Tool::Claude, &a.id, &e.path()).is_err());
    assert!(!marker.exists());
    assert!(other.join("work").exists());
}

#[test]
fn shim_refuses_symlinked_accounts_parent() {
    let e = setup();
    let h = e.home();
    let marker = e.tmp.join("tool-ran");
    e.fake("claude", &format!("touch '{}'", marker.display()));
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    symlink_tool_dir_to_copy(&h, &e, Tool::Claude, &a.id);
    let st = std::process::Command::new(h.layout().shim(Tool::Claude))
        .env("PATH", e.path())
        .env("TWENTY2ND_CLAUDE_ACCOUNT", a.id.as_str())
        .output()
        .unwrap();
    assert_eq!(st.status.code(), Some(1));
    assert!(!marker.exists());
}

#[test]
fn mcp_sync_never_writes_through_symlinked_account_dir() {
    let e = setup();
    let h = e.home();
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    fs::remove_dir_all(&e.shared.claude).unwrap();
    let dir = h.layout().account_dir(Tool::Claude, &a.id);
    let other = e.tmp.join("elsewhere");
    fs::create_dir_all(&other).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&other, &dir).unwrap();
    assert!(h
        .select(Tool::Claude, &Selection::Account(a.id.clone()))
        .is_err());
    assert!(h.sync_all().unwrap().iter().all(|(_, _, r)| r.is_err()));
    assert!(!other.join(".claude.json").exists());
}

#[test]
fn relink_refuses_symlinked_tool_dir() {
    let e = setup();
    let h = e.home();
    let a = h.add(Tool::Claude, "Work", 1).unwrap();
    let other = symlink_tool_dir_to_copy(&h, &e, Tool::Claude, &a.id);
    fs::write(other.join("work").join("CLAUDE.md"), "mine").unwrap();
    let r = h.relink(Tool::Claude, &a.id, "CLAUDE.md", 5);
    assert!(matches!(r, Err(AccountError::UnsafePath(_))));
    assert_eq!(
        fs::read_to_string(other.join("work/CLAUDE.md")).unwrap(),
        "mine"
    );
}

#[test]
fn unreadable_registry_is_never_overwritten() {
    // Root ignores file modes, so the failure cannot be provoked.
    if unsafe { libc_geteuid() } == 0 {
        return;
    }
    let e = setup();
    let h = e.home();
    let kept = h.add(Tool::Claude, "Keep", 1).unwrap();
    let reg_file = e.root.join("accounts").join("accounts.json");
    let before = fs::read(&reg_file).unwrap();
    fs::set_permissions(&reg_file, fs::Permissions::from_mode(0o000)).unwrap();

    let added = h.add(Tool::Claude, "New", 2);
    let removed = h.remove(Tool::Claude, &kept.id, &e.path());
    let selected = h.select(Tool::Claude, &Selection::Account(kept.id.clone()));
    let listed = h.accounts(Tool::Claude);

    fs::set_permissions(&reg_file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(added.is_err(), "add must fail");
    assert!(removed.is_err(), "remove must fail");
    assert!(selected.is_err(), "select must fail");
    assert!(listed.is_err(), "listing surfaces the error");
    assert_eq!(fs::read(&reg_file).unwrap(), before);
    assert!(!e.root.join("accounts").join("accounts.json.bad").exists());
}

extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}
