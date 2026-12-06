//! The update check (spec §10): ask GitHub Releases whether a newer 22nd exists, and only tell
//! the owner. Nothing is downloaded or installed.
//!
//! The only network call is one `GET` of `https://api.github.com/repos/tiendat2204/22nd/releases…`
//! through the system `curl` (no auth, no headers but `Accept`, no body). Failures are fixed
//! short reasons ([`CheckError`]); a failed check never advances the stored last-check time.
//! This module knows nothing about Settings or the UI: callers pass plain values.

use std::cmp::Ordering;
use std::fmt;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use twenty2nd_usage::claude::ProxyEnv;

/// Which releases count: the latest stable one, or the highest of the newest ten (pre-releases
/// included).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Preview,
}

/// The last successful check, as stored by the caller.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LastCheck {
    pub at_unix: u64,
    pub channel: UpdateChannel,
    pub latest_tag: String,
}

/// This build's version.
pub const RUNNING: &str = env!("CARGO_PKG_VERSION");
/// Where the owner downloads a new version.
pub const DOWNLOAD_URL: &str = "https://tiendat.work/22nd";
/// Seconds between automatic checks.
pub const DAY: u64 = 86_400;

/// Seconds since the Unix epoch (0 before it).
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The GitHub API URL for a channel.
pub fn endpoint(c: UpdateChannel) -> &'static str {
    match c {
        UpdateChannel::Stable => "https://api.github.com/repos/tiendat2204/22nd/releases/latest",
        UpdateChannel::Preview => {
            "https://api.github.com/repos/tiendat2204/22nd/releases?per_page=10"
        }
    }
}

/// A semantic version: `major.minor.patch` and an optional pre-release (build metadata dropped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(o.major, o.minor, o.patch))
            .then_with(|| match (&self.pre, &o.pre) {
                (None, None) => Ordering::Equal,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => cmp_pre(a, b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Dot-separated identifiers: numeric pairs compare as numbers, a numeric one sorts below a
/// text one, text compares bytewise, and a shorter list sorts below a longer one it prefixes.
fn cmp_pre(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let ord = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match (numeric(x), numeric(y)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => x.cmp(y),
            },
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
}

fn numeric(s: &str) -> Option<u128> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Longer than u128 digits: still numeric, and larger than any short one.
    Some(s.parse().unwrap_or(u128::MAX))
}

/// `v0.2.0`, `0.2.0`, `V1.2.3-beta.1`, `v1.2.3+build` → a version; anything else → `None`.
pub fn parse_tag(tag: &str) -> Option<Version> {
    let t = tag.trim();
    let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
    let t = t.split('+').next()?;
    let (core, pre) = match t.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
        Some(_) => return None,
        None => (t, None),
    };
    let mut parts = core.split('.');
    let mut num = || {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<u64>().ok()
    };
    let (major, minor, patch) = (num()?, num()?, num()?);
    if parts.next().is_some() {
        return None;
    }
    Some(Version {
        major,
        minor,
        patch,
        pre,
    })
}

/// Why a check failed. Fixed text only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    Offline,
    RateLimited,
    NoRelease,
    BadReply,
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CheckError::Offline => "Offline or GitHub unreachable",
            CheckError::RateLimited => "GitHub rate limit reached, try again later",
            CheckError::NoRelease => "No release found",
            CheckError::BadReply => "Unexpected reply from GitHub",
        })
    }
}

impl std::error::Error for CheckError {}

