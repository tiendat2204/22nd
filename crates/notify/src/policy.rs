//! Pure notification policy: events in, notifications out. Time is passed in by the caller.

use crate::config::NotifyConfig;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use twenty2nd_proto::{AgentKind, AgentState, SessionId};

/// No second notification for the same session within this window.
pub const DEBOUNCE: Duration = Duration::from_secs(10);
/// WAIT must hold this long before it notifies, and a RUN shorter than this never notifies.
pub const MIN_HOLD: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The session's agent state as last detected (feed every change; repeats are harmless).
    State {
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
        state: AgentState,
    },
    /// The terminal rang the bell.
    Bell {
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Waiting,
    Done,
    Bell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub session: SessionId,
    pub worktree: String,
    pub title: String,
    pub body: String,
    pub reason: Reason,
}

/// What the user is looking at right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Context {
    pub focused_session: Option<SessionId>,
    pub window_focused: bool,
}

#[derive(Debug)]
struct Track {
    worktree: String,
    label: String,
    kind: Option<AgentKind>,
    state: AgentState,
    run_since: Option<Instant>,
    pending_wait: Option<Instant>,
    last_notified: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Policy {
    pub config: NotifyConfig,
    tracks: HashMap<SessionId, Track>,
    unread: HashMap<String, HashSet<SessionId>>,
}

impl Policy {
    pub fn new(config: NotifyConfig) -> Self {
        Policy {
            config,
            ..Default::default()
        }
    }

    pub fn observe(&mut self, now: Instant, ev: Event, ctx: Context) -> Vec<Notification> {
        match ev {
            Event::State {
                session,
                worktree,
                label,
                kind,
                state,
            } => {
                let t = self.tracks.entry(session).or_insert_with(|| Track {
                    worktree: worktree.clone(),
                    label: label.clone(),
                    kind,
                    state: AgentState::NoAgent,
                    run_since: None,
                    pending_wait: None,
                    last_notified: None,
                });
                t.worktree = worktree;
                t.label = label;
                t.kind = kind;
                let prev = std::mem::replace(&mut t.state, state);
                if prev == state {
                    return vec![];
                }
                let ran_long = t
                    .run_since
                    .is_some_and(|s| now.duration_since(s) >= MIN_HOLD);
                let was_running = prev == AgentState::Running;
                t.pending_wait = None;
                match state {
                    AgentState::Running => t.run_since = Some(now),
                    AgentState::Waiting => {
                        if was_running && ran_long {
                            t.pending_wait = Some(now);
                        }
                    }
                    AgentState::NoAgent => {
                        t.run_since = None;
                        if was_running && ran_long {
                            return self.fire(now, session, Reason::Done, ctx);
                        }
                    }
                }
                vec![]
            }
            Event::Bell {
                session,
                worktree,
                label,
                kind,
            } => {
                let t = self.tracks.entry(session).or_insert_with(|| Track {
                    worktree: worktree.clone(),
                    label: label.clone(),
                    kind,
                    state: AgentState::NoAgent,
                    run_since: None,
                    pending_wait: None,
                    last_notified: None,
                });
                t.worktree = worktree;
                t.label = label;
                t.kind = kind;
                self.fire(now, session, Reason::Bell, ctx)
            }
        }
    }

    /// Release WAIT notifications whose hold time has elapsed. Call at [`Self::next_deadline`].
    pub fn poll(&mut self, now: Instant, ctx: Context) -> Vec<Notification> {
        let mut due: Vec<SessionId> = self
            .tracks
            .iter()
            .filter(|(_, t)| {
                t.pending_wait
                    .is_some_and(|s| now.duration_since(s) >= MIN_HOLD)
            })
            .map(|(id, _)| *id)
            .collect();
        due.sort_unstable();
        let mut out = vec![];
        for id in due {
            if let Some(t) = self.tracks.get_mut(&id) {
                t.pending_wait = None;
            }
            out.extend(self.fire(now, id, Reason::Waiting, ctx));
        }
        out
    }

