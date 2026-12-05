//! Claude Code usage via Anthropic's OAuth usage endpoint (the spec's scoped exception).
//!
//! Token handling: `/usr/bin/security find-generic-password -s <service> -w` prints the Keychain
//! item (Claude Code's JSON) into a [`SecretBuf`]; only `claudeAiOauth.accessToken` is copied
//! out, into another `SecretBuf`; the header block is built in a third and written to
//! `/usr/bin/curl`'s stdin (`-H @-`). All three are zeroed on drop. The token is never put in
//! argv, env, a `String`, an error, a log line or a file, and only ever goes to [`USAGE_URL`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;
#[cfg(unix)]
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::Value;
use twenty2nd_accounts::{AccountId, Tool};

#[cfg(unix)]
use crate::control::FetchControl;
use crate::model::{pct, Window, LABEL_5H, LABEL_WEEK};
#[cfg(unix)]
use crate::model::{AccountRef, UsageReport, UsageTarget};
#[cfg(unix)]
use crate::proc::{run, RunError};
#[cfg(unix)]
use crate::secret::SecretBuf;
use crate::sha256::{hex, sha256};
use crate::time::parse_timestamp;

/// The only place the token is ever sent. Not configurable on purpose.
pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
/// Claude Code's Keychain service name for the default config dir.
pub const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

#[cfg(unix)]
const SAFE_PATH: &str = "/usr/bin:/bin";
#[cfg(unix)]
const MAX_KEYCHAIN_BYTES: usize = 64 * 1024;
#[cfg(unix)]
const MAX_TOKEN_BYTES: usize = 8 * 1024;
#[cfg(unix)]
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// The `CLAUDE_CONFIG_DIR` string the 22nd `claude` shim exports for account `id`, built the
/// same way the shim builds it: the data root baked in with `to_string_lossy`, then
/// `dir=$root/accounts/claude/$id` (so a root with a trailing slash gives `//`). Claude Code
/// hashes exactly this string for its Keychain service name.
pub fn claude_config_dir(root: &Path, id: &AccountId) -> String {
    format!(
        "{}/accounts/{}/{}",
        root.to_string_lossy(),
        Tool::Claude.name(),
        id.as_str()
    )
}

/// Keychain service for a config dir: unsuffixed for the default (`None`), otherwise
/// `Claude Code-credentials-<first 8 hex of sha256(config dir string)>` (Claude Code 2.1.x:
/// `"Claude Code" + "-credentials" + "-" + sha256(CLAUDE_CONFIG_DIR).hex[..8]`).
pub fn keychain_service(config_dir: Option<&str>) -> String {
    match config_dir {
        None => KEYCHAIN_SERVICE.to_owned(),
        Some(p) => {
            let digest = sha256(p.as_bytes());
            format!("{KEYCHAIN_SERVICE}-{}", &hex(&digest)[..8])
        }
    }
}

/// Parses the usage response: `five_hour` → `5h`, `seven_day` → `week`, then each
/// `limits[]` entry with `kind == "weekly_scoped"` and a model `display_name` (e.g. `Fable`).
/// `Err` when the body is not JSON or yields no window at all.
pub fn parse_claude_usage(body: &[u8]) -> Result<Vec<Window>, &'static str> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "malformed response")?;
    let obj = v.as_object().ok_or("malformed response")?;
    let mut windows = Vec::new();
    for (key, label) in [("five_hour", LABEL_5H), ("seven_day", LABEL_WEEK)] {
        if let Some(w) = obj.get(key).and_then(|w| window(w, label)) {
            windows.push(w);
        }
    }
    if let Some(limits) = obj.get("limits").and_then(Value::as_array) {
        for l in limits {
            if l.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
                continue;
            }
            let name = l
                .pointer("/scope/model/display_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty() && n.len() <= 64);
            let (Some(name), Some(used)) = (name, l.get("percent").and_then(pct)) else {
                continue;
            };
            windows.push(Window {
                label: name.to_owned(),
                used_pct: used,
                resets_at: l.get("resets_at").and_then(parse_timestamp),
            });
        }
    }
    if windows.is_empty() {
        return Err("malformed response");
    }
    Ok(windows)
}

/// `{utilization | used_percentage, resets_at}`.
fn window(v: &Value, label: &str) -> Option<Window> {
    let used = v
        .get("utilization")
        .and_then(pct)
        .or_else(|| v.get("used_percentage").and_then(pct))?;
    Some(Window {
        label: label.to_owned(),
        used_pct: used,
        resets_at: v.get("resets_at").and_then(parse_timestamp),
    })
}

