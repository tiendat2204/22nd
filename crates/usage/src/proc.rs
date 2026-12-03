//! One-shot subprocess with a deadline: optional stdin bytes, stdout captured into a
//! [`SecretBuf`] of fixed capacity, stderr discarded. Never returns subprocess text in errors.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::secret::SecretBuf;

pub(crate) enum RunError {
    Spawn,
    Timeout,
    /// Stdout exceeded the capacity.
    TooLarge,
}

pub(crate) struct RunOutput {
    pub code: Option<i32>,
    pub stdout: SecretBuf,
}

/// Runs `cmd`, writes `input` (if any) to its stdin then closes it, and waits at most
/// `timeout`; the child is killed on timeout.
pub(crate) fn run(
    mut cmd: Command,
    input: Option<&[u8]>,
    timeout: Duration,
    max_out: usize,
) -> Result<RunOutput, RunError> {
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| RunError::Spawn)?;
    let deadline = Instant::now() + timeout;

    let mut out = child.stdout.take().ok_or(RunError::Spawn)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = SecretBuf::with_capacity(max_out);
        let fit = buf.read_from(&mut out);
        let _ = tx.send((buf, fit));
    });

    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        // Small inputs fit the pipe buffer; a child that exits early just closes it.
        let _ = stdin.write_all(bytes);
        drop(stdin);
    }

    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Spawn);
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::Timeout);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A grandchild may hold the pipe open; never wait on it past the deadline.
    let remaining = deadline.saturating_duration_since(Instant::now());
    let (stdout, fit) = rx
        .recv_timeout(remaining.max(Duration::from_millis(200)))
        .map_err(|_| RunError::Timeout)?;
    if !fit {
        return Err(RunError::TooLarge);
    }
    Ok(RunOutput { code, stdout })
}
