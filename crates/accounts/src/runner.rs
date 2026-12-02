//! Owned by Track X (subprocess runner with timeout, login-shell PATH).

use crate::AccountError;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Result of a finished command. No `Debug`: stdout may be sensitive.
pub struct RunOutput {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
}

/// Runs `cmd` with null stdin/stderr and piped stdout, killing it on timeout.
pub fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<RunOutput, AccountError> {
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| AccountError::Command(format!("spawn failed: {e}")))?;
    let mut out = child.stdout.take().expect("stdout piped");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AccountError::Command(format!("wait failed: {e}")));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AccountError::Command("timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    // A grandchild may keep the pipe open; do not wait on it beyond the deadline.
    let stdout = rx
        .recv_timeout(remaining.max(Duration::from_millis(100)))
        .map_err(|_| AccountError::Command("timed out".into()))?;
    Ok(RunOutput { code, stdout })
}

const START: &[u8] = b"__22ND_PATH__";
const END: &[u8] = b"__22ND_END__";

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// Owner's real `PATH` from a login interactive shell, between markers.
pub fn login_shell_path(shell: &Path, timeout: Duration) -> Option<OsString> {
    let mut cmd = Command::new(shell);
    cmd.args(["-l", "-i", "-c"]).arg(OsStr::from_bytes(
        b"printf \"\\n__22ND_PATH__%s__22ND_END__\\n\" \"$PATH\"",
    ));
    let out = run_with_timeout(cmd, timeout).ok()?;
    let s = find(&out.stdout, START, 0)? + START.len();
    let e = find(&out.stdout, END, s)?;
    Some(OsString::from_vec(out.stdout[s..e].to_vec()))
}
