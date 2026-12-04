//! Git command runner (env, redaction). Owned by Track C.

use std::io::Read;
#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use twenty2nd_client::workspace::WorkspaceError;
use twenty2nd_os::Platform;

use crate::program;

/// Bound for quick, local git calls (status, list, refs, config). A git that hangs (a hook, a
/// credential helper, a stuck filesystem) is killed after this.
pub const QUICK_TIMEOUT: Duration = Duration::from_secs(30);
/// Bound for `worktree add` / `worktree remove`, which write or delete a whole checkout.
pub const SLOW_TIMEOUT: Duration = Duration::from_secs(120);

const POLL: Duration = Duration::from_millis(20);

/// After git exits: how long its output pipes may stay open (held by a grandchild) before the
/// output read so far is used.
const READER_GRACE: Duration = Duration::from_secs(2);

/// How often a reader wakes to see whether it was told to stop.
#[cfg(unix)]
const READER_WAKE_MS: i32 = 50;

/// Kept of stderr (the rest is read and dropped, so git never blocks on it).
const MAX_STDERR: usize = 64 * 1024;

/// What `run_capture` does at one poll. Pure, shared by both platforms.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Step {
    Wait,
    Finished,
    KillTimeout,
    KillFull,
}

/// Exit wins over everything (a finished git is never killed); then the output cap; then the
/// deadline.
pub(crate) fn next_step(exited: bool, stdout_full: bool, now: Instant, deadline: Instant) -> Step {
    if exited {
        Step::Finished
    } else if stdout_full {
        Step::KillFull
    } else if now >= deadline {
        Step::KillTimeout
    } else {
        Step::Wait
    }
}

