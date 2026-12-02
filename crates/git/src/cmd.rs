//! Git command runner (env, redaction). Owned by Track C.

use std::path::Path;
use std::process::{Command, Stdio};

use twenty2nd_client::workspace::WorkspaceError;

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

/// Run git and return stdout; non-zero exit becomes `WorkspaceError::Git`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    let out = git(cwd, args).output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(WorkspaceError::Git {
            command: redact(&describe(args)),
            stderr: redact(&String::from_utf8_lossy(&out.stderr)),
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
