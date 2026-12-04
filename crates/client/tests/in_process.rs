use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(unix)]
use twenty2nd_client::ConnectionState;
use twenty2nd_client::{
    Backend, BranchSource, InProcessBackend, MemoryWorkspace, Repo, RepoKind, Workspace,
    WorkspaceError, Worktree,
};
#[cfg(unix)]
use twenty2nd_proto::AgentStatus;
use twenty2nd_proto::SpawnSpec;
use twenty2nd_term::{CommandSpec, Screen, Size};
#[cfg(unix)]
use twenty2nd_term::{Exit, ShellState};

#[cfg(unix)]
const TIMEOUT: Duration = Duration::from_secs(3);
const SIZE: Size = Size { cols: 80, rows: 24 };

#[cfg(unix)]
fn sh(script: &str, tag: &str) -> SpawnSpec {
    SpawnSpec {
        command: CommandSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: tag.into(),
    }
}

fn row_text(scr: &Screen, row: usize) -> String {
    let cols = scr.size.cols as usize;
    scr.cells[row * cols..(row + 1) * cols]
        .iter()
        .map(|c| c.ch)
        .collect()
}

#[cfg(unix)]
fn wait_until(what: &str, mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(start.elapsed() < TIMEOUT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The in-process backend reports the shell integration state of a session; a plain `/bin/sh`
/// sends no OSC 133/7 marks, so it is the default state. An unknown session has none.
#[cfg(unix)]
#[test]
fn in_process_reports_shell_state() {
    let b = InProcessBackend::new();
    let id = b.spawn(sh("sleep 30", "/w"), SIZE).unwrap();
    assert_eq!(b.shell_state(id), Some(ShellState::default()));
    assert_eq!(b.shell_state(id + 1), None);
    b.kill(id).unwrap();
    assert_eq!(b.shell_state(id), None, "a killed session is forgotten");
}

#[cfg(unix)]
#[test]
fn in_process_spawn_echo() {
    let b = InProcessBackend::new();
    assert_eq!(b.connection(), ConnectionState::Connected);
    let id = b.spawn(sh("printf hello", "/w"), SIZE).unwrap();
    b.attach(id).unwrap();
    b.attach(id).unwrap(); // idempotent
    wait_until("hello", || {
        b.screen(id)
            .is_some_and(|s| row_text(&s, 0).starts_with("hello"))
    });
    b.detach(id);
}

#[cfg(unix)]
#[test]
fn in_process_info_reports_exit_and_tag() {
    let b = InProcessBackend::new();
    let id = b.spawn(sh("exit 4", "/w"), SIZE).unwrap();
    wait_until("exit", || b.info(id).is_some_and(|i| i.exit.is_some()));
    let info = b.info(id).unwrap();
    assert_eq!(info.exit, Some(Exit { code: Some(4) }));
    assert_eq!(info.tag, "/w");
    assert_eq!(info.id, id);
    assert_eq!(info.status, AgentStatus::default());
    assert_eq!(b.sessions().unwrap(), vec![info]);
}

#[cfg(unix)]
#[test]
fn in_process_kill_removes() {
    let b = InProcessBackend::new();
    let a = b.spawn(sh("sleep 30", "/w"), SIZE).unwrap();
    let c = b.spawn(sh("sleep 30", "/w"), SIZE).unwrap();
    assert!(c > a && a >= 1, "ids start at 1 and increase");
    b.kill(a).unwrap();
    b.kill(c).unwrap();
    assert_eq!(b.info(a), None);
    assert_eq!(b.screen(a), None);
    assert!(b.sessions().unwrap().is_empty());
    assert!(b.write(a, b"x").is_err());
}

#[cfg(unix)]
#[test]
fn in_process_wakeup_fires() {
    let b = InProcessBackend::new();
    let count = Arc::new(AtomicUsize::new(0));
    {
        let count = Arc::clone(&count);
        b.set_wakeup(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
    }
    let id = b
        .spawn(sh("read x; echo got $x; sleep 5", "/w"), SIZE)
        .unwrap();
    b.write(id, b"hi\r").unwrap();
    wait_until("wakeup", || count.load(Ordering::SeqCst) > 0);
    b.kill(id).unwrap();
}

fn repo(root: &str) -> Repo {
    Repo {
        name: Path::new(root)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into(),
        root: root.into(),
        kind: RepoKind::Git,
    }
}

fn main_wt(path: &str) -> Worktree {
    Worktree {
        path: path.into(),
        branch: Some("main".into()),
        head: "abc1234".into(),
        is_main: true,
        locked: false,
        prunable: false,
    }
}

#[test]
fn memory_workspace_create_delete() {
    let ws = MemoryWorkspace::new(vec![(repo("/w/app"), vec![main_wt("/w/app")])]);
    let root = PathBuf::from("/w/app");
    assert_eq!(ws.repos(), vec![repo("/w/app")]);

    let wt = ws
        .create_worktree(
            &root,
            &BranchSource::New {
                name: "x".into(),
                base: None,
            },
        )
        .unwrap();
    assert_eq!(wt.branch.as_deref(), Some("x"));
    assert!(!wt.is_main);
    assert_eq!(wt.path, PathBuf::from("/w/app-x"));
    assert_eq!(ws.worktrees(&root).unwrap().len(), 2);
    assert!(ws.branches(&root).unwrap().contains(&"x".to_owned()));

    let preview = ws.delete_preview(&wt.path).unwrap();
    assert_eq!(preview.path, wt.path);
    assert_eq!(preview.branch.as_deref(), Some("x"));

    ws.delete_worktree(&root, &wt.path, &preview.expect())
        .unwrap();
    assert_eq!(ws.worktrees(&root).unwrap().len(), 1);

    assert_eq!(
        ws.delete_worktree(&root, &root, &preview.expect()),
        Err(WorkspaceError::MainWorktree(root.clone()))
    );
    assert!(matches!(
        ws.worktrees(Path::new("/nope")),
        Err(WorkspaceError::NotFound(_))
    ));
}

#[test]
fn memory_workspace_demo_shape() {
    let ws = MemoryWorkspace::demo();
    let repos = ws.repos();
    assert_eq!(repos.len(), 2);
    let worktrees: Vec<Worktree> = repos
        .iter()
        .flat_map(|r| ws.worktrees(&r.root).unwrap())
        .collect();
    assert_eq!(worktrees.len(), 3);
    let dirty = worktrees
        .iter()
        .filter(|w| ws.status(&w.path).unwrap().dirty_files > 0)
        .count();
    assert_eq!(dirty, 1);
}

/// Reports a running Claude for 300 ms after creation, then waiting, with no output involved.
#[cfg(unix)]
struct TimedProbe {
    start: Instant,
}

#[cfg(unix)]
impl twenty2nd_agent::StatusProbe for TimedProbe {
    fn on_output(&mut self, _now: Instant) {}
    fn on_input(&mut self, _now: Instant) {}
    fn on_event(&mut self, _event: &twenty2nd_term::TermEvent, _now: Instant) {}
    fn poll(&mut self, _fg: Option<i32>, now: Instant) -> AgentStatus {
        let state = if now - self.start < Duration::from_millis(300) {
            twenty2nd_proto::AgentState::Running
        } else {
            twenty2nd_proto::AgentState::Waiting
        };
        AgentStatus {
            agent: Some(twenty2nd_proto::AgentKind::Claude),
            state,
            attention: false,
        }
    }
}

#[cfg(unix)]
#[test]
fn status_change_without_output_wakes() {
    let b = InProcessBackend::with_probe(Arc::new(|| {
        Box::new(TimedProbe {
            start: Instant::now(),
        })
    }));
    let count = Arc::new(AtomicUsize::new(0));
    // A silent child: no output, so only a status poll can wake the UI.
    let id = b.spawn(sh("sleep 5", "/w"), SIZE).unwrap();
    {
        let count = Arc::clone(&count);
        b.set_wakeup(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
    }
    wait_until("status wakeup", || count.load(Ordering::SeqCst) > 0);
    assert_eq!(
        b.info(id).unwrap().status.state,
        twenty2nd_proto::AgentState::Waiting
    );
    // Unchanged status does not keep waking the UI.
    let settled = count.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(count.load(Ordering::SeqCst), settled);
    b.kill(id).unwrap();
}

/// Windows: a PowerShell session spawns through ConPTY, prints, and `kill` ends it through its
/// Job Object (run on a Windows host: V1/Z2).
#[cfg(windows)]
#[test]
fn in_process_spawns_powershell_and_kills() {
    let b = InProcessBackend::new();
    let id = b
        .spawn(
            SpawnSpec {
                command: CommandSpec {
                    program: "powershell.exe".into(),
                    args: vec![
                        "-NoLogo".into(),
                        "-NoProfile".into(),
                        "-Command".into(),
                        "Write-Output hello; Start-Sleep -Seconds 30".into(),
                    ],
                    cwd: None,
                    env: Vec::new(),
                    env_remove: Vec::new(),
                },
                tag: "C:\\w".into(),
            },
            SIZE,
        )
        .unwrap();
    let start = Instant::now();
    while !b
        .screen(id)
        .is_some_and(|s| (0..s.size.rows as usize).any(|r| row_text(&s, r).contains("hello")))
    {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "powershell never printed"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(b.shell_state(id).is_some());
    assert!(b.info(id).unwrap().exit.is_none());
    b.kill(id).unwrap();
    assert_eq!(b.info(id), None);
    assert!(b.sessions().unwrap().is_empty());
    assert!(b.kill(id).is_err(), "a killed session is forgotten");
}
