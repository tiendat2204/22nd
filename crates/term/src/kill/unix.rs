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
    /// When the leader started and, once this process has reaped it, a [`clock_mark`] taken
    /// just before that reap: `None` while it runs, or when something else reaped it. Its
    /// session's own members started inside that window; see [`SessionScan`].
    fn leader_lifetime(&self) -> Option<(u64, u64)> {
        None
    }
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

    fn leader_lifetime(&self) -> Option<(u64, u64)> {
        crate::Session::leader_lifetime(self)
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
/// A session id cannot be reused while the session has members, so the id is trusted as is
/// only while that is known: the leader's group is still the session's (`leader_group_owned`:
/// leader not reaped, or its group never seen empty), or the previous scan, one poll ago,
/// still found members.
///
/// Past that (the shell exited, was reaped and its own group is gone, but a job it left in
/// another group lives on), members are accepted one by one by start time, and only when this
/// process reaped the leader itself ([`KillTarget::leader_lifetime`]): a member must have
/// started after the leader and before the mark taken just before its reap. Safety: the id is
/// the leader's pid. Every process of the terminal's session descends from the leader, so it
/// started after it, and the kernel hands that pid out again only once the leader was reaped:
/// any later session with the same id, and all its members, start after the mark. Any older
/// session that had the id (the pid was free when the leader was born) and still has
/// processes started them before the leader. So inside the window, a process with the id is
/// the terminal's. Start times come from a monotonic clock (`mach_absolute_time` /
/// `CLOCK_BOOTTIME`, as the kernel records them) and both ends are compared strictly, so
/// wall-clock changes and the clock's granularity cannot let an outsider through; a process
/// whose start cannot be read is skipped. Only groups with an accepted member are signalled
/// (a group never spans sessions).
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
        if let Some(sid) = self.sid {
            let groups = session_groups(sid, None);
            if !groups.is_empty() || t.leader_group_owned() {
                return groups;
            }
            self.sid = None;
        }
        match (t.leader_pid().filter(|&p| p > 1), t.leader_lifetime()) {
            (Some(sid), Some(window)) => session_groups(sid, Some(window)),
            _ => Vec::new(),
        }
    }
}

/// Process groups (pgid > 1) that have at least one member whose session id is `sid` (and,
/// with `within`, that started strictly inside that window of [`clock_mark`] readings; see
/// [`SessionScan`]).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn session_groups(sid: i32, within: Option<(u64, u64)>) -> Vec<i32> {
    let mut groups = Vec::new();
    for pid in all_pids() {
        if pid <= 1 {
            continue;
        }
        // The start time is read before and after the ids: equal, it is one process
        // throughout, not a pid reused in between.
        let start = match within {
            Some((born, reaped)) => match start_mark(pid) {
                Some(start) if born < start && start < reaped => Some(start),
                _ => continue,
            },
            None => None,
        };
        // SAFETY: plain syscalls; they fail (-1) for a pid that is gone.
        let (s, g) = unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
        if s != sid || g <= 1 || start.is_some_and(|start| start_mark(pid) != Some(start)) {
            continue;
        }
        if !groups.contains(&g) {
            groups.push(g);
        }
    }
    groups
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn session_groups(_sid: i32, _within: Option<(u64, u64)>) -> Vec<i32> {
    Vec::new()
}

/// Now, on the clock process start times are kept in ([`start_mark`]): `mach_absolute_time`
/// on macOS, `CLOCK_BOOTTIME` in clock ticks on Linux. Both are monotonic. `None` where there
/// is no such clock (other systems).
pub(crate) fn clock_mark() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; reads a monotonic counter.
        #[allow(deprecated)]
        Some(unsafe { libc::mach_absolute_time() })
    }
    #[cfg(target_os = "linux")]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid out-pointer.
        if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) } != 0 {
            return None;
        }
        let hz = clock_ticks()?;
        // Rounded down, like the kernel's start times: a process started at or after this
        // instant never gets a smaller tick.
        let ns = ts.tv_sec as u128 * 1_000_000_000 + ts.tv_nsec as u128;
        Some((ns * hz as u128 / 1_000_000_000) as u64)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

/// When `pid` started, on the [`clock_mark`] clock; `None` if that cannot be read (gone, not
/// ours to inspect).
#[cfg(target_os = "macos")]
pub(crate) fn start_mark(pid: i32) -> Option<u64> {
    // SAFETY: all-zero is a valid `rusage_info_v2` (plain integers).
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is a `rusage_info_v2`, which `RUSAGE_INFO_V2` fills.
    let r = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            (&mut info as *mut libc::rusage_info_v2).cast(),
        )
    };
    (r == 0 && info.ri_proc_start_abstime > 0).then_some(info.ri_proc_start_abstime)
}

/// When `pid` started, on the [`clock_mark`] clock: field 22 of `/proc/<pid>/stat`, clock
/// ticks since boot (the task's boot-based start time, the clock `CLOCK_BOOTTIME` reads).
#[cfg(target_os = "linux")]
pub(crate) fn start_mark(pid: i32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name (field 2) is in parentheses and may hold spaces and parentheses.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn start_mark(_pid: i32) -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn clock_ticks() -> Option<u64> {
    // SAFETY: plain sysconf query.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    (hz > 0).then_some(hz as u64)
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

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use crate::{CommandSpec, Session, Size};

    /// The start-time window of [`SessionScan`]: a member of the session is accepted only if
    /// it started strictly after the leader and before the mark.
    #[test]
    fn session_members_are_accepted_only_inside_the_leader_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pidfile = dir.path().join("bg.pid");
        let script = format!(
            "sleep 0.1; set -m; /bin/sleep 300 & echo $! > '{}'; exec /bin/sleep 300",
            pidfile.display()
        );
        let session = Session::spawn(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script],
                cwd: Some(dir.path().to_path_buf()),
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
        )
        .expect("spawn");
        let leader = session.pid().expect("pid");
        let start = Instant::now();
        let bg = loop {
            if let Some(pid) = std::fs::read_to_string(&pidfile)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
            {
                break pid;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "job never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        // SAFETY: plain syscall.
        let group = unsafe { libc::getpgid(bg) };
        assert_ne!(group, leader);
        let born = start_mark(leader).expect("leader start");
        let job = start_mark(bg).expect("job start");
        let now = clock_mark().expect("clock");
        assert!(born < job && job < now);

        assert_eq!(session_groups(leader, Some((born, now))), vec![group]);
        // Started at or past the window's end: a later session reusing the id.
        assert!(session_groups(leader, Some((born, job))).is_empty());
        // Started at or before its beginning: an older session that had the id.
        assert!(session_groups(leader, Some((job, now))).is_empty());
        assert!(terminate(&session, Duration::from_millis(300)));
    }
}
