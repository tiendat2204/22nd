//! Windows Job Object (windows-sys). The job handle is an `OwnedHandle`, so it is closed
//! exactly once, on drop; with KILL_ON_JOB_CLOSE that drop also ends every process still in it.

use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_LIMIT_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use super::JobControl;

/// Exit code given to every process ended by `terminate`.
const TERMINATED_EXIT_CODE: u32 = 1;

#[derive(Debug)]
pub struct Job {
    handle: OwnedHandle,
}

impl Job {
    /// Anonymous job with JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE (dropping the last handle kills the
    /// tree: the in-process backend dies with the app, as on macOS without the daemon).
    pub fn new_kill_on_close() -> io::Result<Job> {
        // SAFETY: null security attributes and a null name create an anonymous job with the
        // default descriptor; no pointer outlives the call.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a fresh, valid job handle that nothing else owns; from here the
        // `OwnedHandle` is its only owner and closes it once (also on the error path below).
        let job = Job {
            handle: unsafe { OwnedHandle::from_raw_handle(raw) },
        };

        let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the job handle is valid while `job` lives; `info` is the exact struct this
        // information class expects and its size is passed alongside.
        let ok = unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// AssignProcessToJobObject on a process handle we own (portable-pty Child::as_raw_handle,
    /// std Child::as_raw_handle). Never called with a handle opened from a bare pid.
    ///
    /// Call it immediately after spawn. Membership starts at assignment: anything the process
    /// started before that is not in the job, so `terminate` does not end it and
    /// `active_processes` does not count it. Spawning with CREATE_SUSPENDED and calling
    /// ResumeThread after `assign`, or using `PROC_THREAD_ATTRIBUTE_JOB_LIST` (Windows 10 1607
    /// and later), closes that gap. portable-pty and std `Child` currently allow neither.
    ///
    /// If this returns `Err`, the process runs outside any 22nd job. The caller may only end it
    /// through its own direct child handle (for example `Child::kill`); it must never fall
    /// back to killing by pid (no taskkill, no OpenProcess on a pid), and its descendants are
    /// not 22nd's to kill. A caller that cannot accept that should kill the child it just
    /// spawned (through that handle) and refuse to start the work.
    pub fn assign(&self, process: BorrowedHandle<'_>) -> io::Result<()> {
        // SAFETY: both handles are valid for the call: the job via `self`, the process via the
        // borrow. Neither is closed or retained here.
        let ok = unsafe { AssignProcessToJobObject(self.raw(), process.as_raw_handle()) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle()
    }
}

impl JobControl for Job {
    fn terminate(&self) -> io::Result<()> {
        // SAFETY: the job handle is valid while `self` lives. Only processes inside this job,
        // which 22nd created, are ended.
        let ok = unsafe { TerminateJobObject(self.raw(), TERMINATED_EXIT_CODE) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn active_processes(&self) -> io::Result<u32> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job handle is valid while `self` lives; `info` is a writable struct of
        // the size passed, matching this information class; the return length is optional.
        let ok = unsafe {
            QueryInformationJobObject(
                self.raw(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.ActiveProcesses)
    }
}

#[cfg(test)]
mod tests {
    use super::super::terminate_confirmed;
    use super::*;
    use std::io::Write;
    use std::os::windows::io::AsHandle;
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    /// `cmd` assigned to a fresh job, then told over stdin to run `ping -n 30 127.0.0.1`, so ping
    /// is always started by a job member and is inside the job too (no spawn->assign race).
    fn ping_tree_in(job: &Job) -> Child {
        // /d: skip AutoRun commands; /q: no echo. With piped stdin cmd only runs what we write.
        let mut child = Command::new("cmd")
            .args(["/d", "/q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn cmd");
        job.assign(child.as_handle()).expect("assign");
        // Only now, with cmd in the job, ask for ping. stdin stays open in `child`.
        let stdin = child.stdin.as_mut().expect("cmd stdin");
        stdin
            .write_all(b"ping -n 30 127.0.0.1\r\n")
            .expect("write ping command");
        stdin.flush().expect("flush cmd stdin");
        // Wait for cmd to start ping (which inherits the job). Retrying, not one fixed sleep,
        // so a loaded runner that is slow to start ping does not flake.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let active = job.active_processes().expect("query");
            if active >= 2 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "cmd and ping in the job: {active} active"
            );
            thread::sleep(Duration::from_millis(50));
        }
        child
    }

    #[test]
    fn job_kills_a_ping_tree() {
        let job = Job::new_kill_on_close().expect("job");
        let mut child = ping_tree_in(&job);
        assert!(terminate_confirmed(&job, Duration::from_secs(2)));
        assert_eq!(job.active_processes().expect("query"), 0);
        assert_eq!(child.wait().expect("wait").code(), Some(1));
    }

    #[test]
    fn dropping_the_job_kills_the_tree() {
        let job = Job::new_kill_on_close().expect("job");
        let mut child = ping_tree_in(&job);
        drop(job);
        // KILL_ON_JOB_CLOSE ends the tree; a ping left alive would keep cmd waiting ~30 s.
        let start = Instant::now();
        child.wait().expect("wait");
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
