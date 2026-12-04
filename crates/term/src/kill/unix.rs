//! Killing a session's process tree: SIGHUP the groups, wait, then SIGKILL what is left.
//! Shared by the daemon and the in-process backend, so both confirm the same thing: `true`
//! from [`terminate`] means the leader and every process group of the session are gone.

use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(50);
/// After SIGKILL: how long to wait for the leader and the groups to be gone before giving up
/// on confirming the kill (a process stuck in uninterruptible sleep).
pub const KILL_CONFIRM: Duration = Duration::from_secs(2);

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

/// What [`terminate`] needs to know about a session, asked again at every step.
pub trait KillTarget {
    /// The leader's pid (its own process group has the same id).
    fn leader_pid(&self) -> Option<i32>;
    /// The leader's group is still known to be the session's (see
    /// `Session::leader_group_owned`): once the leader is reaped and its group has been
    /// empty, the pid may name an unrelated group and must never be signalled.
    fn leader_group_owned(&self) -> bool;
    /// The PTY's foreground process group right now (`tcgetpgrp` on the master).
    fn foreground_pgid(&self) -> Option<i32>;
    /// The leader has not exited. Checking it may reap it.
    fn leader_alive(&self) -> bool;
}

impl KillTarget for crate::Session {
    fn leader_pid(&self) -> Option<i32> {
        self.pid()
    }

    fn leader_group_owned(&self) -> bool {
        crate::Session::leader_group_owned(self)
    }

    fn foreground_pgid(&self) -> Option<i32> {
        crate::Session::foreground_pgid(self)
    }

    fn leader_alive(&self) -> bool {
        self.exited().is_none()
    }
}

/// Groups confirmed, right now, to belong to the session.
fn confirmed_groups(t: &impl KillTarget) -> Vec<i32> {
    let mut groups = Vec::new();
    if let Some(pid) = t.leader_pid().filter(|_| t.leader_group_owned()) {
        groups.push(pid);
    }
    if let Some(fg) = t.foreground_pgid() {
        if !groups.contains(&fg) {
            groups.push(fg);
        }
    }
    groups.retain(|&g| g > 1);
    groups
}

/// SIGHUP the session's groups (the leader's own, while it is known to be the session's, and
/// the PTY's foreground job), poll every 50 ms for up to `grace` until the leader and those
/// groups are gone, then SIGKILL every group still answering and wait (up to
/// [`KILL_CONFIRM`]) until they are gone. `true` once the leader and every signalled group are
/// confirmed gone; `false` when that could not be confirmed in time. Blocks for at most about
/// `grace + KILL_CONFIRM`.
///
/// Only groups confirmed at kill time are signalled, and each is followed only while it keeps
/// answering (a pgid cannot be reused while its group has members): a job that survives the
/// leader, a foreground agent or a background job ignoring SIGHUP, is still killed, also when
/// the leader had already exited, but a pid reused by an unrelated group never is.
pub fn terminate(t: &impl KillTarget, grace: Duration) -> bool {
    let mut groups = confirmed_groups(t);
    for &g in &groups {
        signal_group(g, libc::SIGHUP);
    }
    let deadline = Instant::now() + grace;
    let mut killed = false;
    loop {
        // The leader first: checking it reaps it, so its zombie stops counting for its group.
        let leader = t.leader_alive();
        groups.retain(|&g| group_exists(g));
        for g in confirmed_groups(t) {
            if !groups.contains(&g) && group_exists(g) {
                groups.push(g);
            }
        }
        if !leader && groups.is_empty() {
            return true;
        }
        let now = Instant::now();
        if killed && now >= deadline + KILL_CONFIRM {
            return false;
        }
        if now >= deadline {
            // Every group still answering, also one that turned up since the first SIGKILL.
            for &g in &groups {
                signal_group(g, libc::SIGKILL);
            }
            killed = true;
        }
        std::thread::sleep(POLL);
    }
}
