//! UsageService: polling cadence, cache, non-blocking snapshot, kill switch persistence,
//! and an end-to-end redaction check through the live fetcher with fakes.

#[cfg(unix)]
mod common;

use std::collections::HashMap;
use std::fs;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[cfg(unix)]
use common::*;
use twenty2nd_usage::service::{Fetcher, ServiceConfig, UsageService, UsageSettings};
use twenty2nd_usage::{
    AccountId, AccountRef, FetchControl, Tool, UsageReport, UsageStatus, UsageTarget, Window,
};

fn target(tool: Tool, id: &str) -> UsageTarget {
    UsageTarget {
        tool,
        account: AccountRef::Account(AccountId::parse(id).expect("id")),
    }
}

/// Counts calls per target; answers Ok, or Unknown for targets listed in `fail`.
#[derive(Default)]
struct Counting {
    calls: Mutex<HashMap<UsageTarget, u32>>,
    fail: Vec<UsageTarget>,
}

impl Fetcher for Counting {
    fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
        *self.calls.lock().unwrap().entry(t.clone()).or_default() += 1;
        if self.fail.contains(t) {
            return UsageReport::unknown(t, "boom");
        }
        UsageReport {
            tool: t.tool,
            account: t.account.clone(),
            windows: vec![Window {
                label: "5h".into(),
                used_pct: 7,
                resets_at: None,
            }],
            fetched_at: SystemTime::now(),
            status: UsageStatus::Ok,
        }
    }
}

impl Counting {
    fn count(&self, t: &UsageTarget) -> u32 {
        self.calls.lock().unwrap().get(t).copied().unwrap_or(0)
    }
}

fn wait_until(what: &str, timeout: Duration, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn config(poll: Duration) -> ServiceConfig {
    ServiceConfig {
        poll_interval: poll,
        retry_min: Duration::from_millis(50),
        min_spacing: Duration::from_millis(0),
    }
}

#[test]
fn defaults() {
    let c = ServiceConfig::default();
    assert_eq!(c.poll_interval, Duration::from_secs(15 * 60));
    assert_eq!(c.retry_min, Duration::from_secs(60));
    assert_eq!(c.min_spacing, Duration::from_secs(60));
    let s = UsageSettings::default();
    assert!(s.enabled && s.claude_keychain);
}

#[test]
fn polls_each_target_once_per_interval_and_caches() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Arc::new(Counting::default());
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    let a = target(Tool::Claude, "a");
    let b = target(Tool::Codex, "b");
    assert!(svc.snapshot().is_empty());
    svc.set_targets(vec![a.clone(), b.clone()]);
    wait_until("both fetched", Duration::from_secs(5), || {
        svc.snapshot().iter().all(|e| e.latest.is_some())
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(f.count(&a), 1);
    assert_eq!(f.count(&b), 1);

    let snap = svc.snapshot();
    assert_eq!(snap.len(), 2);
    assert_eq!(snap[0].target, a);
    assert_eq!(snap[1].target, b);
    let latest = snap[0].latest.as_ref().unwrap();
    assert_eq!(latest.status, UsageStatus::Ok);
    assert_eq!(snap[0].last_ok.as_ref(), Some(latest));
    assert_eq!(
        svc.entry(&b).unwrap().latest.unwrap().windows[0].used_pct,
        7
    );

    // Forced refresh fetches again; re-setting the same targets does not.
    svc.set_targets(vec![a.clone(), b.clone()]);
    svc.refresh(&a);
    wait_until("refresh", Duration::from_secs(5), || f.count(&a) == 2);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(f.count(&b), 1);
    svc.shutdown();
}

#[test]
fn short_interval_repolls() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Arc::new(Counting::default());
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_millis(100)),
    );
    let a = target(Tool::Codex, "a");
    svc.set_targets(vec![a.clone()]);
    wait_until("repoll", Duration::from_secs(5), || f.count(&a) >= 3);
    let n = f.count(&a);
    assert!(n < 30, "polled too often: {n}");
}

