//! Pure notification policy: events in, notifications out. Time is passed in by the caller.
//!
//! Shell sessions (`kind: None`) never notify, not even on a bell: a bare shell ringing the
//! bell is routine and the feature is about agents. This is intentional.

use crate::config::{Channels, NotifyConfig, OscNotify};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};
use twenty2nd_proto::{AgentKind, AgentState, SessionId};

/// No second notification of the same group for a session within this window.
pub const DEBOUNCE: Duration = Duration::from_secs(10);
/// WAIT must hold this long before it notifies, and a RUN shorter than this never notifies.
pub const MIN_HOLD: Duration = Duration::from_millis(1500);
/// One terminal notice per session within this window.
pub const NOTICE_PER_SESSION: Duration = Duration::from_secs(10);
/// At most [`NOTICE_GLOBAL_MAX`] notices across all sessions within this window.
pub const NOTICE_GLOBAL: Duration = Duration::from_secs(60);
pub const NOTICE_GLOBAL_MAX: usize = 6;

const MAX_TITLE: usize = 128;
const MAX_BODY: usize = 256;

/// Defence in depth: upstream sanitizes, this bounds what a Notification can carry.
fn cap(s: String, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_string(),
        None => s,
    }
}

/// A program phase as reported by a hook or a status report (matrix mode only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Working,
    Blocked,
    Error,
    Done,
}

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
    /// The agent reported a phase (ignored while the matrix is off). `msg` is the body of a
    /// Blocked or Error notification.
    Phase {
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
        phase: Phase,
        msg: Option<String>,
    },
    /// The terminal posted a notice (OSC 9 / 777). Obeys `osc_notify` and the notice limits.
    Notice {
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Waiting,
    Done,
    Bell,
    Blocked,
    Error,
    Notice,
    Working,
}

impl Reason {
    /// The matrix row this reason is announced by, when it has one.
    pub fn phase(self) -> Option<Phase> {
        match self {
            Reason::Waiting | Reason::Bell | Reason::Blocked => Some(Phase::Blocked),
            Reason::Error => Some(Phase::Error),
            Reason::Done => Some(Phase::Done),
            Reason::Working => Some(Phase::Working),
            Reason::Notice => None,
        }
    }
}

