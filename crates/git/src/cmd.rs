//! Git command runner (env, redaction). Owned by Track C.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use twenty2nd_client::workspace::WorkspaceError;

/// Bound for quick, local git calls (status, list, refs, config). A git that hangs (a hook, a
/// credential helper, a stuck filesystem) is killed after this.
pub const QUICK_TIMEOUT: Duration = Duration::from_secs(30);
/// Bound for `worktree add` / `worktree remove`, which write or delete a whole checkout.
pub const SLOW_TIMEOUT: Duration = Duration::from_secs(120);

const POLL: Duration = Duration::from_millis(20);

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
    c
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
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            // SAFETY: plain syscall; a negative pid addresses git's own process group.
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
            let _ = child.kill();
            let _ = child.wait();
            // The readers end once every holder of the pipes is gone; not waited for, so a
            // stray grandchild in another group cannot hold us here.
            return Err(WorkspaceError::TimedOut {
                command: redact(&describe(args)),
                after_secs: timeout.as_secs_f64().ceil() as u64,
            });
        }
        std::thread::sleep(POLL);
    };
    // A finished git may leave a grandchild holding its pipes: stop that group too.
    // SAFETY: as above; the group is empty (ESRCH) in the normal case.
    unsafe { libc::kill(-pgid, libc::SIGKILL) };
    let out = stdout.join().unwrap_or_default();
    let err = stderr.join().unwrap_or_default();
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
