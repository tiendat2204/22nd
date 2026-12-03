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

/// Fix round 2: after git exits and is reaped its pgid may be reused, so the group is never
/// signalled then. A grandchild left holding the output pipe only delays the call by a bounded
/// grace period; the output git wrote is still returned.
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
