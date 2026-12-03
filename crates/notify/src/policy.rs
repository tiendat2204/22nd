//! Pure notification policy: events in, notifications out. Time is passed in by the caller.
//!
//! Shell sessions (`kind: None`) never notify, not even on a bell: a bare shell ringing the
//! bell is routine and the feature is about agents. This is intentional.

use crate::config::NotifyConfig;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use twenty2nd_proto::{AgentKind, AgentState, SessionId};

/// No second notification of the same group for a session within this window.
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

impl Reason {
    /// Debounce group: Waiting and Bell both mean "needs input"; Done is its own.
    fn group(self) -> usize {
        match self {
            Reason::Waiting | Reason::Bell => 0,
            Reason::Done => 1,
        }
    }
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

impl Context {
    fn suppresses(&self, id: SessionId) -> bool {
        self.window_focused && self.focused_session == Some(id)
    }
}

#[derive(Debug)]
struct Track {
    worktree: String,
    label: String,
    kind: Option<AgentKind>,
    state: AgentState,
    run_since: Option<Instant>,
    /// Entered WAIT at this time and has not yet notified; kept until it leaves WAIT.
    pending_wait: Option<Instant>,
    last_notified: [Option<Instant>; 2],
}

enum Verdict {
    Fire,
    /// Not now, but may become eligible later (debounce / focus).
    Defer,
    Drop,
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

