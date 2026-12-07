//! Agent detection: which coding agent runs in a session's foreground and whether it is
//! working or waiting for the user. Inferred from PTY output, terminal events and process
//! info only; never from agent config or credentials.

pub mod detector;
pub mod hook;
pub mod ports;
pub mod probe;
pub mod proc_start;
pub mod resume;

use std::sync::Arc;
use std::time::Instant;

use twenty2nd_proto::AgentStatus;
use twenty2nd_term::TermEvent;

/// Per-session status tracker, fed by the session owner (in-process backend or daemon).
///
/// `on_*` are called from session threads (the event hook runs under the `Term` lock), so
/// implementations must be cheap and must not block.
pub trait StatusProbe: Send {
    fn on_output(&mut self, now: Instant);
    fn on_input(&mut self, now: Instant);
    fn on_event(&mut self, event: &TermEvent, now: Instant);
    fn poll(&mut self, foreground_pgid: Option<i32>, now: Instant) -> AgentStatus;
}

/// Makes one probe per session.
pub type ProbeFactory = Arc<dyn Fn() -> Box<dyn StatusProbe> + Send + Sync>;

/// Probe that never detects an agent.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullProbe;

impl StatusProbe for NullProbe {
    fn on_output(&mut self, _now: Instant) {}
    fn on_input(&mut self, _now: Instant) {}
    fn on_event(&mut self, _event: &TermEvent, _now: Instant) {}
    fn poll(&mut self, _foreground_pgid: Option<i32>, _now: Instant) -> AgentStatus {
        AgentStatus::default()
    }
}

/// Factory of [`NullProbe`]s.
pub fn null_probe_factory() -> ProbeFactory {
    Arc::new(|| Box::new(NullProbe))
}
