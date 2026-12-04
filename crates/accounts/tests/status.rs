#![cfg(unix)]
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use twenty2nd_accounts::runner::login_shell_path;
use twenty2nd_accounts::status::{check_status, sign_out};
use twenty2nd_accounts::{AccountId, AccountStatus, Tool};

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn path_env() -> OsString {
    OsString::from("/usr/bin:/bin")
}

fn id(s: &str) -> AccountId {
    AccountId::parse(s).unwrap()
}

#[test]
fn claude_status_uses_override_env_and_args() {
    let d = tempfile::tempdir().unwrap();
    let rec = d.path().join("rec");
    let fake = script(
        d.path(),
        "claude",
        &format!(
            "echo \"$*|$TWENTY2ND_CLAUDE_ACCOUNT\" > '{}'\necho '{{\"loggedIn\":true,\"email\":\"a@example.test\"}}'",
            rec.display()
        ),
    );
    let st = check_status(
        &fake,
        Tool::Claude,
        &id("work"),
        &path_env(),
        Duration::from_secs(5),
    );
    assert_eq!(
        st,
        AccountStatus::SignedIn {
            email: Some("a@example.test".into()),
            org: None,
            plan: None
        }
    );
    assert_eq!(
        fs::read_to_string(rec).unwrap().trim(),
        "auth status --json|work"
    );
}

#[test]
fn codex_status_from_exit_code() {
    let d = tempfile::tempdir().unwrap();
    let ok = script(
        d.path(),
        "codex-ok",
        "echo 'Logged in using an API key - sk-***'",
    );
    let st = check_status(
        &ok,
        Tool::Codex,
        &id("a"),
        &path_env(),
        Duration::from_secs(5),
    );
    assert_eq!(
        st,
        AccountStatus::SignedIn {
            email: None,
            org: None,
            plan: None
        }
    );
    assert!(!format!("{st:?}").contains("sk-"));
    let bad = script(
        d.path(),
        "codex-bad",
        "echo 'Logged in using an API key - sk-***'\nexit 1",
    );
    let st = check_status(
        &bad,
        Tool::Codex,
        &id("a"),
        &path_env(),
        Duration::from_secs(5),
    );
    assert_eq!(st, AccountStatus::SignedOut);
    assert!(!format!("{st:?}").contains("sk-"));
}

#[test]
fn status_timeout_is_unknown() {
    let d = tempfile::tempdir().unwrap();
    let pidf = d.path().join("pid");
    let fake = script(
        d.path(),
        "claude",
        &format!("echo $$ > '{}'\nexec sleep 30", pidf.display()),
    );
    let t = Instant::now();
    let st = check_status(
        &fake,
        Tool::Claude,
        &id("a"),
        &path_env(),
        Duration::from_millis(300),
    );
    assert_eq!(st, AccountStatus::Unknown);
    assert!(t.elapsed() < Duration::from_secs(2));
    // Under load the fake may be killed before it wrote its pid; then it never ran.
    let Ok(pid) = fs::read_to_string(pidf) else {
        return;
    };
    let pid = pid.trim().to_string();
    let alive = std::process::Command::new("kill")
        .args(["-0", &pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(!alive, "fake process must be gone");
}

#[test]
fn sign_out_runs_logout_args() {
    let d = tempfile::tempdir().unwrap();
    for (tool, want) in [(Tool::Claude, "auth logout"), (Tool::Codex, "logout")] {
        let rec = d.path().join(format!("rec-{}", tool.name()));
        let fake = script(
            d.path(),
            &format!("fake-{}", tool.name()),
            &format!("echo \"$*\" > '{}'", rec.display()),
        );
        sign_out(&fake, tool, &id("a"), &path_env(), Duration::from_secs(5)).unwrap();
        assert_eq!(fs::read_to_string(rec).unwrap().trim(), want);
    }
    let fail = script(d.path(), "fail", "exit 3");
    assert!(sign_out(
        &fail,
        Tool::Codex,
        &id("a"),
        &path_env(),
        Duration::from_secs(5)
    )
    .is_err());
}

#[test]
fn login_shell_path_extracts_between_markers() {
    let d = tempfile::tempdir().unwrap();
    let sh = script(
        d.path(),
        "fakeshell",
        "echo 'banner noise'\nprintf '\\n__22ND_PATH__%s__22ND_END__\\n' '/opt/x:/usr/bin'\necho 'more noise'",
    );
    assert_eq!(
        login_shell_path(&sh, Duration::from_secs(5)),
        Some(OsString::from("/opt/x:/usr/bin"))
    );
}

#[test]
fn login_shell_path_timeout_is_none() {
    let d = tempfile::tempdir().unwrap();
    let sh = script(d.path(), "slowshell", "exec sleep 30");
    let t = Instant::now();
    assert_eq!(login_shell_path(&sh, Duration::from_millis(300)), None);
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn codex_other_exit_codes_are_unknown() {
    let d = tempfile::tempdir().unwrap();
    for code in [2, 127] {
        let p = script(d.path(), &format!("codex-{code}"), &format!("exit {code}"));
        let st = check_status(
            &p,
            Tool::Codex,
            &id("a"),
            &path_env(),
            Duration::from_secs(5),
        );
        assert_eq!(st, AccountStatus::Unknown, "exit {code}");
    }
}