    /// When the app should next call [`Self::poll`], if anything is pending.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.tracks
            .values()
            .filter_map(|t| t.pending_wait.map(|s| s + MIN_HOLD))
            .min()
    }

    fn fire(
        &mut self,
        now: Instant,
        id: SessionId,
        reason: Reason,
        ctx: Context,
    ) -> Vec<Notification> {
        let Some(t) = self.tracks.get_mut(&id) else {
            return vec![];
        };
        let Some(kind) = t.kind else { return vec![] };
        if !self.config.notifications_enabled || !self.config.kind_enabled(kind) {
            return vec![];
        }
        if ctx.window_focused && ctx.focused_session == Some(id) {
            return vec![];
        }
        if t.last_notified
            .is_some_and(|l| now.duration_since(l) < DEBOUNCE)
        {
            return vec![];
        }
        t.last_notified = Some(now);
        self.unread
            .entry(t.worktree.clone())
            .or_default()
            .insert(id);
        let name = match kind {
            AgentKind::Claude => "Claude",
            AgentKind::Codex => "Codex",
        };
        let what = match reason {
            Reason::Waiting | Reason::Bell => "needs input",
            Reason::Done => "finished",
        };
        vec![Notification {
            session: id,
            worktree: t.worktree.clone(),
            title: format!("{name} {what}"),
            body: t.label.clone(),
            reason,
        }]
    }

    pub fn unread_count(&self, worktree: &str) -> usize {
        self.unread.get(worktree).map_or(0, HashSet::len)
    }

    pub fn has_unread(&self, worktree: &str) -> bool {
        self.unread_count(worktree) > 0
    }

    /// The user focused this worktree: clear its unread set.
    pub fn focus_worktree(&mut self, worktree: &str) {
        self.unread.remove(worktree);
    }

    /// The session closed: drop its state and unread mark.
    pub fn forget(&mut self, session: SessionId) {
        if let Some(t) = self.tracks.remove(&session) {
            if let Some(set) = self.unread.get_mut(&t.worktree) {
                set.remove(&session);
                if set.is_empty() {
                    self.unread.remove(&t.worktree);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::*;

    const BG: Context = Context {
        focused_session: None,
        window_focused: false,
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    fn st(session: SessionId, state: AgentState) -> Event {
        Event::State {
            session,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: Some(AgentKind::Claude),
            state,
        }
    }

    fn pol() -> (Policy, Instant) {
        (Policy::new(NotifyConfig::default()), Instant::now())
    }

    #[test]
    fn run_to_wait_notifies_after_hold() {
        let (mut p, t0) = pol();
        assert!(p.observe(t0, st(1, Running), BG).is_empty());
        assert!(p.observe(t0 + ms(5000), st(1, Waiting), BG).is_empty());
        assert_eq!(p.next_deadline(), Some(t0 + ms(6500)));
        assert!(p.poll(t0 + ms(6000), BG).is_empty());
        let n = p.poll(t0 + ms(6500), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Waiting);
        assert_eq!(n[0].title, "Claude needs input");
        assert_eq!(n[0].body, "feat");
        assert_eq!(p.next_deadline(), None);
        assert_eq!(p.unread_count("/w"), 1);
    }

    #[test]
    fn wait_flap_back_to_run_cancels() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(5000), st(1, Waiting), BG);
        p.observe(t0 + ms(5500), st(1, Running), BG);
        assert!(p.poll(t0 + ms(9000), BG).is_empty());
    }

    #[test]
    fn short_run_ignored() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        assert!(p.observe(t0 + ms(500), st(1, NoAgent), BG).is_empty());
        p.observe(t0 + ms(20_000), st(1, Running), BG);
        p.observe(t0 + ms(20_500), st(1, Waiting), BG);
        assert!(p.poll(t0 + ms(30_000), BG).is_empty());
    }

    #[test]
    fn run_to_done_notifies_immediately() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        let n = p.observe(t0 + ms(3000), st(1, NoAgent), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Done);
        assert_eq!(n[0].title, "Claude finished");
    }

    #[test]
    fn debounce_per_session() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        assert_eq!(p.observe(t0 + ms(3000), st(1, NoAgent), BG).len(), 1);
        p.observe(t0 + ms(4000), st(1, Running), BG);
        assert!(p.observe(t0 + ms(8000), st(1, NoAgent), BG).is_empty());
        p.observe(t0 + ms(20_000), st(1, Running), BG);
        assert_eq!(p.observe(t0 + ms(24_000), st(1, NoAgent), BG).len(), 1);
        // other session unaffected
        p.observe(t0 + ms(24_000), st(2, Running), BG);
        assert_eq!(p.observe(t0 + ms(27_000), st(2, NoAgent), BG).len(), 1);
    }

