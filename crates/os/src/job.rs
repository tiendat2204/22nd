//! Job Objects with confirmed kill (W1 O3). Shared by term (sessions), git (W1) and usage (W3).
//!
//! Hard rule: only processes inside a Job Object 22nd created are ever terminated, and
//! "confirmed gone" means the job itself reports 0 active processes.

use std::io;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::Job;

pub trait JobControl {
    /// Ask every process in the job to end now (TerminateJobObject, exit code 1).
    fn terminate(&self) -> io::Result<()>;
    /// Processes still alive in the job (JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.ActiveProcesses).
    fn active_processes(&self) -> io::Result<u32>;
}

pub const CONFIRM_POLL: Duration = Duration::from_millis(50);

/// Longest `confirm` honoured: a larger value (even `Duration::MAX`) is clamped to this, so the
/// deadline never overflows and a stuck job cannot block the caller forever.
pub const MAX_CONFIRM: Duration = Duration::from_secs(60);

/// What `terminate_confirmed_detail` saw, so a timeout can say why.
#[derive(Debug)]
pub struct Confirmation {
    /// The job reported 0 active processes before the deadline.
    pub gone: bool,
    /// `terminate` failed (the polling still ran: processes may have exited anyway).
    pub terminate_error: Option<io::Error>,
    /// The error from the last count query, if that query failed.
    pub last_query_error: Option<io::Error>,
    /// The last count the job reported (`None` if no query succeeded).
    pub last_active: Option<u32>,
}

/// terminate, then poll until 0 active processes or `confirm` elapses. `true` = confirmed gone.
/// An `active_processes` error counts as "not confirmed" (never as gone).
///
/// "Confirmed" covers only processes inside the job. A descendant that started before its
/// parent was assigned (see `Job::assign`) is not a member, is not terminated, and is not
/// counted. `confirm` is clamped to `MAX_CONFIRM`. Use `terminate_confirmed_detail` to learn
/// why a confirmation failed.
pub fn terminate_confirmed(job: &impl JobControl, confirm: Duration) -> bool {
    terminate_confirmed_detail(job, confirm).gone
}

/// `terminate_confirmed`, keeping the terminate error, the last query error and the last count.
pub fn terminate_confirmed_detail(job: &impl JobControl, confirm: Duration) -> Confirmation {
    // A failed terminate does not end the wait: only the job's own count can confirm anything.
    let terminate_error = job.terminate().err();
    let deadline = Instant::now() + confirm_deadline_span(confirm);
    let mut last_active = None;
    loop {
        let last_query_error = match job.active_processes() {
            Ok(0) => {
                return Confirmation {
                    gone: true,
                    terminate_error,
                    last_query_error: None,
                    last_active: Some(0),
                };
            }
            Ok(n) => {
                last_active = Some(n);
                None
            }
            Err(e) => Some(e),
        };
        let now = Instant::now();
        if now >= deadline {
            return Confirmation {
                gone: false,
                terminate_error,
                last_query_error,
                last_active,
            };
        }
        thread::sleep(CONFIRM_POLL.min(deadline - now));
    }
}

