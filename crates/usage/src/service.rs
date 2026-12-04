//! Background poller: one thread, at most one fetch at a time, each target polled at most
//! once per `poll_interval` (default 15 min), never twice within `min_spacing` (60 s), failures
//! backed off from `retry_min` doubling up to the interval (Claude 429/401 and a Keychain
//! timeout: the full interval). A Keychain prompt the user denied pauses that account until a
//! manual refresh (no prompt per poll). A manual refresh is ignored while a target is backing
//! off. The UI reads cached reports
//! with [`UsageService::snapshot`], which only takes a short lock (never held during a fetch).
//!
//! The kill switches live in `<data root>/usage/settings.json` (`{"enabled", "claude_keychain"}`,
//! no secrets). A missing file means both on; an unreadable or corrupt file means both off
//! (fail closed) and is left untouched until the user flips a switch. Off → nothing is
//! fetched, an in-flight fetch of that tool is cancelled (its child killed), and every report
//! reads `Disabled`. The worker re-checks the switch under the lock before the Keychain read
//! and again before the HTTP call.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use twenty2nd_accounts::{Layout, Tool};

#[cfg(unix)]
use crate::claude::claude_config_dir;
use crate::claude::ClaudeFetcher;
use crate::codex::CodexFetcher;
use crate::control::FetchControl;
#[cfg(unix)]
use crate::model::AccountRef;
use crate::model::{UsageReport, UsageStatus, UsageTarget};

/// Fetches one report; called on the service thread only. Must not panic on bad data.
/// Must stop (returning a `Disabled` report) once `ctl.should_stop()`.
pub trait Fetcher: Send + Sync + 'static {
    fn fetch(&self, target: &UsageTarget, ctl: &FetchControl) -> UsageReport;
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

/// Fixed short reason shown while quota is not available on Windows (never subprocess output).
pub const WINDOWS_PENDING: &str = "not on Windows yet";

/// What every fetch returns on Windows until W3 (Claude credentials) and the Codex port land:
/// no network, no subprocess, no credential read. The status bar shows `—`.
pub fn windows_fetch(target: &UsageTarget) -> UsageReport {
    UsageReport::unknown(target, WINDOWS_PENDING)
}

impl Fetcher for LiveFetcher {
    #[cfg(not(unix))]
    fn fetch(&self, target: &UsageTarget, _ctl: &FetchControl) -> UsageReport {
        windows_fetch(target)
    }

    #[cfg(unix)]
    fn fetch(&self, target: &UsageTarget, ctl: &FetchControl) -> UsageReport {
        match target.tool {
            Tool::Claude => {
                let dir = match &target.account {
                    AccountRef::System => None,
                    AccountRef::Account(id) => Some(claude_config_dir(&self.layout.root, id)),
                };
                self.claude.fetch(&target.account, dir.as_deref(), ctl)
            }
            Tool::Codex => self.codex.fetch(&target.account, ctl),
        }
    }
}

/// Persisted switches (no secrets). Both fields are required in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageSettings {
    /// Master switch: off → no fetches at all.
    pub enabled: bool,
    /// Claude only: off → the Keychain is never read (Claude reports `Disabled`).
    pub claude_keychain: bool,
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

    /// Both switches off.
    pub const CLOSED: UsageSettings = UsageSettings {
        enabled: false,
        claude_keychain: false,
    };

    /// Missing file → defaults (on). Unreadable or corrupt → [`UsageSettings::CLOSED`]
    /// (fail closed; the file is not rewritten here).
    pub fn load(data_root: &Path) -> UsageSettings {
        match fs::read(UsageSettings::path(data_root)) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or(UsageSettings::CLOSED),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => UsageSettings::default(),
            Err(_) => UsageSettings::CLOSED,
        }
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
    /// Time between two scheduled fetches of one target (default 15 min).
    pub poll_interval: Duration,
    /// First retry delay after a failure; doubles per failure up to `poll_interval` (60 s).
    pub retry_min: Duration,
    /// Hard floor between any two fetches of one target, refresh included (60 s).
    pub min_spacing: Duration,
}

