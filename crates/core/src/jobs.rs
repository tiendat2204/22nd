//! Background work off the UI thread (git, workspace changes), one worker thread.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::waker::Waker;

/// How often worktree status is refreshed while the app is open.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(10);

type Job = Box<dyn FnOnce() + Send>;

/// A single worker thread running closures in order; the waker fires when one finishes.
/// Clones share the worker (it ends when the last one is dropped).
#[derive(Clone)]
pub struct Jobs {
    tx: mpsc::Sender<Job>,
    waker: Waker,
}

/// The pending result of `Jobs::spawn`.
pub struct JobHandle<T> {
    rx: mpsc::Receiver<T>,
}

impl Jobs {
    pub fn new(waker: Waker) -> Jobs {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("22nd-jobs".into())
            .spawn(move || {
                for job in rx {
                    // A panicking job must not take the worker down with it.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            })
            .expect("spawn job thread");
        Jobs { tx, waker }
    }

    /// A new worker of its own on the same waker; it ends when the returned `Jobs` is dropped.
    pub fn sibling(&self) -> Jobs {
        Jobs::new(self.waker.clone())
    }

    pub fn spawn<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> JobHandle<T> {
        let (tx, rx) = mpsc::channel();
        let waker = self.waker.clone();
        let job: Job = Box::new(move || {
            let _ = tx.send(f());
            waker.wake();
        });
        // The worker lives as long as `Jobs`; a send can fail only after it is gone.
        let _ = self.tx.send(job);
        JobHandle { rx }
    }
}

/// State of a job, from [`JobHandle::poll`].
#[derive(Debug, PartialEq, Eq)]
pub enum JobPoll<T> {
    Pending,
    Ready(T),
    /// The job ended without a result (it panicked, or the worker is gone): it never will.
    Gone,
}

impl<T> JobHandle<T> {
    /// The result once the job has finished; `None` while it runs (or if it panicked).
    pub fn try_take(&mut self) -> Option<T> {
        self.rx.try_recv().ok()
    }

    /// Like [`JobHandle::try_take`], but tells a job that will never answer from one that
    /// is still running.
    pub fn poll(&mut self) -> JobPoll<T> {
        match self.rx.try_recv() {
            Ok(v) => JobPoll::Ready(v),
            Err(mpsc::TryRecvError::Empty) => JobPoll::Pending,
            Err(mpsc::TryRecvError::Disconnected) => JobPoll::Gone,
        }
    }
}

/// Whether worktree status should be refreshed now.
pub fn refresh_due(last: Option<Instant>, now: Instant, focus_gained: bool) -> bool {
    match last {
        None => true,
        Some(last) => focus_gained || now.saturating_duration_since(last) >= REFRESH_INTERVAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn job_result_arrives() {
        let jobs = Jobs::new(Waker::noop());
        let mut h = jobs.spawn(|| 6 * 7);
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut got = None;
        while got.is_none() && Instant::now() < deadline {
            got = h.try_take();
            std::thread::yield_now();
        }
        assert_eq!(got, Some(42));
        // Jobs run in order on the one worker.
        let mut a = jobs.spawn(|| "a");
        let mut b = jobs.spawn(|| "b");
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut order = Vec::new();
        while order.len() < 2 && Instant::now() < deadline {
            if let Some(v) = a.try_take() {
                order.push(v);
            }
            if let Some(v) = b.try_take() {
                order.push(v);
            }
        }
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn a_panicked_job_reports_gone() {
        let jobs = Jobs::new(Waker::noop());
        let mut h = jobs.spawn(|| -> u32 { panic!("boom") });
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut last = JobPoll::Pending;
        while last == JobPoll::Pending && Instant::now() < deadline {
            last = h.poll();
            std::thread::yield_now();
        }
        assert_eq!(last, JobPoll::Gone);
        // The worker survives the panic.
        let mut ok = jobs.spawn(|| 7);
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut got = JobPoll::Pending;
        while got == JobPoll::Pending && Instant::now() < deadline {
            got = ok.poll();
        }
        assert_eq!(got, JobPoll::Ready(7));
    }

    #[test]
    fn refresh_due_rules() {
        let t0 = Instant::now();
        assert!(refresh_due(None, t0, false));
        assert!(!refresh_due(Some(t0), t0 + Duration::from_secs(9), false));
        assert!(refresh_due(Some(t0), t0 + Duration::from_secs(10), false));
        assert!(refresh_due(Some(t0), t0 + Duration::from_secs(1), true));
    }

    #[test]
    fn jobs_wake_once_per_result() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let jobs = Jobs::new(Waker::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        let _a = jobs.spawn(|| 1);
        let _b = jobs.spawn(|| 2);
        let deadline = Instant::now() + Duration::from_secs(1);
        while count.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
