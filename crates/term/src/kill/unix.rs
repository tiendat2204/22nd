//! Killing a session's process tree: SIGHUP the groups, wait, then SIGKILL what is left.
//! Shared by the daemon and the in-process backend, so both confirm the same thing: `true`
//! from [`terminate`] means the leader and every process group of the session are gone.

use std::time::{Duration, Instant};

use super::KILL_CONFIRM;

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

/// The session's own session id (the leader is a session leader: sid = its pid), followed
/// across a kill so background jobs in their own process groups (`nohup cmd &`, `disown` in a
/// job-control shell) are found too.
///
/// The rule is "same session id as the leader", nothing wider: every process in that session
/// descends from the session's shell and never called `setsid`, so it is this terminal's job.
/// Processes that left the session (`setsid`, daemons) and processes merely running in the
/// worktree are never touched: a cwd scan could hit the user's other tools (an editor, a
/// shell in another terminal) and is deliberately not done.
///
/// A session id cannot be reused while the session has members, so the id is trusted only
/// while that is known: the leader's group is still the session's (`leader_group_owned`:
/// leader not reaped, or its group never seen empty), or the previous scan, one poll ago,
/// still found members. Once a scan finds none after that, it is never scanned again.
struct SessionScan {
    sid: Option<i32>,
}

impl SessionScan {
    fn new(t: &impl KillTarget) -> SessionScan {
        SessionScan {
            sid: t.leader_pid().filter(|&p| p > 1 && t.leader_group_owned()),
        }
    }

    /// Process groups with members in the session right now.
    fn groups(&mut self, t: &impl KillTarget) -> Vec<i32> {
        let Some(sid) = self.sid else {
            return Vec::new();
        };
        let groups = session_groups(sid);
        if groups.is_empty() && !t.leader_group_owned() {
            self.sid = None;
        }
        groups
    }
}

/// Process groups (pgid > 1) that have at least one member whose session id is `sid`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn session_groups(sid: i32) -> Vec<i32> {
    let mut groups = Vec::new();
    for pid in all_pids() {
        // SAFETY: plain syscalls; they fail (-1) for a pid that is gone.
        if pid > 1 && unsafe { libc::getsid(pid) } == sid {
            let g = unsafe { libc::getpgid(pid) };
            if g > 1 && !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    groups
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn session_groups(_sid: i32) -> Vec<i32> {
    Vec::new()
}

#[cfg(target_os = "macos")]
fn all_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks for the number of pids.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    // Room for processes started between the two calls.
    let mut pids = vec![0i32; n as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<i32>()) as libc::c_int;
    // SAFETY: the buffer is valid for `bytes` bytes.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    pids
}

#[cfg(target_os = "linux")]
fn all_pids() -> Vec<i32> {
    std::fs::read_dir("/proc")
        .map(|dir| {
            dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<i32>().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// SIGHUP the session's groups (the leader's own, while it is known to be the session's, and
/// the PTY's foreground job), poll every 50 ms for up to `grace` until the leader and those
/// groups are gone, then SIGKILL every group still answering and wait (up to
/// [`KILL_CONFIRM`]) until they are gone. `true` once the leader and every signalled group are
/// confirmed gone; `false` when that could not be confirmed in time. Blocks for at most about
/// `grace + KILL_CONFIRM`.
///
/// Background jobs in their own groups are found by session id (see [`SessionScan`]); a group
/// that turns up later is signalled at the next SIGKILL round.
///
/// Only groups confirmed at kill time are signalled, and each is followed only while it keeps
/// answering (a pgid cannot be reused while its group has members): a job that survives the
/// leader, a foreground agent or a background job ignoring SIGHUP, is still killed, also when
/// the leader had already exited, but a pid reused by an unrelated group never is.
pub fn terminate(t: &impl KillTarget, grace: Duration) -> bool {
    let mut scan = SessionScan::new(t);
    let mut groups = confirmed_groups(t);
    for g in scan.groups(t) {
        if !groups.contains(&g) {
            groups.push(g);
        }
    }
    for &g in &groups {
        signal_group(g, libc::SIGHUP);
    }
    let deadline = Instant::now() + grace;
    let mut killed = false;
    loop {
        // The leader first: checking it reaps it, so its zombie stops counting for its group.
        let leader = t.leader_alive();
        groups.retain(|&g| group_exists(g));
        let mut found = confirmed_groups(t);
        found.extend(scan.groups(t));
        for g in found {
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