#[test]
fn failures_back_off_and_keep_last_ok_separate() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Claude, "a");
    let f = Arc::new(Counting {
        fail: vec![a.clone()],
        ..Default::default()
    });
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    wait_until("retries", Duration::from_secs(5), || f.count(&a) >= 3);
    let e = svc.entry(&a).unwrap();
    assert_eq!(
        e.latest.unwrap().status,
        UsageStatus::Unknown("boom".into())
    );
    assert!(e.last_ok.is_none());
    // Backoff doubles from 50 ms: within 600 ms at most ~5 attempts, never a busy loop.
    std::thread::sleep(Duration::from_millis(600));
    assert!(f.count(&a) < 10, "no backoff: {}", f.count(&a));
}

/// Blocks inside fetch until released.
struct Blocking {
    rx: Mutex<mpsc::Receiver<()>>,
    entered: Mutex<mpsc::Sender<()>>,
}

impl Fetcher for Blocking {
    fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
        let _ = self.entered.lock().unwrap().send(());
        let _ = self.rx.lock().unwrap().recv();
        UsageReport::unknown(t, "released")
    }
}

#[test]
fn snapshot_never_waits_for_a_fetch() {
    let tmp = tempfile::tempdir().unwrap();
    let (release, rx) = mpsc::channel();
    let (entered_tx, entered) = mpsc::channel();
    let f = Arc::new(Blocking {
        rx: Mutex::new(rx),
        entered: Mutex::new(entered_tx),
    });
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f,
        config(Duration::from_secs(3600)),
    );
    let a = target(Tool::Codex, "a");
    svc.set_targets(vec![a.clone()]);
    entered
        .recv_timeout(Duration::from_secs(5))
        .expect("fetch started");
    let t = Instant::now();
    let snap = svc.snapshot();
    let _ = svc.settings();
    svc.set_targets(vec![a.clone()]);
    assert!(t.elapsed() < Duration::from_millis(100));
    assert_eq!(snap.len(), 1);
    assert!(snap[0].latest.is_none());
    release.send(()).unwrap();
    wait_until("stored", Duration::from_secs(5), || {
        svc.entry(&a).and_then(|e| e.latest).is_some()
    });
}

#[test]
fn kill_switch_persists_and_stops_fetching() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let f = Arc::new(Counting::default());
    let a = target(Tool::Claude, "a");
    let b = target(Tool::Codex, "b");
    {
        let svc = UsageService::start(root.clone(), f.clone(), config(Duration::from_millis(50)));
        svc.set_enabled(false).expect("persist");
        svc.set_targets(vec![a.clone(), b.clone()]);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(f.count(&a) + f.count(&b), 0);
        for e in svc.snapshot() {
            assert_eq!(e.latest.unwrap().status, UsageStatus::Disabled);
        }
        svc.shutdown();
    }
    let text = fs::read_to_string(root.join("usage/settings.json")).expect("settings file");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["enabled"], false);

    // Restart: still off. Then the Claude-only switch: Codex runs, Claude does not.
    let svc = UsageService::start(root.clone(), f.clone(), config(Duration::from_secs(3600)));
    assert!(!svc.settings().enabled);
    svc.set_claude_keychain(false).expect("persist");
    svc.set_enabled(true).expect("persist");
    svc.set_targets(vec![a.clone(), b.clone()]);
    wait_until("codex fetched", Duration::from_secs(5), || f.count(&b) == 1);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(f.count(&a), 0);
    assert_eq!(
        svc.entry(&a).unwrap().latest.unwrap().status,
        UsageStatus::Disabled
    );
    assert!(!UsageSettings::load(&root).claude_keychain);
    assert!(UsageSettings::load(&root).enabled);
}

#[test]
fn missing_settings_give_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(UsageSettings::load(tmp.path()), UsageSettings::default());
}

#[test]
fn corrupt_or_unreadable_settings_fail_closed_and_are_kept() {
    let closed = UsageSettings {
        enabled: false,
        claude_keychain: false,
    };
    for content in [
        "{{{",
        "",
        "{}",
        "{\"enabled\": true}",
        "[true]",
        "{\"enabled\":1,\"claude_keychain\":true}",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("usage/settings.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, content).unwrap();
        assert_eq!(UsageSettings::load(tmp.path()), closed, "{content:?}");

        // The service starts closed, fetches nothing, and leaves the file alone.
        let f = Arc::new(Counting::default());
        let svc = UsageService::start(
            tmp.path().to_path_buf(),
            f.clone(),
            config(Duration::from_millis(50)),
        );
        assert_eq!(svc.settings(), closed);
        let a = target(Tool::Codex, "a");
        svc.set_targets(vec![a.clone()]);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(f.count(&a), 0);
        svc.shutdown();
        assert_eq!(fs::read_to_string(&file).unwrap(), content);
    }

    // Unreadable (a directory where the file should be): also closed.
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("usage/settings.json")).unwrap();
    assert_eq!(UsageSettings::load(tmp.path()), closed);

    // Changing a switch rewrites the file (only then).
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("usage/settings.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "garbage").unwrap();
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        Arc::new(Counting::default()),
        config(Duration::from_secs(3600)),
    );
    svc.set_enabled(true).unwrap();
    assert_eq!(
        UsageSettings::load(tmp.path()),
        UsageSettings {
            enabled: true,
            claude_keychain: false
        }
    );
}

