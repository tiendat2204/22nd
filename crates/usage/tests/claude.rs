//! Claude fetch through a fake `security` and a fake `curl`: correct wiring, token only on
//! curl's stdin, never in argv, errors, Debug output or files.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use twenty2nd_usage::claude::{keychain_service, ClaudeFetcher, ProxyEnv, USAGE_URL};
use twenty2nd_usage::{AccountId, AccountRef, FetchControl, Tool, UsageStatus};

const BODY: &str = r#"{"five_hour":{"utilization":36,"resets_at":"2030-01-01T00:00:00Z"},
"seven_day":{"utilization":60,"resets_at":"2030-01-03T00:00:00Z"},
"limits":[{"kind":"weekly_scoped","percent":0,"scope":{"model":{"display_name":"Fable"}}}]}"#;

struct Env {
    _tmp: tempfile::TempDir,
    bin: PathBuf,
    log: PathBuf,
    data: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("bin");
    let log = tmp.path().join("log");
    let data = tmp.path().join("data");
    for d in [&bin, &log, &data] {
        fs::create_dir_all(d).expect("mkdir");
    }
    Env {
        bin,
        log,
        data,
        _tmp: tmp,
    }
}

fn fetcher(security: &Path, curl: &Path) -> ClaudeFetcher {
    ClaudeFetcher {
        security: security.to_path_buf(),
        curl: curl.to_path_buf(),
        keychain_timeout: Duration::from_secs(5),
        http_timeout: Duration::from_secs(5),
        proxy_env: Default::default(),
    }
}

fn ctl() -> FetchControl {
    FetchControl::default()
}

fn account() -> AccountRef {
    AccountRef::Account(AccountId::parse("a").expect("id"))
}

fn check_clean(e: &Env, report: &twenty2nd_usage::UsageReport) {
    assert_no_secret("report Debug", &format!("{report:?}"));
    assert_no_secret("report Debug (pretty)", &format!("{report:#?}"));
    if let UsageStatus::Unknown(reason) = &report.status {
        assert_no_secret("reason", reason);
    }
    // The fakes' argv logs: the token must never be on any command line.
    for name in ["security.args", "curl.args"] {
        if let Ok(text) = fs::read_to_string(e.log.join(name)) {
            assert_no_secret(name, &text);
        }
    }
    assert_tree_clean(&e.data);
}

#[test]
fn fetches_windows_with_token_on_stdin_only() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    let cfg = e.data.join("accounts/claude/a");
    let r = fetcher(&sec, &curl).fetch(&account(), Some(cfg.to_str().unwrap()), &ctl());

    assert_eq!(r.status, UsageStatus::Ok, "{r:?}");
    assert_eq!(r.tool, Tool::Claude);
    assert_eq!(r.account, account());
    let labels: Vec<_> = r.windows.iter().map(|w| w.label.as_str()).collect();
    assert_eq!(labels, ["5h", "week", "Fable"]);
    assert_eq!(r.windows[0].used_pct, 36);
    assert!(
        e.log.join("curl.header-ok").exists(),
        "bearer header on stdin"
    );

    let sec_args = fs::read_to_string(e.log.join("security.args")).expect("security argv");
    let service = keychain_service(Some(cfg.to_str().unwrap()));
    assert_eq!(
        sec_args.lines().collect::<Vec<_>>(),
        ["find-generic-password", "-s", service.as_str(), "-w"]
    );
    let curl_args = fs::read_to_string(e.log.join("curl.args")).expect("curl argv");
    assert_eq!(
        curl_args.lines().next(),
        Some("-q"),
        "-q first: ignore ~/.curlrc"
    );
    assert!(curl_args.lines().any(|l| l == "@-"), "headers from stdin");
    assert_eq!(curl_args.lines().last(), Some(USAGE_URL));
    assert_eq!(USAGE_URL, "https://api.anthropic.com/api/oauth/usage");
    assert!(curl_args.lines().any(|l| l == "=https"), "https only");
    assert!(!curl_args.contains("-L"), "never follow redirects");
    check_clean(&e, &r);
}

#[test]
fn system_account_uses_unsuffixed_service() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    let r = fetcher(&sec, &curl).fetch(&AccountRef::System, None, &ctl());
    assert_eq!(r.status, UsageStatus::Ok);
    assert_eq!(r.account, AccountRef::System);
    let sec_args = fs::read_to_string(e.log.join("security.args")).expect("argv");
    assert!(sec_args.lines().any(|l| l == "Claude Code-credentials"));
    check_clean(&e, &r);
}

#[test]
fn http_errors_are_unknown_without_secret() {
    for (code, want) in [
        (401, "unauthorized"),
        (403, "unauthorized"),
        (429, "rate limited"),
        (500, "http 500"),
    ] {
        let e = env();
        let sec = fake_security(&e.bin, &e.log);
        let curl = fake_curl(&e.bin, &e.log, &format!("{{\"error\":\"{TOKEN}\"}}"), code);
        let r = fetcher(&sec, &curl).fetch(&account(), Some(e.data.to_str().unwrap()), &ctl());
        assert_eq!(r.status, UsageStatus::Unknown(want.into()), "{code}");
        assert!(r.windows.is_empty());
        check_clean(&e, &r);
    }
}

