//! The Windows [`PtyPort`]: a ConPTY pseudoconsole (portable-pty) whose child runs inside its own
//! Job Object (`twenty2nd_os::job`). Every kill goes through the job, never through a pid.

use std::io::{Read, Write};
use std::os::windows::io::BorrowedHandle;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use portable_pty::{native_pty_system, Child, MasterPty, PtySize};
use twenty2nd_os::job::{terminate_confirmed, Job};

use super::{drop_while_draining, sealed, ActivityReader, ChildWaiter, OutputActivity, PtyPort};
use crate::session::{command_builder, lock, CommandSpec, Exit};
use crate::Size;

/// Before closing the pseudoconsole: how long the output must have been quiet. ConPTY renders
/// on its own schedule, so the child's last lines can still be on their way when it exits.
const CLOSE_QUIET: Duration = Duration::from_millis(100);
/// Upper bound on that wait (a job member that never stops writing).
const CLOSE_SETTLE_MAX: Duration = Duration::from_secs(1);

type Parts = (
    Box<dyn Read + Send>,
    Box<dyn Write + Send>,
    Box<dyn Child + Send + Sync>,
);

/// A child on a ConPTY pseudoconsole, assigned to its own kill-on-close Job Object.
///
/// Concurrency (see [`PtyPort`]): the pseudoconsole lives in `master` behind a mutex, and every
/// use of it holds that lock, so a `resize` racing `close` either runs before the pseudoconsole
/// is closed or finds `None`. `terminate` only touches the job, which lives as long as the
/// port.
#[doc(hidden)]
pub struct ConPtyPort {
    /// portable-pty's master: the only owner of the pseudoconsole once the slave is dropped, so
    /// dropping it runs `ClosePseudoConsole`. `None` once closed.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    /// Reader, writer and child, until `split` (behind a mutex only so the port is `Sync`).
    parts: Mutex<Option<Parts>>,
    activity: Arc<OutputActivity>,
    pid: Option<u32>,
    /// Holds the child and everything it starts. Declared last, so it is closed last: dropping
    /// it (KILL_ON_JOB_CLOSE) ends whatever is still in it.
    job: Job,
}

impl sealed::Sealed for ConPtyPort {}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Puts `child` into `job` through the process handle it owns (never one opened from a pid).
fn assign(job: &Job, child: &(dyn Child + Send + Sync)) -> anyhow::Result<()> {
    let raw = child
        .as_raw_handle()
        .context("child has no process handle")?;
    // SAFETY: `raw` is the process handle `child` owns (portable-pty keeps it in an
    // `OwnedHandle` for the child's whole life). `child` outlives this borrow, and the handle
    // is neither closed nor kept by `assign`.
    let process = unsafe { BorrowedHandle::borrow_raw(raw) };
    job.assign(process)?;
    Ok(())
}

impl ConPtyPort {
    /// Open a pseudoconsole of `size` (already normalized) and spawn `cmd` on it (see
    /// [`command_builder`]; no `LANG`), then assign the child to a new kill-on-close Job Object
    /// before returning.
    ///
    /// The job is created before the child, and the child is assigned right after it starts.
    /// What the child starts in between is not in the job (see `Job::assign`); portable-pty
    /// offers no suspended spawn to close that gap. A shell starts nothing that early. If the
    /// assignment fails, the child is killed through its own process handle (never by pid) and
    /// spawning fails: there is no session outside a job.
    pub(crate) fn spawn(cmd: &CommandSpec, size: Size) -> anyhow::Result<ConPtyPort> {
        // portable-pty panics (`expect` in its lazily loaded ConPTY functions) on Windows older
        // than 10 1809, which lacks ConPTY; every later call panics again on the poisoned
        // initializer. Either way it becomes an error here.
        let pair = catch_unwind(|| native_pty_system().openpty(pty_size(size)))
            .map_err(|_| anyhow::anyhow!("ConPTY unavailable (Windows 10 1809 or newer required)"))?
            .context("open pseudoconsole")?;
        let reader = pair
            .master
            .try_clone_reader()
            .context("pseudoconsole output")?;
        let writer = pair.master.take_writer().context("pseudoconsole input")?;
        // Before the child, so this failing leaves nothing running.
        let job = Job::new_kill_on_close().context("create job object")?;
        let mut child = pair
            .slave
            .spawn_command(command_builder(cmd, None))
            .with_context(|| format!("spawn {}", cmd.program))?;
        // The slave shares the pseudoconsole with the master; from here only the master holds
        // it, so closing the master closes the pseudoconsole.
        drop(pair.slave);
        if let Err(e) = assign(&job, child.as_ref()) {
            // Through the child's own handle. Closing the master then closes the
            // pseudoconsole, which also ends anything else attached to it. No session reader
            // runs yet, and the master keeps its own read end open, so `ClosePseudoConsole`
            // could block on conhost's pending output (Windows before 11 24H2): it runs while
            // a drain thread empties the pipe, as `close` does on the normal path.
            let _ = child.kill();
            drop(writer);
            drop_while_draining(pair.master, reader);
            return Err(e.context("assign the shell to its job object"));
        }
        let pid = child.process_id();
        Ok(ConPtyPort {
            master: Mutex::new(Some(pair.master)),
            parts: Mutex::new(Some((reader, writer, child))),
            activity: Arc::new(OutputActivity::new()),
            pid,
            job,
        })
    }
}

