//! Git command runner (env, redaction). Owned by Track C.

use std::io::Read;
use std::os::fd::AsRawFd;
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
const READER_WAKE_MS: i32 = 50;

/// Kept of stderr (the rest is read and dropped, so git never blocks on it).
const MAX_STDERR: usize = 64 * 1024;

/// Reads a pipe to EOF on its own thread into a shared buffer, keeping at most `keep` bytes.
/// The thread polls, so [`finish`](Drain::finish) can stop it and join it in bounded time
/// even while a grandchild holds the pipe open.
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
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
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
}

/// Run git in its own process group with a bound, reading at most `max_stdout` bytes of
/// output. On timeout, or once the output passes the cap, the whole group is killed while
/// git is still unreaped (its pid, the pgid, cannot name another process then); once git has
/// exited on its own its group is never signalled. A grandchild holding the pipes delays the
/// result by at most `READER_GRACE`, and the reader threads are always joined.
pub fn run_capture(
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
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                let _ = kill_unreaped(&mut child);
                let now = Instant::now();
                let _ = (stdout.finish(now), stderr.finish(now));
                return Err(e.into());
            }
        }
        if stdout.full() {
            break kill_unreaped(&mut child)?;
        }
        if Instant::now() >= deadline {
            let _ = kill_unreaped(&mut child);
            let now = Instant::now();
            let _ = (stdout.finish(now), stderr.finish(now));
            return Err(WorkspaceError::TimedOut {
                command: redact(&describe(args)),
                after_secs: timeout.as_secs_f64().ceil() as u64,
            });
        }
        std::thread::sleep(POLL);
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
    use std::io::Write;
    use std::os::unix::net::UnixStream;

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
}