impl Reason {
    /// Debounce group: Waiting and Bell both mean "needs input"; Done is its own.
    fn group(self) -> usize {
        match self {
            Reason::Waiting | Reason::Bell | Reason::Blocked => 0,
            Reason::Done => 1,
            Reason::Error => 2,
            Reason::Notice => 3,
            Reason::Working => 4,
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
    /// False: the matrix row has `sound` on and `notify` off. The notification only stands
    /// for its sound: no banner is posted and nothing is marked unread. Always true with the
    /// matrix off.
    pub banner: bool,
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
    /// The agent the session was last known to run; kept when `kind` goes back to `None`
    /// (the agent exited, or is not recognised right now). Only the notice switch reads it.
    last_agent: Option<AgentKind>,
    state: AgentState,
    run_since: Option<Instant>,
    /// Entered WAIT at this time and has not yet notified; kept until it leaves WAIT.
    pending_wait: Option<Instant>,
    /// The last phase the debounce held back, with its message and the agent it was about;
    /// fires when the debounce ends, unless a later phase or a reported change replaces it
    /// first (G10).
    pending_phase: Option<(Reason, Option<String>, AgentKind)>,
    last_notified: [Option<Instant>; 5],
}

enum Verdict {
    /// Announce it; `banner` false: a sound-only matrix row.
    Fire {
        banner: bool,
    },
    /// Not now, but may become eligible later (debounce / focus).
    Defer,
    Drop,
}

#[derive(Debug, Default)]
pub struct Policy {
    pub config: NotifyConfig,
    tracks: HashMap<SessionId, Track>,
    unread: HashMap<String, HashSet<SessionId>>,
    matrix: bool,
    notice_global: VecDeque<Instant>,
    /// Sessions whose program reports for itself: their detector-derived announcements
    /// (Waiting, Bell, the Done of a run) are withheld; their tracks stay current.
    muted: HashSet<SessionId>,
    /// Sessions of muted tabs (the user's Mute Tab): nothing of theirs is announced, sounded
    /// or marked unread; their tracks stay current. Not the reporter mute above.
    silenced: HashSet<SessionId>,
}

impl Policy {
    pub fn new(config: NotifyConfig) -> Self {
        Policy {
            config,
            ..Default::default()
        }
    }

    /// Apply the per-state matrix (`config.matrix`); off keeps the rules that predate it.
    pub fn set_matrix(&mut self, on: bool) {
        self.matrix = on;
        if !on {
            for t in self.tracks.values_mut() {
                t.pending_phase = None;
            }
        }
    }

    /// Withhold (`true`) or allow the detector-derived announcements of `session` (Waiting,
    /// Bell, a run's Done). Its track keeps following the states, so a held WAIT still fires
    /// once the session is no longer muted. Nothing is muted unless the caller says so.
    pub fn set_muted(&mut self, session: SessionId, muted: bool) {
        if muted {
            self.muted.insert(session);
        } else {
            self.muted.remove(&session);
        }
    }

    pub fn is_muted(&self, session: SessionId) -> bool {
        self.muted.contains(&session)
    }

    /// The sessions whose announcements are all dropped (the muted tabs' panes), replacing
    /// the previous set. What is held for one of them (a WAIT, a debounced phase) is dropped
    /// at once, so unmuting never releases it late.
    pub fn set_silenced(&mut self, sessions: HashSet<SessionId>) {
        for id in &sessions {
            if let Some(t) = self.tracks.get_mut(id) {
                t.pending_wait = None;
                t.pending_phase = None;
            }
        }
        self.silenced = sessions;
    }

    pub fn is_silenced(&self, session: SessionId) -> bool {
        self.silenced.contains(&session)
    }

    pub fn silenced(&self) -> &HashSet<SessionId> {
        &self.silenced
    }

    /// Drop the session's held WAIT (a reported phase change now speaks for it).
    pub fn cancel_wait(&mut self, session: SessionId) {
        if let Some(t) = self.tracks.get_mut(&session) {
            t.pending_wait = None;
        }
    }

    /// Drop the session's held phase (its reported phase changed since).
    pub fn cancel_phase(&mut self, session: SessionId) {
        if let Some(t) = self.tracks.get_mut(&session) {
            t.pending_phase = None;
        }
    }

    fn channels(&self, phase: Phase) -> Channels {
        let m = &self.config.matrix;
        match phase {
            Phase::Working => m.working,
            Phase::Blocked => m.blocked,
            Phase::Error => m.error,
            Phase::Done => m.done,
        }
    }

    /// Whether a notification for this phase also plays a sound. Never with the matrix off.
    /// Call it only for notifications `observe` / `poll` returned, so debounce, focus and
    /// rate limits have already applied.
    pub fn wants_sound(&self, phase: Phase) -> bool {
        self.matrix && self.config.notifications_enabled && self.channels(phase).sound
    }

    /// The sound decision for a delivered notification. A Notice has no phase of its own and
    /// follows the Blocked row.
    pub fn wants_sound_for(&self, n: &Notification) -> bool {
        self.wants_sound(n.reason.phase().unwrap_or(Phase::Blocked))
    }

    /// Whether a notification for this phase counts as unread (the Dock badge).
    pub fn badge_counts(&self, phase: Phase) -> bool {
        if self.matrix {
            self.channels(phase).badge
        } else {
            phase != Phase::Working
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
            last_agent: None,
            state: AgentState::NoAgent,
            run_since: None,
            pending_wait: None,
            pending_phase: None,
            last_notified: [None; 5],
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
        t.last_agent = kind.or(t.last_agent);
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
                        if was_running && ran_long && !self.muted.contains(&session) {
                            // The detector reports `NoAgent` with no kind once the agent has
                            // exited; Done is about the agent that just stopped.
                            let now_kind = std::mem::replace(&mut t.kind, prev_kind.or(kind));
                            let out = self.fire(now, session, Reason::Done, ctx, None);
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
                if self.muted.contains(&session) {
                    return vec![];
                }
                self.fire(now, session, Reason::Bell, ctx, None)
            }
            Event::Phase {
                session,
                worktree,
                label,
                kind,
                phase,
                msg,
            } => {
                if !self.matrix {
                    return vec![];
                }
                self.touch(session, worktree, label, kind);
                let reason = match phase {
                    // Off by default (`matrix.working.notify`); gated like every other row.
                    Phase::Working => Reason::Working,
                    Phase::Blocked => Reason::Blocked,
                    Phase::Error => Reason::Error,
                    Phase::Done => Reason::Done,
                };
                // Held by the debounce only (not by focus): kept to fire when it ends.
                let held = matches!(self.verdict(now, session, reason, ctx), Verdict::Defer)
                    && !ctx.suppresses(session);
                let t = self.tracks.get_mut(&session).expect("just touched");
                t.pending_phase = t.kind.filter(|_| held).map(|k| (reason, msg.clone(), k));
                self.fire(now, session, reason, ctx, msg)
            }
            Event::Notice {
                session,
                worktree,
                label,
                kind,
                text,
            } => self.notice(now, session, worktree, label, kind, text, ctx),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn notice(
        &mut self,
        now: Instant,
        session: SessionId,
        worktree: String,
        label: String,
        kind: Option<AgentKind>,
        text: String,
        ctx: Context,
    ) -> Vec<Notification> {
        let allowed = match self.config.osc_notify {
            OscNotify::Off => false,
            OscNotify::Agents => kind.is_some(),
            OscNotify::All => true,
        };
        // The switch of the pane's agent now and of the one it last ran (G43): a pane not
        // recognised right now stays under its agent's switch. Either one off drops it.
        let last = self.tracks.get(&session).and_then(|t| t.last_agent);
        let off = |k: Option<AgentKind>| k.is_some_and(|k| !self.config.kind_enabled(k));
        if !allowed
            || self.silenced.contains(&session)
            || !self.config.notifications_enabled
            || off(kind)
            || off(last)
            || ctx.suppresses(session)
        {
            return vec![];
        }
        // A notice from an untyped pane does not erase what the session is known to be.
        let known = kind.or(self.tracks.get(&session).and_then(|t| t.kind));
        self.touch(session, worktree.clone(), label.clone(), known);
        while self
            .notice_global
            .front()
            .is_some_and(|t| now.duration_since(*t) >= NOTICE_GLOBAL)
        {
            self.notice_global.pop_front();
        }
        let group = Reason::Notice.group();
        let t = self.tracks.get_mut(&session).expect("just touched");
        if t.last_notified[group].is_some_and(|l| now.duration_since(l) < NOTICE_PER_SESSION)
            || self.notice_global.len() >= NOTICE_GLOBAL_MAX
        {
            return vec![];
        }
        t.last_notified[group] = Some(now);
        self.notice_global.push_back(now);
        // Matrix on: a notice counts as unread like a Blocked one; off: as it always did.
        if !self.matrix || self.badge_counts(Phase::Blocked) {
            self.unread
                .entry(worktree.clone())
                .or_default()
                .insert(session);
        }
        vec![Notification {
            session,
            worktree,
            title: cap(label, MAX_TITLE),
            body: cap(text, MAX_BODY),
            reason: Reason::Notice,
            banner: true,
        }]
    }

    fn verdict(&self, now: Instant, id: SessionId, reason: Reason, ctx: Context) -> Verdict {
        let Some(t) = self.tracks.get(&id) else {
            return Verdict::Drop;
        };
        if self.silenced.contains(&id) {
            return Verdict::Drop;
        }
        let Some(kind) = t.kind else {
            return Verdict::Drop;
        };
        if !self.config.notifications_enabled || !self.config.kind_enabled(kind) {
            return Verdict::Drop;
        }
        let mut banner = true;
        if self.matrix {
            if let Some(p) = reason.phase() {
                let ch = self.channels(p);
                if !ch.notify && !ch.sound {
                    return Verdict::Drop;
                }
                banner = ch.notify;
            }
        }
        if reason == Reason::Waiting && self.muted.contains(&id) {
            // Kept: it fires if the session hands back to the detector while still waiting.
            return Verdict::Defer;
        }
        if ctx.suppresses(id) {
            return Verdict::Defer;
        }
        if t.last_notified[reason.group()].is_some_and(|l| now.duration_since(l) < DEBOUNCE) {
            return Verdict::Defer;
        }
        Verdict::Fire { banner }
    }

    fn fire(
        &mut self,
        now: Instant,
        id: SessionId,
        reason: Reason,
        ctx: Context,
        msg: Option<String>,
    ) -> Vec<Notification> {
        let Verdict::Fire { banner } = self.verdict(now, id, reason, ctx) else {
            return vec![];
        };
        let counts = banner && reason.phase().is_none_or(|p| self.badge_counts(p));
        let t = self.tracks.get_mut(&id).expect("verdict checked");
        let kind = t.kind.expect("verdict checked");
        t.last_notified[reason.group()] = Some(now);
        if counts {
            self.unread
                .entry(t.worktree.clone())
                .or_default()
                .insert(id);
        }
        let name = match kind {
            AgentKind::Claude => "Claude",
            AgentKind::Codex => "Codex",
        };
        let what = match reason {
            Reason::Waiting | Reason::Bell | Reason::Blocked => "needs input",
            Reason::Done => "finished",
            Reason::Error => "hit an error",
            Reason::Notice => "notice",
            Reason::Working => "is working",
        };
        let body = cap(
            msg.filter(|m| !m.is_empty())
                .unwrap_or_else(|| t.label.clone()),
            MAX_BODY,
        );
        vec![Notification {
            session: id,
            worktree: t.worktree.clone(),
            title: cap(format!("{name} {what}"), MAX_TITLE),
            body,
            reason,
            banner,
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
                Verdict::Fire { .. } => {
                    self.tracks.get_mut(&id).expect("listed").pending_wait = None;
                    out.extend(self.fire(now, id, Reason::Waiting, ctx, None));
                }
                Verdict::Drop => self.tracks.get_mut(&id).expect("listed").pending_wait = None,
                Verdict::Defer => {}
            }
        }
        let mut held: Vec<(SessionId, Reason, AgentKind)> = self
            .tracks
            .iter()
            .filter_map(|(id, t)| {
                let (reason, _, kind) = t.pending_phase.as_ref()?;
                Some((*id, *reason, *kind))
            })
            .collect();
        held.sort_unstable_by_key(|(id, ..)| *id);
        for (id, reason, kind) in held {
            // Judge and announce under the agent it was held with (its switch, its name),
            // whatever the detector says now (it may not know the agent the report named, or
            // see another one); the track's kind is put back after.
            let t = self.tracks.get_mut(&id).expect("listed");
            let now_kind = t.kind.replace(kind);
            match self.verdict(now, id, reason, ctx) {
                Verdict::Fire { .. } => {
                    let t = self.tracks.get_mut(&id).expect("listed");
                    let msg = t.pending_phase.take().and_then(|(_, m, _)| m);
                    out.extend(self.fire(now, id, reason, ctx, msg));
                }
                Verdict::Drop => self.tracks.get_mut(&id).expect("listed").pending_phase = None,
                // Watched when it came due: a Blocked or Error waits for focus to leave (it
                // still lasts, or a change would have cancelled it); the user saw the rest.
                Verdict::Defer => {
                    if ctx.suppresses(id) && !matches!(reason, Reason::Blocked | Reason::Error) {
                        self.tracks.get_mut(&id).expect("listed").pending_phase = None;
                    }
                }
            }
            self.tracks.get_mut(&id).expect("listed").kind = now_kind;
        }
        out
    }

    /// When the app should next call [`Self::poll`], if a time-based wake-up is needed.
    /// Waits and phases held back only by focus have no deadline: poll again on focus change.
    pub fn next_deadline(&self, ctx: Context) -> Option<Instant> {
        let waits = self
            .tracks
            .iter()
            .filter(|(id, _)| !ctx.suppresses(**id) && !self.muted.contains(*id))
            .filter_map(|(_, t)| {
                let since = t.pending_wait?;
                let hold = since + MIN_HOLD;
                let deb = t.last_notified[Reason::Waiting.group()].map(|l| l + DEBOUNCE);
                Some(deb.map_or(hold, |d| d.max(hold)))
            });
        let phases = self
            .tracks
            .iter()
            .filter(|(id, _)| !ctx.suppresses(**id))
            .filter_map(|(_, t)| {
                let (reason, ..) = t.pending_phase.as_ref()?;
                Some(t.last_notified[reason.group()]? + DEBOUNCE)
            });
        waits.chain(phases).min()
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

    /// Every session is gone (a new daemon epoch, whose ids name other sessions): as
    /// [`Self::forget`] for each, the last known agents included.
    pub fn forget_all(&mut self) {
        self.tracks.clear();
        self.muted.clear();
        self.unread.clear();
    }

    /// The session closed: drop its state and unread mark under every worktree key.
    pub fn forget(&mut self, session: SessionId) {
        self.tracks.remove(&session);
        self.muted.remove(&session);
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

    fn ph(session: SessionId, phase: Phase, msg: Option<&str>) -> Event {
        Event::Phase {
            session,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: Some(AgentKind::Claude),
            phase,
            msg: msg.map(Into::into),
        }
    }

    fn notice(session: SessionId, kind: Option<AgentKind>) -> Event {
        Event::Notice {
            session,
            worktree: "/w".into(),
            label: format!("tab{session}"),
            kind,
            text: "build done".into(),
        }
    }

    #[test]
    fn matrix_off_keeps_todays_policy() {
        let (mut p, t0) = pol();
        p.set_matrix(false);
        for phase in [Phase::Working, Phase::Blocked, Phase::Error, Phase::Done] {
            assert!(p.observe(t0, ph(1, phase, Some("x")), BG).is_empty());
        }
        assert!(!p.has_unread("/w"));
        assert!(!p.wants_sound(Phase::Done));
        // State rules are the old ones.
        p.observe(t0, st(1, Running), BG);
        let n = p.observe(t0 + ms(3000), st(1, NoAgent), BG);
        assert_eq!(n[0].body, "feat");
        assert!(p.badge_counts(Phase::Done) && !p.badge_counts(Phase::Working));
    }

    fn on() -> (Policy, Instant) {
        let (mut p, t0) = pol();
        p.set_matrix(true);
        (p, t0)
    }

    #[test]
    fn blocked_notifies_with_msg_body() {
        let (mut p, t0) = on();
        let n = p.observe(t0, ph(1, Phase::Blocked, Some("Allow rm -rf?")), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Blocked);
        assert_eq!(n[0].title, "Claude needs input");
        assert_eq!(n[0].body, "Allow rm -rf?");
        assert_eq!(p.unread_count("/w"), 1);
        let n = p.observe(t0 + ms(20_000), ph(1, Phase::Blocked, None), BG);
        assert_eq!(n[0].body, "feat");
    }

    #[test]
    fn working_silent_by_default_notifies_when_enabled() {
        let (mut p, t0) = on();
        assert!(p.observe(t0, ph(1, Phase::Working, None), BG).is_empty());
        assert!(!p.has_unread("/w"));
        p.config.matrix.working.notify = true;
        let n = p.observe(t0, ph(1, Phase::Working, None), BG);
        assert_eq!(n[0].reason, Reason::Working);
        assert_eq!(n[0].title, "Claude is working");
        assert!(p
            .observe(t0 + ms(2000), ph(1, Phase::Working, None), BG)
            .is_empty());
        p.config.matrix.working.sound = true;
        assert!(p.wants_sound_for(&n[0]));
    }

    #[test]
    fn error_notifies_once_then_debounced() {
        let (mut p, t0) = on();
        let n = p.observe(t0, ph(1, Phase::Error, Some("API 500")), BG);
        assert_eq!(n[0].reason, Reason::Error);
        assert_eq!(n[0].title, "Claude hit an error");
        assert!(p
            .observe(t0 + ms(2000), ph(1, Phase::Error, None), BG)
            .is_empty());
        assert_eq!(
            p.observe(t0 + ms(10_000), ph(1, Phase::Error, None), BG)
                .len(),
            1
        );
    }

    #[test]
    fn done_respects_matrix_switch() {
        let (mut p, t0) = on();
        p.config.matrix.done.notify = false;
        assert!(p.observe(t0, ph(1, Phase::Done, None), BG).is_empty());
        p.observe(t0, st(1, Running), BG);
        assert!(p.observe(t0 + ms(3000), st(1, NoAgent), BG).is_empty());
        p.config.matrix.done.notify = true;
        p.config.matrix.done.badge = false;
        let n = p.observe(t0 + ms(20_000), ph(1, Phase::Done, None), BG);
        assert_eq!(n[0].reason, Reason::Done);
        assert!(!p.has_unread("/w"));
        p.config.matrix.done.sound = true;
        assert!(p.wants_sound(Phase::Done) && !p.wants_sound(Phase::Error));
        p.config.notifications_enabled = false;
        assert!(!p.wants_sound(Phase::Done));
    }

    #[test]
    fn focused_pane_never_notified() {
        let (mut p, t0) = on();
        let focused = Context {
            focused_session: Some(1),
            window_focused: true,
        };
        assert!(p
            .observe(t0, ph(1, Phase::Blocked, None), focused)
            .is_empty());
        assert!(p.observe(t0, ph(1, Phase::Error, None), focused).is_empty());
        assert!(p
            .observe(t0, notice(1, Some(AgentKind::Claude)), focused)
            .is_empty());
        assert!(!p.has_unread("/w"));
    }

    #[test]
    fn notice_agents_only_drops_shell_sessions() {
        let (mut p, t0) = pol();
        p.config.osc_notify = OscNotify::Agents;
        assert!(p.observe(t0, notice(1, None), BG).is_empty());
        let n = p.observe(t0, notice(2, Some(AgentKind::Codex)), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(
            (n[0].title.as_str(), n[0].body.as_str()),
            ("tab2", "build done")
        );
        assert_eq!(n[0].reason, Reason::Notice);
        p.config.osc_notify = OscNotify::All;
        assert_eq!(p.observe(t0, notice(1, None), BG).len(), 1);
        p.config.osc_notify = OscNotify::Off;
        assert!(p
            .observe(t0 + ms(30_000), notice(2, Some(AgentKind::Codex)), BG)
            .is_empty());
    }

    #[test]
    fn notice_flood_is_rate_limited() {
        let (mut p, t0) = pol();
        p.config.osc_notify = OscNotify::All;
        let mut got = 0;
        for i in 0..100u64 {
            let s = i % 3 + 1;
            got += p.observe(t0 + ms(i * 10), notice(s, None), BG).len();
        }
        assert_eq!(got, 3);
        let later = t0 + Duration::from_secs(60);
        let mut got = 0;
        for i in 0..100u64 {
            let s = i % 3 + 1;
            got += p.observe(later + ms(i * 10), notice(s, None), BG).len();
        }
        assert_eq!(got, 3);
        // Global cap: 8 sessions, one notice each, within 60 s.
        let (mut q, t0) = pol();
        q.config.osc_notify = OscNotify::All;
        let sent: usize = (1..=8u64)
            .map(|s| q.observe(t0 + ms(s), notice(s, None), BG).len())
            .sum();
        assert_eq!(sent, NOTICE_GLOBAL_MAX);
    }

    #[test]
    fn state_derived_waiting_and_bell_follow_blocked_row() {
        let (mut p, t0) = on();
        p.config.matrix.blocked.notify = false;
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(5000), st(1, Waiting), BG);
        assert!(p.poll(t0 + ms(9000), BG).is_empty());
        assert!(p
            .observe(t0 + ms(9000), bell(1, "/w", Some(AgentKind::Claude)), BG)
            .is_empty());
        assert!(!p.has_unread("/w"));
    }

    #[test]
    fn notice_obeys_enabled_and_kind_switches() {
        let (mut p, t0) = pol();
        p.config.notifications_enabled = false;
        assert!(p
            .observe(t0, notice(1, Some(AgentKind::Claude)), BG)
            .is_empty());
        p.config.notifications_enabled = true;
        p.config.notify_claude = false;
        assert!(p
            .observe(t0, notice(1, Some(AgentKind::Claude)), BG)
            .is_empty());
        assert_eq!(
            p.observe(t0, notice(2, Some(AgentKind::Codex)), BG).len(),
            1
        );
    }

    /// G43: the per-agent switch also applies to the agent the session was last known as, so
    /// a Claude pane not recognised right now (`kind: None`, `osc_notify` All) stays quiet with
    /// `notify_claude` off. Safe side (owner, D1 review M2): either kind switched off drops it,
    /// so a shell after an agent exits stays under that agent's switch.
    #[test]
    fn notice_obeys_the_switch_of_the_last_known_agent() {
        let (mut p, t0) = pol();
        p.config.osc_notify = OscNotify::All;
        p.config.notify_claude = false;
        p.observe(t0, st(1, Running), BG);
        let unknown = Event::State {
            session: 1,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: None,
            state: NoAgent,
        };
        p.observe(t0 + ms(1000), unknown, BG);
        assert!(p.observe(t0 + ms(2000), notice(1, None), BG).is_empty());
        // Now said to be Codex (on), last known as Claude (off): dropped.
        assert!(p
            .observe(t0 + ms(2000), notice(1, Some(AgentKind::Codex)), BG)
            .is_empty());
        // A shell that never ran an agent still posts.
        assert_eq!(p.observe(t0, notice(2, None), BG).len(), 1);
        p.config.notify_claude = true;
        assert_eq!(p.observe(t0 + ms(3000), notice(1, None), BG).len(), 1);
        // Closed and reused: forgotten.
        p.config.notify_claude = false;
        p.forget(1);
        assert_eq!(p.observe(t0 + ms(30_000), notice(1, None), BG).len(), 1);
    }

    #[test]
    fn focused_notice_does_not_consume_budget() {
        let (mut p, t0) = pol();
        let focused = Context {
            focused_session: Some(1),
            window_focused: true,
        };
        let k = Some(AgentKind::Claude);
        assert!(p.observe(t0, notice(1, k), focused).is_empty());
        assert_eq!(p.observe(t0 + ms(1), notice(1, k), BG).len(), 1);
    }

    #[test]
    fn notice_session_window_expires_at_ten_seconds() {
        let (mut p, t0) = pol();
        let k = Some(AgentKind::Claude);
        assert_eq!(p.observe(t0, notice(1, k), BG).len(), 1);
        assert!(p.observe(t0 + ms(9999), notice(1, k), BG).is_empty());
        assert_eq!(p.observe(t0 + ms(10_000), notice(1, k), BG).len(), 1);
    }

    #[test]
    fn phase_without_kind_is_dropped() {
        let (mut p, t0) = on();
        let e = Event::Phase {
            session: 1,
            worktree: "/w".into(),
            label: "x".into(),
            kind: None,
            phase: Phase::Error,
            msg: None,
        };
        assert!(p.observe(t0, e, BG).is_empty());
    }

    #[test]
    fn notice_works_with_matrix_off_and_follows_blocked_row_when_on() {
        let (mut p, t0) = pol();
        let k = Some(AgentKind::Claude);
        let n = p.observe(t0, notice(1, k), BG);
        assert_eq!(n.len(), 1);
        assert!(p.has_unread("/w") && !p.wants_sound_for(&n[0]));
        p.set_matrix(true);
        p.config.matrix.blocked.badge = false;
        p.config.matrix.blocked.sound = true;
        let n = p.observe(t0 + ms(20_000), notice(2, k), BG);
        assert!(p.wants_sound_for(&n[0]));
        assert_eq!(p.unread_count("/w"), 1); // only session 1 from before
    }

    #[test]
    fn untyped_notice_keeps_tracked_kind_and_text_is_capped() {
        let (mut p, t0) = pol();
        p.config.osc_notify = OscNotify::All;
        p.observe(t0, st(1, Running), BG);
        p.observe(t0, notice(1, None), BG);
        let n = p.observe(t0 + ms(3000), st(1, NoAgent), BG);
        assert_eq!(n[0].title, "Claude finished");
        let long = Event::Notice {
            session: 2,
            worktree: "/w".into(),
            label: "l".repeat(500),
            kind: None,
            text: "é".repeat(500),
        };
        let n = p.observe(t0, long, BG);
        assert_eq!(n[0].title.chars().count(), 128);
        assert_eq!(n[0].body.chars().count(), 256);
    }

    #[test]
    fn muted_session_withholds_detector_and_keeps_its_wait() {
        let (mut p, t0) = on();
        p.set_muted(1, true);
        p.observe(t0, st(1, Running), BG);
        assert!(p.observe(t0 + ms(5000), st(1, Waiting), BG).is_empty());
        // Held, with no deadline (no wake-ups while muted).
        assert!(p.poll(t0 + ms(7000), BG).is_empty());
        assert_eq!(p.next_deadline(BG), None);
        assert!(p
            .observe(t0 + ms(7100), bell(1, "/w", Some(AgentKind::Claude)), BG)
            .is_empty());
        // Handed back while still waiting: the WAIT fires.
        p.set_muted(1, false);
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(6500)));
        let n = p.poll(t0 + ms(7200), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Waiting);
        // A muted run's Done is withheld; the track still follows the states.
        p.set_muted(2, true);
        p.observe(t0, st(2, Running), BG);
        assert!(p.observe(t0 + ms(5000), st(2, NoAgent), BG).is_empty());
        p.set_muted(2, false);
        assert!(p.observe(t0 + ms(5100), st(2, NoAgent), BG).is_empty());
    }

    #[test]
    fn cancel_wait_drops_the_held_wait() {
        let (mut p, t0) = on();
        p.set_muted(1, true);
        p.observe(t0, st(1, Running), BG);
        p.observe(t0 + ms(5000), st(1, Waiting), BG);
        p.cancel_wait(1);
        p.set_muted(1, false);
        assert!(p.poll(t0 + ms(9000), BG).is_empty());
        assert_eq!(p.next_deadline(BG), None);
    }

    /// G10: a phase the debounce holds back is kept and fires when the debounce ends, as WAIT
    /// does.
    #[test]
    fn debounced_phase_fires_when_the_debounce_ends() {
        let (mut p, t0) = on();
        let first = p.observe(t0, ph(1, Phase::Blocked, Some("first")), BG);
        assert_eq!(first.len(), 1);
        p.observe(t0 + ms(1000), ph(1, Phase::Working, None), BG);
        assert!(p
            .observe(t0 + ms(3000), ph(1, Phase::Blocked, Some("second")), BG)
            .is_empty());
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(10_000)));
        assert!(p.poll(t0 + ms(9999), BG).is_empty());
        let n = p.poll(t0 + ms(10_000), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(
            (n[0].reason, n[0].body.as_str()),
            (Reason::Blocked, "second")
        );
        assert_eq!(p.next_deadline(BG), None);
        assert!(p.poll(t0 + ms(30_000), BG).is_empty());
        // The matrix turned off drops what is held.
        p.observe(t0 + ms(31_000), ph(1, Phase::Blocked, None), BG);
        assert!(p
            .observe(t0 + ms(32_000), ph(1, Phase::Blocked, None), BG)
            .is_empty());
        p.set_matrix(false);
        assert_eq!(p.next_deadline(BG), None);
        assert!(p.poll(t0 + ms(60_000), BG).is_empty());
    }

    /// G10: only the last held phase of a session is kept; a phase that does not notify, or
    /// `cancel_phase` (any reported change), drops it.
    #[test]
    fn only_the_last_debounced_phase_is_kept() {
        let (mut p, t0) = on();
        assert_eq!(p.observe(t0, ph(1, Phase::Blocked, None), BG).len(), 1);
        let err = p.observe(t0 + ms(1000), ph(1, Phase::Error, Some("boom")), BG);
        assert_eq!(err.len(), 1);
        assert!(p
            .observe(t0 + ms(2000), ph(1, Phase::Blocked, Some("again")), BG)
            .is_empty());
        assert!(p
            .observe(t0 + ms(3000), ph(1, Phase::Error, Some("worse")), BG)
            .is_empty());
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(11_000)));
        // The Blocked was replaced by the Error.
        assert!(p.poll(t0 + ms(10_000), BG).is_empty());
        let n = p.poll(t0 + ms(11_000), BG);
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].reason, n[0].body.as_str()), (Reason::Error, "worse"));
        // A silent phase (Working is off by default) drops the held one.
        assert_eq!(p.observe(t0, ph(2, Phase::Done, None), BG).len(), 1);
        assert!(p
            .observe(t0 + ms(1000), ph(2, Phase::Done, None), BG)
            .is_empty());
        p.observe(t0 + ms(2000), ph(2, Phase::Working, None), BG);
        // So does cancel_phase.
        assert_eq!(p.observe(t0, ph(3, Phase::Done, None), BG).len(), 1);
        assert!(p
            .observe(t0 + ms(1000), ph(3, Phase::Done, None), BG)
            .is_empty());
        p.cancel_phase(3);
        assert_eq!(p.next_deadline(BG), None);
        assert!(p.poll(t0 + ms(20_000), BG).is_empty());
    }

    /// G10: a held Blocked or Error that is watched when the debounce ends fires once focus
    /// leaves (while it lasts); a held Done the user watched is dropped. A phase held back by
    /// focus alone is not kept here (the core owes Blocked / Error itself).
    #[test]
    fn debounced_phase_watched_at_expiry() {
        let (mut p, t0) = on();
        let watching = |id| Context {
            focused_session: Some(id),
            window_focused: true,
        };
        p.observe(t0, ph(1, Phase::Blocked, None), BG);
        assert!(p
            .observe(t0 + ms(1000), ph(1, Phase::Blocked, Some("b")), BG)
            .is_empty());
        assert!(p.poll(t0 + ms(10_000), watching(1)).is_empty());
        assert_eq!(p.next_deadline(watching(1)), None);
        let n = p.poll(t0 + ms(12_000), BG);
        assert_eq!((n[0].reason, n[0].body.as_str()), (Reason::Blocked, "b"));
        p.observe(t0, ph(2, Phase::Done, None), BG);
        assert!(p
            .observe(t0 + ms(1000), ph(2, Phase::Done, None), BG)
            .is_empty());
        assert!(p.poll(t0 + ms(10_000), watching(2)).is_empty());
        assert!(p.poll(t0 + ms(12_000), BG).is_empty());
        p.observe(t0, ph(3, Phase::Blocked, None), BG);
        assert!(p
            .observe(t0 + ms(1000), ph(3, Phase::Blocked, None), watching(3))
            .is_empty());
        assert!(p.poll(t0 + ms(20_000), BG).is_empty());
    }

    /// G10 fix round 2: a held phase is judged and announced under the agent it was held
    /// with, whatever the detector says when it comes due.
    #[test]
    fn held_phase_is_judged_under_the_kind_it_was_held_with() {
        let (mut p, t0) = on();
        let codex = |session| Event::State {
            session,
            worktree: "/w".into(),
            label: "feat".into(),
            kind: Some(AgentKind::Codex),
            state: Running,
        };
        // Claude switched off after the hold: nothing, though the detector says Codex now.
        assert_eq!(p.observe(t0, ph(1, Phase::Blocked, None), BG).len(), 1);
        assert!(p
            .observe(t0 + ms(1000), ph(1, Phase::Blocked, Some("b")), BG)
            .is_empty());
        p.config.notify_claude = false;
        p.observe(t0 + ms(2000), codex(1), BG);
        assert!(p.poll(t0 + ms(10_000), BG).is_empty());
        // Switched on: it is announced as Claude's.
        p.config.notify_claude = true;
        assert_eq!(p.observe(t0, ph(2, Phase::Blocked, None), BG).len(), 1);
        assert!(p
            .observe(t0 + ms(1000), ph(2, Phase::Blocked, Some("b")), BG)
            .is_empty());
        p.observe(t0 + ms(2000), codex(2), BG);
        let n = p.poll(t0 + ms(10_000), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].title, "Claude needs input");
    }

    #[test]
    fn sound_only_row_yields_without_banner() {
        let (mut p, t0) = on();
        p.config.matrix.blocked.notify = false;
        p.config.matrix.blocked.sound = true;
        let n = p.observe(t0, ph(1, Phase::Blocked, Some("why")), BG);
        assert_eq!(n.len(), 1);
        assert!(!n[0].banner);
        assert!(p.wants_sound_for(&n[0]));
        assert!(!p.has_unread("/w"));
        // Debounced like a banner.
        assert!(p
            .observe(t0 + ms(1000), ph(1, Phase::Blocked, None), BG)
            .is_empty());
        // Focus suppresses it.
        let watched = Context {
            focused_session: Some(2),
            window_focused: true,
        };
        assert!(p
            .observe(t0, ph(2, Phase::Blocked, None), watched)
            .is_empty());
        // Both off: nothing.
        p.config.matrix.blocked.sound = false;
        assert!(p.observe(t0, ph(3, Phase::Blocked, None), BG).is_empty());
        // Banner rows still carry one.
        assert!(p.observe(t0, ph(4, Phase::Error, None), BG)[0].banner);
    }

    /// E2 Mute Tab: a silenced session announces nothing (detector, bell, phase, notice), marks
    /// nothing unread and spends no debounce; its track still follows the states, so it is
    /// announced as usual from its next change after the mute ends. Others are untouched.
    #[test]
    fn silenced_session_announces_nothing_and_keeps_its_track() {
        let (mut p, t0) = on();
        p.set_silenced([1].into_iter().collect());
        assert!(p.is_silenced(1) && !p.is_silenced(2));
        p.observe(t0, st(1, Running), BG);
        assert!(p.observe(t0 + ms(5000), st(1, Waiting), BG).is_empty());
        assert!(p.poll(t0 + ms(7000), BG).is_empty());
        assert!(p
            .observe(t0 + ms(7100), bell(1, "/w", Some(AgentKind::Claude)), BG)
            .is_empty());
        assert!(p
            .observe(t0 + ms(7200), ph(1, Phase::Error, Some("boom")), BG)
            .is_empty());
        assert!(p.observe(t0 + ms(7300), notice(1, None), BG).is_empty());
        assert!(!p.has_unread("/w"));
        // The held WAIT was dropped, not kept for later.
        assert_eq!(p.next_deadline(BG), None);
        // Another session is told as usual.
        assert_eq!(
            p.observe(t0 + ms(7400), ph(2, Phase::Error, None), BG)
                .len(),
            1
        );
        // Unmuted: the next change of session 1 is announced (no debounce was spent).
        p.set_silenced(HashSet::new());
        let n = p.observe(t0 + ms(7500), ph(1, Phase::Error, Some("again")), BG);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].reason, Reason::Error);
    }

    /// E2 with G10: a phase the debounce held is dropped when its session is muted, and is
    /// not released after the mute ends; a phase held while muted is never kept.
    #[test]
    fn muting_drops_a_held_phase() {
        let (mut p, t0) = on();
        assert_eq!(p.observe(t0, ph(1, Phase::Blocked, None), BG).len(), 1);
        assert!(p
            .observe(t0 + ms(1000), ph(1, Phase::Blocked, Some("again")), BG)
            .is_empty());
        assert_eq!(p.next_deadline(BG), Some(t0 + ms(10_000)));
        p.set_silenced([1].into_iter().collect());
        assert_eq!(p.next_deadline(BG), None);
        assert!(p.poll(t0 + ms(10_000), BG).is_empty());
        assert!(p
            .observe(t0 + ms(2000), ph(1, Phase::Error, Some("muted")), BG)
            .is_empty());
        p.set_silenced(HashSet::new());
        assert_eq!(p.next_deadline(BG), None);
        assert!(p.poll(t0 + ms(20_000), BG).is_empty());
    }
}
