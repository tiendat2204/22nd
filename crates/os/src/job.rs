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

/// terminate, then poll until 0 active processes or `confirm` elapses. `true` = confirmed gone.
/// An `active_processes` error counts as "not confirmed" (never as gone).
pub fn terminate_confirmed(job: &impl JobControl, confirm: Duration) -> bool {
    // A failed terminate is not fatal: the processes may have ended anyway, and only the
    // job's own count below can confirm that.
    let _ = job.terminate();
    let deadline = Instant::now() + confirm;
    loop {
        if matches!(job.active_processes(), Ok(0)) {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        thread::sleep(CONFIRM_POLL.min(deadline - now));
    }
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
    }

    impl FakeJob {
        fn new(alive: u32, drops_after: u32, fail_query: bool) -> Self {
            FakeJob {
                alive: Cell::new(alive),
                drops_after,
                fail_query,
                terminated: Cell::new(false),
                queries: Cell::new(0),
            }
        }
    }

    impl JobControl for FakeJob {
        fn terminate(&self) -> io::Result<()> {
            assert!(!self.terminated.get(), "terminate called twice");
            self.terminated.set(true);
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
}
