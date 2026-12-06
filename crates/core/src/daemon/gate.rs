//! When the daemon cannot be used at startup: the state behind the full-width error band, with
//! Retry and (only when no daemon runs at all) "Run without daemon". Never a silent fallback
//! (owner decision after the M1-M3 review). The frontends draw the band.
//!
//! The gate needs a daemon (Unix only): Windows starts in-process until W2.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use twenty2nd_client::Workspace;
use twenty2nd_proto::paths::Paths;

use crate::daemon::wiring::{self, DaemonFailure, FailureKind, Wiring};
use crate::waker::Waker;

/// Label of the opt-in button; says what it costs.
pub const RUN_WITHOUT_DAEMON: &str = "Run without daemon (terminals close when the app quits)";

/// How a retry reaches the daemon ([`wiring::connect`] in production; frontends' tests pass
/// their own through [`DaemonGate::with_connect`]).
pub type ConnectFn =
    Arc<dyn Fn(&Paths, Arc<dyn Workspace>) -> Result<Wiring, DaemonFailure> + Send + Sync>;

/// What the owner can do from the band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateAction {
    Retry,
    RunWithoutDaemon,
}

pub struct DaemonGate {
    paths: Paths,
    ws: Arc<dyn Workspace>,
    failure: DaemonFailure,
    retrying: Option<Receiver<Result<Wiring, DaemonFailure>>>,
    connect: ConnectFn,
}

impl DaemonGate {
    pub fn new(paths: Paths, ws: Arc<dyn Workspace>, failure: DaemonFailure) -> DaemonGate {
        DaemonGate::with_connect(paths, ws, failure, Arc::new(wiring::connect))
    }

    /// [`new`](Self::new) with the retry's connect function injected (frontend tests).
    pub fn with_connect(
        paths: Paths,
        ws: Arc<dyn Workspace>,
        failure: DaemonFailure,
        connect: ConnectFn,
    ) -> DaemonGate {
        DaemonGate {
            paths,
            ws,
            failure,
            retrying: None,
            connect,
        }
    }

    /// Running terminals in the app is offered only when no daemon runs: next to a daemon
    /// that refused us it would split the sessions between two owners.
    pub fn offers_in_process(&self) -> bool {
        self.failure.kind == FailureKind::Unreachable
    }

    /// A retry is under way.
    pub fn busy(&self) -> bool {
        self.retrying.is_some()
    }

    /// Run `action`. `RunWithoutDaemon` wires the in-process backend at once (when offered);
    /// `Retry` connects off the UI thread, and [`poll`](Self::poll) hands over the result.
    pub fn act(&mut self, action: GateAction, waker: Option<&Waker>) -> Option<Wiring> {
        match action {
            GateAction::RunWithoutDaemon if self.offers_in_process() && !self.busy() => {
                Some(wiring::in_process(Arc::clone(&self.ws)))
            }
            GateAction::RunWithoutDaemon => None,
            GateAction::Retry => {
                if self.busy() {
                    return None;
                }
                let (tx, rx) = mpsc::channel();
                let (paths, ws, connect) = (
                    self.paths.clone(),
                    Arc::clone(&self.ws),
                    Arc::clone(&self.connect),
                );
                let waker = waker.cloned();
                std::thread::Builder::new()
                    .name("22nd-daemon-retry".into())
                    .spawn(move || {
                        let _ = tx.send(connect(&paths, ws));
                        if let Some(waker) = waker {
                            waker.wake();
                        }
                    })
                    .ok()?;
                self.retrying = Some(rx);
                None
            }
        }
    }

    /// The wiring once a retry reached the daemon; a failed retry updates the error shown
    /// (and whether running without the daemon is offered).
    pub fn poll(&mut self) -> Option<Wiring> {
        let rx = self.retrying.as_ref()?;
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(DaemonFailure {
                kind: self.failure.kind,
                message: "the retry stopped unexpectedly".to_owned(),
            }),
        };
        self.retrying = None;
        match result {
            Ok(w) => Some(w),
            Err(f) => {
                self.failure = f;
                None
            }
        }
    }

    /// The error shown under the explanation.
    pub fn failure_message(&self) -> &str {
        &self.failure.message
    }

    pub fn failure_kind(&self) -> FailureKind {
        self.failure.kind
    }

    /// Headline and explanation for the band.
    pub fn copy(&self) -> (&'static str, &'static str) {
        match self.failure.kind {
            FailureKind::Unreachable => (
                "22nd could not reach its daemon.",
                "Terminals run in the daemon so they keep running when the app quits. Retry, or run without it for now.",
            ),
            FailureKind::Refused => (
                "A 22nd daemon is running but refused this app.",
                "It is another version that could not be upgraded in place, so no terminal was started next to it. Retry the upgrade, or quit the other 22nd first.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use twenty2nd_client::MemoryWorkspace;

    fn gate(kind: FailureKind, connect: ConnectFn) -> DaemonGate {
        DaemonGate::with_connect(
            Paths {
                root: "/tmp/22nd-gate-test".into(),
            },
            Arc::new(MemoryWorkspace::new(Vec::new())),
            DaemonFailure {
                kind,
                message: "boom".into(),
            },
            connect,
        )
    }

    fn failing(kind: FailureKind) -> ConnectFn {
        Arc::new(move |_, _| {
            Err(DaemonFailure {
                kind,
                message: "still down".into(),
            })
        })
    }

    fn wait(g: &mut DaemonGate) -> Option<Wiring> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while g.busy() && Instant::now() < deadline {
            if let Some(w) = g.poll() {
                return Some(w);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!g.busy(), "retry never finished");
        None
    }

    #[test]
    fn running_without_daemon_is_an_explicit_opt_in() {
        let mut g = gate(FailureKind::Unreachable, failing(FailureKind::Unreachable));
        assert!(g.offers_in_process());
        let w = g
            .act(GateAction::RunWithoutDaemon, None)
            .expect("in-process wiring");
        assert!(w.in_process);
        assert_eq!(w.banner.as_deref(), Some(wiring::IN_PROCESS_BANNER));
    }

    #[test]
    fn a_refusing_daemon_is_never_run_next_to() {
        let mut g = gate(FailureKind::Refused, failing(FailureKind::Refused));
        assert!(!g.offers_in_process());
        assert!(g.act(GateAction::RunWithoutDaemon, None).is_none());
    }

    #[test]
    fn failed_retry_updates_the_error_and_the_offer() {
        // Unreachable at first; a retry finds a daemon that refuses us.
        let mut g = gate(FailureKind::Unreachable, failing(FailureKind::Refused));
        assert!(g.act(GateAction::Retry, None).is_none());
        assert!(g.busy());
        assert!(wait(&mut g).is_none());
        assert_eq!(g.failure.message, "still down");
        assert!(
            !g.offers_in_process(),
            "offer withdrawn once a daemon answers"
        );
    }

    #[test]
    fn successful_retry_hands_over_the_daemon_wiring() {
        let connect: ConnectFn = Arc::new(|_, ws| {
            let mut w = wiring::in_process(ws);
            // Stands in for a daemon wiring.
            w.in_process = false;
            w.banner = None;
            Ok(w)
        });
        let mut g = gate(FailureKind::Unreachable, connect);
        g.act(GateAction::Retry, None);
        let w = wait(&mut g).expect("connected");
        assert!(!w.in_process);
    }
}