/// `confirm` clamped to `MAX_CONFIRM`, so `Instant::now() + span` cannot overflow.
fn confirm_deadline_span(confirm: Duration) -> Duration {
    confirm.min(MAX_CONFIRM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// `alive` drops to 0 once `active_processes` has been asked `drops_after` times after
    /// `terminate` (`u32::MAX` = never).
    struct FakeJob {
        alive: Cell<u32>,
        drops_after: u32,
        fail_query: bool,
        terminated: Cell<bool>,
        queries: Cell<u32>,
        fail_terminate: bool,
    }

    impl FakeJob {
        fn new(alive: u32, drops_after: u32, fail_query: bool) -> Self {
            FakeJob {
                alive: Cell::new(alive),
                drops_after,
                fail_query,
                terminated: Cell::new(false),
                queries: Cell::new(0),
                fail_terminate: false,
            }
        }
    }

    impl JobControl for FakeJob {
        fn terminate(&self) -> io::Result<()> {
            assert!(!self.terminated.get(), "terminate called twice");
            self.terminated.set(true);
            if self.fail_terminate {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            Ok(())
        }

        fn active_processes(&self) -> io::Result<u32> {
            assert!(self.terminated.get(), "polled before terminate");
            self.queries.set(self.queries.get() + 1);
            if self.fail_query {
                return Err(io::Error::other("query failed"));
            }
            if self.queries.get() >= self.drops_after {
                self.alive.set(0);
            }
            Ok(self.alive.get())
        }
    }

    #[test]
    fn confirms_when_job_empties() {
        let job = FakeJob::new(3, 3, false);
        assert!(terminate_confirmed(&job, Duration::from_secs(5)));
        assert_eq!(job.queries.get(), 3);
    }

    #[test]
    fn times_out_when_processes_stay() {
        let job = FakeJob::new(2, u32::MAX, false);
        let confirm = Duration::from_millis(200);
        let start = Instant::now();
        assert!(!terminate_confirmed(&job, confirm));
        let took = start.elapsed();
        assert!(took >= confirm, "gave up early: {took:?}");
        assert!(took < confirm + Duration::from_secs(1), "overran: {took:?}");
        assert!(job.queries.get() >= 2);
    }

    #[test]
    fn query_error_is_not_confirmation() {
        let job = FakeJob::new(0, 0, true);
        let confirm = Duration::from_millis(120);
        let start = Instant::now();
        assert!(!terminate_confirmed(&job, confirm));
        assert!(start.elapsed() >= confirm);
    }

    #[test]
    fn terminate_called_once_before_polling() {
        // FakeJob asserts terminate-before-poll and at most one terminate.
        let job = FakeJob::new(1, 2, false);
        assert!(terminate_confirmed(&job, Duration::from_secs(5)));
        assert!(job.terminated.get());
    }

    #[test]
    fn already_empty_job_confirms_immediately() {
        let job = FakeJob::new(0, u32::MAX, false);
        let start = Instant::now();
        assert!(terminate_confirmed(&job, Duration::from_secs(5)));
        assert!(start.elapsed() < CONFIRM_POLL);
        assert_eq!(job.queries.get(), 1);
    }

    #[test]
    fn huge_confirm_does_not_panic() {
        let job = FakeJob::new(0, u32::MAX, false);
        assert!(terminate_confirmed(&job, Duration::MAX));
    }

    #[test]
    fn huge_confirm_is_clamped_to_max_confirm() {
        assert_eq!(confirm_deadline_span(Duration::MAX), MAX_CONFIRM);
        assert_eq!(confirm_deadline_span(CONFIRM_POLL), CONFIRM_POLL);
    }

    #[test]
    fn a_failed_terminate_is_reported_with_the_timeout() {
        let mut job = FakeJob::new(1, u32::MAX, false);
        job.fail_terminate = true;
        let out = terminate_confirmed_detail(&job, Duration::from_millis(60));
        assert!(!out.gone);
        let err = out.terminate_error.expect("terminate error kept");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(out.last_query_error.is_none());
        assert_eq!(out.last_active, Some(1));
    }

    #[test]
    fn a_query_error_is_reported() {
        let job = FakeJob::new(0, 0, true);
        let out = terminate_confirmed_detail(&job, Duration::from_millis(60));
        assert!(!out.gone);
        assert!(out.terminate_error.is_none());
        assert!(out.last_query_error.is_some());
        assert_eq!(out.last_active, None);
    }

    #[test]
    fn a_confirmed_kill_carries_no_errors() {
        let job = FakeJob::new(2, 2, false);
        let out = terminate_confirmed_detail(&job, Duration::from_secs(5));
        assert!(out.gone);
        assert!(out.terminate_error.is_none() && out.last_query_error.is_none());
        assert_eq!(out.last_active, Some(0));
    }
}
