//! Per-pane agent status shown in the pane header and tab marks. Adds a "Done" state on top
//! of the daemon's `AgentStatus`: an agent that stopped running while nobody was looking.

use std::collections::HashMap;

use twenty2nd_proto::{AgentState, AgentStatus, SessionId};
use twenty2nd_ui::status_mark::MarkKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneStatus {
    /// No agent in this pane.
    None,
    Running,
    Waiting,
    /// The agent stopped while the pane was unfocused; cleared once the pane is focused.
    Done,
    Idle,
}

impl From<PaneStatus> for Option<MarkKind> {
    fn from(s: PaneStatus) -> Self {
        match s {
            PaneStatus::None => None,
            PaneStatus::Running => Some(MarkKind::Running),
            PaneStatus::Waiting => Some(MarkKind::Waiting),
            PaneStatus::Done => Some(MarkKind::Done),
            PaneStatus::Idle => Some(MarkKind::Idle),
        }
    }
}

#[derive(Debug, Default)]
pub struct StatusTracker {
    sessions: HashMap<SessionId, Tracked>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Tracked {
    was_running: bool,
    done: bool,
}

impl StatusTracker {
    /// `focused`: the pane currently has keyboard focus.
    pub fn update(&mut self, id: SessionId, status: &AgentStatus, focused: bool) -> PaneStatus {
        let t = self.sessions.entry(id).or_default();
        let running = status.agent.is_some() && status.state == AgentState::Running;
        if t.was_running && !running && !focused {
            t.done = true;
        }
        if focused || running {
            t.done = false;
        }
        t.was_running = running;
        if status.agent.is_none() {
            t.done = false;
            return PaneStatus::None;
        }
        if status.state == AgentState::Waiting || status.attention {
            PaneStatus::Waiting
        } else if running {
            PaneStatus::Running
        } else if t.done {
            PaneStatus::Done
        } else {
            PaneStatus::Idle
        }
    }

    pub fn forget(&mut self, id: SessionId) {
        self.sessions.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentKind;

    fn st(agent: bool, state: AgentState, attention: bool) -> AgentStatus {
        AgentStatus {
            agent: agent.then_some(AgentKind::Claude),
            state,
            attention,
        }
    }
    const RUN: fn() -> AgentStatus = || st(true, AgentState::Running, false);
    const STOP: fn() -> AgentStatus = || st(true, AgentState::NoAgent, false);

    #[test]
    fn running_then_stopped_unfocused_is_done() {
        let mut t = StatusTracker::default();
        assert_eq!(t.update(1, &RUN(), false), PaneStatus::Running);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Done);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Done);
    }

    #[test]
    fn done_clears_to_idle_on_focus() {
        let mut t = StatusTracker::default();
        t.update(1, &RUN(), false);
        t.update(1, &STOP(), false);
        assert_eq!(t.update(1, &STOP(), true), PaneStatus::Idle);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Idle);
    }

    #[test]
    fn finishing_while_focused_is_idle() {
        let mut t = StatusTracker::default();
        t.update(1, &RUN(), true);
        assert_eq!(t.update(1, &STOP(), true), PaneStatus::Idle);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Idle);
    }

    #[test]
    fn attention_is_waiting_even_when_running() {
        let mut t = StatusTracker::default();
        let s = st(true, AgentState::Running, true);
        assert_eq!(t.update(1, &s, false), PaneStatus::Waiting);
        let w = st(true, AgentState::Waiting, false);
        assert_eq!(t.update(2, &w, false), PaneStatus::Waiting);
    }

    #[test]
    fn no_agent_is_none() {
        let mut t = StatusTracker::default();
        assert_eq!(
            t.update(1, &AgentStatus::default(), false),
            PaneStatus::None
        );
        t.forget(1);
        // After forget a fresh update starts clean: no stale Done.
        let mut t = StatusTracker::default();
        t.update(1, &RUN(), false);
        t.forget(1);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Idle);
    }

    #[test]
    fn done_then_running_again_clears_done() {
        let mut t = StatusTracker::default();
        t.update(1, &RUN(), false);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Done);
        assert_eq!(t.update(1, &RUN(), false), PaneStatus::Running);
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Done);
    }

    #[test]
    fn agent_removed_while_done_is_none() {
        let mut t = StatusTracker::default();
        t.update(1, &RUN(), false);
        assert_eq!(
            t.update(1, &AgentStatus::default(), false),
            PaneStatus::None
        );
        assert_eq!(t.update(1, &STOP(), false), PaneStatus::Idle);
    }

    #[test]
    fn maps_to_mark_kind() {
        assert_eq!(Option::<MarkKind>::from(PaneStatus::None), None);
        assert_eq!(
            Option::<MarkKind>::from(PaneStatus::Done),
            Some(MarkKind::Done)
        );
    }
}