/// The newest tag in a reply body. Stable reads `tag_name`; Preview takes the highest parseable
/// non-draft tag of the array.
pub fn latest_tag(c: UpdateChannel, body: &[u8]) -> Result<String, CheckError> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| CheckError::BadReply)?;
    match c {
        UpdateChannel::Stable => v
            .as_object()
            .and_then(|o| o.get("tag_name"))
            .and_then(|t| t.as_str())
            .map(str::to_owned)
            .ok_or(CheckError::BadReply),
        UpdateChannel::Preview => {
            let list = v.as_array().ok_or(CheckError::BadReply)?;
            list.iter()
                .filter(|e| e.get("draft").and_then(|d| d.as_bool()) != Some(true))
                .filter_map(|e| e.get("tag_name")?.as_str())
                .filter_map(|t| parse_tag(t).map(|v| (v, t)))
                .max_by(|a, b| a.0.cmp(&b.0))
                .map(|(_, t)| t.to_owned())
                .ok_or(CheckError::NoRelease)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    Available(String),
}

/// `Available` only when `latest` is strictly newer than `running`.
pub fn compare(latest: &str, running: &str) -> Result<Outcome, CheckError> {
    let l = parse_tag(latest).ok_or(CheckError::BadReply)?;
    let r = parse_tag(running).ok_or(CheckError::BadReply)?;
    Ok(if l > r {
        Outcome::Available(latest.to_owned())
    } else {
        Outcome::UpToDate
    })
}

/// Whether an automatic check is due: never checked, another channel, the clock moved back, or
/// a day has passed.
pub fn due(last: Option<&LastCheck>, c: UpdateChannel, now_unix: u64) -> bool {
    match last {
        None => true,
        Some(l) => l.channel != c || now_unix < l.at_unix || now_unix - l.at_unix >= DAY,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchAction {
    Check,
    Restore,
}

/// At launch: check when automatic checks are on and one is due, else just restore the stored
/// result.
pub fn launch_action(
    auto: bool,
    last: Option<&LastCheck>,
    c: UpdateChannel,
    now_unix: u64,
) -> LaunchAction {
    if auto && due(last, c, now_unix) {
        LaunchAction::Check
    } else {
        LaunchAction::Restore
    }
}

pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// One HTTPS `GET`. Tests use a fake; the app uses [`CurlSource`].
pub trait ReleaseSource: Send + Sync + 'static {
    fn get(&self, url: &str) -> Result<HttpReply, CheckError>;
}

/// The error for a non-200 status (0 means curl never got a reply).
fn status_error(status: u16) -> CheckError {
    match status {
        0 => CheckError::Offline,
        403 | 429 => CheckError::RateLimited,
        404 => CheckError::NoRelease,
        _ => CheckError::BadReply,
    }
}

const MAX_BODY: u64 = 1_048_576;

/// The system `curl`: absolute path, `-q`, https only, a clean environment.
pub struct CurlSource {
    pub curl: PathBuf,
    pub proxy_env: ProxyEnv,
}

impl Default for CurlSource {
    fn default() -> Self {
        CurlSource {
            curl: default_curl(),
            proxy_env: ProxyEnv::from_env(),
        }
    }
}

#[cfg(windows)]
fn system_root() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

#[cfg(windows)]
fn default_curl() -> PathBuf {
    system_root().join("System32").join("curl.exe")
}

#[cfg(not(windows))]
fn default_curl() -> PathBuf {
    PathBuf::from("/usr/bin/curl")
}

impl CurlSource {
    /// The curl command for `url`.
    pub fn command(&self, url: &str) -> Command {
        let mut cmd = Command::new(&self.curl);
        cmd.args([
            "-q",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "--max-filesize",
            "1048576",
            "-H",
            "Accept: application/vnd.github+json",
            "--write-out",
            "\n%{http_code}",
            url,
        ])
        .env_clear();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let root = system_root();
            cmd.env("PATH", root.join("System32"))
                .env("SystemRoot", &root)
                .creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(not(windows))]
        cmd.env("PATH", "/usr/bin:/bin");
        cmd.envs(self.proxy_env.vars());
        cmd
    }
}

/// Splits curl's output (`body`, newline, status code) into a reply or a [`CheckError`].
pub fn parse_curl_output(stdout: &[u8], exit_ok: bool) -> Result<HttpReply, CheckError> {
    if !exit_ok {
        return Err(CheckError::Offline);
    }
    let split = stdout
        .iter()
        .rposition(|&b| b == b'\n')
        .ok_or(CheckError::Offline)?;
    let status: u16 = std::str::from_utf8(&stdout[split + 1..])
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or(CheckError::Offline)?;
    match status {
        200 => Ok(HttpReply {
            status,
            body: stdout[..split].to_vec(),
        }),
        s => Err(status_error(s)),
    }
}

impl ReleaseSource for CurlSource {
    fn get(&self, url: &str) -> Result<HttpReply, CheckError> {
        let mut child = self
            .command(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| CheckError::Offline)?;
        let mut out = Vec::new();
        let mut pipe = child.stdout.take().ok_or(CheckError::Offline)?;
        let read = (&mut pipe).take(MAX_BODY + 16).read_to_end(&mut out);
        drop(pipe);
        let capped = out.len() as u64 >= MAX_BODY + 16;
        if capped || read.is_err() {
            child.kill().ok();
        }
        let status = child.wait().map_err(|_| CheckError::Offline)?;
        if capped {
            return Err(CheckError::BadReply);
        }
        parse_curl_output(&out, read.is_ok() && status.success())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    NotChecked,
    Checking,
    UpToDate {
        at_unix: u64,
    },
    Available {
        tag: String,
        at_unix: u64,
    },
    Failed {
        error: CheckError,
        at_unix: Option<u64>,
    },
}

struct Inner {
    state: UpdateState,
    /// A check asked for while one was running (the owner switched channel): run once the
    /// running one ends, which then publishes nothing of its own.
    pending: Option<(UpdateChannel, u64)>,
    finished: Option<LastCheck>,
    /// Time of the last successful check (restored or fresh), shown beside a failure.
    last_ok: Option<u64>,
}

/// Runs checks on a short-lived thread and holds the latest state.
pub struct UpdateChecker {
    source: Arc<dyn ReleaseSource>,
    inner: Arc<Mutex<Inner>>,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn outcome_state(latest: &str, at_unix: u64) -> Result<UpdateState, CheckError> {
    Ok(match compare(latest, RUNNING)? {
        Outcome::UpToDate => UpdateState::UpToDate { at_unix },
        Outcome::Available(tag) => UpdateState::Available { tag, at_unix },
    })
}

fn run_check(source: &dyn ReleaseSource, c: UpdateChannel) -> Result<String, CheckError> {
    let reply = source.get(endpoint(c))?;
    if reply.status != 200 {
        return Err(status_error(reply.status));
    }
    let tag = latest_tag(c, &reply.body)?;
    parse_tag(&tag).ok_or(CheckError::BadReply)?;
    Ok(tag)
}

type Wake = Arc<Mutex<Box<dyn Fn() + Send>>>;

fn call(wake: &Wake) {
    (wake.lock().unwrap_or_else(|e| e.into_inner()))();
}

/// Run one check for `c` on its own thread (the state is already `Checking`).
fn start(
    source: Arc<dyn ReleaseSource>,
    inner: Arc<Mutex<Inner>>,
    c: UpdateChannel,
    now_unix: u64,
    wake: Wake,
) {
    let job_source = Arc::clone(&source);
    let job_inner = Arc::clone(&inner);
    let job_wake = Arc::clone(&wake);
    let job = move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_check(job_source.as_ref(), c)
        }))
        .unwrap_or(Err(CheckError::Offline));
        let next = {
            let mut g = lock(&job_inner);
            let next = g.pending.take().filter(|(p, _)| *p != c);
            match result.and_then(|tag| outcome_state(&tag, now_unix).map(|s| (tag, s))) {
                Ok((tag, state)) => {
                    g.last_ok = Some(now_unix);
                    g.finished = Some(LastCheck {
                        at_unix: now_unix,
                        channel: c,
                        latest_tag: tag,
                    });
                    if next.is_none() {
                        g.state = state;
                    }
                }
                Err(error) => {
                    if next.is_none() {
                        g.state = UpdateState::Failed {
                            error,
                            at_unix: g.last_ok,
                        }
                    }
                }
            }
            next
        };
        match next {
            Some((p, at)) => start(job_source, job_inner, p, at, job_wake),
            None => call(&job_wake),
        }
    };
    if std::thread::Builder::new()
        .name("update-check".into())
        .spawn(job)
        .is_err()
    {
        let mut g = lock(&inner);
        g.state = UpdateState::Failed {
            error: CheckError::Offline,
            at_unix: g.last_ok,
        };
        drop(g);
        call(&wake);
    }
}

