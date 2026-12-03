//! Background poller: one thread, at most one fetch at a time, each target polled at most
//! once per `poll_interval` (default 15 min) unless refreshed, failures backed off from
//! `retry_min` doubling up to the interval. The UI reads cached reports with [`UsageService::snapshot`],
//! which only takes a short lock (never held during a fetch).
//!
//! The kill switch lives in `<data root>/usage/settings.json` (`{"enabled", "claude_keychain"}`,
//! no secrets). Off → nothing is fetched and every report reads `Disabled`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use twenty2nd_accounts::{Layout, Tool};

use crate::claude::ClaudeFetcher;
use crate::codex::CodexFetcher;
use crate::model::{AccountRef, UsageReport, UsageStatus, UsageTarget};

/// Fetches one report; called on the service thread only. Must not panic on bad data.
pub trait Fetcher: Send + Sync + 'static {
    fn fetch(&self, target: &UsageTarget) -> UsageReport;
}

/// The real fetchers: Claude via Keychain + endpoint, Codex via the shim's app-server.
#[derive(Debug, Clone)]
pub struct LiveFetcher {
    pub layout: Layout,
    pub claude: ClaudeFetcher,
    pub codex: CodexFetcher,
}

impl LiveFetcher {
    /// `path_env` is the owner's login-shell `PATH` (as for `AccountsHome::status`).
    pub fn new(layout: Layout, path_env: OsString) -> LiveFetcher {
        let codex = CodexFetcher::new(layout.shim(Tool::Codex), path_env);
        LiveFetcher {
            layout,
            claude: ClaudeFetcher::default(),
            codex,
        }
    }
}

impl Fetcher for LiveFetcher {
    fn fetch(&self, target: &UsageTarget) -> UsageReport {
        match target.tool {
            Tool::Claude => {
                let dir = match &target.account {
                    AccountRef::System => None,
                    AccountRef::Account(id) => Some(self.layout.account_dir(Tool::Claude, id)),
                };
                self.claude.fetch(&target.account, dir.as_deref())
            }
            Tool::Codex => self.codex.fetch(&target.account),
        }
    }
}

/// Persisted switches (no secrets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSettings {
    /// Master switch: off → no fetches at all.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Claude only: off → the Keychain is never read (Claude reports `Disabled`).
    #[serde(default = "yes")]
    pub claude_keychain: bool,
}

fn yes() -> bool {
    true
}

impl Default for UsageSettings {
    fn default() -> UsageSettings {
        UsageSettings {
            enabled: true,
            claude_keychain: true,
        }
    }
}

impl UsageSettings {
    pub fn path(data_root: &Path) -> PathBuf {
        data_root.join("usage").join("settings.json")
    }

    /// Defaults when missing or unreadable.
    pub fn load(data_root: &Path) -> UsageSettings {
        fs::read(UsageSettings::path(data_root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Atomic write (temp file + rename) under `<data_root>/usage/`.
    pub fn save(&self, data_root: &Path) -> std::io::Result<()> {
        let path = UsageSettings::path(data_root);
        let dir = path.parent().expect("settings path has a parent");
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".settings.json.tmp-{}", std::process::id()));
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let res = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
            fs::rename(&tmp, &path)
        })();
        if res.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        res
    }

    fn allows(&self, tool: Tool) -> bool {
        self.enabled && (tool != Tool::Claude || self.claude_keychain)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    /// Minimum time between two scheduled fetches of one target (default 15 min).
    pub poll_interval: Duration,
    /// First retry delay after a failure; doubles per failure up to `poll_interval` (30 s).
    pub retry_min: Duration,
    /// [`UsageService::refresh`] never fetches a target more often than this (30 s).
    pub refresh_min_spacing: Duration,
}

impl Default for ServiceConfig {
    fn default() -> ServiceConfig {
        ServiceConfig {
            poll_interval: Duration::from_secs(15 * 60),
            retry_min: Duration::from_secs(30),
            refresh_min_spacing: Duration::from_secs(30),
        }
    }
}

