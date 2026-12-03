mod common;
use common::*;
use std::time::{Duration, Instant};
use twenty2nd_client::workspace::WorkspaceError;
use twenty2nd_git::cmd;

/// Final review: a git that hangs (a credential helper, a hook, a locked NFS mount) must not
/// stall the app: it is killed after the timeout and the call fails with `TimedOut`.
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
