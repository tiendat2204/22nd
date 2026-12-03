//! Claude Code usage via Anthropic's OAuth usage endpoint (the spec's scoped exception).
//!
//! Token handling: `/usr/bin/security find-generic-password -s <service> -w` prints the Keychain
//! item (Claude Code's JSON) into a [`SecretBuf`]; only `claudeAiOauth.accessToken` is copied
//! out, into another `SecretBuf`; the header block is built in a third and written to
//! `/usr/bin/curl`'s stdin (`-H @-`). All three are zeroed on drop. The token is never put in
//! argv, env, a `String`, an error, a log line or a file, and only ever goes to [`USAGE_URL`].

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use twenty2nd_accounts::Tool;

use crate::model::{pct, AccountRef, UsageReport, UsageTarget, Window, LABEL_5H, LABEL_WEEK};
use crate::proc::{run, RunError};
use crate::secret::SecretBuf;
use crate::sha256::{hex, sha256};
use crate::time::parse_timestamp;

/// The only place the token is ever sent. Not configurable on purpose.
pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
/// Claude Code's Keychain service name for the default config dir.
pub const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

const SAFE_PATH: &str = "/usr/bin:/bin";
const MAX_KEYCHAIN_BYTES: usize = 64 * 1024;
const MAX_TOKEN_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// Keychain service for a config dir: unsuffixed for the default (`None`), otherwise
/// `Claude Code-credentials-<first 8 hex of sha256(path as given)>`.
pub fn keychain_service(config_dir: Option<&Path>) -> String {
    match config_dir {
        None => KEYCHAIN_SERVICE.to_owned(),
        Some(p) => {
            let digest = sha256(p.as_os_str().as_encoded_bytes());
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

/// Copies the `claudeAiOauth.accessToken` string out of Claude Code's Keychain JSON without
/// building any `String`/`Value` from it. Tokens with escapes or odd bytes are refused.
pub(crate) fn extract_access_token(item: &[u8]) -> Option<SecretBuf> {
    const OUTER: &[u8] = b"\"claudeAiOauth\"";
    const KEY: &[u8] = b"\"accessToken\"";
    let outer = find(item, OUTER, 0)?;
    let key = find(item, KEY, outer + OUTER.len())?;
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

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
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
}

impl Default for ClaudeFetcher {
    fn default() -> ClaudeFetcher {
        ClaudeFetcher {
            security: PathBuf::from("/usr/bin/security"),
            curl: PathBuf::from("/usr/bin/curl"),
            keychain_timeout: Duration::from_secs(60),
            http_timeout: Duration::from_secs(15),
        }
    }
}

impl ClaudeFetcher {
    /// `config_dir` is the account's `CLAUDE_CONFIG_DIR` exactly as the shim exports it
    /// (`Layout::account_dir`), or `None` for the owner's default login.
    pub fn fetch(&self, account: &AccountRef, config_dir: Option<&Path>) -> UsageReport {
        let target = UsageTarget {
            tool: Tool::Claude,
            account: account.clone(),
        };
        match self.fetch_windows(config_dir) {
            Ok(w) => UsageReport::ok(&target, w),
            Err(reason) => UsageReport::unknown(&target, reason),
        }
    }

    fn fetch_windows(&self, config_dir: Option<&Path>) -> Result<Vec<Window>, &'static str> {
        let headers = {
            let token = self.read_token(config_dir)?;
            build_headers(token.as_bytes()).ok_or("no credentials")?
            // `token` (and the Keychain item, inside read_token) are zeroed here.
        };
        let body = self.call(&headers)?;
        drop(headers);
        parse_claude_usage(&body)
    }

    fn read_token(&self, config_dir: Option<&Path>) -> Result<SecretBuf, &'static str> {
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
        let out = match run(cmd, None, self.keychain_timeout, MAX_KEYCHAIN_BYTES) {
            Ok(out) => out,
            Err(RunError::Spawn) => return Err("keychain unavailable"),
            Err(RunError::Timeout) => return Err("keychain timeout"),
            Err(RunError::TooLarge) => return Err("no credentials"),
        };
        if out.code != Some(0) {
            return Err("no credentials");
        }
        extract_access_token(out.stdout.as_bytes()).ok_or("no credentials")
    }

    /// `curl -q` ignores `~/.curlrc`; https only; no redirects; headers from stdin.
    fn call(&self, headers: &SecretBuf) -> Result<Vec<u8>, &'static str> {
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
        .env("PATH", SAFE_PATH);
        let out = run(
            cmd,
            Some(headers.as_bytes()),
            self.http_timeout + Duration::from_secs(2),
            MAX_BODY_BYTES + 16,
        )
        .map_err(|_| "network error")?;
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
            return Err("network error");
        }
        match code {
            200 => Ok(raw[..split].to_vec()),
            401 | 403 => Err("unauthorized"),
            429 => Err("rate limited"),
            _ => Err(http_reason(code)),
        }
    }
}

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

fn build_headers(token: &[u8]) -> Option<SecretBuf> {
    const PRE: &[u8] = b"Authorization: Bearer ";
    const REST: &[u8] = b"\nanthropic-beta: oauth-2025-04-20\nUser-Agent: claude-code/2.1.0\nAccept: application/json\n";
    let mut h = SecretBuf::with_capacity(PRE.len() + token.len() + REST.len());
    h.push(PRE).ok()?;
    h.push(token).ok()?;
    h.push(REST).ok()?;
    Some(h)
}

#[cfg(test)]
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
    fn refuses_odd_items() {
        for item in [
            &br#"{"accessToken":"x"}"#[..],
            br#"{"claudeAiOauth":{"accessToken":""}}"#,
            br#"{"claudeAiOauth":{"accessToken":"a\"b"}}"#,
            br#"{"claudeAiOauth":{"accessToken":"a b"}}"#,
            br#"{"claudeAiOauth":{"accessToken":12}}"#,
            br#"{"claudeAiOauth":{"accessToken":"unterminated"#,
            b"",
        ] {
            assert!(extract_access_token(item).is_none());
        }
    }

    #[test]
    fn headers_layout() {
        let h = build_headers(b"T0K").unwrap();
        assert!(h
            .as_bytes()
            .starts_with(b"Authorization: Bearer T0K\nanthropic-beta: oauth-2025-04-20\n"));
    }
}
