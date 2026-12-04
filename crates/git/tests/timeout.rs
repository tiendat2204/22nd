mod common;
use common::*;
use std::time::{Duration, Instant};
use twenty2nd_client::workspace::WorkspaceError;
use twenty2nd_git::cmd;

#[cfg(windows)]
/// A path as `sh` (Git for Windows' MSYS shell, or a Unix one) takes it inside single quotes.
fn sh_path(p: &std::path::Path) -> String {
    format!("'{}'", p.display().to_string().replace('\\', "/"))
}

/// Final review: a git that hangs (a credential helper, a hook, a locked NFS mount) must not
/// stall the app: it is killed after the timeout and the call fails with `TimedOut`.
#[cfg(unix)]
#[test]
fn hung_git_is_killed_after_the_timeout() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let marker = t.path().join("still-running");
    // A shell alias stands in for a git that never finishes; its child would write the marker
    // if it outlived the kill.
    let alias = format!("alias.hang=!sleep 3; touch {}", marker.display());
    let start = Instant::now();
    let r = cmd::run_with_timeout(&repo, &["-c", &alias, "hang"], Duration::from_millis(300));
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "waited {:?} for a hung git",
        start.elapsed()
    );
    match r {
        Err(WorkspaceError::TimedOut { command, .. }) => assert!(command.contains("hang")),
        other => panic!("expected TimedOut, got {other:?}"),
    }
    std::thread::sleep(Duration::from_millis(3500));
    assert!(!marker.exists(), "the hung git's children were not killed");
}

/// `n` commits in one `git fast-import` (2 000 `commit --allow-empty` spawns would be slow).
fn many_commits(repo: &std::path::Path, n: usize) {
    use std::io::Write;
    use std::process::Stdio;
    let mut stream = String::new();
    for i in 0..n {
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter t <t@t> {} +0000\ndata 6\nc{:04}\n\n",
            1_700_000_000 + i,
            i
        ));
    }
    let mut c = cmd::git(repo, &["fast-import", "--quiet", "--force"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(c.wait().unwrap().success());
}

/// The output cap stops a huge `git log`: the first bytes come back, flagged truncated.
#[test]
fn output_cap_truncates_and_kills() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    many_commits(&repo, 2000);
    let start = Instant::now();
    let c = cmd::run_capture(
        &repo,
        &["log", "--format=%H %s"],
        Duration::from_secs(30),
        1024,
    )
    .unwrap();
    assert!(c.truncated);
    assert_eq!(c.stdout.len(), 1024);
    assert!(start.elapsed() < Duration::from_secs(10));
}

/// Windows: a hung git (an `sh` alias running `ping`) is gone after `TimedOut`: the job ends
/// the tree. `started` proves the tree was running when the timeout hit.
#[cfg(windows)]
#[test]
fn hung_git_tree_is_killed_after_the_timeout() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let (started, survived) = (t.path().join("started"), t.path().join("survived"));
    let alias = format!(
        "alias.hang=!touch {}; ping.exe -n 6 127.0.0.1 >/dev/null; touch {}",
        sh_path(&started),
        sh_path(&survived)
    );
    let r = cmd::run_with_timeout(&repo, &["-c", &alias, "hang"], Duration::from_secs(3));
    assert!(matches!(r, Err(WorkspaceError::TimedOut { .. })), "{r:?}");
    assert!(
        started.exists(),
        "the alias never started: nothing was tested"
    );
    std::thread::sleep(Duration::from_secs(7));
    assert!(!survived.exists(), "the alias tree outlived the timeout");
}

/// Windows: after git exits, a grandchild holding the pipes delays the call by the reader
/// grace plus the job kill (documented), the output git wrote is returned, and the job
/// ends the grandchild.
#[cfg(windows)]
#[test]
fn finished_git_returns_after_the_grace_and_the_job_ends_a_held_pipe_grandchild() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let marker = t.path().join("grandchild-done");
    let alias = format!(
        "alias.bg=!(ping.exe -n 6 127.0.0.1 >/dev/null; touch {}) & echo hi",
        sh_path(&marker)
    );
    let start = Instant::now();
    let c = cmd::run_capture(
        &repo,
        &["-c", &alias, "bg"],
        Duration::from_secs(30),
        usize::MAX,
    )
    .unwrap();
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(1500), "no grace: {took:?}");
    assert!(took < Duration::from_secs(6), "unbounded: {took:?}");
    assert_eq!(String::from_utf8_lossy(&c.stdout).trim(), "hi");
    assert!(c.unconfirmed.is_some(), "held pipes should be reported");
    std::thread::sleep(Duration::from_secs(7));
    assert!(!marker.exists(), "the job did not end the grandchild");
}

#[test]
fn quick_git_is_unaffected_by_the_timeout() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let out = cmd::run_with_timeout(
        &repo,
        &["rev-parse", "--abbrev-ref", "HEAD"],
        Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(out.trim(), "main");
    // Non-zero exit is still a `Git` error, with stderr.
    match cmd::run(&repo, &["rev-parse", "--verify", "no-such-ref"]) {
        Err(WorkspaceError::Git { stderr, .. }) => assert!(!stderr.is_empty()),
        other => panic!("expected Git error, got {other:?}"),
    }
}

#[test]
fn timeouts_depend_on_the_command() {
    assert_eq!(cmd::timeout_for(&["status"]), cmd::QUICK_TIMEOUT);
    assert_eq!(cmd::timeout_for(&["worktree", "list"]), cmd::QUICK_TIMEOUT);
    assert_eq!(
        cmd::timeout_for(&["worktree", "add", "-b", "x"]),
        cmd::SLOW_TIMEOUT
    );
    assert_eq!(
        cmd::timeout_for(&["worktree", "remove", "--force"]),
        cmd::SLOW_TIMEOUT
    );
}

/// Fix round 2: after git exits and is reaped its pgid may be reused, so the group is never
/// signalled then. A grandchild left holding the output pipe only delays the call by a bounded
/// grace period; the output git wrote is still returned.
#[cfg(unix)]
#[test]
fn finished_git_never_signals_its_group_and_returns_despite_held_pipes() {
    let t = tmp();
    let repo = t.path().join("repo");
    init_repo(&repo);
    let marker = t.path().join("grandchild-done");
    let alias = format!(
        "alias.bg=!(sleep 1; touch {}; sleep 2) & echo hi",
        marker.display()
    );
    let start = Instant::now();
    let out = cmd::run_with_timeout(&repo, &["-c", &alias, "bg"], Duration::from_secs(30)).unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(2800),
        "held pipe stalled the call for {:?}",
        start.elapsed()
    );
    assert_eq!(out.trim(), "hi");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        marker.exists(),
        "a finished git's process group was signalled"
    );
}
