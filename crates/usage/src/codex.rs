//! Codex usage via `codex app-server` JSON-RPC (`initialize`, `initialized`,
//! `account/rateLimits/read`), run through the 22nd `codex` shim so the account's
//! `CODEX_HOME` is set exactly as in a terminal. Codex reads its own `auth.json`; 22nd never
//! does. The child is killed as soon as the answer (or a timeout) arrives.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use twenty2nd_accounts::Tool;

use crate::model::{pct, AccountRef, UsageReport, UsageTarget, Window, LABEL_5H, LABEL_WEEK};
use crate::time::parse_timestamp;

/// Per-process `-c` overrides (never written to `config.toml`), then the subcommand.
pub const APP_SERVER_ARGS: [&str; 5] = [
    "-c",
    "approval_policy=never",
    "-c",
    "features.plugins=false",
    "app-server",
];

const MAX_LINE: usize = 1024 * 1024;

/// Parses an `account/rateLimits/read` result: `rateLimits.primary` / `.secondary`, each
/// `{usedPercent, windowDurationMins?, resetsAt? (epoch s)}`. Missing durations default to
/// 300 (primary) and 10080 (secondary) minutes, as in Orca.
pub fn parse_codex_rate_limits(result: &Value) -> Result<Vec<Window>, &'static str> {
    let limits = match result.get("rateLimits") {
        Some(l) => l,
        None if result.get("primary").is_some() => result,
        None => return Err("malformed response"),
    };
    let limits = limits.as_object().ok_or("malformed response")?;
    let mut windows = Vec::new();
    for (key, default_mins) in [("primary", 300u64), ("secondary", 10_080)] {
        let Some(w) = limits.get(key).filter(|w| !w.is_null()) else {
            continue;
        };
        let used = w
            .get("usedPercent")
            .and_then(pct)
            .ok_or("malformed response")?;
        let mins = w
            .get("windowDurationMins")
            .and_then(Value::as_u64)
            .filter(|m| *m > 0)
            .unwrap_or(default_mins);
        windows.push(Window {
            label: label_for_minutes(mins),
            used_pct: used,
            resets_at: w.get("resetsAt").and_then(parse_timestamp),
        });
    }
    if windows.is_empty() {
        return Err("malformed response");
    }
    Ok(windows)
}

fn label_for_minutes(m: u64) -> String {
    match m {
        300 => LABEL_5H.to_owned(),
        10_080 => LABEL_WEEK.to_owned(),
        43_200 => "month".to_owned(),
        m if m % 1440 == 0 => format!("{}d", m / 1440),
        m if m % 60 == 0 => format!("{}h", m / 60),
        m => format!("{m}m"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexFetcher {
    /// The 22nd `codex` shim (`Layout::shim(Tool::Codex)`), never the real binary directly.
    pub shim: PathBuf,
    /// The owner's login-shell `PATH` (the shim finds the real `codex` on it).
    pub path_env: OsString,
    pub init_timeout: Duration,
    pub rpc_timeout: Duration,
}

impl CodexFetcher {
    /// Timeouts as Orca: 30 s to initialize, 10 s for the read.
    pub fn new(shim: PathBuf, path_env: OsString) -> CodexFetcher {
        CodexFetcher {
            shim,
            path_env,
            init_timeout: Duration::from_secs(30),
            rpc_timeout: Duration::from_secs(10),
        }
    }

    pub fn fetch(&self, account: &AccountRef) -> UsageReport {
        let target = UsageTarget {
            tool: Tool::Codex,
            account: account.clone(),
        };
        match self.fetch_windows(account) {
            Ok(w) => UsageReport::ok(&target, w),
            Err(reason) => UsageReport::unknown(&target, reason),
        }
    }

    fn fetch_windows(&self, account: &AccountRef) -> Result<Vec<Window>, &'static str> {
        let id = match account {
            AccountRef::System => "system",
            AccountRef::Account(id) => id.as_str(),
        };
        let mut cmd = Command::new(&self.shim);
        cmd.args(APP_SERVER_ARGS)
            .env("PATH", &self.path_env)
            .env(Tool::Codex.override_env(), id)
            // The shim sets CODEX_HOME for an account; `system` must see the owner's default.
            .env_remove(Tool::Codex.config_env())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|_| "codex unavailable")?;
        let result = converse(&mut child, self.init_timeout, self.rpc_timeout);
        let _ = child.kill();
        let _ = child.wait();
        parse_codex_rate_limits(&result?)
    }
}

enum Line {
    Msg(Value),
    Eof,
}

fn converse(
    child: &mut Child,
    init_timeout: Duration,
    rpc_timeout: Duration,
) -> Result<Value, &'static str> {
    let mut stdin = child.stdin.take().ok_or("codex unavailable")?;
    let stdout = child.stdout.take().ok_or("codex unavailable")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut r = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            match (&mut r).take(MAX_LINE as u64).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(Line::Eof);
                    return;
                }
                Ok(_) => {}
            }
            if line.last() != Some(&b'\n') && line.len() >= MAX_LINE {
                let _ = tx.send(Line::Eof);
                return;
            }
            if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                if tx.send(Line::Msg(v)).is_err() {
                    return;
                }
            }
        }
    });

    let mut send = |v: Value| -> Result<(), &'static str> {
        let mut line = v.to_string();
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|_| "codex exited")
    };

    send(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"clientInfo": {"name": "22nd", "version": env!("CARGO_PKG_VERSION")}}
    }))?;
    wait_for(&rx, 1, Instant::now() + init_timeout)?;
    send(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}))?;
    send(json!({"jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {}}))?;
    wait_for(&rx, 2, Instant::now() + rpc_timeout)
}

/// Waits for the response with `id`; notifications and other ids are skipped.
fn wait_for(rx: &mpsc::Receiver<Line>, id: u64, deadline: Instant) -> Result<Value, &'static str> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("codex timeout");
        }
        match rx.recv_timeout(left) {
            Err(mpsc::RecvTimeoutError::Timeout) => return Err("codex timeout"),
            Err(mpsc::RecvTimeoutError::Disconnected) | Ok(Line::Eof) => {
                return Err("codex exited")
            }
            Ok(Line::Msg(v)) => {
                if v.get("id").and_then(Value::as_u64) != Some(id) {
                    continue;
                }
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    return Err("codex error");
                }
                return v.get("result").cloned().ok_or("malformed response");
            }
        }
    }
}
