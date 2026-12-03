//! Child processes with a deadline and a cancel flag.
//!
//! - Every child runs in its own process group and is owned by a [`ChildGuard`]: on any exit
//!   path (return, `?`, panic) the guard kills the group while the leader is still unreaped,
//!   then reaps it. The group is never signalled after reaping (the pgid could be reused).
//! - Exit is detected with `waitid(WNOWAIT)`, which does not reap.
//! - Readers use [`PolledReader`], which gives up once the guard is dropped, so a grandchild
//!   that escaped the group cannot pin a reader thread forever.
//! - Stdout goes into a [`SecretBuf`]; stderr is discarded; errors never carry child output.

use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::secret::SecretBuf;

const TICK: Duration = Duration::from_millis(10);

pub(crate) enum RunError {
    Spawn,
    Timeout,
    Cancelled,
    /// Stdout exceeded the capacity.
    TooLarge,
}

pub(crate) struct RunOutput {
    pub code: Option<i32>,
    pub stdout: SecretBuf,
}

/// Owns a spawned child (leader of its own process group). Dropping it kills the group and
/// reaps the leader, unless it was already reaped through [`ChildGuard::reap`].
pub(crate) struct ChildGuard {
    child: Option<Child>,
    /// Set on drop: tells [`PolledReader`]s to stop.
    stop: Arc<AtomicBool>,
}

impl ChildGuard {
    /// Spawns `cmd` as the leader of a new process group.
    pub(crate) fn spawn(mut cmd: Command) -> std::io::Result<ChildGuard> {
        cmd.process_group(0);
        let child = cmd.spawn()?;
        Ok(ChildGuard {
            child: Some(child),
            stop: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(crate) fn child(&mut self) -> &mut Child {
        self.child.as_mut().expect("child present until reaped")
    }

    /// A reader for the child's stdout that stops when this guard is dropped.
    pub(crate) fn reader(&mut self) -> Option<PolledReader> {
        let inner = self.child().stdout.take()?;
        Some(PolledReader {
            inner,
            stop: self.stop.clone(),
        })
    }

    /// Has the leader exited? Does not reap (`WNOWAIT`), so the group may still be signalled.
    pub(crate) fn exited(&mut self) -> bool {
        let pid = self.child().id() as libc::id_t;
        // SAFETY: zeroed siginfo_t is a valid out-parameter for waitid.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        // SAFETY: plain syscall on our own child pid with a valid out pointer.
        let rc = unsafe { libc::waitid(libc::P_PID, pid, &mut info, flags) };
        if rc != 0 {
            // ECHILD etc.: treat as gone; reap() will sort it out.
            return true;
        }
        // SAFETY: waitid filled (or left zeroed) the struct.
        unsafe { info.si_pid() != 0 }
    }

    /// Kills the whole group (leader still unreaped, so the pgid is ours), then reaps.
    /// Returns the leader's exit code.
    pub(crate) fn reap(&mut self) -> Option<i32> {
        let mut child = self.child.take()?;
        let pgid = child.id() as libc::pid_t;
        // SAFETY: signalling our own process group; the leader is not yet reaped, so the
        // group id cannot have been reused.
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
        let status = child.wait().ok();
        self.stop.store(true, Ordering::SeqCst);
        status.and_then(|s| s.code())
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.reap();
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Reads a child's stdout, waking every 100 ms to check whether its guard was dropped
/// (then reports EOF). Never blocks forever on a pipe held open by an escaped grandchild.
pub(crate) struct PolledReader {
    inner: ChildStdout,
    stop: Arc<AtomicBool>,
}

impl Read for PolledReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(0);
            }
            let mut fds = libc::pollfd {
                fd: self.inner.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd on a fd we own.
            let rc = unsafe { libc::poll(&mut fds, 1, 100) };
            if rc < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if rc > 0 {
                return self.inner.read(buf);
            }
        }
    }
}

/// Runs `cmd`, writes `input` (if any) to its stdin then closes it, and waits at most
/// `timeout` (or until `cancel` is set); the group is killed on every path.
pub(crate) fn run(
    mut cmd: Command,
    input: Option<&[u8]>,
    timeout: Duration,
    max_out: usize,
    cancel: &AtomicBool,
) -> Result<RunOutput, RunError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(RunError::Cancelled);
    }
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut guard = ChildGuard::spawn(cmd).map_err(|_| RunError::Spawn)?;
    let deadline = Instant::now() + timeout;

    let mut out = guard.reader().ok_or(RunError::Spawn)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = SecretBuf::with_capacity(max_out);
        let fit = buf.read_from(&mut out);
        let _ = tx.send((buf, fit));
    });

    if cancel.load(Ordering::SeqCst) {
        return Err(RunError::Cancelled); // switched off while spawning: nothing handed over
    }
    if let (Some(bytes), Some(mut stdin)) = (input, guard.child().stdin.take()) {
        // Small inputs fit the pipe buffer; a child that exits early just closes it.
        let _ = stdin.write_all(bytes);
        drop(stdin);
    }

    loop {
        if guard.exited() {
            break;
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(RunError::Cancelled); // guard kills and reaps
        }
        if Instant::now() >= deadline {
            return Err(RunError::Timeout);
        }
        std::thread::sleep(TICK);
    }
    // Leader exited (unreaped): give the reader until the deadline to see EOF, then kill any
    // leftovers in the group and reap.
    let remaining = deadline.saturating_duration_since(Instant::now());
    let got = rx.recv_timeout(remaining.max(Duration::from_millis(200)));
    let code = guard.reap();
    let (stdout, fit) = got.map_err(|_| RunError::Timeout)?;
    if !fit {
        return Err(RunError::TooLarge);
    }
    Ok(RunOutput { code, stdout })
}