/// Waits on the child's own process handle.
#[doc(hidden)]
pub struct ConPtyWaiter(Box<dyn Child + Send + Sync>);

impl ChildWaiter for ConPtyWaiter {
    fn wait(mut self) -> Exit {
        match self.0.wait() {
            // Kept bit for bit: NTSTATUS codes (0xC000013A, ...) come out negative.
            Ok(status) => Exit {
                code: Some(status.exit_code() as i32),
            },
            Err(_) => Exit { code: None },
        }
    }
}

impl PtyPort for ConPtyPort {
    type Reader = ActivityReader<Box<dyn Read + Send>>;
    type Writer = Box<dyn Write + Send>;
    type Waiter = ConPtyWaiter;

    fn split(&mut self) -> anyhow::Result<(Self::Reader, Self::Writer, Self::Waiter)> {
        let (reader, writer, child) = self
            .parts
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| anyhow::anyhow!("split twice"))?;
        Ok((
            ActivityReader::new(reader, Arc::clone(&self.activity)),
            writer,
            ConPtyWaiter(child),
        ))
    }

    /// `ResizePseudoConsole` under the lock `close` takes the pseudoconsole with; a no-op once
    /// closed.
    fn resize(&self, size: Size) -> anyhow::Result<()> {
        match lock(&self.master).as_ref() {
            Some(master) => master.resize(pty_size(size)),
            None => Ok(()),
        }
    }

    fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Takes the pseudoconsole (a second, concurrent call finds `None` and returns at once),
    /// then waits for the output to settle ([`CLOSE_QUIET`], at most [`CLOSE_SETTLE_MAX`]) so
    /// the child's last lines are read before `ClosePseudoConsole`. The session's reader
    /// thread keeps draining the pipe throughout, also during `ClosePseudoConsole`, which may
    /// write a final frame and, on older Windows builds, blocks until that frame is read.
    /// (`spawn`'s assign-failure path has no session reader yet: it closes through
    /// [`drop_while_draining`], so that close never blocks undrained either.)
    /// The settle sees reads, not output: a reader backpressured by a slow parser looks quiet.
    /// Nothing is lost then (it keeps draining through the close); do not shrink the cap.
    ///
    /// Never panics: the pseudoconsole is dropped under `catch_unwind`, and a panic there only
    /// leaks it (the job still ends the processes).
    fn close(&self) {
        let Some(master) = lock(&self.master).take() else {
            return;
        };
        self.activity.wait_quiet(CLOSE_QUIET, CLOSE_SETTLE_MAX);
        let _ = catch_unwind(AssertUnwindSafe(move || drop(master)));
    }

    /// `TerminateJobObject`, then wait up to `confirm` for the job to report 0 processes.
    fn terminate(&self, confirm: Duration) -> bool {
        terminate_confirmed(&self.job, confirm)
    }
}