    #[test]
    fn bell_notifies_and_debounces_with_wait() {
        let (mut p, t0) = pol();
        let bell = Event::Bell {
            session: 1,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: Some(AgentKind::Codex),
        };
        let n = p.observe(t0, bell.clone(), BG);
        assert_eq!(n[0].reason, Reason::Bell);
        assert_eq!(n[0].title, "Codex needs input");
        assert!(p.observe(t0 + ms(2000), bell, BG).is_empty());
    }

    #[test]
    fn suppressed_when_focused_session_and_window() {
        let (mut p, t0) = pol();
        let focused = Context {
            focused_session: Some(1),
            window_focused: true,
        };
        p.observe(t0, st(1, Running), focused);
        assert!(p.observe(t0 + ms(3000), st(1, NoAgent), focused).is_empty());
        assert_eq!(p.unread_count("/w"), 0);
        // window unfocused: not suppressed
        p.observe(t0 + ms(4000), st(1, Running), BG);
        let bg_sel = Context {
            focused_session: Some(1),
            window_focused: false,
        };
        assert_eq!(p.observe(t0 + ms(8000), st(1, NoAgent), bg_sel).len(), 1);
        // other session focused: not suppressed
        p.observe(t0, st(2, Running), focused);
        assert_eq!(p.observe(t0 + ms(3000), st(2, NoAgent), focused).len(), 1);
    }

    #[test]
    fn switches() {
        let (mut p, t0) = pol();
        p.config.notify_claude = false;
        p.observe(t0, st(1, Running), BG);
        assert!(p.observe(t0 + ms(3000), st(1, NoAgent), BG).is_empty());
        p.config.notify_claude = true;
        p.config.notifications_enabled = false;
        p.observe(t0 + ms(4000), st(1, Running), BG);
        assert!(p.observe(t0 + ms(9000), st(1, NoAgent), BG).is_empty());
        assert_eq!(p.unread_count("/w"), 0);
    }

    #[test]
    fn non_agent_never_notifies() {
        let (mut p, t0) = pol();
        let e = |s| Event::State {
            session: 1,
            worktree: "/w".into(),
            label: "x".into(),
            kind: None,
            state: s,
        };
        p.observe(t0, e(Running), BG);
        assert!(p.observe(t0 + ms(3000), e(NoAgent), BG).is_empty());
    }

    #[test]
    fn unread_per_worktree_cleared_on_focus_and_forget() {
        let (mut p, t0) = pol();
        let other = |s| Event::State {
            session: 2,
            worktree: "/v".into(),
            label: "o".into(),
            kind: Some(AgentKind::Claude),
            state: s,
        };
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(3000), st(1, NoAgent), BG);
        p.observe(t0, other(Running), BG);
        p.observe(t0 + ms(3000), other(NoAgent), BG);
        assert!(p.has_unread("/w") && p.has_unread("/v"));
        p.focus_worktree("/w");
        assert!(!p.has_unread("/w") && p.has_unread("/v"));
        p.forget(2);
        assert!(!p.has_unread("/v"));
    }

    #[test]
    fn wait_to_done_without_run_is_quiet() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(5000), st(1, Waiting), BG);
        assert!(p.observe(t0 + ms(5200), st(1, NoAgent), BG).is_empty());
        assert!(p.poll(t0 + ms(9000), BG).is_empty());
    }
}