/// What the UI sees per target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageEntry {
    pub target: UsageTarget,
    /// Latest result: `None` until the first fetch finishes; `Disabled` while switched off.
    pub latest: Option<UsageReport>,
    /// Most recent `Ok` report (for "last known, 42m ago" while `latest` is `Unknown`).
    pub last_ok: Option<UsageReport>,
}

#[derive(Default)]
struct Slot {
    latest: Option<UsageReport>,
    last_ok: Option<UsageReport>,
    next_due: Option<Instant>,
    last_attempt: Option<Instant>,
    failures: u32,
}

struct State {
    targets: Vec<UsageTarget>,
    slots: HashMap<UsageTarget, Slot>,
    settings: UsageSettings,
    shutdown: bool,
    on_update: Option<Arc<dyn Fn() + Send + Sync>>,
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct UsageService {
    shared: Arc<Shared>,
    data_root: PathBuf,
}

impl UsageService {
    /// Loads the settings under `data_root` and starts the polling thread (idle until
    /// [`set_targets`](Self::set_targets)).
    pub fn start(
        data_root: PathBuf,
        fetcher: Arc<dyn Fetcher>,
        config: ServiceConfig,
    ) -> UsageService {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                targets: Vec::new(),
                slots: HashMap::new(),
                settings: UsageSettings::load(&data_root),
                shutdown: false,
                on_update: None,
            }),
            cv: Condvar::new(),
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("22nd-usage".into())
            .spawn(move || run(&worker, fetcher.as_ref(), &config))
            .expect("spawn usage thread");
        UsageService { shared, data_root }
    }

    /// Called (on the service thread) after each stored report, e.g. `ctx.request_repaint()`.
    pub fn set_on_update(&self, f: impl Fn() + Send + Sync + 'static) {
        self.shared.lock().on_update = Some(Arc::new(f));
    }

    /// The accounts to poll, in display order. New targets are fetched right away; known
    /// ones keep their cache and schedule; dropped ones are forgotten.
    pub fn set_targets(&self, targets: Vec<UsageTarget>) {
        let mut st = self.shared.lock();
        st.slots.retain(|t, _| targets.contains(t));
        for t in &targets {
            st.slots.entry(t.clone()).or_default();
        }
        st.targets = targets;
        drop(st);
        self.shared.cv.notify_all();
    }

    /// Fetch `target` soon (not sooner than `refresh_min_spacing` after its last attempt).
    pub fn refresh(&self, target: &UsageTarget) {
        let mut st = self.shared.lock();
        if let Some(slot) = st.slots.get_mut(target) {
            slot.next_due = Some(Instant::now());
            slot.failures = 0;
        }
        drop(st);
        self.shared.cv.notify_all();
    }

    pub fn refresh_all(&self) {
        let mut st = self.shared.lock();
        let now = Instant::now();
        for slot in st.slots.values_mut() {
            slot.next_due = Some(now);
            slot.failures = 0;
        }
        drop(st);
        self.shared.cv.notify_all();
    }

    /// Cached state of every target, in `set_targets` order. Never waits for a fetch.
    pub fn snapshot(&self) -> Vec<UsageEntry> {
        let st = self.shared.lock();
        st.targets.iter().map(|t| entry(&st, t)).collect()
    }

    pub fn entry(&self, target: &UsageTarget) -> Option<UsageEntry> {
        let st = self.shared.lock();
        st.slots.contains_key(target).then(|| entry(&st, target))
    }

    pub fn settings(&self) -> UsageSettings {
        self.shared.lock().settings
    }

    /// Master kill switch; persisted before it takes effect.
    pub fn set_enabled(&self, on: bool) -> std::io::Result<()> {
        self.update_settings(|s| s.enabled = on)
    }

    /// Claude Keychain switch; persisted before it takes effect.
    pub fn set_claude_keychain(&self, on: bool) -> std::io::Result<()> {
        self.update_settings(|s| s.claude_keychain = on)
    }

    fn update_settings(&self, f: impl FnOnce(&mut UsageSettings)) -> std::io::Result<()> {
        let mut st = self.shared.lock();
        let mut next = st.settings;
        f(&mut next);
        next.save(&self.data_root)?;
        let was = st.settings;
        st.settings = next;
        let now = Instant::now();
        for (t, slot) in st.slots.iter_mut() {
            if next.allows(t.tool) && !was.allows(t.tool) {
                // Switched back on: fetch now (Disabled reports are not real data).
                slot.latest = None;
                slot.next_due = Some(now);
                slot.failures = 0;
            }
        }
        drop(st);
        self.shared.cv.notify_all();
        Ok(())
    }

    /// Stops the thread after any fetch in flight (does not wait for it).
    pub fn shutdown(&self) {
        self.shared.lock().shutdown = true;
        self.shared.cv.notify_all();
    }
}