impl UpdateChecker {
    pub fn new(source: Arc<dyn ReleaseSource>) -> Self {
        UpdateChecker {
            source,
            inner: Arc::new(Mutex::new(Inner {
                state: UpdateState::NotChecked,
                pending: None,
                finished: None,
                last_ok: None,
            })),
        }
    }

    /// Show the stored result for channel `c` without a request. A stored result from another
    /// channel says nothing about `c` (Stable's "up to date" is not Preview's), so it is
    /// ignored: the card reads "Not checked yet".
    pub fn restore_for(&self, last: Option<&LastCheck>, c: UpdateChannel) {
        self.restore(last.filter(|l| l.channel == c));
    }

    /// Show the stored result without a request (whatever channel it was for; callers use
    /// [`UpdateChecker::restore_for`]).
    fn restore(&self, last: Option<&LastCheck>) {
        let mut g = lock(&self.inner);
        if g.state == UpdateState::Checking {
            return;
        }
        match last {
            None => g.state = UpdateState::NotChecked,
            Some(l) => {
                g.last_ok = Some(l.at_unix);
                g.state =
                    outcome_state(&l.latest_tag, l.at_unix).unwrap_or(UpdateState::NotChecked);
            }
        }
    }

    /// Start a check on its own thread. While one is running, the request waits: when the
    /// running check ends, the latest waiting channel is checked and the running check's
    /// state is not shown (it answered for a channel no longer asked about). `wake` runs once
    /// the state changed, also when the thread could not be started.
    pub fn check(&self, c: UpdateChannel, now_unix: u64, wake: impl Fn() + Send + 'static) {
        {
            let mut g = lock(&self.inner);
            if g.state == UpdateState::Checking {
                g.pending = Some((c, now_unix));
                return;
            }
            g.state = UpdateState::Checking;
            g.pending = None;
        }
        let wake: Wake = Arc::new(Mutex::new(Box::new(wake)));
        start(
            Arc::clone(&self.source),
            Arc::clone(&self.inner),
            c,
            now_unix,
            wake,
        );
    }

