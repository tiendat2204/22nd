//! Wires `twenty2nd-notify` to the workspace: session status in, notifications out.
//!
//! Sessions are diffed once per frame ([`NotifyGlue::tick`]); the policy's next deadline is
//! returned to the caller, which schedules a wake-up for it (egui: `request_repaint_after`),
//! never a continuous repaint. Delivery (`osascript`, which can block for seconds) runs on one
//! long-lived worker thread.

use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
#[cfg(any(test, feature = "test-util"))]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_notify::{
    default_notifier, default_power, Context, Event, KeepAwake, Notification, Notifier,
    NotifyConfig, NullNotifier, NullPower, Phase, Policy, PowerBackend,
};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

use crate::features::Features;

/// State behind the status line's notification chip and its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotifyChip {
    /// The power assertion is held right now.
    pub held: bool,
    pub keep_awake: bool,
    pub notifications: bool,
    pub claude: bool,
    pub codex: bool,
}

/// A click in the chip's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusAction {
    KeepAwake,
    Notifications,
    Claude,
    Codex,
}

impl NotifyChip {
    /// The chip menu's rows, top to bottom: (label, on, the action a click sends).
    pub fn menu_items(&self) -> [(&'static str, bool, StatusAction); 4] {
        [
            (
                "Keep awake while agents run",
                self.keep_awake,
                StatusAction::KeepAwake,
            ),
            (
                "Notifications",
                self.notifications,
                StatusAction::Notifications,
            ),
            ("Claude", self.claude, StatusAction::Claude),
            ("Codex", self.codex, StatusAction::Codex),
        ]
    }
}

/// `KeepAwake` over a boxed backend (the trait is foreign, so `Box<dyn _>` cannot impl it).
struct DynPower(Box<dyn PowerBackend + Send>);

impl PowerBackend for DynPower {
    fn acquire(&mut self) -> bool {
        self.0.acquire()
    }
    fn release(&mut self) {
        self.0.release()
    }
}

/// One session as the glue needs it.
#[derive(Clone, PartialEq)]
pub struct SessionFacts {
    pub id: SessionId,
    pub worktree: String,
    pub label: String,
    pub status: AgentStatus,
}

/// One session's program phase as its report gives it (`WorkspaceCore::phase_facts`).
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseFact {
    pub id: SessionId,
    pub worktree: String,
    pub label: String,
    pub kind: Option<AgentKind>,
    /// `None`: the program reported Idle (still a reporting program).
    pub phase: Option<Phase>,
    pub msg: Option<String>,
}

/// One terminal notice (OSC 9 / 777) as the glue needs it (`WorkspaceCore::poll_program`).
#[derive(Debug, Clone, PartialEq)]
pub struct NoticeFact {
    pub id: SessionId,
    pub worktree: String,
    /// The notification's title: the pane's name and its worktree's.
    pub label: String,
    /// The agent the pane runs now (`None`: a plain shell, dropped under `osc_notify` Agents).
    pub kind: Option<AgentKind>,
    /// The notice's text (OSC 777's title and body, or OSC 9's body).
    pub text: String,
}

/// The reported phase already ended the turn the detector's WAIT is about.
fn covers_turn(p: Option<Phase>) -> bool {
    matches!(p, Some(Phase::Done | Phase::Blocked | Phase::Error))
}

/// A session whose program reports (N2).
#[derive(Debug, Clone, Copy)]
struct Reporting {
    phase: Option<Phase>,
    /// When the report last changed (or was first seen).
    changed: Instant,
    /// It has reported Working or Blocked: it speaks for its whole turn, so its phases are
    /// announced and the detector is muted for runs it reports on. A program that only ever
    /// reports Done (the Codex hook) drives the pane status only; the detector announces it.
    live: bool,
}

/// A report change this close before the detector's Running edge still counts for that run
/// (the hook and the screen detector see a turn start at slightly different times).
pub const RUN_GRACE: Duration = Duration::from_secs(2);

/// A terminal notice and a "needs input" banner (detector WAIT or Bell, reported Blocked) of
/// the same session this close together are one event (Codex sends OSC 9 when it asks for
/// approval): the later banner is dropped. Error, Done and sound-only rows never are.
pub const SAME_EVENT: Duration = Duration::from_secs(5);

/// Most notifications waiting for the worker; more are dropped.
const QUEUE_CAP: usize = 8;
/// A notification older than this when the worker reaches it is dropped (stale).
const STALE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Queue {
    items: VecDeque<Queued>,
    /// The settings now in force; checked again right before each delivery.
    config: NotifyConfig,
    closed: bool,
}

struct Queued {
    at: Instant,
    /// The agent the notification is about (`None`: unknown, only the master switch applies).
    kind: Option<AgentKind>,
    n: Notification,
}

fn allowed(c: &NotifyConfig, kind: Option<AgentKind>) -> bool {
    c.notifications_enabled && kind.is_none_or(|k| c.kind_enabled(k))
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// One long-lived worker for `osascript`, which can block. The queue is bounded and never
/// blocks the producer. Settings writes use a separate [`Writer`].
pub struct Delivery {
    shared: Arc<Shared>,
}

impl Delivery {
    fn start(notifier: Box<dyn Notifier + Send>, config: NotifyConfig) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                items: VecDeque::new(),
                config,
                closed: false,
            }),
            wake: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("22nd-notify".into())
            .spawn(move || Self::run(&worker, &*notifier));
        if let Err(e) = spawned {
            eprintln!("22nd: notification worker did not start: {e}");
        }
        Delivery { shared }
    }

    fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Queue> {
        shared.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(shared: &Shared, notifier: &dyn Notifier) {
        loop {
            let item = {
                let mut q = Self::lock(shared);
                while q.items.is_empty() && !q.closed {
                    q = shared.wake.wait(q).unwrap_or_else(|e| e.into_inner());
                }
                if q.closed {
                    return;
                }
                q.items.pop_front()
            };
            let Some(Queued { at, kind, n }) = item else {
                continue;
            };
            if Instant::now().saturating_duration_since(at) > STALE {
                continue;
            }
            // The switches may have changed while this waited behind a slow delivery.
            if !allowed(&Self::lock(shared).config, kind) {
                continue;
            }
            if let Err(e) = notifier.notify(&n) {
                eprintln!("22nd: notification failed: {e}");
            }
        }
    }

    /// Queue `n` (enqueued at `at`, about `kind`). A queued notification of the same session
    /// is replaced; when the queue is full, `n` is dropped.
    pub fn push(&self, at: Instant, kind: Option<AgentKind>, n: Notification) {
        let mut q = Self::lock(&self.shared);
        if !allowed(&q.config, kind) {
            return;
        }
        let item = Queued { at, kind, n };
        if let Some(slot) = q.items.iter_mut().find(|o| o.n.session == item.n.session) {
            *slot = item;
        } else if q.items.len() < QUEUE_CAP {
            q.items.push_back(item);
        } else {
            return;
        }
        drop(q);
        self.shared.wake.notify_one();
    }

    /// Drop everything waiting (not the one being delivered): the daemon epoch changed, so
    /// their session ids may name other sessions now.
    fn drop_queued(&self) {
        Self::lock(&self.shared).items.clear();
    }

    /// New settings: queued items they now forbid are purged.
    fn set_config(&self, config: NotifyConfig) {
        let mut q = Self::lock(&self.shared);
        q.items.retain(|i| allowed(&config, i.kind));
        q.config = config;
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        Self::lock(&self.shared).closed = true;
        self.shared.wake.notify_all();
    }
}

/// Writes `notify.json` on its own thread, so a stuck `osascript` never holds a settings
/// change back. Only the latest pending value is written.
struct WriterState {
    pending: Option<(PathBuf, NotifyConfig)>,
    busy: bool,
    closed: bool,
}

/// How long dropping the glue waits for the last settings write.
const FLUSH_WAIT: Duration = Duration::from_millis(500);

pub struct Writer {
    shared: Arc<(Mutex<WriterState>, Condvar)>,
}