#[cfg(unix)]
/// Copies the `claudeAiOauth.accessToken` string out of Claude Code's Keychain JSON without
/// building any `String`/`Value` from it. Tokens with escapes or odd bytes are refused.
pub(crate) fn extract_access_token(item: &[u8]) -> Option<SecretBuf> {
    const OUTER: &[u8] = b"\"claudeAiOauth\"";
    const KEY: &[u8] = b"\"accessToken\"";
    // Both keys must be direct members: `claudeAiOauth` of the root object, and
    // `accessToken` of `claudeAiOauth`.
    let root = skip_ws(item, 0);
    if item.get(root) != Some(&b'{') {
        return None;
    }
    let outer = member_key(item, root, OUTER)?;
    // `claudeAiOauth` must be an object, and the key is looked up only among its own
    // top-level members: never in a later sibling or a nested object.
    let mut i = skip_ws(item, outer + OUTER.len());
    if item.get(i) != Some(&b':') {
        return None;
    }
    i = skip_ws(item, i + 1);
    if item.get(i) != Some(&b'{') {
        return None;
    }
    let key = member_key(item, i, KEY)?;
    let mut i = skip_ws(item, key + KEY.len());
    if item.get(i) != Some(&b':') {
        return None;
    }
    i = skip_ws(item, i + 1);
    if item.get(i) != Some(&b'"') {
        return None;
    }
    let start = i + 1;
    let len = item.get(start..)?.iter().position(|&b| b == b'"')?;
    let tok = &item[start..start + len];
    let ok = |b: &u8| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'+' | b'/' | b'=')
    };
    if tok.is_empty() || tok.len() > MAX_TOKEN_BYTES || !tok.iter().all(ok) {
        return None;
    }
    let mut out = SecretBuf::with_capacity(tok.len());
    out.push(tok).ok()?;
    Some(out)
}

#[cfg(unix)]
/// Position of `key` (quoted) as a direct member key of the object opening at `open`.
/// Walks strings (with escapes) and nesting without copying anything.
fn member_key(b: &[u8], open: usize, key: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    let mut expect_key = false;
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => {
                depth += 1;
                expect_key = b[i] == b'{' && depth == 1;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return None;
                }
            }
            b',' => expect_key = depth == 1,
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if i >= b.len() {
                    return None;
                }
                if depth == 1 && expect_key {
                    if &b[start..=i] == key {
                        return Some(start);
                    }
                    expect_key = false;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(unix)]
fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// The proxy variables `curl` gets from the app's environment: only `HTTPS_PROXY`,
/// `https_proxy`, `NO_PROXY` and `no_proxy` (the endpoint is https). Never `ALL_PROXY`,
/// `HTTP_PROXY`, `CURL_HOME` or anything else; `-q` keeps `~/.curlrc` out too. `Debug` shows
/// the names only (a proxy URL may hold a password).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProxyEnv(Vec<(OsString, OsString)>);

impl ProxyEnv {
    /// The names passed through.
    pub const NAMES: [&'static str; 4] = ["HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy"];

    /// The kept variables, for `Command::envs`.
    pub fn vars(&self) -> impl Iterator<Item = (&OsString, &OsString)> {
        self.0.iter().map(|(k, v)| (k, v))
    }

    /// From this process's environment.
    pub fn from_env() -> ProxyEnv {
        ProxyEnv::from_vars(std::env::vars_os())
    }

    /// The allowed variables out of `vars`.
    pub fn from_vars(vars: impl IntoIterator<Item = (OsString, OsString)>) -> ProxyEnv {
        ProxyEnv(
            vars.into_iter()
                .filter(|(k, _)| ProxyEnv::NAMES.iter().any(|n| k == n))
                .collect(),
        )
    }
}

impl std::fmt::Debug for ProxyEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(k, _)| k))
            .finish()
    }
}

/// Reads the Keychain and calls the usage endpoint. Paths default to `/usr/bin/security` and
/// `/usr/bin/curl` (absolute, so `PATH` cannot redirect the token); tests point them at fakes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeFetcher {
    pub security: PathBuf,
    pub curl: PathBuf,
    /// Generous: macOS may show an "allow access" prompt the first time.
    pub keychain_timeout: Duration,
    pub http_timeout: Duration,
    /// Proxy settings for `curl` ([`ProxyEnv::from_env`] by default).
    pub proxy_env: ProxyEnv,
}

impl Default for ClaudeFetcher {
    fn default() -> ClaudeFetcher {
        ClaudeFetcher {
            security: PathBuf::from("/usr/bin/security"),
            curl: PathBuf::from("/usr/bin/curl"),
            keychain_timeout: Duration::from_secs(60),
            http_timeout: Duration::from_secs(15),
            proxy_env: ProxyEnv::from_env(),
        }
    }
}

