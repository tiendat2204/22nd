//! Live check: a fake `claude` script in a real PTY session is detected as running, then
//! waiting with attention after it rings the bell.
// Unix only: the fake `claude` is a shell script, killed by process group.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_agent::detector::AgentTracker;
use twenty2nd_agent::StatusProbe;
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus};
use twenty2nd_term::{CommandSpec, Session, Size};

#[test]
fn fake_claude_running_then_waiting() {
    let dir = tempfile::Builder::new()
        .prefix("t22-live-")
        .tempdir_in("/tmp")
        .unwrap();
    let script = dir.path().join("claude");
    std::fs::write(
        &script,
        "#!/bin/sh\ni=0\nwhile [ $i -lt 20 ]; do printf .; sleep 0.1; i=$((i+1)); done\nprintf '\\a'\nsleep 30\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let session = Session::spawn(
        CommandSpec {
            program: script.to_string_lossy().into_owned(),
            args: vec![],
            cwd: Some(dir.path().to_path_buf()),
            env: vec![],
            env_remove: vec![],
        },
        Size { cols: 80, rows: 24 },
    )
    .unwrap();

    // Kills the child's process group on every exit path, including a failed assert.
    let kill_guard = KillGroup(session.pid());
    let tracker: Arc<Mutex<AgentTracker>> = Arc::new(Mutex::new(AgentTracker::new()));
    {
        let t = tracker.clone();
        session.set_wakeup(Box::new(move || {
            t.lock().unwrap().on_output(Instant::now());
        }));
        let t = tracker.clone();
        session.set_event_hook(Box::new(move |e| {
            t.lock().unwrap().on_event(&e, Instant::now());
        }));
    }
    let poll = || -> AgentStatus {
        tracker
            .lock()
            .unwrap()
            .poll(session.foreground_pgid(), Instant::now())
    };

    let start = Instant::now();
    let mut running = false;
    while start.elapsed() < Duration::from_secs(1) {
        let s = poll();
        if s.agent == Some(AgentKind::Claude) && s.state == AgentState::Running {
            running = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(running, "expected Claude running within 1s");

    let start = Instant::now();
    let mut waiting = false;
    let mut last = AgentStatus::default();
    while start.elapsed() < Duration::from_secs(5) {
        last = poll();
        if last.state == AgentState::Waiting && last.attention {
            waiting = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    drop(kill_guard);
    drop(session);
    assert!(
        waiting,
        "expected waiting+attention within 5s, last {last:?}"
    );
}

struct KillGroup(Option<i32>);

impl Drop for KillGroup {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            // SAFETY: signalling the process group of the child this test spawned.
            unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
    }
}