impl Writer {
    fn start() -> Self {
        let shared = Arc::new((
            Mutex::new(WriterState {
                pending: None,
                busy: false,
                closed: false,
            }),
            Condvar::new(),
        ));
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("22nd-notify-settings".into())
            .spawn(move || {
                let (m, cv) = &*worker;
                loop {
                    let job = {
                        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
                        while st.pending.is_none() && !st.closed {
                            st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                        let job = st.pending.take();
                        if job.is_none() {
                            return;
                        }
                        st.busy = true;
                        job
                    };
                    if let Some((root, cfg)) = job {
                        if let Err(e) = cfg.save(&root) {
                            eprintln!("22nd: saving notify settings failed: {e}");
                        }
                    }
                    m.lock().unwrap_or_else(|e| e.into_inner()).busy = false;
                    cv.notify_all();
                }
            });
        if let Err(e) = spawned {
            eprintln!("22nd: settings writer did not start: {e}");
        }
        Writer { shared }
    }

    fn save(&self, root: PathBuf, cfg: NotifyConfig) {
        let (m, cv) = &*self.shared;
        m.lock().unwrap_or_else(|e| e.into_inner()).pending = Some((root, cfg));
        cv.notify_all();
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let (m, cv) = &*self.shared;
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.closed = true;
        cv.notify_all();
        // Flush the latest write, but never hang shutdown on a stuck disk.
        let _ = cv.wait_timeout_while(st, FLUSH_WAIT, |s| s.pending.is_some() || s.busy);
    }
}

pub struct NotifyGlue {
    writer: Writer,
    /// The agent each session last ran, so a Done after the agent exits still has a kind.
    kinds: HashMap<SessionId, AgentKind>,
    delivery: Delivery,
    /// Sessions as last built from the view, and what they were built under.
    facts: Vec<SessionFacts>,
    facts_key: Option<u64>,
    policy: Policy,
    keep: KeepAwake<DynPower>,
    /// Where `notify.json` lives; `None` never saves.
    root: Option<PathBuf>,
    seen: HashMap<SessionId, AgentStatus>,
    last_ctx: Option<Context>,
    /// Sessions whose program reports (N2, `Features::program_status`).
    phases: HashMap<SessionId, Reporting>,
    /// The detector's last Running edge per session (the start of its current run).
    run_start: HashMap<SessionId, Instant>,
    /// Blocked / Error phases held back because the user watched the pane; announced when
    /// the focus moves while the phase lasts.
    owed: HashSet<SessionId>,
    last_phase_ctx: Option<Context>,
    /// Sounds for delivered notifications, one per phase, until [`Self::take_sounds`].
    sounds: Vec<Phase>,
    /// `Features::program_status`: phases and the matrix apply.
    program: bool,
    /// `Features::osc_notices`: terminal notices are announced.
    osc: bool,
    /// With `osc`: when each session's last notice banner, and last Waiting / Blocked / Bell
    /// banner, was released (see [`SAME_EVENT`]).
    last_notice: HashMap<SessionId, Instant>,
    last_state: HashMap<SessionId, Instant>,
}

impl NotifyGlue {
    /// The real thing for this platform (osascript and IOKit on macOS, stand-ins on Windows
    /// until W4), config from `root`.
    pub fn start(root: &Path) -> Self {
        Self::new(
            NotifyConfig::load(root),
            Some(root.to_owned()),
            default_notifier(),
            default_power(),
        )
    }

    /// Does nothing observable (tests and views before `main` installs the real one).
    pub fn inert() -> Self {
        Self::new(
            NotifyConfig::default(),
            None,
            Box::new(NullNotifier),
            Box::new(NullPower),
        )
    }

    pub fn new(
        config: NotifyConfig,
        root: Option<PathBuf>,
        notifier: Box<dyn Notifier + Send>,
        power: Box<dyn PowerBackend + Send>,
    ) -> Self {
        let delivery = Delivery::start(notifier, config.clone());
        let keep = KeepAwake::new(DynPower(power), config.keep_awake);
        NotifyGlue {
            policy: Policy::new(config),
            keep,
            delivery,
            writer: Writer::start(),
            kinds: HashMap::new(),
            facts: Vec::new(),
            facts_key: None,
            root,
            seen: HashMap::new(),
            last_ctx: None,
            phases: HashMap::new(),
            run_start: HashMap::new(),
            owed: HashSet::new(),
            last_phase_ctx: None,
            sounds: Vec::new(),
            program: false,
            osc: false,
            last_notice: HashMap::new(),
            last_state: HashMap::new(),
        }
    }

    /// True when the cached facts still describe `sessions` under `key` (no allocation).
    pub fn facts_current<'a>(
        &self,
        key: u64,
        mut sessions: impl ExactSizeIterator<Item = (SessionId, &'a str, &'a AgentStatus)>,
    ) -> bool {
        self.facts_key == Some(key)
            && self.facts.len() == sessions.len()
            && self.facts.iter().all(|f| {
                sessions
                    .next()
                    .is_some_and(|(id, tag, st)| f.id == id && f.worktree == tag && f.status == *st)
            })
    }

    /// Replace the cached facts, built under `key`.
    pub fn set_facts(&mut self, key: u64, facts: Vec<SessionFacts>) {
        self.facts_key = Some(key);
        self.facts = facts;
    }

    /// `tick` over the cached facts; returns the policy's next deadline, as `tick` does.
    pub fn tick_cached(
        &mut self,
        now: Instant,
        focused_session: Option<SessionId>,
        selected: Option<&str>,
        window_focused: bool,
    ) -> Option<Instant> {
        let facts = std::mem::take(&mut self.facts);
        let deadline = self.tick(now, &facts, focused_session, selected, window_focused);
        self.facts = facts;
        deadline
    }

    pub fn has_unread(&self, worktree: &str) -> bool {
        self.policy.has_unread(worktree)
    }

    /// A new daemon epoch: its ids name other sessions, so nothing known about the old ones
    /// carries over (the policy's tracks and last known agents, kinds, phases, keep-awake),
    /// even if the new sessions are listed under the same ids before the next `tick`.
    pub fn forget_sessions(&mut self) {
        for id in std::mem::take(&mut self.seen).into_keys() {
            self.keep.set_running(id, false);
        }
        self.policy.forget_all();
        self.kinds.clear();
        self.facts.clear();
        self.facts_key = None;
        self.phases.clear();
        self.run_start.clear();
        self.owed.clear();
        self.last_notice.clear();
        self.last_state.clear();
    }

    pub fn chip(&self) -> NotifyChip {
        let c = &self.policy.config;
        NotifyChip {
            held: self.keep.is_held(),
            keep_awake: c.keep_awake,
            notifications: c.notifications_enabled,
            claude: c.notify_claude,
            codex: c.notify_codex,
        }
    }

    /// The whole config as it is (the gpui Settings' Notifications page draws from it).
    pub fn config(&self) -> &NotifyConfig {
        &self.policy.config
    }

    /// Change the settings, apply them at once and save them.
    pub fn update_config(&mut self, f: impl FnOnce(&mut NotifyConfig)) {
        f(&mut self.policy.config);
        self.keep.set_enabled(self.policy.config.keep_awake);
        self.delivery.set_config(self.policy.config.clone());
        if let Some(root) = &self.root {
            // Written by its own thread, off the UI thread; rapid toggles keep the latest.
            self.writer.save(root.clone(), self.policy.config.clone());
        }
    }

    /// The Rex-adopt features in force (from `WorkspaceCore::set_features` and `set_notify`):
    /// the per-state matrix applies with `program_status`. Off ([`Features::NONE`], the egui
    /// app): the policy's rules as before, and nothing the phases kept survives.
    pub fn set_features(&mut self, f: &Features) {
        self.program = f.program_status;
        self.osc = f.osc_notices;
        if !self.osc {
            self.last_notice.clear();
            self.last_state.clear();
        }
        self.policy.set_matrix(f.program_status);
        if !f.program_status {
            let ids: Vec<SessionId> = self.phases.keys().copied().collect();
            for id in ids {
                // What was held while muted belonged to the reports, now gone.
                if self.policy.is_muted(id) {
                    self.policy.cancel_wait(id);
                }
                self.policy.set_muted(id, false);
            }
            self.phases.clear();
            self.run_start.clear();
            self.owed.clear();
            self.last_phase_ctx = None;
            self.sounds.clear();
        }
    }

    /// Whether the detector's announcements of `id` are withheld: a live reporter whose
    /// report changed since the detector's current run started (less [`RUN_GRACE`]). A run
    /// the report did not follow (the program crashed, its hooks are gone, a Done-only
    /// reporter) is the detector's to announce.
    fn muted(&self, id: SessionId) -> bool {
        self.phases.get(&id).is_some_and(|r| {
            r.live
                && self
                    .run_start
                    .get(&id)
                    .is_none_or(|s| r.changed + RUN_GRACE >= *s)
        })
    }

    /// The last reported phase of `id` (`None`: Idle, or not reporting).
    fn reported(&self, id: SessionId) -> Option<Phase> {
        self.phases.get(&id).and_then(|r| r.phase)
    }

    /// Mute or hand back `id`. A WAIT held while muted is dropped on hand-back when the last
    /// reported phase (`last`) already covered the turn (Done, Blocked, Error): the report
    /// announced it, and releasing the WAIT then (on /clear, an epoch change, hours later)
    /// would be a late duplicate. After Working or Idle it is kept: the report never said
    /// the turn ended.
    fn set_mute(&mut self, id: SessionId, muted: bool, last: Option<Phase>) {
        if !muted && self.policy.is_muted(id) && covers_turn(last) {
            self.policy.cancel_wait(id);
        }
        self.policy.set_muted(id, muted);
    }

    /// Before `tick` (whose poll releases phases the debounce held): drop the held phase of
    /// every session whose report changed since, or that no longer reports, so a phase is
    /// never announced on the tick its report already left. `tick_phases` still sees and
    /// handles the change itself. A no-op unless [`Self::set_features`] turned
    /// `program_status` on.
    pub fn settle_phases(&mut self, facts: &[PhaseFact]) {
        if !self.program {
            return;
        }
        for (&id, r) in &self.phases {
            if facts
                .iter()
                .find(|f| f.id == id)
                .is_none_or(|f| f.phase != r.phase)
            {
                self.policy.cancel_phase(id);
            }
        }
    }