#[test]
fn curl_echoing_the_token_back_still_leaks_nothing() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    // Hostile/broken curl: echoes stdin to stdout and stderr, then a 200.
    let curl = script(&e.bin, "curl", "cat | tee /dev/stderr\nprintf '\\n200'\n");
    let r = fetcher(&sec, &curl).fetch(&account(), Some(e.data.to_str().unwrap()), &ctl());
    assert_eq!(r.status, UsageStatus::Unknown("malformed response".into()));
    check_clean(&e, &r);
}

#[test]
fn malformed_bodies_are_unknown() {
    for body in [
        "",
        "{}",
        "[1,2",
        "<html>oops</html>",
        "{\"five_hour\":\"x\"}",
    ] {
        let e = env();
        let sec = fake_security(&e.bin, &e.log);
        let curl = fake_curl(&e.bin, &e.log, body, 200);
        let r = fetcher(&sec, &curl).fetch(&account(), Some(e.data.to_str().unwrap()), &ctl());
        assert_eq!(
            r.status,
            UsageStatus::Unknown("malformed response".into()),
            "{body:?}"
        );
        check_clean(&e, &r);
    }
}

#[test]
fn keychain_failures_are_unknown() {
    let e = env();
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    let cases: [(&str, &str); 5] = [
        ("exit 44\n", "no credentials"),
        ("echo 'not json'\n", "no credentials"),
        ("printf '{\"claudeAiOauth\":{}}'\n", "no credentials"),
        (
            "printf '{\"claudeAiOauth\":{\"accessToken\":\"sk-ant-\\\\u0041\"}}'\n",
            "no credentials",
        ),
        ("sleep 5\n", "keychain timeout"),
    ];
    for (body, want) in cases {
        let sec = script(&e.bin, "security", body);
        let mut f = fetcher(&sec, &curl);
        f.keychain_timeout = Duration::from_millis(500);
        let r = f.fetch(&account(), Some(e.data.to_str().unwrap()), &ctl());
        assert_eq!(r.status, UsageStatus::Unknown(want.into()), "{body}");
        check_clean(&e, &r);
    }
    assert!(
        !e.log.join("curl.args").exists(),
        "curl never ran without a token"
    );
}

/// Final review S11: only "item not found" (exit 44) means no credentials; a prompt the user
/// denied or cancelled reads "keychain access denied" (the service then stops asking).
#[test]
fn keychain_denial_is_not_missing_credentials() {
    let e = env();
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    for (code, want) in [
        (44, "no credentials"),
        (128, "keychain access denied"),
        (51, "keychain access denied"),
        (36, "keychain access denied"),
        (1, "keychain error"),
    ] {
        let sec = script(&e.bin, "security", &format!("exit {code}\n"));
        let r = fetcher(&sec, &curl).fetch(&account(), None, &ctl());
        assert_eq!(r.status, UsageStatus::Unknown(want.into()), "exit {code}");
        check_clean(&e, &r);
    }
}

/// Final review S12: curl gets the HTTPS proxy variables (and only those) from the app's
/// environment, so the quota loads behind a proxy; never ALL_PROXY, HTTP_PROXY or a curlrc.
#[test]
fn curl_gets_only_the_https_proxy_variables() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let curl = script(
        &e.bin,
        "curl",
        &format!(
            "env > '{log}/curl.env'\ncat >/dev/null\ncat '{body}'\nprintf '\\n200'\n",
            log = e.log.display(),
            body = {
                let b = e.log.join("body");
                fs::write(&b, BODY).unwrap();
                b
            }
            .display()
        ),
    );
    let vars = [
        ("HTTPS_PROXY", "http://proxy.example:3128"),
        ("https_proxy", "http://proxy.example:3129"),
        ("NO_PROXY", "localhost"),
        ("no_proxy", "127.0.0.1"),
        ("ALL_PROXY", "socks5://evil.example"),
        ("all_proxy", "socks5://evil.example"),
        ("HTTP_PROXY", "http://plain.example"),
        ("http_proxy", "http://plain.example"),
        ("CURL_HOME", "/tmp/nope"),
        ("SSL_CERT_FILE", "/tmp/nope"),
    ];
    let mut f = fetcher(&sec, &curl);
    f.proxy_env = ProxyEnv::from_vars(vars.iter().map(|(k, v)| (k.into(), v.into())));
    assert!(
        !format!("{f:?}").contains("proxy.example"),
        "Debug shows names only"
    );
    let r = f.fetch(&account(), None, &ctl());
    assert_eq!(r.status, UsageStatus::Ok, "{r:?}");
    let env = fs::read_to_string(e.log.join("curl.env")).unwrap();
    for (k, v) in &vars[..4] {
        assert!(
            env.lines().any(|l| l == format!("{k}={v}")),
            "{k} missing: {env}"
        );
    }
    for (k, _) in &vars[4..] {
        assert!(
            !env.lines().any(|l| l.starts_with(&format!("{k}="))),
            "{k} passed: {env}"
        );
    }
    check_clean(&e, &r);
}