impl Drop for UsageService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn entry(st: &State, t: &UsageTarget) -> UsageEntry {
    let slot = st.slots.get(t);
    let latest = if st.settings.allows(t.tool) {
        slot.and_then(|s| s.latest.clone())
    } else {
        Some(UsageReport::disabled(t))
    };
    UsageEntry {
        target: t.clone(),
        latest,
        last_ok: slot.and_then(|s| s.last_ok.clone()),
    }
}

fn run(shared: &Shared, fetcher: &dyn Fetcher, config: &ServiceConfig) {
    let mut st = shared.lock();
    loop {
        if st.shutdown {
            return;
        }
        let now = Instant::now();
        let mut next_wake: Option<Instant> = None;
        let mut due = None;
        for t in &st.targets {
            if !st.settings.allows(t.tool) {
                continue;
            }
            let Some(slot) = st.slots.get(t) else {
                continue;
            };
            let mut at = slot.next_due.unwrap_or(now);
            if let Some(last) = slot.last_attempt {
                at = at.max(last + config.refresh_min_spacing);
            }
            if at <= now {
                due = Some(t.clone());
                break;
            }
            next_wake = Some(next_wake.map_or(at, |w| w.min(at)));
        }

        let Some(target) = due else {
            let wait = next_wake
                .map(|w| w.saturating_duration_since(now))
                .unwrap_or(Duration::from_secs(3600));
            st = shared
                .cv
                .wait_timeout(st, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            continue;
        };

        if let Some(slot) = st.slots.get_mut(&target) {
            slot.last_attempt = Some(now);
            // Provisional: if the fetch outlives a refresh, the refresh is not lost.
            slot.next_due = Some(now + config.poll_interval);
        }
        drop(st);
        let report = fetcher.fetch(&target);
        st = shared.lock();

        let Some(slot) = st.slots.get_mut(&target) else {
            continue; // target dropped while fetching
        };
        let finished = Instant::now();
        let refreshed = slot
            .next_due
            .is_some_and(|d| d < now + config.poll_interval);
        let delay = match report.status {
            UsageStatus::Ok => {
                slot.failures = 0;
                slot.last_ok = Some(report.clone());
                config.poll_interval
            }
            _ => {
                let d = backoff(config, slot.failures, &report);
                slot.failures = slot.failures.saturating_add(1);
                d
            }
        };
        if !refreshed {
            slot.next_due = Some(finished + delay);
        }
        slot.latest = Some(report);
        let notify = st.on_update.clone();
        if let Some(f) = notify {
            drop(st);
            f();
            st = shared.lock();
        }
    }
}

/// `retry_min * 2^failures`, capped at the poll interval. Claude 429/401 wait the full
/// interval: the endpoint punishes polling with long rate limits.
fn backoff(config: &ServiceConfig, failures: u32, report: &UsageReport) -> Duration {
    if report.tool == Tool::Claude
        && matches!(&report.status, UsageStatus::Unknown(r) if r == "rate limited" || r == "unauthorized")
    {
        return config.poll_interval;
    }
    let factor = 1u32.checked_shl(failures.min(16)).unwrap_or(u32::MAX);
    config
        .retry_min
        .checked_mul(factor)
        .unwrap_or(config.poll_interval)
        .min(config.poll_interval)
}