#[cfg(unix)]
/// `security` exits with the low byte of the `OSStatus`: `errSecItemNotFound` (-25300) is 44.
#[cfg(unix)]
const EXIT_NOT_FOUND: i32 = 44;
/// `errSecUserCanceled` (-128), `errSecAuthFailed` (-25293, "Deny"), and
/// `errSecInteractionNotAllowed` (-25308, no UI allowed): the item exists, access was refused.
#[cfg(unix)]
const EXIT_DENIED: [i32; 3] = [128, 51, 36];

#[cfg(unix)]
impl ClaudeFetcher {
    /// `config_dir` is the account's `CLAUDE_CONFIG_DIR` exactly as the shim exports it
    /// ([`claude_config_dir`]), or `None` for the owner's default login. `ctl` is checked
    /// before the Keychain read and again before the HTTP call; cancelling it kills a running
    /// `security`/`curl`. A stopped fetch reports `Disabled`.
    pub fn fetch(
        &self,
        account: &AccountRef,
        config_dir: Option<&str>,
        ctl: &FetchControl,
    ) -> UsageReport {
        let target = UsageTarget {
            tool: Tool::Claude,
            account: account.clone(),
        };
        match self.fetch_windows(config_dir, ctl) {
            Ok(w) => UsageReport::ok(&target, w),
            Err(Fail::Stopped) => UsageReport::disabled(&target),
            Err(Fail::Reason(reason)) => UsageReport::unknown(&target, reason),
        }
    }

    fn fetch_windows(
        &self,
        config_dir: Option<&str>,
        ctl: &FetchControl,
    ) -> Result<Vec<Window>, Fail> {
        if ctl.should_stop() {
            return Err(Fail::Stopped);
        }
        let headers = {
            let token = self.read_token(config_dir, ctl.flag())?;
            build_headers(token.as_bytes()).ok_or(Fail::Reason("no credentials"))?
            // `token` (and the Keychain item, inside read_token) are zeroed here.
        };
        if ctl.should_stop() {
            return Err(Fail::Stopped); // `headers` zeroed on return
        }
        let body = self.call(&headers, ctl.flag())?;
        drop(headers);
        parse_claude_usage(&body).map_err(Fail::Reason)
    }

    /// No `-a <account>`: Claude Code 2.1.x writes and reads its item with
    /// `-a "$USER"` (falling back to `os.userInfo().username`, or `claude-code-user` when that
    /// is not `[A-Za-z0-9._-]+`), always together with the per-config-dir service name. The
    /// service alone identifies the item; guessing the account attribute could only miss it
    /// (e.g. a different `USER` in the app's environment). Verified read-only in the installed
    /// Claude Code 2.1.331 bundle.
    fn read_token(&self, config_dir: Option<&str>, cancel: &AtomicBool) -> Result<SecretBuf, Fail> {
        let mut cmd = Command::new(&self.security);
        cmd.arg("find-generic-password")
            .arg("-s")
            .arg(keychain_service(config_dir))
            .arg("-w")
            .env_clear()
            .env("PATH", SAFE_PATH);
        // The Keychain search list is per user; pass only the identity variables.
        for var in ["HOME", "USER", "LOGNAME"] {
            if let Some(v) = std::env::var_os(var) {
                cmd.env(var, v);
            }
        }
        let out = match run(cmd, None, self.keychain_timeout, MAX_KEYCHAIN_BYTES, cancel) {
            Ok(out) => out,
            Err(RunError::Spawn) => return Err(Fail::Reason("keychain unavailable")),
            Err(RunError::Timeout) => return Err(Fail::Reason("keychain timeout")),
            Err(RunError::Cancelled) => return Err(Fail::Stopped),
            Err(RunError::TooLarge) => return Err(Fail::Reason("no credentials")),
        };
        match out.code {
            Some(0) => {}
            Some(EXIT_NOT_FOUND) => return Err(Fail::Reason("no credentials")),
            Some(c) if EXIT_DENIED.contains(&c) => {
                return Err(Fail::Reason("keychain access denied"))
            }
            _ => return Err(Fail::Reason("keychain error")),
        }
        extract_access_token(out.stdout.as_bytes()).ok_or(Fail::Reason("no credentials"))
    }

