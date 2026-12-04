//! Killing a session's process tree. On Unix: SIGHUP the groups, wait, then SIGKILL what is
//! left (see `unix`). [`terminate_session`] is the platform-neutral entry point.

use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{group_exists, pid_exists, terminate, KillTarget, KILL_CONFIRM};

/// Platform-neutral kill: Unix -> [`terminate`]; Windows (later) -> job confirm. `true` means
/// the session's processes are confirmed gone.
#[cfg(unix)]
pub fn terminate_session(s: &crate::Session, grace: Duration) -> bool {
    terminate(s, grace)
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
}
