//! Codex fetch through the real 22nd shim and a fake `codex` on PATH speaking JSON-RPC.
#![cfg(unix)]

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::*;
use twenty2nd_accounts::{AccountsHome, SharedDirs, Tool};
use twenty2nd_usage::codex::CodexFetcher;
use twenty2nd_usage::{AccountRef, FetchControl, UsageStatus};

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    bin: PathBuf,
    log: PathBuf,
    home: AccountsHome,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("data");
    let bin = tmp.path().join("bin");
    let log = tmp.path().join("log");
    let fake_home = tmp.path().join("home");
    for d in [
        &bin,
        &log,
        &fake_home.join(".codex"),
        &fake_home.join(".claude"),
    ] {
        fs::create_dir_all(d).expect("mkdir");
    }
    let home = AccountsHome::new(root.clone(), SharedDirs::from_home(&fake_home));
    home.install().expect("install shims");
    Env {
        root,
        bin,
        log,
        home,
        _tmp: tmp,
    }
}

const OK_RESULT: &str = r#"{"rateLimits":{"primary":{"usedPercent":4,"windowDurationMins":300,"resetsAt":1900000000},"secondary":{"usedPercent":35,"windowDurationMins":10080,"resetsAt":1900500000},"planType":"plus"}}"#;

/// Fake `codex` app-server: logs argv/env, answers initialize then rateLimits/read.
fn fake_codex(e: &Env, result: &str) -> PathBuf {
    script(
        &e.bin,
        "codex",
        &format!(
            "printf '%s\\n' \"$@\" > '{log}/codex.args'\n\
             printf '%s\\n' \"${{CODEX_HOME-none}}\" > '{log}/codex.home'\n\
             IFS= read -r l1; printf '%s\\n' \"$l1\" > '{log}/rpc.1'\n\
             case \"$l1\" in *'\"method\":\"initialize\"'*) ;; *) exit 3 ;; esac\n\
             echo '{{\"method\":\"noise/notification\",\"params\":{{}}}}'\n\
             echo '{{\"id\":1,\"result\":{{\"userAgent\":\"fake\"}}}}'\n\
             IFS= read -r l2; printf '%s\\n' \"$l2\" > '{log}/rpc.2'\n\
             IFS= read -r l3; printf '%s\\n' \"$l3\" > '{log}/rpc.3'\n\
             echo 'garbage line'\n\
             echo '{{\"id\":2,\"result\":{result}}}'\n\
             IFS= read -r _ || :\n",
            log = e.log.display()
        ),
    )
}

fn fetcher(e: &Env) -> CodexFetcher {
    let path = format!("{}:/usr/bin:/bin", e.bin.display());
    let mut f = CodexFetcher::new(e.home.layout().shim(Tool::Codex), OsString::from(path));
    f.init_timeout = Duration::from_secs(5);
    f.rpc_timeout = Duration::from_secs(5);
    f
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn account_runs_app_server_with_its_codex_home() {
    let e = env();
    let acct = e.home.add(Tool::Codex, "b", 0).expect("add account");
    fake_codex(&e, OK_RESULT);
    let account = AccountRef::Account(acct.id.clone());
    let r = fetcher(&e).fetch(&account, &FetchControl::default());

    assert_eq!(r.status, UsageStatus::Ok, "{r:?}");
    assert_eq!(r.tool, Tool::Codex);
    assert_eq!(r.account, account);
    assert_eq!(r.windows.len(), 2);
    assert_eq!(
        (r.windows[0].label.as_str(), r.windows[0].used_pct),
        ("5h", 4)
    );
    assert_eq!(
        (r.windows[1].label.as_str(), r.windows[1].used_pct),
        ("week", 35)
    );

    assert_eq!(
        read(&e.log.join("codex.args")).lines().collect::<Vec<_>>(),
        [
            "-c",
            "approval_policy=never",
            "-c",
            "features.plugins=false",
            "app-server"
        ]
    );
    let want_home = e.home.layout().account_dir(Tool::Codex, &acct.id);
    assert_eq!(
        read(&e.log.join("codex.home")).trim(),
        want_home.to_str().unwrap()
    );
    assert!(read(&e.log.join("rpc.1")).contains("\"id\":1"));
    assert!(read(&e.log.join("rpc.2")).contains("\"method\":\"initialized\""));
    let l3 = read(&e.log.join("rpc.3"));
    assert!(
        l3.contains("\"method\":\"account/rateLimits/read\""),
        "{l3}"
    );
    assert!(l3.contains("\"id\":2"), "{l3}");
    // Nothing was written into the account dir or data root except what the shims made.
    assert!(!want_home.join("auth.json").exists());
    assert_tree_clean(&e.root);
}

#[test]
fn system_runs_without_codex_home() {
    let e = env();
    fake_codex(&e, OK_RESULT);
    let r = fetcher(&e).fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Ok, "{r:?}");
    assert_eq!(read(&e.log.join("codex.home")).trim(), "none");
}

