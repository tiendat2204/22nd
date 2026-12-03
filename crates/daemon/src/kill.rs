//! Killing a session's process tree: SIGHUP the groups, wait, then SIGKILL what is left.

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

/// The process group still has members. A pgid cannot be reused while it has any, so
/// signalling a group that answers here never hits an unrelated process.
pub fn group_exists(pgid: i32) -> bool {
    pgid > 1 && pid_exists(-pgid)
}

/// SIGHUP the foreground job's group and `pid`'s group, poll every 50 ms for up to `grace`
/// until the leader and both groups are gone, then SIGKILL every group still answering.
/// Blocks for at most about `grace`.
pub fn terminate(pid: i32, fg_pgid: Option<i32>, grace: Duration) {
    terminate_while(pid, fg_pgid, grace, || pid_exists(pid));
}

/// [`terminate`] with a custom liveness check for the leader: the daemon is the child's
/// parent, so an exited child stays a zombie (and `kill(pid, 0)` keeps succeeding) until it is
/// reaped. The groups are checked as well, so a job that survives the leader (a foreground
/// agent or a background job ignoring SIGHUP) is still killed, also when the leader had
/// already exited before the kill.
pub fn terminate_while(
    pid: i32,
    fg_pgid: Option<i32>,
    grace: Duration,
    mut leader_alive: impl FnMut() -> bool,
) {
    let mut groups = vec![pid];
    if let Some(g) = fg_pgid.filter(|&g| g != pid) {
        groups.push(g);
    }
    groups.retain(|&g| g > 1);
    for &g in &groups {
        signal_group(g, libc::SIGHUP);
    }
    let deadline = Instant::now() + grace;
    loop {
        // The leader first: checking it reaps it, so its zombie stops counting for its group.
        let leader = leader_alive();
        let live: Vec<i32> = groups
            .iter()
            .copied()
            .filter(|&g| group_exists(g))
            .collect();
        if !leader && live.is_empty() {
            return;
        }
        if Instant::now() >= deadline {
            for g in live {
                signal_group(g, libc::SIGKILL);
            }
            return;
        }
        std::thread::sleep(POLL);
    }
}