    pub fn state(&self) -> UpdateState {
        lock(&self.inner).state.clone()
    }

    pub fn update_available(&self) -> bool {
        matches!(lock(&self.inner).state, UpdateState::Available { .. })
    }

    /// The result of a successful check, once. Failures never produce one.
    pub fn take_finished(&self) -> Option<LastCheck> {
        lock(&self.inner).finished.take()
    }
}

/// A source that never reaches the network: what a view has until the app hands it the real
/// one, so nothing in a test (or before startup) can send a request.
pub struct NoSource;

impl ReleaseSource for NoSource {
    fn get(&self, _url: &str) -> Result<HttpReply, CheckError> {
        Err(CheckError::Offline)
    }
}

/// A fake source for tests in other modules: records every URL, answers with one release tag.
#[cfg(any(test, feature = "test-util"))]
pub mod fake {
    use super::*;

    pub struct FakeSource {
        pub urls: Mutex<Vec<String>>,
        pub tag: Mutex<String>,
    }

    impl FakeSource {
        pub fn new(tag: &str) -> Arc<FakeSource> {
            Arc::new(FakeSource {
                urls: Mutex::default(),
                tag: Mutex::new(tag.to_owned()),
            })
        }

        pub fn urls(&self) -> Vec<String> {
            self.urls.lock().unwrap().clone()
        }
    }