#[test]
fn rpc_error_and_malformed_result_are_unknown() {
    let e = env();
    fake_codex(&e, r#"{"rateLimits":null}"#);
    let r = fetcher(&e).fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("malformed response".into()));

    script(
        &e.bin,
        "codex",
        "read -r l\necho '{\"id\":1,\"result\":{}}'\nread -r l\nread -r l\n\
         echo '{\"id\":2,\"error\":{\"code\":-32600,\"message\":\"not signed in\"}}'\n",
    );
    let r = fetcher(&e).fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex error".into()));
}

#[test]
fn exit_and_timeouts_are_unknown_and_bounded() {
    let e = env();
    script(&e.bin, "codex", "exit 1\n");
    let r = fetcher(&e).fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex exited".into()));

    script(&e.bin, "codex", "sleep 30\n");
    let mut f = fetcher(&e);
    f.init_timeout = Duration::from_millis(400);
    let t = Instant::now();
    let r = f.fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex timeout".into()));
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());

    script(
        &e.bin,
        "codex",
        "read -r l\necho '{\"id\":1,\"result\":{}}'\nsleep 30\n",
    );
    let mut f = fetcher(&e);
    f.rpc_timeout = Duration::from_millis(400);
    let r = f.fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex timeout".into()));
}

#[test]
fn missing_shim_or_codex_is_unknown() {
    let e = env();
    let r = CodexFetcher::new(e.bin.join("nope"), OsString::from("/usr/bin:/bin"))
        .fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex unavailable".into()));
    // Shim present but no codex on PATH: shim exits 127.
    let r = fetcher(&e).fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex exited".into()));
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
fn timeout_kills_the_group_and_does_not_hang_on_inherited_stdout() {
    let e = env();
    let pids = e.log.join("pids");
    // A grandchild keeps our stdout pipe open; the leader stops answering.
    script(
        &e.bin,
        "codex",
        &format!(
            "sleep 30 &\necho $! > '{p}.child'\necho $$ > '{p}'\nread -r l\nsleep 30\n",
            p = pids.display()
        ),
    );
    let mut f = fetcher(&e);
    // Long enough for a freshly written script to start (first-launch scan on macOS).
    f.init_timeout = Duration::from_millis(1500);
    let t = Instant::now();
    let r = f.fetch(&AccountRef::System, &FetchControl::default());
    assert_eq!(r.status, UsageStatus::Unknown("codex timeout".into()));
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    let leader = fs::read_to_string(&pids).unwrap();
    let child = fs::read_to_string(format!("{}.child", pids.display())).unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while (pid_exists(leader.trim()) || pid_exists(child.trim())) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid_exists(leader.trim()), "leader reaped");
    assert!(
        !pid_exists(child.trim()),
        "grandchild killed with the group"
    );
}

#[test]
fn cancel_stops_a_running_app_server() {
    let e = env();
    script(&e.bin, "codex", "sleep 30\n");
    let c = std::sync::Arc::new(FetchControl::default());
    let c2 = c.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        c2.cancel();
    });
    let t = Instant::now();
    let r = fetcher(&e).fetch(&AccountRef::System, &c);
    assert_eq!(r.status, UsageStatus::Disabled);
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}