impl Default for ServiceConfig {
    fn default() -> ServiceConfig {
        ServiceConfig {
            poll_interval: Duration::from_secs(15 * 60),
            retry_min: Duration::from_secs(60),
            min_spacing: Duration::from_secs(60),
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
    /// The Keychain refused access (the user denied the prompt): not fetched again until a
    /// manual refresh.
    paused: bool,
    /// Bumped each time the target is dropped: a fetch started under an older generation
    /// may belong to a previous login and never publishes its report.
    generation: u64,
}

struct State {
    targets: Vec<UsageTarget>,
    slots: HashMap<UsageTarget, Slot>,
    settings: UsageSettings,
    shutdown: bool,
    on_update: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The fetch running now and its cancel flag.
    in_flight: Option<(UsageTarget, Arc<AtomicBool>)>,
}

impl State {
    /// Cancels the in-flight fetch when its tool is no longer allowed (or on shutdown).
    fn cancel_disallowed(&self) {
        if let Some((t, flag)) = &self.in_flight {
            if self.shutdown || !self.settings.allows(t.tool) {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }
}

impl Slot {
    /// Backing off after a failure: a manual refresh must not cut the wait short.
    fn backing_off(&self, now: Instant) -> bool {
        self.failures > 0 && self.next_due.is_some_and(|d| d > now)
    }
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
                in_flight: None,
            }),
            cv: Condvar::new(),
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("22nd-usage".into())
            .spawn(move || run(worker, fetcher.as_ref(), &config))
            .expect("spawn usage thread");
        UsageService { shared, data_root }
    }

    /// Called (on the service thread) after each stored report, e.g. `ctx.request_repaint()`.
    pub fn set_on_update(&self, f: impl Fn() + Send + Sync + 'static) {
        self.shared.lock().on_update = Some(Arc::new(f));
    }

    /// The accounts to poll, in display order. New targets are fetched right away; known
    /// ones keep their cache and schedule; dropped ones stop being polled but keep their
    /// schedule and backoff, so dropping and re-adding an account cannot bypass a 429.
    pub fn set_targets(&self, targets: Vec<UsageTarget>) {
        let mut st = self.shared.lock();
        // A dropped account may come back as a different login under the same id: its
        // cached reports go, its schedule and backoff stay.
        for (t, slot) in st.slots.iter_mut() {
            if !targets.contains(t) {
                slot.latest = None;
                slot.last_ok = None;
                slot.generation += 1;
            }
        }
        for t in &targets {
            st.slots.entry(t.clone()).or_default();
        }
        st.targets = targets;
        drop(st);
        self.shared.cv.notify_all();
    }

    /// Fetch `target` soon: not within `min_spacing` of its last attempt, and not at all
    /// while it is backing off after a failure (e.g. a 429; the request is then ignored).
    pub fn refresh(&self, target: &UsageTarget) {
        let mut st = self.shared.lock();
        let now = Instant::now();
        if let Some(slot) = st.slots.get_mut(target) {
            if !slot.backing_off(now) {
                slot.next_due = Some(now);
                slot.paused = false;
            }
        }
        drop(st);
        self.shared.cv.notify_all();
    }

    /// [`refresh`](Self::refresh) for every target.
    pub fn refresh_all(&self) {
        let mut st = self.shared.lock();
        let now = Instant::now();
        for slot in st.slots.values_mut() {
            if !slot.backing_off(now) {
                slot.next_due = Some(now);
                slot.paused = false;
            }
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
        (st.targets.contains(target) && st.slots.contains_key(target)).then(|| entry(&st, target))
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
        st.settings = next;
        // Switching off kills a running fetch of that tool. Switching on keeps each target's
        // schedule and backoff (no burst of requests).
        st.cancel_disallowed();
        drop(st);
        self.shared.cv.notify_all();
        Ok(())
    }

    /// Stops the thread after any fetch in flight (does not wait for it).
    /// Also cancels the fetch in flight (its child is killed).
    pub fn shutdown(&self) {
        let mut st = self.shared.lock();
        st.shutdown = true;
        st.cancel_disallowed();
        drop(st);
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

fn run(shared: Arc<Shared>, fetcher: &dyn Fetcher, config: &ServiceConfig) {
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
            if slot.paused {
                continue;
            }
            let mut at = slot.next_due.unwrap_or(now);
            if let Some(last) = slot.last_attempt {
                at = at.max(last + config.min_spacing);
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

        let started_gen = st.slots.get(&target).map_or(0, |s| s.generation);
        if let Some(slot) = st.slots.get_mut(&target) {
            slot.last_attempt = Some(now);
            // Provisional: if the fetch outlives a refresh, the refresh is not lost.
            slot.next_due = Some(now + config.poll_interval);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        st.in_flight = Some((target.clone(), cancelled.clone()));
        drop(st);
        // The gate re-reads the switches under the lock at each sensitive step.
        let gate_shared = shared.clone();
        let tool = target.tool;
        let ctl = FetchControl::with_flag(cancelled, move || {
            let st = gate_shared.lock();
            !st.shutdown && st.settings.allows(tool)
        });
        let report = fetcher.fetch(&target, &ctl);
        drop(ctl);
        st = shared.lock();
        st.in_flight = None;

        let Some(slot) = st.slots.get_mut(&target) else {
            continue;
        };
        // Dropped (and maybe re-added as another login) while fetching: the schedule and any
        // backoff below still apply, but the report is not published.
        let publish = slot.generation == started_gen;
        if report.status == UsageStatus::Disabled {
            // Stopped by a switch: not a result, not a failure. Due again once allowed
            // (still subject to min_spacing).
            slot.next_due = None;
            continue;
        }
        let finished = Instant::now();
        let refreshed = slot
            .next_due
            .is_some_and(|d| d < now + config.poll_interval);
        let delay = match report.status {
            UsageStatus::Ok => {
                slot.failures = 0;
                if publish {
                    slot.last_ok = Some(report.clone());
                }
                config.poll_interval
            }
            _ => {
                let d = backoff(config, slot.failures, &report);
                slot.failures = slot.failures.saturating_add(1);
                d
            }
        };
        let ok = report.status == UsageStatus::Ok;
        if !refreshed || !ok {
            // A refresh queued during the fetch survives a success; a failure's backoff
            // always wins over it.
            slot.next_due = Some(finished + delay);
        }
        if denied(&report) {
            // Asking again would prompt again: wait for the user to ask (a manual refresh).
            slot.paused = true;
            slot.next_due = None;
        }
        if !publish {
            continue;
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

/// The Keychain refused a Claude read (the user denied or cancelled its prompt).
fn denied(report: &UsageReport) -> bool {
    report.tool == Tool::Claude
        && matches!(&report.status, UsageStatus::Unknown(r) if r == "keychain access denied")
}

/// `retry_min * 2^failures`, capped at the poll interval. Claude 429/401 wait the full
/// interval: the endpoint punishes polling with long rate limits. So does a Keychain timeout:
/// a prompt may be waiting for the user, and must not come back sooner.
fn backoff(config: &ServiceConfig, failures: u32, report: &UsageReport) -> Duration {
    if report.tool == Tool::Claude
        && matches!(&report.status, UsageStatus::Unknown(r)
            if r == "rate limited" || r == "unauthorized" || r == "keychain timeout")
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
