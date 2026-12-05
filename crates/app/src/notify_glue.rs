//! Wires `twenty2nd-notify` into the workspace view: session status in, notifications out.
//!
//! This is a child of `workspace_view` so it can read the view's state. Sessions are
//! diffed once per frame ([`WorkspaceView::notify_tick`]); the policy's deadline is
//! scheduled with `request_repaint_after`, never a continuous repaint. Delivery
//! (`osascript`, which can block for seconds) runs on one long-lived worker thread.

use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
#[cfg(test)]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use twenty2nd_notify::{
    default_notifier, default_power, Context, Event, KeepAwake, Notification, Notifier,
    NotifyConfig, NullNotifier, NullPower, Policy, PowerBackend,
};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

use super::{dir_name, is_provisional, tag_of, WorkspaceView};
use crate::status_line::{NotifyChip, StatusAction};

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
        }
    }

    /// True when the cached facts still describe `sessions` under `key` (no allocation).
    fn facts_current<'a>(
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

    fn set_facts(&mut self, key: u64, facts: Vec<SessionFacts>) {
        self.facts_key = Some(key);
        self.facts = facts;
    }

    /// `tick` over the cached facts.
    fn tick_cached(
        &mut self,
        egui_ctx: &egui::Context,
        now: Instant,
        focused_session: Option<SessionId>,
        selected: Option<&str>,
        window_focused: bool,
    ) {
        let facts = std::mem::take(&mut self.facts);
        self.tick(
            egui_ctx,
            now,
            &facts,
            focused_session,
            selected,
            window_focused,
        );
        self.facts = facts;
    }

    pub fn has_unread(&self, worktree: &str) -> bool {
        self.policy.has_unread(worktree)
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

    /// Feed the current sessions, focus and time; deliver what the policy releases and
    /// schedule the next deadline.
    pub fn tick(
        &mut self,
        egui_ctx: &egui::Context,
        now: Instant,
        sessions: &[SessionFacts],
        focused_session: Option<SessionId>,
        selected: Option<&str>,
        window_focused: bool,
    ) {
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
            let was = prev.map(|p| p.state == AgentState::Running);
            let is = s.status.state == AgentState::Running;
            if was != Some(is) {
                self.keep.set_running(s.id, is);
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
        for n in out {
            let kind = self.kinds.get(&n.session).copied();
            self.delivery.push(now, kind, n);
        }
        self.kinds.retain(|id, _| live.contains(id));
        if let Some(d) = self.policy.next_deadline(ctx) {
            egui_ctx.request_repaint_after(d.saturating_duration_since(now));
        }
    }
}

impl WorkspaceView {
    pub fn set_notify(&mut self, glue: NotifyGlue) {
        self.notify = glue;
    }

    /// Feed `notify` from the sessions, the focused pane and the window focus.
    pub(super) fn notify_tick(&mut self, ctx: &egui::Context, now: Instant) {
        // Windowing on macOS always reports focus; when it is unknown (a headless run, a
        // platform without it) we count the window as focused. Silence beats spamming
        // notifications for a window we cannot judge.
        let window = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        // Labels depend on the snapshot, so a changed snapshot also rebuilds the facts.
        let key = (self.snapshot.loaded as u64) << 40
            ^ (self.snapshot.repos.len() as u64) << 20
            ^ self
                .snapshot
                .repos
                .iter()
                .map(|r| r.worktrees.len() as u64)
                .sum::<u64>();
        if !self.notify.facts_current(
            key,
            self.infos
                .values()
                .map(|i| (i.id, i.tag.as_str(), &i.status)),
        ) {
            let facts = self
                .infos
                .values()
                .map(|i| SessionFacts {
                    id: i.id,
                    worktree: i.tag.clone(),
                    label: self.worktree_label(&i.tag),
                    status: i.status,
                })
                .collect();
            self.notify.set_facts(key, facts);
        }
        let focused = self.focused_session_now();
        let selected = self.layout.selected.as_deref().map(tag_of);
        self.notify
            .tick_cached(ctx, now, focused, selected.as_deref(), window);
    }

    /// The session with keyboard focus in the selected worktree (the one place that knows
    /// how a focused session is found): `None` while CHANGES covers the terminals, else the
    /// focused group's focused pane. (Settings is its own window: while it has the focus the
    /// main window's does not, which the callers already check.)
    pub(crate) fn focused_session_now(&self) -> Option<SessionId> {
        // A terminal hidden behind CHANGES is not being watched.
        if self.changes.is_some() {
            return None;
        }
        self.focused_pane_session()
    }

    /// The focused pane's session in the selected worktree: the focused group's active tab,
    /// its focused pane (shown or not; the status line still describes it).
    pub(crate) fn focused_pane_session(&self) -> Option<SessionId> {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())
            .and_then(|t| t.focused_session())
            .filter(|s| !is_provisional(*s))
    }

    /// The worktree's branch, or its directory name.
    fn worktree_label(&self, tag: &str) -> String {
        let path = Path::new(tag);
        self.snapshot
            .find(path)
            .and_then(|(_, w)| w.worktree.branch.clone())
            .unwrap_or_else(|| dir_name(path))
    }

    pub(super) fn notify_status_actions(&mut self, actions: &[StatusAction]) {
        for a in actions {
            self.notify.update_config(|c| match a {
                StatusAction::KeepAwake => c.keep_awake = !c.keep_awake,
                StatusAction::Notifications => c.notifications_enabled = !c.notifications_enabled,
                StatusAction::Claude => c.notify_claude = !c.notify_claude,
                StatusAction::Codex => c.notify_codex = !c.notify_codex,
            });
        }
    }
}

