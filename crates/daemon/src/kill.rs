//! Killing a session's process tree: SIGHUP the groups, wait, then SIGKILL.

use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(50);

fn signal_group(pgid: i32, sig: libc::c_int) {
    if pgid > 1 {
        // SAFETY: plain syscall; a negative pid addresses a process group.
        unsafe { libc::kill(-pgid, sig) };
    }
}

/// `kill(pid, 0)` succeeds (or fails only for lack of permission).
pub fn pid_exists(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// SIGHUP the foreground job's group (when it is not `pid`'s own) and `pid`'s group, poll every
/// 50 ms for up to `grace`, then SIGKILL both groups. Blocks for at most about `grace`.
pub fn terminate(pid: i32, fg_pgid: Option<i32>, grace: Duration) {
    terminate_while(pid, fg_pgid, grace, || pid_exists(pid));
}

/// [`terminate`] with a custom liveness check: the daemon is the child's parent, so an exited
/// child stays a zombie (and `kill(pid, 0)` keeps succeeding) until it is reaped.
pub fn terminate_while(
    pid: i32,
    fg_pgid: Option<i32>,
    grace: Duration,
    mut alive: impl FnMut() -> bool,
) {
    let fg = fg_pgid.filter(|&g| g != pid);
    if let Some(g) = fg {
        signal_group(g, libc::SIGHUP);
    }
    signal_group(pid, libc::SIGHUP);
    let deadline = Instant::now() + grace;
    while alive() {
        if Instant::now() >= deadline {
            if let Some(g) = fg {
                signal_group(g, libc::SIGKILL);
            }
            signal_group(pid, libc::SIGKILL);
            return;
        }
        std::thread::sleep(POLL);
    }
}
