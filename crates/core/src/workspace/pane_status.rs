//! Per-pane agent status shown in the pane header and tab marks, derived from what the
//! detector really emits while an agent is present: `Running` (spinner title or recent output),
//! `Waiting` (quiet), and `attention` (it rang the bell and nobody typed since).
//!
//! Mapping:
//! - no agent: `None` (any latch is forgotten);
//! - `attention`: `Waiting` (needs you: permission or question);
//! - `Running`: `Running` (remembered as having run);
//! - quiet after running while the pane was unfocused: `Done`, latched until the first update
//!   with the pane focused, then `Idle`;
//! - quiet after running while focused, or quiet with no running seen: `Idle`;
//! - running again clears the `Done` latch.
//!
//! Mark as Unread (gpui, E2): a Done the user has seen (its latch cleared by focus, or a run
//! that finished while focused) can be latched again; it is then held while the pane stays
//! focused, until the first unfocused update. egui never marks, so its path is unchanged.

use std::collections::HashMap;

use twenty2nd_design::status::MarkKind;
use twenty2nd_proto::{AgentState, AgentStatus, SessionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneStatus {
    /// No agent in this pane.
    None,
    Running,
    Waiting,
    /// The agent stopped while the pane was unfocused; cleared once the pane is focused.
    Done,
    Idle,
    /// The program reported an error (gpui only: needs `Features::program_status`).
    Error,
}

impl From<PaneStatus> for Option<MarkKind> {
    fn from(s: PaneStatus) -> Self {
        match s {
            PaneStatus::None => None,
            PaneStatus::Running => Some(MarkKind::Running),
            PaneStatus::Waiting => Some(MarkKind::Waiting),
            PaneStatus::Done => Some(MarkKind::Done),
            PaneStatus::Idle => Some(MarkKind::Idle),
            PaneStatus::Error => Some(MarkKind::Error),
        }
    }
}

impl PaneStatus {
    /// A tab capsule shows a mark for it: Running, Waiting, Error or Done (not Idle or no
    /// agent).
    pub fn shows_mark(self) -> bool {
        matches!(
            self,
            PaneStatus::Running | PaneStatus::Waiting | PaneStatus::Error | PaneStatus::Done
        )
    }

    /// Higher is more urgent: Waiting > Error > Running > Done > Idle > None.
    fn urgency(self) -> u8 {
        match self {
            PaneStatus::None => 0,
            PaneStatus::Idle => 1,
            PaneStatus::Done => 2,
            PaneStatus::Running => 3,
            PaneStatus::Error => 4,
            PaneStatus::Waiting => 5,
        }
    }
}

/// The most urgent of `statuses` (a worktree's mark from its panes); `None` when empty.
pub fn most_urgent(statuses: impl IntoIterator<Item = PaneStatus>) -> PaneStatus {
    statuses
        .into_iter()
        .max_by_key(|s| s.urgency())
        .unwrap_or(PaneStatus::None)
}

#[derive(Debug, Default)]
pub struct StatusTracker {
    sessions: HashMap<SessionId, Tracked>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Tracked {
    was_running: bool,
    done: bool,
    /// The last run's Done was seen (focused): Mark as Unread can latch it again.
    seen: bool,
    /// Marked unread: focus does not clear the latch until an unfocused update.
    hold: bool,
}

impl StatusTracker {
    /// `focused`: the pane currently has keyboard focus.
    pub fn update(&mut self, id: SessionId, status: &AgentStatus, focused: bool) -> PaneStatus {
        let t = self.sessions.entry(id).or_default();
        if status.agent.is_none() {
            *t = Tracked::default();
            return PaneStatus::None;
        }
        if !focused {
            t.hold = false;
        }
        // A focused update means the user has seen the pane: acknowledge any Done latch and
        // forget the run, even when attention keeps the status at Waiting. A run that is still
        // going is remembered regardless of focus.
        if focused && status.state != AgentState::Running {
            if (t.done || t.was_running) && !t.hold && !status.attention {
                t.seen = true;
            }
            if !t.hold {
                t.done = false;
            }
            t.was_running = false;
        }
        if status.state == AgentState::Running {
            t.was_running = true;
            t.seen = false;
            if !status.attention {
                t.done = false;
                t.hold = false;
                return PaneStatus::Running;
            }
        }
        if status.attention {
            return PaneStatus::Waiting;
        }
        // Quiet, no attention.
        if t.was_running {
            t.was_running = false;
            if !focused {
                t.done = true;
            }
        }
        if focused && !t.hold {
            t.done = false;
        }
        if t.done {
            PaneStatus::Done
        } else {
            PaneStatus::Idle
        }
    }

    /// Session `id`'s last Done was seen and can be marked unread.
    pub fn can_mark_unread(&self, id: SessionId) -> bool {
        self.sessions.get(&id).is_some_and(|t| t.seen)
    }

    /// Latch `id`'s seen Done again, held while the pane stays focused (Mark as Unread).
    /// False when there is no seen Done to mark.
    pub fn mark_unread(&mut self, id: SessionId) -> bool {
        match self.sessions.get_mut(&id) {
            Some(t) if t.seen => {
                t.seen = false;
                t.done = true;
                t.hold = true;
                true
            }
            _ => false,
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

    fn st(state: AgentState, attention: bool) -> AgentStatus {
        AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention,
        }
    }
    fn run() -> AgentStatus {
        st(AgentState::Running, false)
    }
    fn quiet() -> AgentStatus {
        st(AgentState::Waiting, false)
    }

    #[test]
    fn error_is_more_urgent_than_running() {
        use PaneStatus as P;
        assert_eq!(most_urgent([P::Running, P::Error, P::Done]), P::Error);
        assert_eq!(most_urgent([P::Error, P::Waiting]), P::Waiting);
        assert_eq!(most_urgent([P::Idle, P::Error, P::None]), P::Error);
        let order = [P::None, P::Idle, P::Done, P::Running, P::Error, P::Waiting];
        for w in order.windows(2) {
            assert!(w[0].urgency() < w[1].urgency(), "{:?} < {:?}", w[0], w[1]);
        }
    }

    #[test]
    fn error_maps_to_error_mark() {
        assert_eq!(
            Option::<MarkKind>::from(PaneStatus::Error),
            Some(MarkKind::Error)
        );
        assert!(PaneStatus::Error.shows_mark());
    }

    #[test]
    fn running_then_quiet_unfocused_is_done() {
        let mut t = StatusTracker::default();
        assert_eq!(t.update(1, &run(), false), PaneStatus::Running);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
    }

    #[test]
    fn done_clears_to_idle_on_focus() {
        let mut t = StatusTracker::default();
        t.update(1, &run(), false);
        t.update(1, &quiet(), false);
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Idle);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
    }

    #[test]
    fn finishing_while_focused_is_idle() {
        let mut t = StatusTracker::default();
        t.update(1, &run(), true);
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Idle);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
    }

    #[test]
    fn attention_is_waiting_even_when_running() {
        let mut t = StatusTracker::default();
        assert_eq!(
            t.update(1, &st(AgentState::Running, true), false),
            PaneStatus::Waiting
        );
        assert_eq!(
            t.update(2, &st(AgentState::Waiting, true), false),
            PaneStatus::Waiting
        );
    }

    #[test]
    fn attention_while_quiet_is_waiting_then_done_when_cleared_unfocused() {
        let mut t = StatusTracker::default();
        t.update(1, &run(), false);
        assert_eq!(
            t.update(1, &st(AgentState::Waiting, true), false),
            PaneStatus::Waiting
        );
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
    }

    #[test]
    fn done_then_focused_attention_then_cleared_unfocused_is_idle() {
        let mut t = StatusTracker::default();
        t.update(1, &run(), false);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
        assert_eq!(
            t.update(1, &st(AgentState::Waiting, true), true),
            PaneStatus::Waiting
        );
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
    }

    #[test]
    fn running_attention_focused_then_quiet_unfocused_is_done() {
        // R7: Done iff the agent went quiet while unfocused after running.
        let mut t = StatusTracker::default();
        assert_eq!(
            t.update(1, &st(AgentState::Running, true), true),
            PaneStatus::Waiting
        );
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
    }

    #[test]
    fn running_focused_then_switch_away_then_quiet_is_done() {
        let mut t = StatusTracker::default();
        assert_eq!(t.update(1, &run(), true), PaneStatus::Running);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
    }

    #[test]
    fn no_agent_is_none_and_forgets() {
        let mut t = StatusTracker::default();
        assert_eq!(
            t.update(1, &AgentStatus::default(), false),
            PaneStatus::None
        );
        t.update(1, &run(), false);
        assert_eq!(
            t.update(1, &AgentStatus::default(), false),
            PaneStatus::None
        );
        // The latch was forgotten: quiet with no running seen is Idle.
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
        t.update(1, &run(), false);
        t.forget(1);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
    }

    #[test]
    fn done_then_running_again_clears_done() {
        let mut t = StatusTracker::default();
        t.update(1, &run(), false);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
        assert_eq!(t.update(1, &run(), false), PaneStatus::Running);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
    }

    #[test]
    fn quiet_without_running_is_idle() {
        let mut t = StatusTracker::default();
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Idle);
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Idle);
    }

    #[test]
    fn most_urgent_ranks_waiting_running_done_idle_none() {
        use PaneStatus as P;
        assert_eq!(most_urgent([]), P::None);
        assert_eq!(most_urgent([P::Idle, P::None]), P::Idle);
        assert_eq!(most_urgent([P::Idle, P::Done, P::None]), P::Done);
        assert_eq!(most_urgent([P::Done, P::Running, P::Idle]), P::Running);
        assert_eq!(most_urgent([P::Running, P::Waiting, P::Done]), P::Waiting);
    }

    #[test]
    fn maps_to_mark_kind() {
        assert_eq!(Option::<MarkKind>::from(PaneStatus::None), None);
        assert_eq!(
            Option::<MarkKind>::from(PaneStatus::Done),
            Some(MarkKind::Done)
        );
    }

    /// E2 Mark as Unread: a Done seen by focus (or a run that finished while watched) is
    /// latched again and held while the pane stays focused; the first unfocused update ends
    /// the hold, and the next focused one sees it.
    #[test]
    fn mark_unread_relatches_a_seen_done_until_focus_leaves_and_returns() {
        let mut t = StatusTracker::default();
        // Nothing seen yet: nothing to mark.
        assert!(!t.mark_unread(1));
        t.update(1, &run(), false);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
        // Latched but not seen: nothing to mark either.
        assert!(!t.mark_unread(1));
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Idle);
        assert!(t.can_mark_unread(1));
        assert!(t.mark_unread(1));
        assert!(!t.can_mark_unread(1));
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Done);
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Done);
        assert_eq!(t.update(1, &quiet(), false), PaneStatus::Done);
        assert_eq!(t.update(1, &quiet(), true), PaneStatus::Idle);
        // A run that finished while watched is a seen Done too.
        t.update(2, &run(), true);
        assert_eq!(t.update(2, &quiet(), true), PaneStatus::Idle);
        assert!(t.mark_unread(2));
        assert_eq!(t.update(2, &quiet(), true), PaneStatus::Done);
        // A new run forgets both the hold and the seen Done.
        assert_eq!(t.update(2, &run(), true), PaneStatus::Running);
        assert!(!t.can_mark_unread(2));
        assert_eq!(t.update(2, &quiet(), false), PaneStatus::Done);
        assert_eq!(t.update(2, &quiet(), true), PaneStatus::Idle);
    }
}
