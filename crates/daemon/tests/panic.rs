//! Final review: a panic in the ticker (probe or registry code) must not end the daemon: its
//! exit closes every PTY master and hangs up every agent.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use twenty2nd_agent::{ProbeFactory, StatusProbe};
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::Backend;
use twenty2nd_daemon::server::{run, ServerConfig};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{AgentStatus, SpawnSpec};
use twenty2nd_term::{CommandSpec, Size, TermEvent};

/// Panics in `poll` while the flag is set (the ticker polls every session each tick).
struct PanickyProbe(Arc<AtomicBool>);

impl StatusProbe for PanickyProbe {
    fn on_output(&mut self, _now: Instant) {}
    fn on_input(&mut self, _now: Instant) {}
    fn on_event(&mut self, _event: &TermEvent, _now: Instant) {}
    fn poll(&mut self, _fg: Option<i32>, _now: Instant) -> AgentStatus {
        if self.0.load(Ordering::SeqCst) {
            panic!("probe bug (test)");
        }
        AgentStatus::default()
    }
}

#[test]
fn ticker_panic_is_logged_and_the_daemon_keeps_serving() {
    let home = tempfile::Builder::new()
        .prefix("22nd-p-")
        .tempdir_in("/tmp")
        .unwrap();
    let paths = Paths {
        root: home.path().to_owned(),
    };
    let armed = Arc::new(AtomicBool::new(false));
    let factory: ProbeFactory = {
        let armed = Arc::clone(&armed);
        Arc::new(move || Box::new(PanickyProbe(Arc::clone(&armed))) as Box<dyn StatusProbe>)
    };
    let config = ServerConfig {
        paths: paths.clone(),
        idle_exit: Duration::from_millis(300),
        build: "test".into(),
        probe_factory: factory,
    };
    let server = std::thread::spawn(move || run(config));
    let start = Instant::now();
    let client = loop {
        if let Ok(c) = DaemonClient::connect(&paths) {
            break c;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "daemon never listened"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let spec = SpawnSpec {
        command: CommandSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "sleep 30".into()],
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: format!("/t/{:?}", SystemTime::now()),
    };
    let id = client.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();

    armed.store(true, Ordering::SeqCst);
    // Several ticks, each of which panics.
    std::thread::sleep(Duration::from_millis(1000));
    assert!(
        !server.is_finished(),
        "a panicking tick ended the daemon (and with it every session)"
    );
    armed.store(false, Ordering::SeqCst);

    // Still serving: the session is there and can be killed.
    assert!(client.sessions().unwrap().iter().any(|s| s.id == id));
    client.kill(id).unwrap();
    drop(client);
    let start = Instant::now();
    while !server.is_finished() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "daemon never went idle"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    server.join().unwrap().unwrap();
}