/// Test doubles: nothing here posts a notification or holds a power assertion.
#[cfg(test)]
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
    fn run_then_wait(r: &mut Rig, egui: &egui::Context, focused: Option<SessionId>, win: bool) {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        r.glue.tick(
            egui,
            at(0),
            &facts(AgentState::Running, false),
            focused,
            None,
            win,
        );
        r.glue.tick(
            egui,
            at(2),
            &facts(AgentState::Waiting, false),
            focused,
            None,
            win,
        );
        r.glue.tick(
            egui,
            at(4),
            &facts(AgentState::Waiting, false),
            focused,
            None,
            win,
        );
    }

    #[test]
    fn unfocused_window_gets_one_notification_after_the_hold() {
        let mut r = rig();
        let egui = egui::Context::default();
        run_then_wait(&mut r, &egui, Some(7), false);
        assert_eq!(wait_sent(&r.notifier, 1), 1);
        assert!(r.glue.has_unread("/r/x"));
    }

    #[test]
    fn focused_session_is_never_notified() {
        let mut r = rig();
        let egui = egui::Context::default();
        run_then_wait(&mut r, &egui, Some(7), true);
        // Nothing is due: no delivery to wait for, only a pause long enough to show a wrong one.
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(r.notifier.sent.lock().unwrap().len(), 0);
        assert!(!r.glue.has_unread("/r/x"));
    }

    #[test]
    fn focus_change_releases_a_held_wait() {
        let mut r = rig();
        let egui = egui::Context::default();
        run_then_wait(&mut r, &egui, Some(7), true);
        // The user looks away: the still-waiting session now notifies.
        let t = Instant::now() + Duration::from_secs(6);
        r.glue.tick(
            &egui,
            t,
            &facts(AgentState::Waiting, false),
            None,
            None,
            true,
        );
        assert_eq!(wait_sent(&r.notifier, 1), 1);
    }

    #[test]
    fn bell_rising_edge_notifies_once() {
        let mut r = rig();
        let egui = egui::Context::default();
        let t0 = Instant::now();
        let tick = |r: &mut Rig, s: u64, att: bool| {
            r.glue.tick(
                &egui,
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
        let egui = egui::Context::default();
        let t = Instant::now();
        r.glue.tick(
            &egui,
            t,
            &facts(AgentState::Running, false),
            None,
            None,
            true,
        );
        assert!(r.power.load(Ordering::SeqCst));
        assert!(r.glue.chip().held);
        r.glue.tick(
            &egui,
            t,
            &facts(AgentState::Waiting, false),
            None,
            None,
            true,
        );
        assert!(!r.power.load(Ordering::SeqCst));
        r.glue.tick(
            &egui,
            t,
            &facts(AgentState::Running, false),
            None,
            None,
            true,
        );
        assert!(r.power.load(Ordering::SeqCst));
        // The session closes: the assertion goes.
        r.glue.tick(&egui, t, &[], None, None, true);
        assert!(!r.power.load(Ordering::SeqCst));
    }

    #[test]
    fn keep_awake_toggle_releases() {
        let mut r = rig();
        let egui = egui::Context::default();
        r.glue.tick(
            &egui,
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
    }

    impl Notifier for Gate {
        fn notify(&self, n: &Notification) -> io::Result<()> {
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
    /// item out of the queue, i.e. it is inside the closed gate; items pushed after this
    /// point queue up behind it, whatever the machine's load.
    fn wait_taken(d: &Delivery) {
        let end = Instant::now() + Duration::from_secs(10);
        while !Delivery::lock(&d.shared).items.is_empty() {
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
        }
    }

    #[test]
    fn delivery_is_bounded_coalesced_and_never_blocks_the_producer() {
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let d = Delivery::start(
            Box::new(Gate {
                open: Arc::clone(&open),
                sent: Arc::clone(&sent),
            }),
            NotifyConfig::default(),
        );
        let now = Instant::now();
        // The worker takes session 0 and blocks inside the notifier.
        d.push(now, None, note(0, "first"));
        wait_taken(&d);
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
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let d = Delivery::start(
            Box::new(Gate {
                open: Arc::clone(&open),
                sent: Arc::clone(&sent),
            }),
            NotifyConfig::default(),
        );
        let old = Instant::now()
            .checked_sub(STALE + Duration::from_secs(5))
            .expect("monotonic clock far enough from its origin");
        d.push(Instant::now(), None, note(0, "blocker"));
        wait_taken(&d);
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

    fn gate() -> (OpenGate, SentLog, Gate) {
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let g = Gate {
            open: Arc::clone(&open),
            sent: Arc::clone(&sent),
        };
        (open, sent, g)
    }

    fn release(open: &(Mutex<bool>, Condvar)) {
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
    }

    #[test]
    fn turning_a_tool_off_purges_its_queued_items() {
        let (open, sent, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Codex), note(0, "blocker"));
        wait_taken(&d);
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

    #[test]
    fn the_master_switch_purges_everything_queued() {
        let (open, sent, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Claude), note(0, "blocker"));
        wait_taken(&d);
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
        let (open, sent, g) = gate();
        let d = Delivery::start(Box::new(g), NotifyConfig::default());
        let now = Instant::now();
        d.push(now, Some(AgentKind::Claude), note(0, "blocker"));
        wait_taken(&d);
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
        let (open, _sent, g) = gate();
        let mut glue = NotifyGlue::new(
            NotifyConfig::default(),
            Some(dir.path().to_owned()),
            Box::new(g),
            Box::new(NullPower),
        );
        let egui = egui::Context::default();
        // Park the worker inside the notifier.
        glue.delivery.push(Instant::now(), None, note(0, "blocker"));
        wait_taken(&glue.delivery);
        let _ = &egui;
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
        let egui = egui::Context::default();
        r.glue.tick(
            &egui,
            Instant::now(),
            &facts(AgentState::Running, false),
            None,
            None,
            false,
        );
        assert_eq!(r.glue.kinds.get(&7), Some(&AgentKind::Claude));
        r.glue.tick(&egui, Instant::now(), &[], None, None, false);
        assert!(r.glue.kinds.is_empty());
    }
}