    impl ReleaseSource for FakeSource {
        fn get(&self, url: &str) -> Result<HttpReply, CheckError> {
            self.urls.lock().unwrap().push(url.to_owned());
            let tag = self.tag.lock().unwrap().clone();
            let body = if url.contains("per_page") {
                format!(r#"[{{"tag_name":"{tag}"}}]"#)
            } else {
                format!(r#"{{"tag_name":"{tag}"}}"#)
            };
            Ok(HttpReply {
                status: 200,
                body: body.into_bytes(),
            })
        }
    }

    /// The checker's state once the running check ended (≤ 5 s).
    pub fn settle(c: &UpdateChecker) -> UpdateState {
        let t = std::time::Instant::now();
        loop {
            let s = c.state();
            if s != UpdateState::Checking {
                return s;
            }
            assert!(t.elapsed().as_secs() < 5, "check never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::{Barrier, Mutex};
    use std::time::{Duration, Instant};

    struct Fake {
        urls: Mutex<Vec<String>>,
        reply: Mutex<Result<(u16, Vec<u8>), CheckError>>,
        gate: Option<Arc<Barrier>>,
    }

    impl Fake {
        fn new(reply: Result<(u16, &str), CheckError>) -> Arc<Fake> {
            Arc::new(Fake {
                urls: Mutex::default(),
                reply: Mutex::new(reply.map(|(s, b)| (s, b.as_bytes().to_vec()))),
                gate: None,
            })
        }
        fn tag(t: &str) -> Arc<Fake> {
            Fake::new(Ok((200, &format!(r#"{{"tag_name":"{t}"}}"#))))
        }
    }

    impl ReleaseSource for Fake {
        fn get(&self, url: &str) -> Result<HttpReply, CheckError> {
            self.urls.lock().unwrap().push(url.to_string());
            if let Some(g) = &self.gate {
                g.wait();
            }
            self.reply
                .lock()
                .unwrap()
                .clone()
                .map(|(status, body)| HttpReply { status, body })
        }
    }

    fn settle(c: &UpdateChecker) -> UpdateState {
        let t = Instant::now();
        loop {
            let s = c.state();
            if s != UpdateState::Checking {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "check never finished");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn v(s: &str) -> Version {
        parse_tag(s).unwrap()
    }

    #[test]
    fn endpoints_are_the_spec_urls() {
        assert_eq!(
            endpoint(UpdateChannel::Stable),
            "https://api.github.com/repos/tiendat2204/22nd/releases/latest"
        );
        assert_eq!(
            endpoint(UpdateChannel::Preview),
            "https://api.github.com/repos/tiendat2204/22nd/releases?per_page=10"
        );
        assert_eq!(
            serde_json::to_string(&UpdateChannel::Preview).unwrap(),
            "\"preview\""
        );
        assert_eq!(
            serde_json::to_string(&UpdateChannel::Stable).unwrap(),
            "\"stable\""
        );
    }

    #[test]
    fn parse_tag_table() {
        for ok in ["v0.2.0", "0.2.0", "V0.2.0", "v1.2.3-beta.1", "v1.2.3+build"] {
            assert!(parse_tag(ok).is_some(), "{ok}");
        }
        for bad in ["v1.2", "release-1", "", "v1.2.3.4", "v1.2.x", "v1.2.3-"] {
            assert!(parse_tag(bad).is_none(), "{bad}");
        }
        assert_eq!(v("v1.2.3+build"), v("1.2.3"));
    }

    #[test]
    fn version_order() {
        let order = [
            "0.1.0",
            "0.1.1",
            "0.2.0-beta.1",
            "0.2.0-beta.2",
            "0.2.0-beta.10",
            "0.2.0-rc.1",
            "0.2.0",
            "1.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
    }

    #[test]
    fn compare_newer_equal_older() {
        assert_eq!(
            compare("v0.2.0", "0.1.0"),
            Ok(Outcome::Available("v0.2.0".into()))
        );
        assert_eq!(compare("v0.1.0", "0.1.0"), Ok(Outcome::UpToDate));
        assert_eq!(compare("v0.0.9", "0.1.0"), Ok(Outcome::UpToDate));
        assert_eq!(compare("nightly", "0.1.0"), Err(CheckError::BadReply));
    }

    #[test]
    fn stable_reads_tag_name() {
        let s = UpdateChannel::Stable;
        assert_eq!(
            latest_tag(s, br#"{"tag_name":"v0.2.0","x":1}"#),
            Ok("v0.2.0".into())
        );
        assert_eq!(latest_tag(s, b"{}"), Err(CheckError::BadReply));
        assert_eq!(latest_tag(s, b"[]"), Err(CheckError::BadReply));
        assert_eq!(latest_tag(s, b"<html>"), Err(CheckError::BadReply));
    }

    #[test]
    fn preview_picks_highest_non_draft() {
        let body = br#"[
            {"tag_name":"v0.3.0","draft":true},
            {"tag_name":"v0.2.0-rc.1","prerelease":true},
            {"tag_name":"junk"},
            {"tag_name":"v0.1.0"}]"#;
        assert_eq!(
            latest_tag(UpdateChannel::Preview, body),
            Ok("v0.2.0-rc.1".into())
        );
        assert_eq!(
            latest_tag(UpdateChannel::Preview, b"[]"),
            Err(CheckError::NoRelease)
        );
        assert_eq!(
            latest_tag(
                UpdateChannel::Preview,
                br#"[{"tag_name":"v1.0.0","draft":true}]"#
            ),
            Err(CheckError::NoRelease)
        );
    }

    fn last(at: u64, c: UpdateChannel) -> LastCheck {
        LastCheck {
            at_unix: at,
            channel: c,
            latest_tag: "v0.1.0".into(),
        }
    }

    #[test]
    fn due_rule() {
        let s = UpdateChannel::Stable;
        let l = last(1_000_000, s);
        assert!(due(None, s, 5));
        assert!(!due(Some(&l), s, 1_000_000 + DAY - 1));
        assert!(due(Some(&l), s, 1_000_000 + DAY));
        assert!(due(Some(&l), UpdateChannel::Preview, 1_000_001));
        assert!(due(Some(&l), s, 999_999));
    }

    #[test]
    fn launch_action_respects_auto_and_due() {
        let s = UpdateChannel::Stable;
        let l = last(1_000, s);
        assert_eq!(launch_action(true, None, s, 5), LaunchAction::Check);
        assert_eq!(launch_action(false, None, s, 5), LaunchAction::Restore);
        assert_eq!(
            launch_action(true, Some(&l), s, 1_001),
            LaunchAction::Restore
        );
        assert_eq!(
            launch_action(true, Some(&l), s, 1_000 + DAY),
            LaunchAction::Check
        );
        assert_eq!(
            launch_action(false, Some(&l), s, 1_000 + DAY),
            LaunchAction::Restore
        );
    }

    #[test]
    fn checker_reports_available_and_records_last_check() {
        let f = Fake::tag("v9.9.9");
        let c = UpdateChecker::new(f.clone());
        assert_eq!(c.state(), UpdateState::NotChecked);
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        c.check(UpdateChannel::Stable, 1234, move || {
            w.fetch_add(1, SeqCst);
        });
        assert_eq!(
            settle(&c),
            UpdateState::Available {
                tag: "v9.9.9".into(),
                at_unix: 1234
            }
        );
        assert!(c.update_available());
        assert_eq!(
            c.take_finished(),
            Some(LastCheck {
                at_unix: 1234,
                channel: UpdateChannel::Stable,
                latest_tag: "v9.9.9".into()
            })
        );
        assert_eq!(c.take_finished(), None);
        assert_eq!(
            *f.urls.lock().unwrap(),
            vec![endpoint(UpdateChannel::Stable)]
        );
        let t = Instant::now();
        while woke.load(SeqCst) == 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(woke.load(SeqCst), 1);
    }

    #[test]
    fn failures_never_advance_last_check() {
        type Reply = Result<(u16, &'static str), CheckError>;
        let cases: [(Reply, CheckError); 6] = [
            (Err(CheckError::Offline), CheckError::Offline),
            (Ok((403, "{}")), CheckError::RateLimited),
            (Ok((429, "{}")), CheckError::RateLimited),
            (Ok((404, "{}")), CheckError::NoRelease),
            (Ok((500, "{}")), CheckError::BadReply),
            (Ok((200, "<html>")), CheckError::BadReply),
        ];
        for (reply, want) in cases {
            let c = UpdateChecker::new(Fake::new(reply));
            c.check(UpdateChannel::Stable, 50, || {});
            assert_eq!(
                settle(&c),
                UpdateState::Failed {
                    error: want,
                    at_unix: None
                }
            );
            assert_eq!(c.take_finished(), None, "{want:?}");
            assert!(!c.update_available());
        }
        // A failure after a restored success keeps showing when that success was.
        let c = UpdateChecker::new(Fake::new(Err(CheckError::Offline)));
        c.restore(Some(&last(7, UpdateChannel::Stable)));
        c.check(UpdateChannel::Stable, 50, || {});
        assert_eq!(
            settle(&c),
            UpdateState::Failed {
                error: CheckError::Offline,
                at_unix: Some(7)
            }
        );
    }

    #[test]
    fn check_while_checking_is_a_no_op() {
        let gate = Arc::new(Barrier::new(2));
        let f = Arc::new(Fake {
            urls: Mutex::default(),
            reply: Mutex::new(Ok((200, br#"{"tag_name":"v0.0.1"}"#.to_vec()))),
            gate: Some(gate.clone()),
        });
        let c = UpdateChecker::new(f.clone());
        c.check(UpdateChannel::Stable, 1, || {});
        c.check(UpdateChannel::Stable, 2, || {});
        assert_eq!(c.state(), UpdateState::Checking);
        gate.wait();
        assert_eq!(settle(&c), UpdateState::UpToDate { at_unix: 1 });
        assert_eq!(f.urls.lock().unwrap().len(), 1);
    }

    /// Switching channel while a check runs: the old channel's result is not shown as the
    /// new channel's, and the new channel is checked once the running check ends.
    #[test]
    fn channel_switch_during_a_check_checks_the_new_channel() {
        let gate = Arc::new(Barrier::new(2));
        let f = Arc::new(Fake {
            urls: Mutex::default(),
            reply: Mutex::new(Ok((200, br#"{"tag_name":"v0.0.1"}"#.to_vec()))),
            gate: Some(gate.clone()),
        });
        let c = UpdateChecker::new(f.clone());
        c.check(UpdateChannel::Stable, 1, || {});
        c.check(UpdateChannel::Preview, 2, || {});
        gate.wait();
        // The Preview request should follow on its own and wait at the gate too; release it
        // from a helper thread so a missing request fails the test instead of hanging it.
        let g = gate.clone();
        std::thread::spawn(move || g.wait());
        let t = Instant::now();
        while f.urls.lock().unwrap().len() < 2 && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = settle(&c);
        let urls = f.urls.lock().unwrap().clone();
        assert_eq!(
            urls,
            vec![
                endpoint(UpdateChannel::Stable).to_owned(),
                endpoint(UpdateChannel::Preview).to_owned()
            ]
        );
        assert_ne!(
            c.state(),
            UpdateState::UpToDate { at_unix: 1 },
            "Stable's result shown"
        );
    }

    #[test]
    fn restore_shows_up_to_date_after_installing() {
        let c = UpdateChecker::new(Fake::tag("v0.0.1"));
        c.restore(None);
        assert_eq!(c.state(), UpdateState::NotChecked);
        let mut l = last(9, UpdateChannel::Stable);
        l.latest_tag = "v0.1.0".into();
        c.restore(Some(&l));
        assert_eq!(c.state(), UpdateState::UpToDate { at_unix: 9 });
        l.latest_tag = "v9.9.9".into();
        c.restore(Some(&l));
        assert_eq!(
            c.state(),
            UpdateState::Available {
                tag: "v9.9.9".into(),
                at_unix: 9
            }
        );
        assert!(c.update_available());
    }

    fn curl_with(env: &[(&str, &str)]) -> CurlSource {
        CurlSource {
            curl: default_curl(),
            proxy_env: ProxyEnv::from_vars(env.iter().map(|(k, v)| (k.into(), v.into()))),
        }
    }

    #[test]
    fn curl_command_sends_nothing_extra() {
        let src = curl_with(&[]);
        assert!(src.curl.is_absolute());
        let cmd = src.command("https://example.test/x");
        assert!(PathBuf::from(cmd.get_program()).is_absolute());
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "-q",
                "--silent",
                "--proto",
                "=https",
                "--max-time",
                "15",
                "--max-filesize",
                "1048576",
                "-H",
                "Accept: application/vnd.github+json",
                "--write-out",
                "\n%{http_code}",
                "https://example.test/x",
            ]
        );
        for bad in ["-A", "--user-agent", "-d", "--data", "-u"] {
            assert!(!args.iter().any(|a| a == bad), "{bad}");
        }
        assert!(!args
            .iter()
            .any(|a| a.to_lowercase().contains("authorization")));
    }

    #[cfg(unix)]
    #[test]
    fn curl_gets_a_clean_environment() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_env::tempdir();
        let script = dir.path().join("curl");
        std::fs::write(&script, "#!/bin/sh\nexec /usr/bin/env\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let src = CurlSource {
            curl: script,
            proxy_env: ProxyEnv::from_vars([
                ("HTTPS_PROXY".into(), "http://proxy.test:1".into()),
                ("ALL_PROXY".into(), "nope".into()),
            ]),
        };
        let mut out = None;
        for _ in 0..20 {
            match src.command("https://example.test/").output() {
                Ok(o) => {
                    out = Some(o);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let text = String::from_utf8(out.unwrap().stdout).unwrap();
        let mut names: Vec<&str> = text
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, _)| k))
            .filter(|k| !["PWD", "SHLVL", "_", "OLDPWD"].contains(k))
            .collect();
        names.sort();
        assert_eq!(names, ["HTTPS_PROXY", "PATH"]);
    }

    #[test]
    fn parse_curl_output_maps_status_codes() {
        let ok = parse_curl_output(b"{\"a\":1}\n200", true).unwrap();
        assert_eq!((ok.status, ok.body.as_slice()), (200, &b"{\"a\":1}"[..]));
        let err = |o: &[u8], exit| parse_curl_output(o, exit).err();
        assert_eq!(err(b"x\n200", false), Some(CheckError::Offline));
        assert_eq!(err(b"\n000", true), Some(CheckError::Offline));
        assert_eq!(err(b"", true), Some(CheckError::Offline));
        assert_eq!(err(b"x\nabc", true), Some(CheckError::Offline));
        assert_eq!(err(b"x\n403", true), Some(CheckError::RateLimited));
        assert_eq!(err(b"x\n429", true), Some(CheckError::RateLimited));
        assert_eq!(err(b"x\n404", true), Some(CheckError::NoRelease));
        assert_eq!(err(b"x\n500", true), Some(CheckError::BadReply));
        assert_eq!(err(b"x\n302", true), Some(CheckError::BadReply));
    }
}