/// Reads a pipe to EOF on its own thread into a shared buffer, keeping at most `keep` bytes.
/// The thread polls, so [`finish`](Drain::finish) can stop it and join it in bounded time
/// even while a grandchild holds the pipe open.
#[cfg(unix)]
struct Drain {
    buf: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
    stop: Arc<AtomicBool>,
    /// More than `keep` bytes arrived.
    full: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// What a [`Drain`] read.
struct Drained {
    bytes: Vec<u8>,
    /// More arrived than was kept.
    full: bool,
}

#[cfg(unix)]
impl Drain {
    /// `stop_when_full`: stop reading once more than `keep` bytes came (the writer then
    /// blocks, and the caller stops it); otherwise the excess is read and dropped.
    fn start(
        pipe: Option<impl Read + AsRawFd + Send + 'static>,
        keep: usize,
        stop_when_full: bool,
    ) -> Drain {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let full = Arc::new(AtomicBool::new(false));
        let (tx, done) = mpsc::channel();
        let (shared, stopped, overflow) = (Arc::clone(&buf), Arc::clone(&stop), Arc::clone(&full));
        let thread = std::thread::Builder::new()
            .name("22nd-git-reader".into())
            .spawn(move || {
                if let Some(mut p) = pipe {
                    let mut chunk = [0u8; 8192];
                    while !stopped.load(Ordering::Acquire) {
                        let mut fds = libc::pollfd {
                            fd: p.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        // SAFETY: one valid pollfd on a fd this thread owns.
                        let rc = unsafe { libc::poll(&mut fds, 1, READER_WAKE_MS) };
                        if rc < 0 {
                            if std::io::Error::last_os_error().kind()
                                == std::io::ErrorKind::Interrupted
                            {
                                continue;
                            }
                            break;
                        }
                        if rc == 0 {
                            continue;
                        }
                        match p.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                let mut b = shared.lock().unwrap_or_else(|e| e.into_inner());
                                let room = keep.saturating_sub(b.len());
                                b.extend_from_slice(&chunk[..n.min(room)]);
                                if n > room {
                                    overflow.store(true, Ordering::Release);
                                    if stop_when_full {
                                        break;
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                }
                let _ = tx.send(());
            })
            .ok();
        Drain {
            buf,
            done,
            stop,
            full,
            thread,
        }
    }

    fn full(&self) -> bool {
        self.full.load(Ordering::Acquire)
    }

    /// The bytes read once the pipe closed, or by `until` (whatever arrived by then). The
    /// reader is then stopped and joined (it wakes within `READER_WAKE_MS`).
    fn finish(mut self, until: Instant) -> Drained {
        let _ = self
            .done
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        Drained {
            bytes: std::mem::take(&mut *self.buf.lock().unwrap_or_else(|e| e.into_inner())),
            full: self.full(),
        }
    }
}

/// The env pairs [`git`] sets, for tests and review.
pub fn git_env(p: Platform) -> &'static [(&'static str, &'static str)] {
    const MAC: &[(&str, &str)] = &[
        ("LC_ALL", "C"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_PAGER", "cat"),
    ];
    const WINDOWS: &[(&str, &str)] = &[
        ("LC_ALL", "C"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_PAGER", "cat"),
        ("GCM_INTERACTIVE", "never"),
    ];
    match p {
        Platform::Mac => MAC,
        Platform::Windows => WINDOWS,
    }
}

/// Windows: no console window for the git child.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The single builder for every git call: no optional locks (agents run git in
/// the same worktrees), no credential prompts, no pager, stable English output. On Windows
/// git is the resolved `git.exe` and runs without a console window.
pub fn git(cwd: &Path, args: &[&str]) -> Command {
    let mut c = match program::git_program() {
        Ok(p) => Command::new(p),
        // Never a PATH search (it could find a `git.exe` in the current directory), and never a
        // path anyone can create: `NUL` is a device name, so nothing can exist beneath it and
        // the spawn fails. The text is `git_program().err()`, for the spawn site to map (G2).
        Err(_) => Command::new("\\\\?\\NUL\\22nd-git-not-found"),
    };
    c.current_dir(cwd).args(args).stdin(Stdio::null());
    for (k, v) in git_env(Platform::CURRENT) {
        c.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(test)]
    isolate(&mut c);
    c
}

/// Unit tests only: git must not read the owner's global or system config (hooks, signing,
/// templates, fsmonitor) nor `~/.config/git` (ignore, attributes), so `HOME` points at an
/// empty test dir. Integration tests set the same variables process-wide (`tests/common`).
#[cfg(test)]
pub(crate) fn isolate(c: &mut Command) {
    static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let home = HOME.get_or_init(|| {
        let d = std::env::temp_dir().join("22nd-git-test-home");
        let _ = std::fs::create_dir_all(&d);
        d
    });
    c.env("GIT_CONFIG_GLOBAL", program::null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME");
}

fn describe(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}

/// How long `run` lets `git <args>` take.
pub fn timeout_for(args: &[&str]) -> Duration {
    match args {
        ["worktree", "add" | "remove", ..] => SLOW_TIMEOUT,
        _ => QUICK_TIMEOUT,
    }
}

/// Run git and return stdout; non-zero exit becomes `WorkspaceError::Git`, a git still
/// running after [`timeout_for`] is killed and becomes `WorkspaceError::TimedOut`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    run_with_timeout(cwd, args, timeout_for(args))
}

/// [`run`] with an explicit bound. git runs in its own process group, so on timeout the whole
/// group (hooks, helpers, aliases it started) is killed, not just git.
pub fn run_with_timeout(
    cwd: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, WorkspaceError> {
    let c = run_capture(cwd, args, timeout, usize::MAX)?;
    if c.status.success() {
        Ok(String::from_utf8_lossy(&c.stdout).into_owned())
    } else {
        Err(WorkspaceError::Git {
            command: redact(&describe(args)),
            stderr: redact(&String::from_utf8_lossy(&c.stderr)),
        })
    }
}

/// What [`run_capture`] got from a git that finished (or was stopped at the output cap).
pub struct Capture {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    /// At most 64 KiB.
    pub stderr: Vec<u8>,
    /// stdout went over `max_stdout`: git (and its group) was killed, `stdout` holds the first
    /// `max_stdout` bytes.
    pub truncated: bool,
    /// Windows only: set when ending git's job left something unconfirmed (the job did not
    /// report empty, output pipes stayed open past the grace, or a reader had to be detached),
    /// so the caller can tell a clean finish from a leaky one. Always `None` on macOS.
    pub unconfirmed: Option<String>,
}

/// Run git with a bound, reading at most `max_stdout` bytes of output. On timeout, or once the
/// output passes the cap, git and everything it started is killed (macOS: git's process group,
/// while git is unreaped; Windows: its Job Object). A grandchild holding the pipes delays the
/// result by a bounded time, and reader threads are joined (Windows: a reader still blocked
/// after the bound is detached and counted, see [`detached_readers`]).
///
/// An unresolved git (Windows, no `git.exe` on PATH) is `WorkspaceError::Git` before any spawn.
pub fn run_capture(
    cwd: &Path,
    args: &[&str],
    timeout: Duration,
    max_stdout: usize,
) -> Result<Capture, WorkspaceError> {
    if let Some(e) = program::git_program().err() {
        return Err(e);
    }
    capture(cwd, args, timeout, max_stdout)
}

fn timed_out(args: &[&str], timeout: Duration) -> WorkspaceError {
    WorkspaceError::TimedOut {
        command: redact(&describe(args)),
        after_secs: timeout.as_secs_f64().ceil() as u64,
    }
}

/// git runs in its own process group, so the whole group is killed while git is still
/// unreaped (its pid, the pgid, cannot name another process then); once git has exited on its
/// own its group is never signalled. A grandchild holding the pipes delays the result by at
/// most `READER_GRACE`, and the reader threads are always joined.
#[cfg(unix)]
fn capture(
    cwd: &Path,
    args: &[&str],
    timeout: Duration,
    max_stdout: usize,
) -> Result<Capture, WorkspaceError> {
    let mut child = git(cwd, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let pgid = child.id() as i32;
    let stdout = Drain::start(child.stdout.take(), max_stdout, true);
    let stderr = Drain::start(child.stderr.take(), MAX_STDERR, false);
    // Signal git's group only while git is unreaped: until then its pid (= the pgid) cannot
    // name another process. Once reaped, the group is never signalled again.
    let kill_unreaped = |child: &mut Child| {
        // SAFETY: plain syscall; a negative pid addresses git's own process group, reserved
        // while its leader is not reaped.
        unsafe { libc::kill(-pgid, libc::SIGKILL) };
        let _ = child.kill();
        child.wait()
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        let polled = match child.try_wait() {
            Ok(s) => s,
            Err(e) => {
                let _ = kill_unreaped(&mut child);
                let now = Instant::now();
                let _ = (stdout.finish(now), stderr.finish(now));
                return Err(e.into());
            }
        };
        match next_step(polled.is_some(), stdout.full(), Instant::now(), deadline) {
            Step::Finished => break polled.expect("Finished means try_wait gave a status"),
            Step::KillFull => break kill_unreaped(&mut child)?,
            Step::KillTimeout => {
                let _ = kill_unreaped(&mut child);
                let now = Instant::now();
                let _ = (stdout.finish(now), stderr.finish(now));
                return Err(timed_out(args, timeout));
            }
            Step::Wait => std::thread::sleep(POLL),
        }
    };
    // git has exited; a grandchild may still hold the pipes. Wait a bounded time for EOF,
    // then take what was read (all git itself wrote) and stop the readers.
    let until = Instant::now() + READER_GRACE;
    let out = stdout.finish(until);
    let err = stderr.finish(until);
    Ok(Capture {
        status,
        stdout: out.bytes,
        stderr: err.bytes,
        truncated: out.full,
        unconfirmed: None,
    })
}

/// How long a killed job may take to report 0 active processes.
#[cfg(windows)]
const KILL_CONFIRM: Duration = Duration::from_secs(2);

/// Longest wait for git's own process to be reaped after it was told to die. A process with
/// stuck pending I/O can outlive TerminateProcess; the caller must not hang on it.
#[cfg(windows)]
const REAP_LIMIT: Duration = Duration::from_secs(5);

/// `try_wait` until git is reaped or [`REAP_LIMIT`] passes. `Ok(None)`: still alive; the
/// caller drops the `Child` (closing the handle, no kill, no wait) and carries on.
#[cfg(windows)]
fn reap_bounded(child: &mut Child) -> std::io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + REAP_LIMIT;
    loop {
        if let Some(s) = child.try_wait()? {
            return Ok(Some(s));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
}

/// Reader threads still blocked after the post-kill join bound, left behind. Each call has two
/// readers (stdout, stderr), so a stuck call leaves at most two; a detached reader stops
/// accumulating and ends by itself when its pipe finally closes.
#[cfg(windows)]
static DETACHED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many reader threads were detached because a pipe stayed open past the job kill.
#[cfg(windows)]
pub fn detached_readers() -> usize {
    DETACHED.load(Ordering::Relaxed)
}

/// A plain blocking reader (no polling: a pipe read cannot be woken from outside). It ends at
/// EOF, which comes when every holder of the write end is gone; the caller makes that happen
/// by ending git's job, and detaches the thread if it still has not.
#[cfg(windows)]
struct Drain {
    buf: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
    full: Arc<AtomicBool>,
    /// Set when the reader is detached: it drops whatever it reads and exits.
    discard: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(windows)]
impl Drain {
    /// `stop_when_full`: stop reading (and close the pipe) once more than `keep` bytes came.
    fn start(pipe: Option<impl Read + Send + 'static>, keep: usize, stop_when_full: bool) -> Drain {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let full = Arc::new(AtomicBool::new(false));
        let (tx, done) = mpsc::channel();
        let discard = Arc::new(AtomicBool::new(false));
        let (shared, overflow, dropped) =
            (Arc::clone(&buf), Arc::clone(&full), Arc::clone(&discard));
        let thread = std::thread::Builder::new()
            .name("22nd-git-reader".into())
            .spawn(move || {
                if let Some(mut p) = pipe {
                    let mut chunk = [0u8; 8192];
                    loop {
                        match p.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(_) if dropped.load(Ordering::Acquire) => break,
                            Ok(n) => {
                                let mut b = shared.lock().unwrap_or_else(|e| e.into_inner());
                                let room = keep.saturating_sub(b.len());
                                b.extend_from_slice(&chunk[..n.min(room)]);
                                if n > room {
                                    overflow.store(true, Ordering::Release);
                                    if stop_when_full {
                                        break;
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                }
                let _ = tx.send(());
            })
            .ok();
        Drain {
            buf,
            done,
            full,
            discard,
            thread,
        }
    }

    fn full(&self) -> bool {
        self.full.load(Ordering::Acquire)
    }

    /// The reader ended (or never started) by `until`.
    fn wait(&self, until: Instant) -> bool {
        !matches!(
            self.done
                .recv_timeout(until.saturating_duration_since(Instant::now())),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    }

    /// What was read so far. A finished reader is joined; one still blocked is told to
    /// discard from now on, detached and counted.
    fn take(mut self) -> (Drained, bool) {
        let mut detached = false;
        if self.wait(Instant::now()) {
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        } else if self.thread.take().is_some() {
            self.discard.store(true, Ordering::Release);
            DETACHED.fetch_add(1, Ordering::Relaxed);
            detached = true;
        }
        let drained = Drained {
            bytes: std::mem::take(&mut *self.buf.lock().unwrap_or_else(|e| e.into_inner())),
            full: self.full(),
        };
        (drained, detached)
    }
}

/// git runs inside a kill-on-close Job Object, so a timeout or the output cap ends git and
/// every descendant that is in the job, and dropping the job (any return path) ends whatever
/// is left. Only processes git started are ever ended, never by pid.
///
/// Race: std's `Command` cannot spawn suspended or take a job list, so the job is assigned
/// right after `spawn`. A descendant started in that window is outside the job (see
/// `Job::assign`). With the default Git for Windows install the resolved program is the
/// `Git\cmd\git.exe` wrapper, which starts the real `mingw64\bin\git.exe` at once, so the
/// window covers the real git, not only hooks. Losing it is unlikely (assign runs microseconds
/// after `CreateProcess` returns, while the wrapper is still loading) but possible; the call
/// stays bounded, and `Capture::unconfirmed` records pipes held past the grace. The wrapper is
/// kept on purpose: it sets up the environment Git for Windows expects.
/// Follow-ups: `PROC_THREAD_ATTRIBUTE_JOB_LIST` spawn for git (W2: `CreateProcessW`, Windows
/// 10 1607+, needs `windows-sys` here and leaves std's `Command`); `core.fsmonitor=true` makes
/// the job kill end the fsmonitor daemon after every call (M6).
#[cfg(windows)]
fn capture(
    cwd: &Path,
    args: &[&str],
    timeout: Duration,
    max_stdout: usize,
) -> Result<Capture, WorkspaceError> {
    use std::os::windows::io::AsHandle as _;
    use std::os::windows::process::ExitStatusExt as _;
    use twenty2nd_os::job::{terminate_confirmed_detail, Job};

    // Before spawning, so a failure here starts nothing.
    let job = Job::new_kill_on_close()?;
    let mut cmd = git(cwd, args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Err(e) = job.assign(child.as_handle()) {
        // Outside any job: end it through our own handle only, never by pid.
        let _ = child.kill();
        if !matches!(reap_bounded(&mut child), Ok(Some(_))) {
            // Still alive after the bound: detach (drop) the handle rather than hang.
            return Err(WorkspaceError::Git {
                command: redact(&describe(args)),
                stderr: format!(
                    "could not assign git to its job ({e}); it did not exit within {REAP_LIMIT:?} \
                     and was detached"
                ),
            });
        }
        return Err(e.into());
    }
    let stdout = Drain::start(child.stdout.take(), max_stdout, true);
    let stderr = Drain::start(child.stderr.take(), MAX_STDERR, false);
    // Ends the job (confirmed within KILL_CONFIRM), then git's own handle as a fallback,
    // and reaps git. An unconfirmed job is noted.
    let end_job = |notes: &mut Vec<String>| {
        let c = terminate_confirmed_detail(&job, KILL_CONFIRM);
        if !c.gone {
            notes.push(format!(
                "job not confirmed empty (active {:?}, terminate error {:?}, query error {:?})",
                c.last_active, c.terminate_error, c.last_query_error
            ));
        }
    };
    let kill = |child: &mut Child, notes: &mut Vec<String>| -> std::io::Result<ExitStatus> {
        end_job(notes);
        let _ = child.kill();
        match reap_bounded(child)? {
            Some(s) => Ok(s),
            None => {
                // Detached by the caller dropping `child`. The exit code is the one the job
                // kill gives (1); the real status is not known.
                notes.push(format!(
                    "git still alive {REAP_LIMIT:?} after being killed; handle detached"
                ));
                Ok(ExitStatus::from_raw(1))
            }
        }
    };
    // The readers see EOF once the job is gone; a reader still blocked is detached.
    let reap_readers = |stdout: Drain, stderr: Drain, notes: &mut Vec<String>| {
        let until = Instant::now() + READER_GRACE;
        let (a, b) = (stdout.wait(until), stderr.wait(until));
        if !(a && b) {
            // A descendant holds a pipe (git, or its wrapper, may be gone already): end the
            // job (it is the only thing that can), then give the readers one more wait.
            notes.push(format!(
                "output pipes still open {READER_GRACE:?} after git ended; job terminated"
            ));
            end_job(notes);
            let until = Instant::now() + READER_GRACE;
            stdout.wait(until);
            stderr.wait(until);
        }
        let ((out, d1), (err, d2)) = (stdout.take(), stderr.take());
        if d1 || d2 {
            notes.push("a reader is still blocked and was detached".into());
        }
        (out, err)
    };
    let mut notes = Vec::new();
    let deadline = Instant::now() + timeout;
    let status = loop {
        let polled = match child.try_wait() {
            Ok(s) => s,
            Err(e) => {
                let _ = kill(&mut child, &mut notes);
                let _ = reap_readers(stdout, stderr, &mut notes);
                return Err(e.into());
            }
        };
        match next_step(polled.is_some(), stdout.full(), Instant::now(), deadline) {
            Step::Finished => break polled.expect("Finished means try_wait gave a status"),
            Step::KillFull => match kill(&mut child, &mut notes) {
                Ok(s) => break s,
                Err(e) => {
                    // Still counted: the readers are taken before returning.
                    let _ = reap_readers(stdout, stderr, &mut notes);
                    return Err(e.into());
                }
            },
            Step::KillTimeout => {
                let _ = kill(&mut child, &mut notes);
                let _ = reap_readers(stdout, stderr, &mut notes);
                return Err(timed_out(args, timeout));
            }
            Step::Wait => std::thread::sleep(POLL),
        }
    };
    let (out, err) = reap_readers(stdout, stderr, &mut notes);
    Ok(Capture {
        status,
        stdout: out.bytes,
        stderr: err.bytes,
        truncated: out.full,
        unconfirmed: (!notes.is_empty()).then(|| notes.join("; ")),
    })
}

/// Replace `scheme://user:pass@` (or `scheme://token@`) with `scheme://***@`.
pub fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        // Authority ends at the first '/', whitespace or quote.
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str("***");
                rest = &tail[at..];
            }
            None => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::net::UnixStream;

    #[test]
    fn next_step_table() {
        let now = Instant::now();
        let later = now + Duration::from_secs(1);
        // exited wins over everything
        assert_eq!(next_step(true, true, later, now), Step::Finished);
        assert_eq!(next_step(true, false, later, now), Step::Finished);
        // full before the deadline kills for the cap; full past it too (cap is reported)
        assert_eq!(next_step(false, true, now, later), Step::KillFull);
        assert_eq!(next_step(false, true, later, now), Step::KillFull);
        // past or at the deadline: timeout
        assert_eq!(next_step(false, false, later, now), Step::KillTimeout);
        assert_eq!(next_step(false, false, now, now), Step::KillTimeout);
        // otherwise wait
        assert_eq!(next_step(false, false, now, later), Step::Wait);
    }

    #[test]
    fn windows_env_has_gcm_never() {
        assert!(git_env(Platform::Windows).contains(&("GCM_INTERACTIVE", "never")));
        assert!(!git_env(Platform::Mac)
            .iter()
            .any(|(k, _)| *k == "GCM_INTERACTIVE"));
    }

    #[test]
    fn mac_env_unchanged() {
        assert_eq!(
            git_env(Platform::Mac),
            &[
                ("LC_ALL", "C"),
                ("GIT_OPTIONAL_LOCKS", "0"),
                ("GIT_TERMINAL_PROMPT", "0"),
                ("GIT_PAGER", "cat")
            ]
        );
    }

    #[test]
    fn git_sets_the_platform_env() {
        let c = git(Path::new("."), &["status"]);
        for (k, v) in git_env(Platform::CURRENT) {
            assert!(c
                .get_envs()
                .any(|(a, b)| a == *k && b == Some(std::ffi::OsStr::new(v))));
        }
    }

    #[test]
    fn isolate_uses_null_device() {
        let c = git(Path::new("."), &["status"]);
        let v = c
            .get_envs()
            .find(|(k, _)| *k == "GIT_CONFIG_GLOBAL")
            .and_then(|(_, v)| v)
            .unwrap();
        assert_eq!(v, std::ffi::OsStr::new(program::null_device()));
    }

    /// Final review S17: a reader whose pipe stays open (a daemonised helper holds it) is
    /// stopped and joined once the grace ends, instead of being left blocked forever.
    #[cfg(unix)]
    #[test]
    fn a_held_pipe_does_not_leak_its_reader() {
        let (held, read) = UnixStream::pair().unwrap();
        (&held).write_all(b"partial").unwrap();
        let drain = Drain::start(Some(read), usize::MAX, false);
        let start = Instant::now();
        let got = drain.finish(Instant::now() + Duration::from_millis(100));
        assert_eq!(got.bytes, b"partial");
        assert!(
            start.elapsed() < Duration::from_millis(600),
            "finish took {:?}",
            start.elapsed()
        );
        drop(held);
    }

    /// Windows: a reader whose pipe never closes is detached and counted, not joined forever.
    #[cfg(windows)]
    #[test]
    fn a_stuck_reader_is_detached_and_counted() {
        struct Stuck(mpsc::Receiver<()>);
        impl Read for Stuck {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                let _ = self.0.recv(); // blocks until the sender is dropped
                Ok(0)
            }
        }
        let (tx, rx) = mpsc::channel();
        let before = detached_readers();
        let drain = Drain::start(Some(Stuck(rx)), usize::MAX, false);
        assert!(!drain.wait(Instant::now() + Duration::from_millis(50)));
        let (got, detached) = drain.take();
        assert!(got.bytes.is_empty());
        // The count is process-wide and tests run in parallel: only this call's own delta.
        assert!(detached, "take reports its own detach");
        assert!(detached_readers() > before);
        drop(tx);
    }
}