#[test]
fn missing_programs_and_curl_failures_are_unknown() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let r = fetcher(&e.bin.join("nope"), &e.bin.join("nope")).fetch(&account(), None, &ctl());
    assert_eq!(
        r.status,
        UsageStatus::Unknown("keychain unavailable".into())
    );

    let r = fetcher(&sec, &e.bin.join("nope")).fetch(&account(), None, &ctl());
    assert_eq!(r.status, UsageStatus::Unknown("network error".into()));
    check_clean(&e, &r);

    let curl = script(&e.bin, "curl", "cat >/dev/null\nprintf '\\n000'\nexit 6\n");
    let r = fetcher(&sec, &curl).fetch(&account(), None, &ctl());
    assert_eq!(r.status, UsageStatus::Unknown("network error".into()));
    check_clean(&e, &r);

    let curl = script(&e.bin, "curl", "cat >/dev/null\nsleep 5\n");
    let mut f = fetcher(&sec, &curl);
    f.http_timeout = Duration::from_millis(500);
    let r = f.fetch(&account(), None, &ctl());
    assert_eq!(r.status, UsageStatus::Unknown("network error".into()));
    check_clean(&e, &r);
}

#[test]
fn fetcher_debug_has_no_secret() {
    let f = ClaudeFetcher::default();
    assert_eq!(f.security, PathBuf::from("/usr/bin/security"));
    assert_eq!(f.curl, PathBuf::from("/usr/bin/curl"));
    assert_no_secret("fetcher", &format!("{f:?}"));
}

#[test]
fn cancelled_before_start_never_reads_the_keychain() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    let c = ctl();
    c.cancel();
    let r = fetcher(&sec, &curl).fetch(&account(), None, &c);
    assert_eq!(r.status, UsageStatus::Disabled);
    assert!(!e.log.join("security.args").exists());
    assert!(!e.log.join("curl.args").exists());
}

#[test]
fn gate_is_rechecked_before_the_http_call() {
    let e = env();
    let sec = fake_security(&e.bin, &e.log);
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    // Allowed for the first check (before the Keychain), refused for the second (before HTTP).
    let calls = Arc::new(AtomicU32::new(0));
    let c2 = calls.clone();
    let c = FetchControl::with_gate(move || c2.fetch_add(1, Ordering::SeqCst) == 0);
    let r = fetcher(&sec, &curl).fetch(&account(), None, &c);
    assert_eq!(r.status, UsageStatus::Disabled);
    assert!(e.log.join("security.args").exists(), "keychain was read");
    assert!(!e.log.join("curl.args").exists(), "curl never ran");
    assert!(calls.load(Ordering::SeqCst) >= 2);
    check_clean(&e, &r);
}

/// True while `pid` exists in any state (a zombie counts).
fn pid_exists(pid: &str) -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

#[test]
fn cancel_kills_and_reaps_a_running_security() {
    let e = env();
    let pidfile = e.log.join("security.pid");
    let sec = script(
        &e.bin,
        "security",
        &format!(
            "sleep 30 &\necho $! > '{}.child'\necho $$ > '{}'\nwait\n",
            pidfile.display(),
            pidfile.display()
        ),
    );
    let curl = fake_curl(&e.bin, &e.log, BODY, 200);
    let c = Arc::new(ctl());
    let c2 = c.clone();
    let pf = pidfile.clone();
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(5);
        while !pf.exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        c2.cancel();
    });
    let t = Instant::now();
    let r = fetcher(&sec, &curl).fetch(&account(), None, &c);
    assert_eq!(r.status, UsageStatus::Disabled);
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    let pid = fs::read_to_string(&pidfile).unwrap();
    let child = fs::read_to_string(format!("{}.child", pidfile.display())).unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while (pid_exists(pid.trim()) || pid_exists(child.trim())) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid_exists(pid.trim()), "security reaped (no zombie)");
    assert!(!pid_exists(child.trim()), "its process group was killed");
    assert!(!e.log.join("curl.args").exists());
}

#[test]
fn timeout_kills_the_whole_process_group() {
    let e = env();
    let pidfile = e.log.join("curl.child");
    let sec = fake_security(&e.bin, &e.log);
    let curl = script(
        &e.bin,
        "curl",
        &format!(
            "cat >/dev/null\nsleep 30 &\necho $! > '{}'\nwait\n",
            pidfile.display()
        ),
    );
    let mut f = fetcher(&sec, &curl);
    f.http_timeout = Duration::from_millis(300);
    let t = Instant::now();
    let r = f.fetch(&account(), None, &ctl());
    assert_eq!(r.status, UsageStatus::Unknown("network error".into()));
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    let child = fs::read_to_string(&pidfile).unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while pid_exists(child.trim()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid_exists(child.trim()), "grandchild killed");
}