    /// Program phases (`WorkspaceCore::phase_facts`, called from `notify_tick` only with
    /// `Features::program_status`; a no-op unless [`Self::set_features`] turned it on). A
    /// change of a live reporter's phase is announced by the matrix (Blocked / Error with the
    /// program's message) and drops the detector's held WAIT for it; the first phase seen of
    /// a session is not a change. While muted (see `muted`) the detector's Waiting, Bell and
    /// Done of that session are withheld by the policy, whose track still follows the states:
    /// one change is never announced twice, and a session handed back while waiting still
    /// gets its WAIT. A phase the debounce held back is announced when it ends (`tick` polls)
    /// unless the report changes first (G10). Returns the policy's next deadline (a hand-back
    /// can make a held WAIT due, a held phase is due when its debounce ends).
    pub fn tick_phases(
        &mut self,
        now: Instant,
        facts: &[PhaseFact],
        focused_session: Option<SessionId>,
        window_focused: bool,
    ) -> Option<Instant> {
        if !self.program {
            return None;
        }
        let ctx = Context {
            focused_session,
            window_focused,
        };
        let watched = |id: SessionId| window_focused && focused_session == Some(id);
        let ctx_changed = self.last_phase_ctx.is_some_and(|c| c != ctx);
        self.last_phase_ctx = Some(ctx);
        let mut out = Vec::new();
        let mut live = HashSet::with_capacity(facts.len());
        for f in facts {
            live.insert(f.id);
            let kind = f.kind.or_else(|| self.kinds.get(&f.id).copied());
            if let Some(k) = kind {
                self.kinds.insert(f.id, k);
            }
            let is_live = matches!(f.phase, Some(Phase::Working | Phase::Blocked));
            let changed = match self.phases.get_mut(&f.id) {
                None => {
                    self.phases.insert(
                        f.id,
                        Reporting {
                            phase: f.phase,
                            changed: now,
                            live: is_live,
                        },
                    );
                    false
                }
                Some(r) if r.phase != f.phase => {
                    r.phase = f.phase;
                    r.changed = now;
                    r.live |= is_live;
                    true
                }
                Some(_) => false,
            };
            let reporter = self.phases[&f.id].live;
            if changed {
                self.owed.remove(&f.id);
                // A phase the debounce held is no longer the current one (G10).
                self.policy.cancel_phase(f.id);
                if reporter {
                    // Any reported change (Idle included) speaks for the turn the detector's
                    // held WAIT is about.
                    self.policy.cancel_wait(f.id);
                }
            }
            let (Some(phase), true) = (f.phase, reporter) else {
                continue;
            };
            let retry = !changed && ctx_changed && self.owed.contains(&f.id) && !watched(f.id);
            if !changed && !retry {
                continue;
            }
            let got = self.policy.observe(
                now,
                Event::Phase {
                    session: f.id,
                    worktree: f.worktree.clone(),
                    label: f.label.clone(),
                    kind,
                    phase,
                    msg: f.msg.clone(),
                },
                ctx,
            );
            if got.is_empty()
                && watched(f.id)
                && matches!(phase, Phase::Blocked | Phase::Error)
                && !self.policy.is_silenced(f.id)
            {
                self.owed.insert(f.id);
            } else {
                self.owed.remove(&f.id);
            }
            out.extend(got);
        }
        let gone: Vec<SessionId> = self
            .phases
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        for id in gone {
            let last = self.reported(id);
            self.phases.remove(&id);
            self.policy.cancel_phase(id);
            self.set_mute(id, false, last);
        }
        self.owed.retain(|id| live.contains(id));
        for f in facts {
            let m = self.muted(f.id);
            self.set_mute(f.id, m, f.phase);
        }
        self.deliver(now, out);
        self.policy.next_deadline(ctx)
    }

    /// Terminal notices (OSC 9 / 777, from `WorkspaceCore::poll_program`), announced through
    /// the policy's notice rules: `osc_notify` (Off, Agents: only panes running an agent,
    /// All), the switches, the watched pane dropped, and the rate limits (one per session per
    /// 10 s, six a minute in all). A no-op unless [`Self::set_features`] turned
    /// `osc_notices` on.
    pub fn notices(
        &mut self,
        now: Instant,
        facts: Vec<NoticeFact>,
        focused_session: Option<SessionId>,
        window_focused: bool,
    ) {
        if !self.osc {
            return;
        }
        let ctx = Context {
            focused_session,
            window_focused,
        };
        let mut out = Vec::new();
        for f in facts {
            out.extend(self.policy.observe(
                now,
                Event::Notice {
                    session: f.id,
                    worktree: f.worktree,
                    label: f.label,
                    kind: f.kind,
                    text: f.text,
                },
                ctx,
            ));
        }
        self.deliver(now, out);
    }

    /// Queue `out` for delivery, and their sounds. A sound is queued for every notification
    /// the policy released whose row wants one, banner or not; the delivery worker may still
    /// drop the banner (stale, queue full, switched off since): the sound then plays without
    /// it. Accepted: both report the same event, and the sound is never played for an event
    /// the policy held back.
    fn deliver(&mut self, now: Instant, out: Vec<Notification>) {
        for n in out {
            if self.same_event(now, &n) {
                continue;
            }
            if self.policy.wants_sound_for(&n) {
                let phase = n.reason.phase().unwrap_or(Phase::Blocked);
                if !self.sounds.contains(&phase) {
                    self.sounds.push(phase);
                }
            }
            if n.banner {
                let kind = self.kinds.get(&n.session).copied();
                self.delivery.push(now, kind, n);
            }
        }
    }

    /// With `osc_notices`: whether banner `n` repeats an event of its session already
    /// announced by the other path within [`SAME_EVENT`] (a notice after a Waiting, Blocked
    /// or Bell banner, or the other way round); otherwise it is recorded. Without
    /// `osc_notices` nothing is recorded or dropped.
    fn same_event(&mut self, now: Instant, n: &Notification) -> bool {
        use twenty2nd_notify::Reason as R;
        // Only banners, and only "needs input" (Waiting, Blocked, Bell) against a notice:
        // an Error, a Done or a sound-only row is never one event with a notice.
        if !self.osc || !n.banner {
            return false;
        }
        let recent = |t: &Instant| now.saturating_duration_since(*t) < SAME_EVENT;
        self.last_notice.retain(|_, t| recent(t));
        self.last_state.retain(|_, t| recent(t));
        let (other, own) = match n.reason {
            R::Notice => (&self.last_state, &mut self.last_notice),
            R::Waiting | R::Blocked | R::Bell => (&self.last_notice, &mut self.last_state),
            R::Done | R::Error | R::Working => return false,
        };
        if other.contains_key(&n.session) {
            return true;
        }
        own.insert(n.session, now);
        false
    }

    /// The sessions of muted tabs (`WorkspaceCore`'s Mute Tab): from now on nothing of
    /// theirs is announced (phase, notice, detector, bell), sounded or marked unread. Their
    /// states are still followed. Copied only when it changed. Nothing seen while muted is
    /// owed: a session muted or unmuted here leaves `owed`, so focus leaving it later brings
    /// no late banner.
    pub fn set_silenced(&mut self, sessions: &HashSet<SessionId>) {
        if self.policy.silenced() != sessions {
            let old = self.policy.silenced();
            self.owed
                .retain(|id| !old.contains(id) && !sessions.contains(id));
            self.policy.set_silenced(sessions.clone());
        }
    }

    /// Drop the notifications still waiting for the delivery worker (the frontend, when the
    /// daemon epoch changes: their session ids may name other sessions in the new one).
    pub fn drop_queued(&self) {
        self.delivery.drop_queued();
    }

    /// The sounds owed since the last call, at most one per phase (the frontend plays them;
    /// none unless the matrix's `sound` switch is on, which it is not by default).
    pub fn take_sounds(&mut self) -> Vec<Phase> {
        std::mem::take(&mut self.sounds)
    }

    /// The Dock badge: of `counts` (`WorkspaceCore::phase_counts`: blocked, error,
    /// done-unseen, working), the sum of the phases whose `badge` switch is on.
    pub fn badge(&self, counts: [u32; 4]) -> u32 {
        [Phase::Blocked, Phase::Error, Phase::Done, Phase::Working]
            .into_iter()
            .zip(counts)
            .filter(|(p, _)| self.policy.badge_counts(*p))
            .map(|(_, n)| n)
            .sum()
    }