#[test]
fn refresh_is_ignored_while_backing_off_after_429() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Claude, "a");
    struct RateLimited(Mutex<u32>);
    impl Fetcher for RateLimited {
        fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
            *self.0.lock().unwrap() += 1;
            UsageReport::unknown(t, "rate limited")
        }
    }
    let f = Arc::new(RateLimited(Mutex::new(0)));
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    wait_until("first fetch", Duration::from_secs(5), || {
        *f.0.lock().unwrap() == 1
    });
    let before = svc.entry(&a).unwrap();
    for _ in 0..5 {
        svc.refresh(&a);
        svc.refresh_all();
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*f.0.lock().unwrap(), 1, "refresh bypassed the 429 backoff");
    assert_eq!(svc.entry(&a).unwrap(), before, "state unchanged");
}

/// Final review S11: after a denied Keychain prompt the account is not fetched again on its
/// own (no prompt every poll interval); a manual refresh asks once more.
#[test]
fn keychain_denial_pauses_until_a_manual_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Claude, "a");
    let b = target(Tool::Claude, "b");
    struct Denied(Mutex<HashMap<UsageTarget, u32>>);
    impl Fetcher for Denied {
        fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
            *self.0.lock().unwrap().entry(t.clone()).or_default() += 1;
            UsageReport::unknown(t, "keychain access denied")
        }
    }
    let f = Arc::new(Denied(Mutex::default()));
    let count = |t: &UsageTarget| f.0.lock().unwrap().get(t).copied().unwrap_or(0);
    // A short interval and retry: without the pause it would be asked again many times.
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_millis(50)),
    );
    svc.set_targets(vec![a.clone(), b.clone()]);
    wait_until("first fetches", Duration::from_secs(5), || {
        count(&a) == 1 && count(&b) == 1
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!((count(&a), count(&b)), (1, 1), "asked again after a denial");
    assert_eq!(
        svc.entry(&a).unwrap().latest.unwrap().status,
        UsageStatus::Unknown("keychain access denied".into())
    );
    svc.refresh(&a);
    wait_until("manual refresh", Duration::from_secs(5), || count(&a) == 2);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!((count(&a), count(&b)), (2, 1), "one refresh, one more ask");
    svc.refresh_all();
    wait_until("refresh all", Duration::from_secs(5), || {
        count(&a) == 3 && count(&b) == 2
    });
}

/// Final review S11: a Keychain timeout (a prompt left unanswered) waits the full interval.
#[test]
fn keychain_timeout_waits_the_full_interval() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Claude, "a");
    struct Slow(Mutex<u32>);
    impl Fetcher for Slow {
        fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
            *self.0.lock().unwrap() += 1;
            UsageReport::unknown(t, "keychain timeout")
        }
    }
    let f = Arc::new(Slow(Mutex::new(0)));
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    wait_until("first fetch", Duration::from_secs(5), || {
        *f.0.lock().unwrap() == 1
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(*f.0.lock().unwrap(), 1, "retried before the interval");
}

#[test]
fn refresh_respects_min_spacing() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Arc::new(Counting::default());
    let mut cfg = config(Duration::from_secs(3600));
    cfg.min_spacing = Duration::from_millis(500);
    let svc = UsageService::start(tmp.path().to_path_buf(), f.clone(), cfg);
    let a = target(Tool::Codex, "a");
    svc.set_targets(vec![a.clone()]);
    wait_until("first fetch", Duration::from_secs(5), || f.count(&a) == 1);
    let t = Instant::now();
    svc.refresh(&a);
    wait_until("second fetch", Duration::from_secs(5), || f.count(&a) == 2);
    assert!(
        t.elapsed() >= Duration::from_millis(400),
        "{:?}",
        t.elapsed()
    );
}