    /// `curl -q` ignores `~/.curlrc`; https only; no redirects; headers from stdin; the
    /// environment is `PATH` plus the HTTPS proxy variables ([`ProxyEnv`]).
    fn call(&self, headers: &SecretBuf, cancel: &AtomicBool) -> Result<Vec<u8>, Fail> {
        let max_time = self.http_timeout.as_secs().max(1).to_string();
        let mut cmd = Command::new(&self.curl);
        cmd.args([
            "-q",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            &max_time,
            "--max-filesize",
            "1048576",
            "-H",
            "@-",
            "--write-out",
            "\n%{http_code}",
            USAGE_URL,
        ])
        .env_clear()
        .env("PATH", SAFE_PATH)
        .envs(self.proxy_env.0.iter().map(|(k, v)| (k, v)));
        let out = match run(
            cmd,
            Some(headers.as_bytes()),
            self.http_timeout + Duration::from_secs(2),
            MAX_BODY_BYTES + 16,
            cancel,
        ) {
            Ok(out) => out,
            Err(RunError::Cancelled) => return Err(Fail::Stopped),
            Err(_) => return Err("network error".into()),
        };
        let raw = out.stdout.as_bytes();
        let split = raw
            .iter()
            .rposition(|&b| b == b'\n')
            .ok_or("network error")?;
        let code: u16 = std::str::from_utf8(&raw[split + 1..])
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .ok_or("network error")?;
        if out.code != Some(0) || code == 0 {
            return Err("network error".into());
        }
        match code {
            200 => Ok(raw[..split].to_vec()),
            401 | 403 => Err("unauthorized".into()),
            429 => Err("rate limited".into()),
            _ => Err(http_reason(code).into()),
        }
    }
}

#[cfg(unix)]
enum Fail {
    /// Cancelled or switched off mid-fetch.
    Stopped,
    Reason(&'static str),
}

#[cfg(unix)]
impl From<&'static str> for Fail {
    fn from(r: &'static str) -> Fail {
        Fail::Reason(r)
    }
}

#[cfg(unix)]
fn http_reason(code: u16) -> &'static str {
    match code {
        400..=499 => "http 4xx",
        500 => "http 500",
        502 => "http 502",
        503 => "http 503",
        504 => "http 504",
        _ => "http error",
    }
}

#[cfg(unix)]
fn build_headers(token: &[u8]) -> Option<SecretBuf> {
    const PRE: &[u8] = b"Authorization: Bearer ";
    const REST: &[u8] = b"\nanthropic-beta: oauth-2025-04-20\nUser-Agent: claude-code/2.1.0\nAccept: application/json\n";
    let mut h = SecretBuf::with_capacity(PRE.len() + token.len() + REST.len());
    h.push(PRE).ok()?;
    h.push(token).ok()?;
    h.push(REST).ok()?;
    Some(h)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn extracts_token_only() {
        let item = br#"{"claudeAiOauth":{"refreshToken":"r-1","accessToken" : "sk-ant-oat01-abc_DEF","expiresAt":1}}"#;
        assert_eq!(
            extract_access_token(item).unwrap().as_bytes(),
            b"sk-ant-oat01-abc_DEF"
        );
    }

    #[test]
    fn token_after_other_members() {
        let item = br#"{"other":{"accessToken":"no","claudeAiOauth":{"accessToken":"no"}},"claudeAiOauth":{"scopes":["a","b"],"x":{"accessToken":"no"},"accessToken":"yes-1"}}"#;
        assert_eq!(extract_access_token(item).unwrap().as_bytes(), b"yes-1");
    }

    #[test]
    fn refuses_odd_items() {
        for item in [
            &br#"{"accessToken":"x"}"#[..],
            br#"{"claudeAiOauth":{"accessToken":""}}"#,
            br#"{"claudeAiOauth":{"accessToken":"a\"b"}}"#,
            br#"{"claudeAiOauth":{"accessToken":"a b"}}"#,
            br#"{"claudeAiOauth":{"accessToken":12}}"#,
            br#"{"claudeAiOauth":{"accessToken":"unterminated"#,
            br#"{"claudeAiOauth":null,"other":{"accessToken":"stolen"}}"#,
            br#"{"claudeAiOauth":{"refreshToken":"r"},"other":{"accessToken":"stolen"}}"#,
            br#"{"claudeAiOauth":{"nested":{"accessToken":"deep"}}}"#,
            br#"{"other":{"claudeAiOauth":{"accessToken":"wrong"}}}"#,
            br#"["claudeAiOauth",{"accessToken":"wrong"}]"#,
            br#"{"claudeAiOauth":{"note":"\"accessToken\":\"x\""}}"#,
            b"",
        ] {
            assert!(extract_access_token(item).is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn headers_layout() {
        let h = build_headers(b"T0K").unwrap();
        assert!(h
            .as_bytes()
            .starts_with(b"Authorization: Bearer T0K\nanthropic-beta: oauth-2025-04-20\n"));
    }
}