    /// Feed the current sessions, focus and time, and deliver what the policy releases.
    /// Returns the policy's next deadline (a WAIT hold ending, a debounce): the caller wakes
    /// the UI then and ticks again.
    pub fn tick(
        &mut self,
        now: Instant,
        sessions: &[SessionFacts],
        focused_session: Option<SessionId>,
        selected: Option<&str>,
        window_focused: bool,
    ) -> Option<Instant> {
        let ctx = Context {
            focused_session,
            window_focused,
        };
        let mut out = Vec::new();
        let mut live = HashSet::new();
        for s in sessions {
            live.insert(s.id);
            if let Some(k) = s.status.agent {
                self.kinds.insert(s.id, k);
            }
            let prev = self.seen.insert(s.id, s.status);
            let kind = s.status.agent;
            let was = prev.map(|p| p.state == AgentState::Running);
            let is = s.status.state == AgentState::Running;
            if was != Some(is) {
                self.keep.set_running(s.id, is);
            }
            if self.program {
                if is && was != Some(true) {
                    self.run_start.insert(s.id, now);
                }
                let m = self.muted(s.id);
                let last = self.reported(s.id);
                self.set_mute(s.id, m, last);
            }
            out.extend(self.policy.observe(
                now,
                Event::State {
                    session: s.id,
                    worktree: s.worktree.clone(),
                    label: s.label.clone(),
                    kind,
                    state: s.status.state,
                },
                ctx,
            ));
            // A WAIT edge while muted after the report already ended the turn (Done,
            // Blocked, Error) is the same event seen late: not held for a hand-back.
            if self.program
                && s.status.state == AgentState::Waiting
                && prev.is_none_or(|p| p.state != AgentState::Waiting)
                && self.policy.is_muted(s.id)
                && covers_turn(self.reported(s.id))
            {
                self.policy.cancel_wait(s.id);
            }
            if prev.is_some_and(|p| !p.attention) && s.status.attention {
                out.extend(self.policy.observe(
                    now,
                    Event::Bell {
                        session: s.id,
                        worktree: s.worktree.clone(),
                        label: s.label.clone(),
                        kind,
                    },
                    ctx,
                ));
            }
        }
        let gone: Vec<SessionId> = self
            .seen
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        for id in gone {
            self.seen.remove(&id);
            self.run_start.remove(&id);
            self.policy.forget(id);
            self.keep.set_running(id, false);
        }
        if window_focused {
            if let Some(wt) = selected {
                self.policy.focus_worktree(wt);
            }
        }
        let due = self.policy.next_deadline(ctx).is_some_and(|d| d <= now);
        if due || self.last_ctx != Some(ctx) {
            out.extend(self.policy.poll(now, ctx));
        }
        self.last_ctx = Some(ctx);
        self.deliver(now, out);
        self.kinds.retain(|id, _| live.contains(id));
        self.policy.next_deadline(ctx)
    }
}

/// Test doubles: nothing here posts a notification or holds a power assertion.
#[cfg(any(test, feature = "test-util"))]
pub mod fakes {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use twenty2nd_notify::FakeNotifier;

    pub struct SharedNotifier(pub Arc<FakeNotifier>);

    impl Notifier for SharedNotifier {
        fn notify(&self, n: &Notification) -> io::Result<()> {
            self.0.notify(n)
        }
    }

    pub struct FakePower(pub Arc<AtomicBool>);