#[cfg(unix)]
mod fake_binaries {
    use super::*;
    use std::ffi::OsString;
    use twenty2nd_accounts::{AccountsHome, Layout, SharedDirs};
    use twenty2nd_usage::claude::{claude_config_dir, keychain_service, ClaudeFetcher};
    use twenty2nd_usage::service::LiveFetcher;

    /// True while `pid` exists in any state (a zombie counts).
    fn pid_exists(pid: &str) -> bool {
        std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(false)
    }

    #[test]
    fn switching_off_kills_an_in_flight_keychain_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("data");
        let bin = tmp.path().join("bin");
        let log = tmp.path().join("log");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&log).unwrap();
        let pidfile = log.join("security.pid");
        let mut live = LiveFetcher::new(Layout::new(root.clone()), OsString::from("/usr/bin:/bin"));
        live.claude = ClaudeFetcher {
            security: script(
                &bin,
                "security",
                &format!("echo $$ > '{}'\nexec sleep 30\n", pidfile.display()),
            ),
            curl: fake_curl(&bin, &log, "{}", 200),
            keychain_timeout: Duration::from_secs(60),
            http_timeout: Duration::from_secs(5),
            proxy_env: Default::default(),
        };
        let svc = UsageService::start(
            root.clone(),
            Arc::new(live),
            config(Duration::from_secs(3600)),
        );
        let a = target(Tool::Claude, "a");
        svc.set_targets(vec![a.clone()]);
        wait_until("security started", Duration::from_secs(5), || {
            pidfile.exists()
        });
        std::thread::sleep(Duration::from_millis(50));
        let pid = fs::read_to_string(&pidfile).unwrap();
        let t = Instant::now();
        svc.set_claude_keychain(false).unwrap();
        wait_until("security killed", Duration::from_secs(2), || {
            !pid_exists(pid.trim())
        });
        assert!(t.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            svc.entry(&a).unwrap().latest.unwrap().status,
            UsageStatus::Disabled
        );
        assert!(!log.join("curl.args").exists());
    }

    #[test]
    fn keychain_service_matches_the_shim_with_trailing_slash_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::path::PathBuf::from(format!("{}/data/", tmp.path().display()));
        let bin = tmp.path().join("bin");
        let log = tmp.path().join("log");
        let fake_home = tmp.path().join("home");
        for d in [&log, &fake_home.join(".claude"), &fake_home.join(".codex")] {
            fs::create_dir_all(d).unwrap();
        }
        let home = AccountsHome::new(root.clone(), SharedDirs::from_home(&fake_home));
        home.install().unwrap();
        let acct = home.add(Tool::Claude, "a", 0).unwrap();

        // What the real shim exports as CLAUDE_CONFIG_DIR.
        script(&bin, "claude", "printf '%s' \"$CLAUDE_CONFIG_DIR\"\n");
        let out = std::process::Command::new(home.layout().shim(Tool::Claude))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("TWENTY2ND_CLAUDE_ACCOUNT", acct.id.as_str())
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        let exported = String::from_utf8(out.stdout).unwrap();
        assert!(exported.ends_with("/accounts/claude/a"), "{exported}");
        assert_eq!(claude_config_dir(&root, &acct.id), exported);

        // The live fetcher asks the Keychain for exactly that service.
        let mut live = LiveFetcher::new(Layout::new(root.clone()), OsString::from("/usr/bin:/bin"));
        live.claude.security = fake_security(&bin, &log);
        live.claude.curl = fake_curl(&bin, &log, "{\"five_hour\":{\"utilization\":1}}", 200);
        let r = live.fetch(
            &UsageTarget {
                tool: Tool::Claude,
                account: AccountRef::Account(acct.id.clone()),
            },
            &FetchControl::default(),
        );
        assert_eq!(r.status, UsageStatus::Ok);
        let args = fs::read_to_string(log.join("security.args")).unwrap();
        assert_eq!(
            args.lines().nth(2),
            Some(keychain_service(Some(&exported)).as_str())
        );
    }

    #[test]
    fn live_fetcher_end_to_end_leaks_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("data");
        let bin = tmp.path().join("bin");
        let log = tmp.path().join("log");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&log).unwrap();
        let mut live = LiveFetcher::new(Layout::new(root.clone()), OsString::from("/usr/bin:/bin"));
        live.claude = ClaudeFetcher {
            security: fake_security(&bin, &log),
            curl: fake_curl(&bin, &log, "{\"five_hour\":{\"utilization\":36}}", 200),
            keychain_timeout: Duration::from_secs(5),
            http_timeout: Duration::from_secs(5),
            proxy_env: Default::default(),
        };
        let svc = UsageService::start(
            root.clone(),
            Arc::new(live),
            config(Duration::from_secs(3600)),
        );
        let a = target(Tool::Claude, "a");
        svc.set_targets(vec![
            a.clone(),
            UsageTarget {
                tool: Tool::Claude,
                account: AccountRef::System,
            },
        ]);
        wait_until("fetched", Duration::from_secs(10), || {
            svc.snapshot().iter().all(|e| e.latest.is_some())
        });
        let snap = svc.snapshot();
        assert_eq!(snap[0].latest.as_ref().unwrap().status, UsageStatus::Ok);
        assert_eq!(snap[0].latest.as_ref().unwrap().windows[0].used_pct, 36);
        assert_no_secret("snapshot", &format!("{snap:?}"));
        let sec_args = fs::read_to_string(log.join("security.args")).unwrap();
        assert_no_secret("security argv", &sec_args);
        assert_no_secret(
            "curl argv",
            &fs::read_to_string(log.join("curl.args")).unwrap(),
        );
        svc.set_enabled(false).unwrap();
        svc.shutdown();
        assert_tree_clean(&root);
    }
}