    fn touch(
        &mut self,
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
    ) {
        let t = self.tracks.entry(session).or_insert_with(|| Track {
            worktree: worktree.clone(),
            label: String::new(),
            kind,
            state: AgentState::NoAgent,
            run_since: None,
            pending_wait: None,
            last_notified: [None; 2],
        });
        if t.worktree != worktree {
            // Stale unread entry under the old worktree.
            if let Some(set) = self.unread.get_mut(&t.worktree) {
                set.remove(&session);
                if set.is_empty() {
                    self.unread.remove(&t.worktree);
                }
            }
            t.worktree = worktree;
        }
        t.label = label;
        t.kind = kind;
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
                let prev_kind = self.tracks.get(&session).and_then(|t| t.kind);
                self.touch(session, worktree, label, kind);
                let t = self.tracks.get_mut(&session).expect("just touched");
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
                            // The detector reports `NoAgent` with no kind once the agent has
                            // exited; Done is about the agent that just stopped.
                            let now_kind = std::mem::replace(&mut t.kind, prev_kind.or(kind));
                            let out = self.fire(now, session, Reason::Done, ctx);
                            if let Some(t) = self.tracks.get_mut(&session) {
                                t.kind = now_kind;
                            }
                            return out;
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
                self.touch(session, worktree, label, kind);
                self.fire(now, session, Reason::Bell, ctx)
            }
        }
    }

    fn verdict(&self, now: Instant, id: SessionId, reason: Reason, ctx: Context) -> Verdict {
        let Some(t) = self.tracks.get(&id) else {
            return Verdict::Drop;
        };
        let Some(kind) = t.kind else {
            return Verdict::Drop;
        };
        if !self.config.notifications_enabled || !self.config.kind_enabled(kind) {
            return Verdict::Drop;
        }
        if ctx.suppresses(id) {
            return Verdict::Defer;
        }
        if t.last_notified[reason.group()].is_some_and(|l| now.duration_since(l) < DEBOUNCE) {
            return Verdict::Defer;
        }
        Verdict::Fire
    }

    fn fire(
        &mut self,
        now: Instant,
        id: SessionId,
        reason: Reason,
        ctx: Context,
    ) -> Vec<Notification> {
        if !matches!(self.verdict(now, id, reason, ctx), Verdict::Fire) {
            return vec![];
        }
        let t = self.tracks.get_mut(&id).expect("verdict checked");
        let kind = t.kind.expect("verdict checked");
        t.last_notified[reason.group()] = Some(now);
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

    /// Release pending WAIT notifications that are now eligible. Call at
    /// [`Self::next_deadline`], and again whenever focus changes (a WAIT that was held back
    /// because its session was focused fires once focus leaves).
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
            match self.verdict(now, id, Reason::Waiting, ctx) {
                Verdict::Fire => {
                    self.tracks.get_mut(&id).expect("listed").pending_wait = None;
                    out.extend(self.fire(now, id, Reason::Waiting, ctx));
                }
                Verdict::Drop => self.tracks.get_mut(&id).expect("listed").pending_wait = None,
                Verdict::Defer => {}
            }
        }
        out
    }

    /// When the app should next call [`Self::poll`], if a time-based wake-up is needed.
    /// Waits held back only by focus have no deadline: poll again on focus change.
    pub fn next_deadline(&self, ctx: Context) -> Option<Instant> {
        self.tracks
            .iter()
            .filter(|(id, _)| !ctx.suppresses(**id))
            .filter_map(|(_, t)| {
                let since = t.pending_wait?;
                let hold = since + MIN_HOLD;
                let deb = t.last_notified[Reason::Waiting.group()].map(|l| l + DEBOUNCE);
                Some(deb.map_or(hold, |d| d.max(hold)))
            })
            .min()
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

    /// The session closed: drop its state and unread mark under every worktree key.
    pub fn forget(&mut self, session: SessionId) {
        self.tracks.remove(&session);
        self.unread.retain(|_, set| {
            set.remove(&session);
            !set.is_empty()
        });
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
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(6500)));
        assert!(p.poll(t0 + ms(6000), BG).is_empty());
        let n = p.poll(t0 + ms(6500), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Waiting);
        assert_eq!(n[0].title, "Claude needs input");
        assert_eq!(n[0].body, "feat");
        assert_eq!(p.next_deadline(BG), None);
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
    fn done_uses_previous_kind_when_detector_reports_none() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        let exited = Event::State {
            session: 1,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: None,
            state: NoAgent,
        };
        let n = p.observe(t0 + ms(3000), exited, BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].title, "Claude finished");
        // Afterwards it is a plain shell: a bell stays silent.
        let bell = Event::Bell {
            session: 1,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: None,
        };
        assert!(p.observe(t0 + ms(30_000), bell, BG).is_empty());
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

    fn bell(session: SessionId, wt: &str, kind: Option<AgentKind>) -> Event {
        Event::Bell {
            session,
            worktree: wt.into(),
            label: "feat".into(),
            kind,
        }
    }

    #[test]
    fn debounced_wait_fires_at_debounce_expiry() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        assert_eq!(
            p.observe(t0, bell(1, "/w", Some(AgentKind::Claude)), BG)
                .len(),
            1
        );
        p.observe(t0 + ms(5000), st(1, Waiting), BG);
        assert!(p.poll(t0 + ms(7000), BG).is_empty());
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(10_000)));
        assert!(p.poll(t0 + ms(9999), BG).is_empty());
        let n = p.poll(t0 + ms(30_000), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Waiting);
        assert!(p.poll(t0 + ms(40_000), BG).is_empty());
    }

    #[test]
    fn focused_wait_fires_when_focus_leaves() {
        let (mut p, t0) = pol();
        let focused = Context {
            focused_session: Some(1),
            window_focused: true,
        };
        p.observe(t0, st(1, Running), focused);
        p.observe(t0 + ms(5000), st(1, Waiting), focused);
        assert!(p.poll(t0 + ms(8000), focused).is_empty());
        assert_eq!(p.next_deadline(focused), None);
        let n = p.poll(t0 + ms(9000), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Waiting);
    }

    #[test]
    fn pending_wait_dropped_when_leaving_wait_or_disabled() {
        let (mut p, t0) = pol();
        let focused = Context {
            focused_session: Some(1),
            window_focused: true,
        };
        p.observe(t0, st(1, Running), focused);
        p.observe(t0 + ms(5000), st(1, Waiting), focused);
        p.observe(t0 + ms(6000), st(1, Running), focused);
        assert!(p.poll(t0 + ms(9000), BG).is_empty());
        p.observe(t0 + ms(10_000), st(1, Waiting), focused);
        p.config.notify_claude = false;
        assert!(p.poll(t0 + ms(20_000), BG).is_empty());
        p.config.notify_claude = true;
        assert!(p.poll(t0 + ms(30_000), BG).is_empty());
    }

    #[test]
    fn done_not_eaten_by_earlier_wait() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(3000), st(1, Waiting), BG);
        assert_eq!(p.poll(t0 + ms(5000), BG)[0].reason, Reason::Waiting);
        p.observe(t0 + ms(6000), st(1, Running), BG);
        p.observe(t0 + ms(8000), st(1, Waiting), BG);
        let n = p.observe(t0 + ms(8500), st(1, NoAgent), BG);
        assert!(n.is_empty()); // WAIT->NoAgent is quiet
        p.observe(t0 + ms(9000), st(1, Running), BG);
        let n = p.observe(t0 + ms(11_000), st(1, NoAgent), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Done);
    }

    #[test]
    fn unread_follows_worktree_change_and_forget_clears_all() {
        let (mut p, t0) = pol();
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(3000), st(1, NoAgent), BG);
        assert!(p.has_unread("/w"));
        let moved = Event::State {
            session: 1,
            worktree: "/v".into(),
            label: "feat".into(),
            kind: Some(AgentKind::Claude),
            state: NoAgent,
        };
        p.observe(t0 + ms(4000), moved, BG);
        assert!(!p.has_unread("/w"));
        p.observe(t0 + ms(30_000), st(1, Running), BG);
        p.observe(t0 + ms(33_000), st(1, NoAgent), BG);
        assert!(p.has_unread("/w"));
        p.forget(1);
        assert!(!p.has_unread("/w") && !p.has_unread("/v"));
    }

    #[test]
    fn shell_bell_is_silent_by_design() {
        let (mut p, t0) = pol();
        assert!(p.observe(t0, bell(1, "/w", None), BG).is_empty());
        assert!(!p.has_unread("/w"));
    }
}
