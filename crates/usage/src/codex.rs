//! Codex usage via `codex app-server` JSON-RPC (`initialize`, `initialized`,
//! `account/rateLimits/read`), run through the 22nd `codex` shim so the account's
//! `CODEX_HOME` is set exactly as in a terminal. Codex reads its own `auth.json`; 22nd never
//! does. The child runs in its own process group, which is killed (leader still unreaped)
//! as soon as the answer, a timeout or a cancel arrives; then the leader is reaped.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::model::{pct, Window, LABEL_5H, LABEL_WEEK};
use crate::time::parse_timestamp;

/// Per-process `-c` overrides (never written to `config.toml`), then the subcommand.
pub const APP_SERVER_ARGS: [&str; 5] = [
    "-c",
    "approval_policy=never",
    "-c",
    "features.plugins=false",
    "app-server",
];

#[cfg(unix)]
const MAX_LINE: usize = 1024 * 1024;
#[cfg(unix)]
/// How often a wait wakes to check the cancel flag.
const POLL: Duration = Duration::from_millis(50);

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
}

#[cfg(unix)]
mod live {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};
    use twenty2nd_accounts::Tool;

    use super::{parse_codex_rate_limits, CodexFetcher, APP_SERVER_ARGS, MAX_LINE, POLL};
    use crate::control::FetchControl;
    use crate::model::{AccountRef, UsageReport, UsageTarget, Window};
    use crate::proc::ChildGuard;

    impl CodexFetcher {
        /// Cancelling `ctl` kills the app-server's process group; a stopped fetch is `Disabled`.
        pub fn fetch(&self, account: &AccountRef, ctl: &FetchControl) -> UsageReport {
            let target = UsageTarget {
                tool: Tool::Codex,
                account: account.clone(),
            };
            if ctl.should_stop() {
                return UsageReport::disabled(&target);
            }
            match self.fetch_windows(account, ctl.flag()) {
                Ok(w) => UsageReport::ok(&target, w),
                Err(Fail::Stopped) => UsageReport::disabled(&target),
                Err(Fail::Reason(reason)) => UsageReport::unknown(&target, reason),
            }
        }

        fn fetch_windows(
            &self,
            account: &AccountRef,
            cancel: &AtomicBool,
        ) -> Result<Vec<Window>, Fail> {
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
            // Own process group; the guard kills the group (leader unreaped) then reaps, on every
            // path, and its drop also releases the reader thread.
            let mut guard =
                ChildGuard::spawn(cmd).map_err(|_| Fail::Reason("codex unavailable"))?;
            let result = converse(&mut guard, self.init_timeout, self.rpc_timeout, cancel);
            drop(guard);
            parse_codex_rate_limits(&result?).map_err(Fail::Reason)
        }
    }

    enum Fail {
        Stopped,
        Reason(&'static str),
    }

    impl From<&'static str> for Fail {
        fn from(r: &'static str) -> Fail {
            Fail::Reason(r)
        }
    }

    enum Line {
        Msg(Value),
        Eof,
    }

    fn converse(
        guard: &mut ChildGuard,
        init_timeout: Duration,
        rpc_timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, Fail> {
        let mut stdin = guard.child().stdin.take().ok_or("codex unavailable")?;
        let stdout = guard.reader().ok_or("codex unavailable")?;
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

        let mut send = |v: Value| -> Result<(), Fail> {
            let mut line = v.to_string();
            line.push('\n');
            stdin
                .write_all(line.as_bytes())
                .and_then(|_| stdin.flush())
                .map_err(|_| Fail::Reason("codex exited"))
        };

        send(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"clientInfo": {"name": "22nd", "version": env!("CARGO_PKG_VERSION")}}
        }))?;
        wait_for(&rx, 1, Instant::now() + init_timeout, cancel)?;
        send(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}))?;
        send(
            json!({"jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {}}),
        )?;
        wait_for(&rx, 2, Instant::now() + rpc_timeout, cancel)
    }

    /// Waits for the response with `id`; notifications and other ids are skipped.
    fn wait_for(
        rx: &mpsc::Receiver<Line>,
        id: u64,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<Value, Fail> {
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(Fail::Stopped);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("codex timeout".into());
            }
            match rx.recv_timeout(left.min(POLL)) {
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) | Ok(Line::Eof) => {
                    return Err("codex exited".into())
                }
                Ok(Line::Msg(v)) => {
                    if v.get("id").and_then(Value::as_u64) != Some(id) {
                        continue;
                    }
                    if v.get("error").is_some_and(|e| !e.is_null()) {
                        return Err("codex error".into());
                    }
                    return v.get("result").cloned().ok_or("malformed response".into());
                }
            }
        }
    }
}