/// A removed account that comes back (maybe as another login) shows no stale quota.
#[test]
fn dropped_target_forgets_cached_reports() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Codex, "work");
    let f = Arc::new(Counting::default());
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    wait_until("first report", Duration::from_secs(5), || {
        svc.entry(&a).is_some_and(|e| e.latest.is_some())
    });
    svc.set_targets(vec![]);
    svc.set_targets(vec![a.clone()]);
    let e = svc.entry(&a).expect("target is active again");
    assert!(
        e.latest.is_none() && e.last_ok.is_none(),
        "stale quota kept"
    );
}

/// Blocks each fetch until released, so a test can act while the fetch is in flight.
struct Gated {
    go: Mutex<mpsc::Receiver<()>>,
    status: UsageStatus,
    calls: std::sync::atomic::AtomicU32,
}

impl Fetcher for Gated {
    fn fetch(&self, t: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _ = self.go.lock().unwrap().recv();
        let mut r = Counting::default().fetch(t, _ctl);
        r.status = self.status.clone();
        r
    }
}

/// A fetch started before the account was dropped and re-added never publishes its report.
#[test]
fn in_flight_result_of_an_old_login_is_not_published() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Codex, "work");
    let (tx, rx) = mpsc::channel();
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        Arc::new(Gated {
            go: Mutex::new(rx),
            status: UsageStatus::Ok,
            calls: Default::default(),
        }),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    std::thread::sleep(Duration::from_millis(100)); // fetch is now blocked in flight
    svc.set_targets(vec![]);
    svc.set_targets(vec![a.clone()]);
    tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let e = svc.entry(&a).expect("active");
    assert!(
        e.latest.is_none() && e.last_ok.is_none(),
        "old login's quota published"
    );
}

/// A refresh queued while a Claude fetch is in flight does not survive that fetch's 429.
#[test]
fn rate_limit_beats_a_refresh_queued_during_the_fetch() {
    let tmp = tempfile::tempdir().unwrap();
    let a = target(Tool::Claude, "work");
    let (tx, rx) = mpsc::channel();
    let f = Arc::new(Gated {
        go: Mutex::new(rx),
        status: UsageStatus::Unknown("rate limited".into()),
        calls: Default::default(),
    });
    let svc = UsageService::start(
        tmp.path().to_path_buf(),
        f.clone(),
        config(Duration::from_secs(3600)),
    );
    svc.set_targets(vec![a.clone()]);
    std::thread::sleep(Duration::from_millis(100));
    svc.refresh(&a); // queued while in flight
    tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        f.calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "refetched during the 429 cooldown"
    );
    drop(tx);
}
