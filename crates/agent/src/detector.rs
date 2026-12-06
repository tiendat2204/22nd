//! Running/waiting detector. Owned by Track E.
//!
//! State is inferred only from PTY output timing, BEL, the OSC window title and the
//! foreground process. Nothing here reads agent config or credentials.

use std::time::{Duration, Instant};

use twenty2nd_proto::{AgentKind, AgentState, AgentStatus};
use twenty2nd_term::TermEvent;

use crate::probe::AgentProbe;
use crate::{ProbeFactory, StatusProbe};

/// No output for this long means the agent is waiting for the user.
pub const QUIET: Duration = Duration::from_secs(2);
/// Output this soon after an input is the terminal echoing the user's typing.
pub const ECHO_WINDOW: Duration = Duration::from_millis(300);

#[derive(Debug, Default)]
pub struct Detector {
    agent: Option<AgentKind>,
    last_output: Option<Instant>,
    last_input: Option<Instant>,
    attention: bool,
    spinner_title: bool,
}

impl Detector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Detection runs on the poll tick, after the agent may already have rung the bell or set
    /// its spinner title, so None -> Some keeps what was seen. Any other change (agent exited,
    /// or a different agent took over) starts clean.
    pub fn set_agent(&mut self, kind: Option<AgentKind>, _now: Instant) {
        if kind != self.agent {
            if self.agent.is_some() {
                self.last_output = None;
                self.attention = false;
                self.spinner_title = false;
            }
            self.agent = kind;
        }
    }

    pub fn output(&mut self, now: Instant) {
        if let Some(i) = self.last_input {
            if now.saturating_duration_since(i) <= ECHO_WINDOW {
                return;
            }
        }
        self.last_output = Some(now);
    }

    pub fn input(&mut self, now: Instant) {
        self.last_input = Some(now);
        self.attention = false;
    }

    pub fn event(&mut self, e: &TermEvent, _now: Instant) {
        match e {
            TermEvent::Bell => self.attention = true,
            TermEvent::Title(t) => {
                self.spinner_title = t
                    .chars()
                    .next()
                    .is_some_and(|c| ('\u{2800}'..='\u{28FF}').contains(&c));
            }
            TermEvent::ResetTitle => self.spinner_title = false,
        }
    }

    pub fn status(&self, now: Instant) -> AgentStatus {
        if self.agent.is_none() {
            return AgentStatus::default();
        }
        let recent = self
            .last_output
            .is_some_and(|o| now.saturating_duration_since(o) < QUIET);
        let state = if self.spinner_title || recent {
            AgentState::Running
        } else {
            AgentState::Waiting
        };
        AgentStatus {
            agent: self.agent,
            state,
            attention: self.attention,
        }
    }
}

/// Process probe plus detector: the [`StatusProbe`] sessions use.
#[derive(Debug, Default)]
pub struct AgentTracker {
    probe: AgentProbe,
    detector: Detector,
}

impl AgentTracker {
    pub fn new() -> Self {
        Self::default()
    }
}

impl StatusProbe for AgentTracker {
    fn on_output(&mut self, now: Instant) {
        self.detector.output(now);
    }
    fn on_input(&mut self, now: Instant) {
        self.detector.input(now);
    }
    fn on_event(&mut self, event: &TermEvent, now: Instant) {
        self.detector.event(event, now);
    }
    fn poll(&mut self, foreground_pgid: Option<i32>, now: Instant) -> AgentStatus {
        let kind = self.probe.probe(foreground_pgid);
        self.detector.set_agent(kind, now);
        self.detector.status(now)
    }
}

pub fn tracker_factory() -> ProbeFactory {
    std::sync::Arc::new(|| Box::new(AgentTracker::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Option<AgentKind> = Some(AgentKind::Claude);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn no_agent_is_noagent() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.output(t0);
        d.event(&TermEvent::Bell, t0);
        assert_eq!(d.status(t0), AgentStatus::default());
    }

    #[test]
    fn output_means_running() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.output(t0);
        let s = d.status(t0 + ms(500));
        assert_eq!((s.agent, s.state), (C, AgentState::Running));
    }

    #[test]
    fn quiet_means_waiting() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.output(t0);
        assert_eq!(d.status(t0 + ms(2100)).state, AgentState::Waiting);
    }

    #[test]
    fn echo_after_input_is_not_activity() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.input(t0);
        d.output(t0 + ms(50));
        assert_eq!(d.status(t0 + ms(100)).state, AgentState::Waiting);
        d.output(t0 + ms(400));
        assert_eq!(d.status(t0 + ms(500)).state, AgentState::Running);
    }

    #[test]
    fn bell_sets_attention_until_input() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.event(&TermEvent::Bell, t0);
        assert!(d.status(t0).attention);
        d.input(t0 + ms(10));
        assert!(!d.status(t0 + ms(20)).attention);
    }

    #[test]
    fn spinner_title_means_running() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.event(&TermEvent::Title("\u{280B} task".into()), t0);
        assert_eq!(d.status(t0 + ms(10_000)).state, AgentState::Running);
        d.event(&TermEvent::Title("\u{2733} task".into()), t0);
        assert_eq!(d.status(t0 + ms(10_000)).state, AgentState::Waiting);
        d.event(&TermEvent::Title("\u{2801}".into()), t0);
        d.event(&TermEvent::ResetTitle, t0);
        assert_eq!(d.status(t0 + ms(10_000)).state, AgentState::Waiting);
    }

    #[test]
    fn agent_change_resets() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.output(t0);
        d.event(&TermEvent::Bell, t0);
        d.set_agent(C, t0);
        assert!(d.status(t0).attention);
        d.set_agent(Some(AgentKind::Codex), t0);
        let s = d.status(t0 + ms(10));
        assert_eq!(s.state, AgentState::Waiting);
        assert!(!s.attention);
    }

    #[test]
    fn detection_keeps_bell_and_spinner_seen_before_it() {
        // The agent's first BEL / spinner title can land before the poll that classifies the
        // foreground process; None -> Some must not erase them.
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.event(&TermEvent::Bell, t0);
        d.event(&TermEvent::Title("\u{280B} task".into()), t0);
        d.set_agent(C, t0 + ms(250));
        let s = d.status(t0 + ms(10_000));
        assert_eq!((s.agent, s.state), (C, AgentState::Running));
        assert!(s.attention);
    }

    #[test]
    fn agent_exit_clears_state() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.event(&TermEvent::Bell, t0);
        d.event(&TermEvent::Title("\u{280B} task".into()), t0);
        d.set_agent(None, t0);
        d.set_agent(C, t0);
        let s = d.status(t0 + ms(10_000));
        assert_eq!(s.state, AgentState::Waiting);
        assert!(!s.attention);
    }

    #[test]
    fn new_agent_clears_stale_spinner_title() {
        let t0 = Instant::now();
        let mut d = Detector::new();
        d.set_agent(C, t0);
        d.event(&TermEvent::Title("\u{280B} x".into()), t0);
        d.set_agent(Some(AgentKind::Codex), t0);
        assert_eq!(d.status(t0 + ms(10_000)).state, AgentState::Waiting);
    }
}
