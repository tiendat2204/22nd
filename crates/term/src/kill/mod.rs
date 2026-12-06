//! Killing a session's process tree. On Unix: SIGHUP the groups, wait, then SIGKILL what is
//! left (see `unix`). On Windows: terminate the session's Job Object and wait until it reports
//! no process left; never by pid. [`terminate_session`] is the platform-neutral entry point.

use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::{clock_mark, start_mark};
#[cfg(unix)]
pub use unix::{group_exists, pid_exists, terminate, KillTarget};

/// After the kill: how long to wait for the session's processes to be gone before giving up on
/// confirming it (a process stuck in uninterruptible sleep, or a job that will not empty). The
/// one value for every platform: the Unix kill and the port session (`port`) both use it.
pub const KILL_CONFIRM: Duration = Duration::from_secs(2);

/// Platform-neutral kill: Unix -> [`terminate`]; Windows -> the session's Job Object
/// (`twenty2nd_os::job::terminate_confirmed`). `true` means the session's processes are
/// confirmed gone.
#[cfg(unix)]
pub fn terminate_session(s: &crate::Session, grace: Duration) -> bool {
    terminate(s, grace)
}

/// Platform-neutral kill, Windows: `TerminateJobObject` on the session's job, then wait up to
/// [`KILL_CONFIRM`] for the job to report 0 processes. `_grace` is unused: there is no polite
/// signal to wait on (the job ends everything at once). Blocks for at most [`KILL_CONFIRM`].
#[cfg(windows)]
pub fn terminate_session(s: &crate::Session, _grace: Duration) -> bool {
    s.terminate(KILL_CONFIRM)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{CommandSpec, Session, Size};

    #[test]
    fn terminate_session_matches_terminate() {
        let session = Session::spawn(
            CommandSpec {
                program: "/bin/sleep".into(),
                args: vec!["30".into()],
                cwd: None,
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
        )
        .expect("spawn");
        let pid = session.pid().expect("pid");
        assert!(terminate_session(&session, Duration::from_millis(500)));
        assert!(!group_exists(pid));
    }

    /// SIGKILLs `pid` on drop, so a failing test leaves nothing running.
    struct KillOnDrop(i32);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if self.0 > 1 {
                // SAFETY: plain syscall on a pid this test started.
                unsafe { libc::kill(self.0, libc::SIGKILL) };
            }
        }
    }

    fn wait_for_pid(path: &std::path::Path) -> i32 {
        let start = std::time::Instant::now();
        loop {
            if let Some(pid) = std::fs::read_to_string(path)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
            {
                return pid;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "job never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Daemon audit item 10: a `nohup cmd &` job of a job-control shell runs in its own
    /// process group, is not the PTY's foreground job and ignores SIGHUP; it must still be
    /// killed with the session. A process outside the session (here the test's own child, in
    /// the test's session) is never touched.
    #[test]
    fn terminate_kills_nohup_background_job_in_own_group() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pidfile = dir.path().join("bg.pid");
        let mut outsider = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("outsider");
        let script = format!(
            "set -m; nohup /bin/sleep 300 >/dev/null 2>&1 & echo $! > '{}'; exec /bin/sleep 300",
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
        let bg = wait_for_pid(&pidfile);
        let _guard = KillOnDrop(bg);
        // SAFETY: plain syscalls.
        let (bg_group, bg_sid) = unsafe { (libc::getpgid(bg), libc::getsid(bg)) };
        assert_ne!(
            bg_group, leader,
            "the job must run in its own process group"
        );
        assert_eq!(bg_sid, leader, "the job stays in the session");

        assert!(terminate(&session, Duration::from_millis(300)));
        assert!(!pid_exists(bg), "nohup job survived the kill");
        assert!(
            matches!(outsider.try_wait(), Ok(None)),
            "a process outside the session was signalled"
        );
        let _ = outsider.kill();
        let _ = outsider.wait();
    }

    /// Codex review: the shell has already exited and been reaped (its own group is gone, so
    /// the leader's group is no longer owned) when the pane is closed. A `nohup cmd &` job it
    /// left in its own process group is still in the terminal's session and must be killed.
    /// A process outside the session is never touched.
    #[test]
    fn terminate_kills_nohup_job_left_by_an_exited_shell() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pidfile = dir.path().join("bg.pid");
        let mut outsider = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("outsider");
        let script = format!(
            // The pause keeps the job's start clear of the shell's own (Linux records start
            // times in clock ticks; one sharing the shell's tick is not accepted).
            "sleep 0.1; set -m; nohup /bin/sleep 300 >/dev/null 2>&1 & echo $! > '{}'; exit 0",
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
        let bg = wait_for_pid(&pidfile);
        let _guard = KillOnDrop(bg);
        let start = std::time::Instant::now();
        while session.exited().is_none() || session.leader_group_owned() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "shell never exited"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: plain syscalls.
        let (bg_group, bg_sid) = unsafe { (libc::getpgid(bg), libc::getsid(bg)) };
        assert_ne!(bg_group, leader, "the job runs in its own process group");
        assert_eq!(bg_sid, leader, "the job stays in the session");

        assert!(terminate(&session, Duration::from_millis(300)));
        assert!(
            !pid_exists(bg),
            "nohup job of an exited shell survived the kill"
        );
        assert!(
            matches!(outsider.try_wait(), Ok(None)),
            "a process outside the session was signalled"
        );
        let _ = outsider.kill();
        let _ = outsider.wait();
    }
}
