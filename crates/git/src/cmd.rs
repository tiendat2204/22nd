//! Git command runner (env, redaction). Owned by Track C.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_client::workspace::WorkspaceError;

/// Bound for quick, local git calls (status, list, refs, config). A git that hangs (a hook, a
/// credential helper, a stuck filesystem) is killed after this.
pub const QUICK_TIMEOUT: Duration = Duration::from_secs(30);
/// Bound for `worktree add` / `worktree remove`, which write or delete a whole checkout.
pub const SLOW_TIMEOUT: Duration = Duration::from_secs(120);

const POLL: Duration = Duration::from_millis(20);

/// After git exits: how long its output pipes may stay open (held by a grandchild) before the
/// output read so far is used.
const READER_GRACE: Duration = Duration::from_secs(2);

/// Reads a pipe to EOF on its own thread into a shared buffer.
struct Drain {
    buf: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
}

impl Drain {
    fn start(pipe: Option<impl Read + Send + 'static>) -> Drain {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, done) = mpsc::channel();
        let shared = Arc::clone(&buf);
        std::thread::spawn(move || {
            if let Some(mut p) = pipe {
                let mut chunk = [0u8; 8192];
                loop {
                    match p.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => shared
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .extend_from_slice(&chunk[..n]),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            }
            let _ = tx.send(());
        });
        Drain { buf, done }
    }

    /// The bytes read once the pipe closed, or by `until` (whatever arrived by then).
    fn finish(self, until: Instant) -> Vec<u8> {
        let _ = self
            .done
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        std::mem::take(&mut *self.buf.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The single builder for every git call: no optional locks (agents run git in
/// the same worktrees), no credential prompts, no pager, stable English output.
pub fn git(cwd: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.current_dir(cwd)
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .stdin(Stdio::null());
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
    c.env("GIT_CONFIG_GLOBAL", "/dev/null")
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
    let mut child = git(cwd, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let pgid = child.id() as i32;
    let stdout = Drain::start(child.stdout.take());
    let stderr = Drain::start(child.stderr.take());
    // Signal git's group only while git is unreaped: until then its pid (= the pgid) cannot
    // name another process. Once reaped, the group is never signalled again.
    let kill_unreaped = |child: &mut std::process::Child| {
        // SAFETY: plain syscall; a negative pid addresses git's own process group, reserved
        // while its leader is not reaped.
        unsafe { libc::kill(-pgid, libc::SIGKILL) };
        let _ = child.kill();
        let _ = child.wait();
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                kill_unreaped(&mut child);
                return Err(e.into());
            }
        }
        if Instant::now() >= deadline {
            kill_unreaped(&mut child);
            return Err(WorkspaceError::TimedOut {
                command: redact(&describe(args)),
                after_secs: timeout.as_secs_f64().ceil() as u64,
            });
        }
        std::thread::sleep(POLL);
    };
    // git has exited; a grandchild may still hold the pipes. Wait a bounded time for EOF,
    // then take what was read (all git itself wrote) and leave the reader threads behind.
    let until = Instant::now() + READER_GRACE;
    let out = stdout.finish(until);
    let err = stderr.finish(until);
    if status.success() {
        Ok(String::from_utf8_lossy(&out).into_owned())
    } else {
        Err(WorkspaceError::Git {
            command: redact(&describe(args)),
            stderr: redact(&String::from_utf8_lossy(&err)),
        })
    }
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
