//! UsageService: polling cadence, cache, non-blocking snapshot, kill switch persistence,
//! and an end-to-end redaction check through the live fetcher with fakes.

mod common;

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use common::*;
use twenty2nd_accounts::Layout;
use twenty2nd_usage::claude::ClaudeFetcher;
use twenty2nd_usage::service::{Fetcher, LiveFetcher, ServiceConfig, UsageService, UsageSettings};
use twenty2nd_usage::{AccountId, AccountRef, Tool, UsageReport, UsageStatus, UsageTarget, Window};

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
    fn fetch(&self, t: &UsageTarget) -> UsageReport {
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
        refresh_min_spacing: Duration::from_millis(0),
    }
}

#[test]
fn defaults() {
    let c = ServiceConfig::default();
    assert_eq!(c.poll_interval, Duration::from_secs(15 * 60));
    assert_eq!(c.retry_min, Duration::from_secs(30));
    assert_eq!(c.refresh_min_spacing, Duration::from_secs(30));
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
    fn fetch(&self, t: &UsageTarget) -> UsageReport {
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
fn corrupt_settings_fall_back_to_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("usage")).unwrap();
    fs::write(tmp.path().join("usage/settings.json"), "{{{").unwrap();
    assert_eq!(UsageSettings::load(tmp.path()), UsageSettings::default());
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