    impl PowerBackend for FakePower {
        fn acquire(&mut self) -> bool {
            self.0.store(true, Ordering::SeqCst);
            true
        }
        fn release(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    pub struct Rig {
        pub glue: NotifyGlue,
        pub notifier: Arc<FakeNotifier>,
        pub power: Arc<AtomicBool>,
    }

    pub fn rig() -> Rig {
        let notifier = Arc::new(FakeNotifier::default());
        let power = Arc::new(AtomicBool::new(false));
        let glue = NotifyGlue::new(
            NotifyConfig::default(),
            None,
            Box::new(SharedNotifier(Arc::clone(&notifier))),
            Box::new(FakePower(Arc::clone(&power))),
        );
        Rig {
            glue,
            notifier,
            power,
        }
    }

    /// Wait for the worker thread to have delivered `n` notifications (or time out).
    pub fn wait_sent(notifier: &FakeNotifier, n: usize) -> usize {
        let end = Instant::now() + Duration::from_secs(10);
        while notifier.sent.lock().unwrap().len() < n && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        // A little longer, so an unexpected extra delivery would show.
        std::thread::sleep(Duration::from_millis(30));
        notifier.sent.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn chip_menu_items_follow_the_chip() {
        let chip = NotifyChip {
            held: false,
            keep_awake: true,
            notifications: false,
            claude: true,
            codex: false,
        };
        let items = chip.menu_items();
        let labels: Vec<&str> = items.iter().map(|i| i.0).collect();
        assert_eq!(
            labels,
            [
                "Keep awake while agents run",
                "Notifications",
                "Claude",
                "Codex"
            ]
        );
        assert_eq!(
            items.map(|i| (i.1, i.2)),
            [
                (true, StatusAction::KeepAwake),
                (false, StatusAction::Notifications),
                (true, StatusAction::Claude),
                (false, StatusAction::Codex),
            ]
        );
    }

    use super::fakes::*;
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use twenty2nd_proto::AgentKind;

    fn facts(state: AgentState, attention: bool) -> Vec<SessionFacts> {
        vec![SessionFacts {
            id: 7,
            worktree: "/r/x".into(),
            label: "x".into(),
            status: AgentStatus {
                agent: Some(AgentKind::Claude),
                state,
                attention,
            },
        }]
    }

    /// RUN at t0, WAIT at t0+2s; returns the time after the 1.5 s WAIT hold.
    fn run_then_wait(r: &mut Rig, focused: Option<SessionId>, win: bool) {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        r.glue.tick(
            at(0),
            &facts(AgentState::Running, false),
            focused,
            None,
            win,
        );
        r.glue.tick(
            at(2),
            &facts(AgentState::Waiting, false),
            focused,
            None,
            win,
        );
        r.glue.tick(
            at(4),
            &facts(AgentState::Waiting, false),
            focused,
            None,
            win,
        );
    }

    /// Review Focus 5: the hold expiring must still wake the frontend, so `tick` reports when.
    #[test]
    fn notify_tick_reports_hold_deadline() {
        let mut r = rig();
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(2);
        // RUN with nothing due yet: no deadline.
        let running = r
            .glue
            .tick(t0, &facts(AgentState::Running, false), None, None, false);
        assert_eq!(running, None);
        // WAIT in an unfocused window: the hold ends `MIN_HOLD` after the WAIT was seen.
        let waiting = r
            .glue
            .tick(t1, &facts(AgentState::Waiting, false), None, None, false);
        assert_eq!(waiting, Some(t1 + twenty2nd_notify::policy::MIN_HOLD));
        // The cached path reports the same deadline.
        r.glue.set_facts(1, facts(AgentState::Waiting, false));
        assert_eq!(
            r.glue.tick_cached(t1, None, None, false),
            Some(t1 + twenty2nd_notify::policy::MIN_HOLD)
        );
    }

    #[test]
    fn unfocused_window_gets_one_notification_after_the_hold() {
        let mut r = rig();
        run_then_wait(&mut r, Some(7), false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert!(r.glue.has_unread("/r/x"));
    }

    #[test]
    fn focused_session_is_never_notified() {
        let mut r = rig();
        run_then_wait(&mut r, Some(7), true);
        // Nothing is due: no delivery to wait for, only a pause long enough to show a wrong one.
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(r.notifier.sent.lock().unwrap().len(), 0);
        assert!(!r.glue.has_unread("/r/x"));
    }

    #[test]
    fn focus_change_releases_a_held_wait() {
        let mut r = rig();
        run_then_wait(&mut r, Some(7), true);
        // The user looks away: the still-waiting session now notifies.
        let t = Instant::now() + Duration::from_secs(6);
        r.glue
            .tick(t, &facts(AgentState::Waiting, false), None, None, true);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    #[test]
    fn bell_rising_edge_notifies_once() {
        let mut r = rig();
        let t0 = Instant::now();
        let tick = |r: &mut Rig, s: u64, att: bool| {
            r.glue.tick(
                t0 + Duration::from_secs(s),
                &facts(AgentState::Running, att),
                None,
                None,
                false,
            )
        };
        tick(&mut r, 0, false);
        tick(&mut r, 1, true);
        tick(&mut r, 2, true);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    #[test]
    fn keep_awake_follows_run_and_closing() {
        let mut r = rig();
        let t = Instant::now();
        r.glue
            .tick(t, &facts(AgentState::Running, false), None, None, true);
        assert!(r.power.load(Ordering::SeqCst));
        assert!(r.glue.chip().held);
        r.glue
            .tick(t, &facts(AgentState::Waiting, false), None, None, true);
        assert!(!r.power.load(Ordering::SeqCst));
        r.glue
            .tick(t, &facts(AgentState::Running, false), None, None, true);
        assert!(r.power.load(Ordering::SeqCst));
        // The session closes: the assertion goes.
        r.glue.tick(t, &[], None, None, true);
        assert!(!r.power.load(Ordering::SeqCst));
    }

    #[test]
    fn keep_awake_toggle_releases() {
        let mut r = rig();
        r.glue.tick(
            Instant::now(),
            &facts(AgentState::Running, false),
            None,
            None,
            true,
        );
        assert!(r.power.load(Ordering::SeqCst));
        r.glue.update_config(|c| c.keep_awake = false);
        assert!(!r.power.load(Ordering::SeqCst));
        assert!(!r.glue.chip().keep_awake);
    }

    /// Blocks every notification until `open` is set.
    struct Gate {
        open: Arc<(Mutex<bool>, Condvar)>,
        sent: Arc<Mutex<Vec<Notification>>>,
        /// Set once the worker is inside `notify` (past its last config check).
        inside: Inside,
    }

    type Inside = Arc<std::sync::atomic::AtomicBool>;

    impl Notifier for Gate {
        fn notify(&self, n: &Notification) -> io::Result<()> {
            self.inside.store(true, Ordering::SeqCst);
            let (m, cv) = &*self.open;
            let mut g = m.lock().unwrap();
            while !*g {
                g = cv.wait(g).unwrap();
            }
            self.sent.lock().unwrap().push(n.clone());
            Ok(())
        }
    }

    /// Waits (generously: only a failure takes long) until the worker has taken the queued
    /// item out of the queue and is inside the closed gate; items pushed and settings changed
    /// after this point act on what comes behind it, whatever the machine's load. (Out of
    /// the queue alone is not enough: the worker checks the settings once more before the
    /// gate, and a change landing in between would drop the blocker.)
    fn wait_taken(d: &Delivery, inside: &Inside) {
        let end = Instant::now() + Duration::from_secs(10);
        while !Delivery::lock(&d.shared).items.is_empty() || !inside.load(Ordering::SeqCst) {
            assert!(Instant::now() < end, "the worker never took the item");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits until `n` notifications were delivered, then a little longer so an unexpected
    /// extra delivery would show.
    fn settle_sent(sent: &Mutex<Vec<Notification>>, n: usize) -> usize {
        let end = Instant::now() + Duration::from_secs(10);
        while sent.lock().unwrap().len() < n && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        sent.lock().unwrap().len()
    }

    fn note(session: SessionId, body: &str) -> Notification {
        Notification {
            session,
            worktree: "/w".into(),
            title: "t".into(),
            body: body.into(),
            reason: twenty2nd_notify::Reason::Waiting,
            banner: true,
        }
    }

    #[test]
    fn delivery_is_bounded_coalesced_and_never_blocks_the_producer() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        // The worker takes session 0 and blocks inside the notifier.
        d.push(now, None, note(0, "first"));
        wait_taken(&d, &inside);
        let t = Instant::now();
        for s in 1..=30 {
            d.push(now, None, note(s, "x"));
        }
        // Same session replaces the queued one.
        d.push(now, None, note(1, "newer"));
        // The gate is shut: a push that waited for the worker would never return.
        assert!(t.elapsed() < Duration::from_secs(10), "producer blocked");
        assert_eq!(Delivery::lock(&d.shared).items.len(), QUEUE_CAP);
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
        let end = Instant::now() + Duration::from_secs(10);
        while sent.lock().unwrap().len() < 1 + QUEUE_CAP && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        let got = sent.lock().unwrap().clone();
        assert_eq!(got.len(), 1 + QUEUE_CAP);
        assert!(got.iter().any(|n| n.body == "newer"));
        assert_eq!(got.iter().filter(|n| n.session == 1).count(), 1);
    }

    #[test]
    fn stale_notifications_are_dropped() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let old = Instant::now()
            .checked_sub(STALE + Duration::from_secs(5))
            .expect("monotonic clock far enough from its origin");
        d.push(Instant::now(), None, note(0, "blocker"));
        wait_taken(&d, &inside);
        d.push(old, None, note(1, "stale"));
        d.push(Instant::now(), None, note(2, "fresh"));
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
        let end = Instant::now() + Duration::from_secs(10);
        while sent.lock().unwrap().len() < 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        settle_sent(&sent, 2);
        let bodies: Vec<String> = sent
            .lock()
            .unwrap()
            .iter()
            .map(|n| n.body.clone())
            .collect();
        assert_eq!(bodies, ["blocker", "fresh"]);
    }

    #[test]
    fn config_saves_off_thread_and_keeps_the_latest() {
        let dir = crate::test_env::tempdir();
        let mut r = rig();
        r.glue.root = Some(dir.path().to_owned());
        r.glue.update_config(|c| c.notify_codex = false);
        r.glue.update_config(|c| c.notify_claude = false);
        drop(r.glue); // flushes the pending save
        let end = Instant::now() + Duration::from_secs(10);
        let mut cfg = NotifyConfig::load(dir.path());
        while cfg.notify_claude && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            cfg = NotifyConfig::load(dir.path());
        }
        assert!(!cfg.notify_claude && !cfg.notify_codex);
    }

    #[test]
    fn cached_facts_match_only_while_unchanged() {
        let mut r = rig();
        let f = facts(AgentState::Running, false);
        r.glue.set_facts(1, f.clone());
        let same = |g: &NotifyGlue, key, f: &[SessionFacts]| {
            g.facts_current(
                key,
                f.iter().map(|x| (x.id, x.worktree.as_str(), &x.status)),
            )
        };
        assert!(same(&r.glue, 1, &f));
        assert!(!same(&r.glue, 2, &f));
        let g = facts(AgentState::Waiting, false);
        assert!(!same(&r.glue, 1, &g));
        assert!(!same(&r.glue, 1, &[]));
    }

    type OpenGate = Arc<(Mutex<bool>, Condvar)>;
    type SentLog = Arc<Mutex<Vec<Notification>>>;

    fn gate() -> (OpenGate, SentLog, Inside, Gate) {
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let inside = Inside::default();
        let g = Gate {
            open: Arc::clone(&open),
            sent: Arc::clone(&sent),
            inside: Arc::clone(&inside),
        };
        (open, sent, inside, g)
    }

    fn release(open: &(Mutex<bool>, Condvar)) {
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
    }

    #[test]
    fn turning_a_tool_off_purges_its_queued_items() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Codex), note(0, "blocker"));
        wait_taken(&d, &inside);
        d.push(now, Some(AgentKind::Claude), note(1, "claude"));
        d.push(now, Some(AgentKind::Codex), note(2, "codex"));
        let off = NotifyConfig {
            notify_claude: false,
            ..NotifyConfig::default()
        };
        d.set_config(off);
        release(&open);
        settle_sent(&sent, 2);
        let bodies: Vec<String> = sent
            .lock()
            .unwrap()
            .iter()
            .map(|n| n.body.clone())
            .collect();
        assert_eq!(bodies, ["blocker", "codex"]);
    }

    /// FU1 (G3 follow-up 2): what waits in the queue when the daemon epoch changes is
    /// dropped (its session ids belong to the old epoch); the one being delivered is not.
    #[test]
    fn drop_queued_forgets_what_waits() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Claude), note(0, "blocker"));
        wait_taken(&d, &inside);
        d.push(now, Some(AgentKind::Claude), note(1, "old epoch"));
        d.push(now, Some(AgentKind::Claude), note(2, "old epoch too"));
        d.drop_queued();
        release(&open);
        assert_eq!(settle_sent(&sent, 1), 1);
        d.push(Instant::now(), Some(AgentKind::Claude), note(3, "new"));
        assert_eq!(settle_sent(&sent, 2), 2);
    }

    #[test]
    fn the_master_switch_purges_everything_queued() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Claude), note(0, "blocker"));
        wait_taken(&d, &inside);
        d.push(now, Some(AgentKind::Claude), note(1, "queued"));
        d.set_config(NotifyConfig {
            notifications_enabled: false,
            ..NotifyConfig::default()
        });
        release(&open);
        assert_eq!(settle_sent(&sent, 1), 1);
    }

    #[test]
    fn the_worker_rechecks_the_config_before_delivering() {
        let (open, sent, inside, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Claude), note(0, "blocker"));
        wait_taken(&d, &inside);
        d.push(now, Some(AgentKind::Claude), note(1, "queued"));
        // Take the item out of the queue as the worker would, then flip the switch.
        d.set_config(NotifyConfig {
            notify_claude: false,
            ..NotifyConfig::default()
        });
        assert!(!allowed(
            &Delivery::lock(&d.shared).config,
            Some(AgentKind::Claude)
        ));
        release(&open);
        assert_eq!(settle_sent(&sent, 1), 1);
    }

    #[test]
    fn settings_reach_disk_even_while_delivery_is_blocked() {
        let dir = crate::test_env::tempdir();
        let (open, _sent, inside, g) = gate();
        let mut glue = NotifyGlue::new(
            NotifyConfig::default(),
            Some(dir.path().to_owned()),
            Box::new(g),
            Box::new(NullPower),
        );
        // Park the worker inside the notifier.
        glue.delivery.push(Instant::now(), None, note(0, "blocker"));
        wait_taken(&glue.delivery, &inside);
        glue.update_config(|c| c.notify_codex = false);
        let t = Instant::now();
        drop(glue);
        // The worker is stuck in the shut gate: a drop that waited for it would never return.
        assert!(t.elapsed() < Duration::from_secs(10), "drop hung");
        assert!(!NotifyConfig::load(dir.path()).notify_codex);
        release(&open);
    }

    #[test]
    fn queued_kind_comes_from_the_session_even_after_the_agent_exits() {
        let mut r = rig();
        r.glue.tick(
            Instant::now(),
            &facts(AgentState::Running, false),
            None,
            None,
            false,
        );
        assert_eq!(r.glue.kinds.get(&7), Some(&AgentKind::Claude));
        r.glue.tick(Instant::now(), &[], None, None, false);
        assert!(r.glue.kinds.is_empty());
    }

    // --- Program phases (N2) ---

    fn program() -> Features {
        Features {
            program_status: true,
            ..Features::NONE
        }
    }

    fn phase_rig() -> Rig {
        let mut r = rig();
        r.glue.set_features(&program());
        r
    }

    fn fact(id: SessionId, phase: Option<Phase>, msg: Option<&str>) -> PhaseFact {
        PhaseFact {
            id,
            worktree: "/r/x".into(),
            label: "x".into(),
            kind: Some(AgentKind::Claude),
            phase,
            msg: msg.map(str::to_owned),
        }
    }

    /// One `tick_phases` per entry, a second apart, in an unfocused window.
    fn phases(r: &mut Rig, t0: Instant, steps: &[Vec<PhaseFact>]) {
        for (i, f) in steps.iter().enumerate() {
            r.glue
                .tick_phases(t0 + Duration::from_secs(i as u64), f, None, false);
        }
    }

    fn sent(r: &Rig) -> Vec<Notification> {
        r.notifier.sent.lock().unwrap().clone()
    }

    #[test]
    fn blocked_phase_notifies_with_msg() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        phases(
            &mut r,
            t0,
            &[
                vec![fact(7, Some(Phase::Working), None)],
                vec![fact(7, Some(Phase::Blocked), Some("Allow Bash?"))],
                // Still blocked: no second notification.
                vec![fact(7, Some(Phase::Blocked), Some("Allow Bash?"))],
            ],
        );
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        let n = &sent(&r)[0];
        assert_eq!(n.session, 7);
        assert_eq!(n.title, "Claude needs input");
        assert_eq!(n.body, "Allow Bash?");
        assert_eq!(n.reason, twenty2nd_notify::Reason::Blocked);
        assert!(r.glue.has_unread("/r/x"));
    }

    #[test]
    fn first_report_of_a_session_does_not_notify() {
        // Attaching to a session that is already blocked is not a change.
        let mut r = phase_rig();
        phases(
            &mut r,
            Instant::now(),
            &[vec![fact(7, Some(Phase::Blocked), Some("old"))]],
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
    }

    #[test]
    fn matrix_switches_respected() {
        let mut r = phase_rig();
        r.glue.update_config(|c| {
            c.matrix.blocked.notify = false;
            c.matrix.working.notify = true;
        });
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        r.glue
            .tick_phases(at(0), &[fact(7, None, None)], None, false);
        let step = |r: &mut Rig, s: u64, p: Phase, msg: Option<&str>| {
            r.glue
                .tick_phases(at(s), &[fact(7, Some(p), msg)], None, false);
        };
        step(&mut r, 1, Phase::Blocked, Some("hidden"));
        step(&mut r, 2, Phase::Working, None);
        // (Delivery keeps only the latest queued item of a session: let each one through.)
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        step(&mut r, 3, Phase::Error, Some("boom"));
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        r.glue.update_config(|c| c.matrix.done.notify = false);
        step(&mut r, 4, Phase::Done, None);
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        let got: Vec<_> = sent(&r).iter().map(|n| n.reason).collect();
        assert_eq!(
            got,
            [
                twenty2nd_notify::Reason::Working,
                twenty2nd_notify::Reason::Error
            ]
        );
        assert_eq!(sent(&r)[1].title, "Claude hit an error");
        assert_eq!(sent(&r)[1].body, "boom");
    }

    #[test]
    fn sounds_coalesce_and_default_off() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let both = |p: Option<Phase>| vec![fact(7, p, None), fact(8, p, None)];
        phases(
            &mut r,
            t0,
            &[both(Some(Phase::Working)), both(Some(Phase::Blocked))],
        );
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        // Off by default.
        assert!(r.glue.take_sounds().is_empty());
        r.glue.update_config(|c| {
            c.matrix.error.sound = true;
            c.matrix.done.sound = true;
        });
        r.glue.tick_phases(
            t0 + Duration::from_secs(2),
            &both(Some(Phase::Error)),
            None,
            false,
        );
        assert_eq!(wait_sent(&r.notifier, 4), 4);
        r.glue.tick_phases(
            t0 + Duration::from_secs(3),
            &both(Some(Phase::Done)),
            None,
            false,
        );
        assert_eq!(wait_sent(&r.notifier, 6), 6);
        // Two sessions each: one sound per phase.
        assert_eq!(r.glue.take_sounds(), [Phase::Error, Phase::Done]);
        assert!(r.glue.take_sounds().is_empty());
    }

    #[test]
    fn suppressed_notification_plays_no_sound() {
        let mut r = phase_rig();
        r.glue.update_config(|c| c.matrix.blocked.sound = true);
        let t0 = Instant::now();
        // The user watches the pane: no notification, so no sound.
        r.glue
            .tick_phases(t0, &[fact(7, Some(Phase::Working), None)], Some(7), true);
        r.glue.tick_phases(
            t0 + Duration::from_secs(1),
            &[fact(7, Some(Phase::Blocked), None)],
            Some(7),
            true,
        );
        assert!(r.glue.take_sounds().is_empty());
    }

    #[test]
    fn badge_counts_only_enabled_phases() {
        let mut r = phase_rig();
        // [blocked, error, done, working]; Working is off by default.
        assert_eq!(r.glue.badge([2, 1, 3, 4]), 6);
        r.glue.update_config(|c| c.matrix.error.badge = false);
        assert_eq!(r.glue.badge([2, 1, 3, 4]), 5);
        r.glue.update_config(|c| c.matrix.working.badge = true);
        assert_eq!(r.glue.badge([2, 1, 3, 4]), 9);
        assert_eq!(r.glue.badge([0; 4]), 0);
    }

    #[test]
    fn blocked_while_watched_notifies_once_focus_leaves() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let f = |p| [fact(7, Some(p), Some("why"))];
        r.glue.tick_phases(t0, &f(Phase::Working), Some(7), true);
        r.glue.tick_phases(
            t0 + Duration::from_secs(1),
            &f(Phase::Blocked),
            Some(7),
            true,
        );
        r.glue.tick_phases(
            t0 + Duration::from_secs(2),
            &f(Phase::Blocked),
            Some(7),
            true,
        );
        std::thread::sleep(Duration::from_millis(100));
        assert!(sent(&r).is_empty());
        // The user looks away while it is still blocked.
        r.glue
            .tick_phases(t0 + Duration::from_secs(3), &f(Phase::Blocked), None, true);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        // Owed only once.
        r.glue.tick_phases(
            t0 + Duration::from_secs(4),
            &f(Phase::Blocked),
            Some(7),
            true,
        );
        r.glue
            .tick_phases(t0 + Duration::from_secs(20), &f(Phase::Blocked), None, true);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    /// G10: a phase change inside the debounce is announced when the debounce ends (time
    /// stepped through `tick` and `tick_phases`); any reported change, Idle included, drops
    /// what is held.
    #[test]
    fn debounced_phase_is_announced_when_the_debounce_ends() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let run = facts(AgentState::Running, false);
        let step = |r: &mut Rig, ms: u64, phase: Option<Phase>, msg: Option<&str>| {
            r.glue.tick(at(ms), &run, None, None, false);
            r.glue
                .tick_phases(at(ms), &[fact(7, phase, msg)], None, false)
        };
        step(&mut r, 0, Some(Phase::Working), None);
        step(&mut r, 1_000, Some(Phase::Blocked), Some("first"));
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        step(&mut r, 2_000, Some(Phase::Working), None);
        let deadline = step(&mut r, 3_000, Some(Phase::Blocked), Some("second"));
        assert_eq!(deadline, Some(at(11_000)));
        step(&mut r, 10_999, Some(Phase::Blocked), Some("second"));
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        step(&mut r, 11_000, Some(Phase::Blocked), Some("second"));
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        assert_eq!(sent(&r)[1].reason, twenty2nd_notify::Reason::Blocked);
        assert_eq!(sent(&r)[1].body, "second");
        // Held again, then the report goes Idle: nothing is announced late.
        step(&mut r, 12_000, Some(Phase::Working), None);
        let held = step(&mut r, 13_000, Some(Phase::Blocked), Some("third"));
        assert_eq!(held, Some(at(21_000)));
        assert_eq!(step(&mut r, 14_000, None, None), None);
        step(&mut r, 25_000, None, None);
        assert_eq!(wait_sent(&r.notifier, 2), 2);
    }

    /// G10 fix round 1 (review I1): the detector does not know the agent (`agent: None`, every
    /// `tick` touches the track with no kind) and only the report names it: the held phase
    /// still posts when the debounce ends, under the report's kind.
    #[test]
    fn held_phase_posts_when_only_the_report_names_the_agent() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut unknown = facts(AgentState::NoAgent, false);
        unknown[0].status.agent = None;
        let step = |r: &mut Rig, ms: u64, phase: Option<Phase>| {
            r.glue.tick(at(ms), &unknown, None, None, false);
            r.glue
                .tick_phases(at(ms), &[fact(7, phase, Some("why"))], None, false)
        };
        step(&mut r, 0, Some(Phase::Working));
        step(&mut r, 1_000, Some(Phase::Blocked));
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        step(&mut r, 2_000, Some(Phase::Working));
        assert_eq!(step(&mut r, 3_000, Some(Phase::Blocked)), Some(at(11_000)));
        step(&mut r, 11_000, Some(Phase::Blocked));
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        let n = &sent(&r)[1];
        assert_eq!(n.reason, twenty2nd_notify::Reason::Blocked);
        assert_eq!(n.title, "Claude needs input");
    }

    /// G10 fix round 1 (review M3): a session that stops reporting while a phase is held
    /// (its fact goes) drops what is held.
    #[test]
    fn held_phase_goes_when_the_session_stops_reporting() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let run = facts(AgentState::Running, false);
        let step = |r: &mut Rig, ms: u64, f: &[PhaseFact]| {
            r.glue.tick(at(ms), &run, None, None, false);
            r.glue.tick_phases(at(ms), f, None, false)
        };
        step(&mut r, 0, &[fact(7, Some(Phase::Working), None)]);
        step(&mut r, 1_000, &[fact(7, Some(Phase::Blocked), None)]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        step(&mut r, 2_000, &[fact(7, Some(Phase::Working), None)]);
        let held = step(&mut r, 3_000, &[fact(7, Some(Phase::Blocked), None)]);
        assert_eq!(held, Some(at(11_000)));
        assert_eq!(step(&mut r, 4_000, &[]), None);
        step(&mut r, 20_000, &[]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    /// N1 note: a reported Done and the detector's Done (agent exit after a long run) must not
    /// both notify, however far apart they are.
    #[test]
    fn reported_and_detected_done_notify_once() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let run = facts(AgentState::Running, false);
        // The detector sees a long run; then the program starts reporting.
        r.glue.tick(at(0), &run, None, None, false);
        r.glue.tick(at(5), &run, None, None, false);
        r.glue
            .tick_phases(at(5), &[fact(7, Some(Phase::Working), None)], None, false);
        r.glue.tick(at(6), &run, None, None, false);
        r.glue
            .tick_phases(at(6), &[fact(7, Some(Phase::Done), None)], None, false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        // Much later the agent exits: its Done stays, the detector says NoAgent.
        let done = [fact(7, Some(Phase::Done), None)];
        r.glue.tick(at(60), &run, None, None, false);
        r.glue.tick_phases(at(60), &done, None, false);
        r.glue.tick(
            at(61),
            &facts(AgentState::NoAgent, false),
            None,
            None,
            false,
        );
        r.glue.tick_phases(at(61), &done, None, false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        // Back on the detector: a fresh run that ends in a wait notifies as before.
        r.glue.tick(at(70), &run, None, None, false);
        r.glue.tick(
            at(80),
            &facts(AgentState::Waiting, false),
            None,
            None,
            false,
        );
        r.glue.tick(
            at(82),
            &facts(AgentState::Waiting, false),
            None,
            None,
            false,
        );
        assert_eq!(wait_sent(&r.notifier, 2), 2);
    }

    #[test]
    fn detector_wait_of_a_reporting_session_is_not_announced_twice() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        r.glue
            .tick(at(0), &facts(AgentState::Running, false), None, None, false);
        r.glue
            .tick_phases(at(0), &[fact(7, Some(Phase::Working), None)], None, false);
        r.glue
            .tick(at(5), &facts(AgentState::Waiting, false), None, None, false);
        r.glue
            .tick_phases(at(5), &[fact(7, Some(Phase::Blocked), None)], None, false);
        for s in [7, 20, 40] {
            r.glue
                .tick(at(s), &facts(AgentState::Waiting, false), None, None, false);
            r.glue
                .tick_phases(at(s), &[fact(7, Some(Phase::Blocked), None)], None, false);
        }
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent(&r)[0].reason, twenty2nd_notify::Reason::Blocked);
    }

    /// The egui app never sets features: phases are ignored, no sound is queued, and the
    /// detector path is exactly as before (the tests above it run with `Features::NONE`).
    #[test]
    fn egui_glue_unchanged_without_features() {
        let mut r = rig();
        r.glue.set_features(&Features::NONE);
        r.glue.update_config(|c| c.matrix.blocked.sound = true);
        let t0 = Instant::now();
        phases(
            &mut r,
            t0,
            &[
                vec![fact(7, Some(Phase::Working), None)],
                vec![fact(7, Some(Phase::Blocked), Some("x"))],
            ],
        );
        run_then_wait(&mut r, None, false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent(&r)[0].reason, twenty2nd_notify::Reason::Waiting);
        assert!(r.glue.take_sounds().is_empty());
        // Turning the features off again drops what the phases kept.
        let mut r = phase_rig();
        r.glue.update_config(|c| c.matrix.blocked.sound = true);
        phases(
            &mut r,
            t0,
            &[
                vec![fact(7, Some(Phase::Working), None)],
                vec![fact(7, Some(Phase::Blocked), None)],
            ],
        );
        r.glue.set_features(&Features::NONE);
        assert!(r.glue.take_sounds().is_empty());
        assert!(r.glue.phases.is_empty());
    }

    // --- Fix round 1: muting by run, hand-back, sound-only rows ---

    fn both(r: &mut Rig, s: u64, t0: Instant, st: AgentState, f: &[PhaseFact]) -> Option<Instant> {
        let at = t0 + Duration::from_secs(s);
        r.glue.tick(at, &facts(st, false), None, None, false);
        r.glue.tick_phases(at, f, None, false)
    }

    #[test]
    fn done_only_reporter_keeps_the_detector() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let done = [fact(7, Some(Phase::Done), None)];
        let idle = [fact(7, None, None)];
        both(&mut r, 0, t0, AgentState::Running, &done);
        both(&mut r, 5, t0, AgentState::Waiting, &done);
        both(&mut r, 7, t0, AgentState::Waiting, &idle);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent(&r)[0].reason, twenty2nd_notify::Reason::Waiting);
        both(&mut r, 20, t0, AgentState::Running, &idle);
        both(&mut r, 30, t0, AgentState::NoAgent, &done);
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        // The detector's Done; the reported Done announced nothing.
        assert_eq!(sent(&r)[1].reason, twenty2nd_notify::Reason::Done);
        assert_eq!(sent(&r)[1].body, "x");
    }

    #[test]
    fn sticky_done_after_a_crash_leaves_later_runs_to_the_detector() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        let done = [fact(7, Some(Phase::Done), None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 10, t0, AgentState::Running, &done);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        // The agent crashed later; its Done stays. A new run the report does not follow:
        both(&mut r, 100, t0, AgentState::NoAgent, &done);
        both(&mut r, 200, t0, AgentState::Running, &done);
        both(&mut r, 210, t0, AgentState::Waiting, &done);
        both(&mut r, 212, t0, AgentState::Waiting, &done);
        assert_eq!(wait_sent(&r.notifier, 2), 2);
        assert_eq!(sent(&r)[1].reason, twenty2nd_notify::Reason::Waiting);
    }

    #[test]
    fn hook_stop_right_after_detector_waiting_notifies_once() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let working = [fact(7, Some(Phase::Working), None)];
        let done = [fact(7, Some(Phase::Done), None)];
        let step = |r: &mut Rig, ms: u64, st: AgentState, f: &[PhaseFact]| {
            r.glue.tick(at(ms), &facts(st, false), None, None, false);
            r.glue.tick_phases(at(ms), f, None, false);
        };
        step(&mut r, 0, AgentState::Running, &[fact(7, None, None)]);
        step(&mut r, 500, AgentState::Running, &working);
        step(&mut r, 5_000, AgentState::Waiting, &working);
        step(&mut r, 5_500, AgentState::Waiting, &done);
        for ms in [7_000, 20_000, 40_000] {
            step(&mut r, ms, AgentState::Waiting, &done);
        }
        // Handed back much later (the report goes): the WAIT the Done covered stays quiet.
        step(&mut r, 41_000, AgentState::Waiting, &[]);
        step(&mut r, 42_000, AgentState::Waiting, &[]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent(&r)[0].reason, twenty2nd_notify::Reason::Done);
    }

    #[test]
    fn hand_back_while_waiting_still_fires() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 5, t0, AgentState::Waiting, &working);
        both(&mut r, 7, t0, AgentState::Waiting, &working);
        std::thread::sleep(Duration::from_millis(100));
        assert!(sent(&r).is_empty());
        // The report goes (live records dropped) while the detector still says Waiting: the
        // held WAIT is due at once.
        let due = both(&mut r, 8, t0, AgentState::Waiting, &[]);
        assert!(due.is_some_and(|d| d <= t0 + Duration::from_secs(8)));
        both(&mut r, 8, t0, AgentState::Waiting, &[]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent(&r)[0].reason, twenty2nd_notify::Reason::Waiting);
    }

    fn osc_rig() -> Rig {
        let mut r = rig();
        r.glue.set_features(&Features {
            program_status: true,
            osc_notices: true,
            ..Features::NONE
        });
        r
    }

    fn notice_at(r: &mut Rig, at: Instant, id: SessionId) {
        r.glue.notices(
            at,
            vec![NoticeFact {
                id,
                worktree: "/r/x".into(),
                label: "x".into(),
                kind: Some(AgentKind::Claude),
                text: "Approval requested".into(),
            }],
            None,
            false,
        );
    }

    fn sent_reasons(r: &Rig) -> Vec<(SessionId, twenty2nd_notify::Reason)> {
        sent(r).iter().map(|n| (n.session, n.reason)).collect()
    }

    fn phase_at(r: &mut Rig, at: Instant, id: SessionId, phase: Phase) {
        r.glue
            .tick_phases(at, &[fact(id, Some(phase), Some("why"))], None, false);
    }

    /// FU1 round 1: an Error is never the same event as a notice, either way round; a
    /// Blocked the notice swallowed does not swallow the Error after it.
    #[test]
    fn notice_and_error_are_both_told() {
        use twenty2nd_notify::Reason as R;
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        // Notice, then Error.
        let mut r = osc_rig();
        phase_at(&mut r, at(0), 7, Phase::Working);
        notice_at(&mut r, at(1), 7);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        phase_at(&mut r, at(2), 7, Phase::Error);
        assert_eq!(wait_sent(&r.notifier, 2), 2, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Notice), (7, R::Error)]);
        // Error, then notice.
        let mut r = osc_rig();
        phase_at(&mut r, at(0), 7, Phase::Working);
        phase_at(&mut r, at(1), 7, Phase::Error);
        // (Delivered before the next: the queue keeps one item per session.)
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        notice_at(&mut r, at(2), 7);
        assert_eq!(wait_sent(&r.notifier, 2), 2, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Error), (7, R::Notice)]);
    }

    #[test]
    fn notice_then_blocked_then_error_is_notice_and_error() {
        use twenty2nd_notify::Reason as R;
        let mut r = osc_rig();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        phase_at(&mut r, at(0), 7, Phase::Working);
        notice_at(&mut r, at(1), 7);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        phase_at(&mut r, at(2), 7, Phase::Blocked);
        phase_at(&mut r, at(3), 7, Phase::Error);
        assert_eq!(wait_sent(&r.notifier, 2), 2, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Notice), (7, R::Error)]);
    }

    /// FU1 round 1: a sound-only Blocked (no banner) neither swallows the notice's banner
    /// nor is swallowed by it (its sound still plays).
    #[test]
    fn sound_only_row_and_a_notice_do_not_swallow_each_other() {
        use twenty2nd_notify::Reason as R;
        let mut r = osc_rig();
        r.glue.update_config(|c| {
            c.matrix.blocked.notify = false;
            c.matrix.blocked.sound = true;
        });
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        // Sound-only Blocked, then the notice.
        phase_at(&mut r, at(0), 7, Phase::Working);
        phase_at(&mut r, at(1), 7, Phase::Blocked);
        assert_eq!(r.glue.take_sounds(), [Phase::Blocked]);
        notice_at(&mut r, at(2), 7);
        assert_eq!(wait_sent(&r.notifier, 1), 1, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Notice)]);
        // The notice, then sound-only Blocked: the sound still plays.
        let mut r = osc_rig();
        r.glue.update_config(|c| {
            c.matrix.blocked.notify = false;
            c.matrix.blocked.sound = true;
        });
        phase_at(&mut r, at(0), 7, Phase::Working);
        notice_at(&mut r, at(1), 7);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        phase_at(&mut r, at(2), 7, Phase::Blocked);
        assert_eq!(r.glue.take_sounds(), [Phase::Blocked]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    /// FU1 round 1: turning `osc_notices` off forgets what was announced: a Blocked right
    /// after it comes back on is told.
    #[test]
    fn osc_off_forgets_the_recent_announcements() {
        use twenty2nd_notify::Reason as R;
        let mut r = osc_rig();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        phase_at(&mut r, at(0), 7, Phase::Working);
        notice_at(&mut r, at(1), 7);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        r.glue.set_features(&program());
        r.glue.set_features(&Features {
            program_status: true,
            osc_notices: true,
            ..Features::NONE
        });
        phase_at(&mut r, at(2), 7, Phase::Blocked);
        assert_eq!(wait_sent(&r.notifier, 2), 2, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Notice), (7, R::Blocked)]);
    }

    /// FU1 round 1: a WAIT the reports held (muted) and released on hand-back is the same
    /// event as the agent's notice just before it: one banner.
    #[test]
    fn handed_back_wait_after_a_notice_is_one_banner() {
        use twenty2nd_notify::Reason as R;
        let mut r = osc_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 5, t0, AgentState::Waiting, &working);
        both(&mut r, 7, t0, AgentState::Waiting, &working);
        notice_at(&mut r, t0 + Duration::from_secs(7), 7);
        // The report goes while the detector still says Waiting: the held WAIT is due.
        both(&mut r, 8, t0, AgentState::Waiting, &[]);
        both(&mut r, 8, t0, AgentState::Waiting, &[]);
        assert_eq!(wait_sent(&r.notifier, 1), 1, "{:?}", sent_reasons(&r));
        assert_eq!(sent_reasons(&r), [(7, R::Notice)]);
    }

    #[test]
    fn unread_dot_survives_a_session_starting_to_report() {
        let mut r = phase_rig();
        run_then_wait(&mut r, None, false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert!(r.glue.has_unread("/r/x"));
        r.glue.tick_phases(
            Instant::now() + Duration::from_secs(5),
            &[fact(7, Some(Phase::Working), None)],
            None,
            false,
        );
        assert!(r.glue.has_unread("/r/x"));
    }

    #[test]
    fn sound_only_row_plays_without_a_banner() {
        let mut r = phase_rig();
        r.glue.update_config(|c| {
            c.matrix.blocked.notify = false;
            c.matrix.blocked.sound = true;
        });
        phases(
            &mut r,
            Instant::now(),
            &[
                vec![fact(7, Some(Phase::Working), None)],
                vec![fact(7, Some(Phase::Blocked), Some("why"))],
            ],
        );
        assert_eq!(r.glue.take_sounds(), [Phase::Blocked]);
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
        assert!(!r.glue.has_unread("/r/x"));
    }

    // --- Fix round 2: held WAITs the report already covered ---

    fn reasons(r: &Rig) -> Vec<twenty2nd_notify::Reason> {
        sent(r).iter().map(|n| n.reason).collect()
    }

    #[test]
    fn wait_after_reported_done_never_fires_late() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        let done = [fact(7, Some(Phase::Done), None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 30, t0, AgentState::Running, &done);
        both(&mut r, 31, t0, AgentState::Waiting, &done);
        both(&mut r, 40, t0, AgentState::Waiting, &done);
        // An hour later the report is cleared (/clear, a new epoch): nothing more.
        let due = both(&mut r, 3600, t0, AgentState::Waiting, &[]);
        assert_eq!(due, None);
        both(&mut r, 3601, t0, AgentState::Waiting, &[]);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(reasons(&r), [twenty2nd_notify::Reason::Done]);
    }

    #[test]
    fn reported_idle_drops_the_held_wait() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        let idle = [fact(7, None, None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 5, t0, AgentState::Waiting, &working);
        both(&mut r, 6, t0, AgentState::Waiting, &idle);
        both(&mut r, 3600, t0, AgentState::Waiting, &[]);
        both(&mut r, 3601, t0, AgentState::Waiting, &[]);
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
    }

    #[test]
    fn features_off_drops_the_held_waits() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let working = [fact(7, Some(Phase::Working), None)];
        both(&mut r, 0, t0, AgentState::Running, &working);
        both(&mut r, 5, t0, AgentState::Waiting, &working);
        r.glue.set_features(&Features::NONE);
        let at = t0 + Duration::from_secs(10);
        assert_eq!(
            r.glue
                .tick(at, &facts(AgentState::Waiting, false), None, None, false),
            None
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
    }

    /// E2 Mute Tab: the silenced sessions (a muted tab's panes) get no banner, no sound and
    /// no unread mark, from a phase, a notice, the detector or the bell; the others do.
    #[test]
    fn silenced_sessions_get_no_banner_sound_or_unread() {
        use twenty2nd_notify::Reason as R;
        let muted: HashSet<SessionId> = [7].into_iter().collect();
        let mut r = osc_rig();
        r.glue.update_config(|c| {
            c.matrix.blocked.sound = true;
            c.matrix.error.sound = true;
        });
        r.glue.set_silenced(&muted);
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let step = |r: &mut Rig, s: u64, a: Phase, b: Phase| {
            let f = [
                fact(7, Some(a), Some("why")),
                fact(8, Some(b), Some("boom")),
            ];
            r.glue.tick_phases(at(s), &f, None, false);
        };
        step(&mut r, 0, Phase::Working, Phase::Working);
        step(&mut r, 1, Phase::Blocked, Phase::Working);
        notice_at(&mut r, at(2), 7);
        step(&mut r, 3, Phase::Error, Phase::Working);
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty(), "{:?}", sent_reasons(&r));
        assert!(r.glue.take_sounds().is_empty());
        assert!(!r.glue.has_unread("/r/x"));
        // The other session is told, with its sound.
        step(&mut r, 4, Phase::Error, Phase::Error);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert_eq!(sent_reasons(&r), [(8, R::Error)]);
        assert_eq!(r.glue.take_sounds(), [Phase::Error]);
        // The detector and the bell (no program reports: the policy as egui runs it).
        let mut r = rig();
        r.glue.set_silenced(&muted);
        run_then_wait(&mut r, None, false);
        let at = Instant::now() + Duration::from_secs(10);
        r.glue
            .tick(at, &facts(AgentState::Waiting, true), None, None, false);
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
        assert!(!r.glue.has_unread("/r/x"));
        // Unmuted: the next WAIT is told as usual.
        r.glue.set_silenced(&HashSet::new());
        run_then_wait(&mut r, None, false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    /// E2 M3: a Blocked seen while muted and watched is not owed: unmuted, focus leaving
    /// does not bring a late banner for it.
    #[test]
    fn unmute_owes_nothing_seen_while_muted() {
        let mut r = phase_rig();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let muted: HashSet<SessionId> = [7].into_iter().collect();
        r.glue.set_silenced(&muted);
        r.glue
            .tick_phases(at(0), &[fact(7, Some(Phase::Working), None)], Some(7), true);
        r.glue.tick_phases(
            at(1),
            &[fact(7, Some(Phase::Blocked), Some("why"))],
            Some(7),
            true,
        );
        r.glue.set_silenced(&HashSet::new());
        // Focus leaves while it is still Blocked.
        r.glue.tick_phases(
            at(2),
            &[fact(7, Some(Phase::Blocked), Some("why"))],
            None,
            true,
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(sent(&r).is_empty());
    }
}
