//! Wires `twenty2nd-notify` into the workspace view: session status in, notifications out.
//!
//! This is a child of `workspace_view` so it can read the view's state. Sessions are
//! diffed once per frame ([`WorkspaceView::notify_tick`]); the policy's deadline is
//! scheduled with `request_repaint_after`, never a continuous repaint. Delivery
//! (`osascript`, which can block for seconds) runs on one long-lived worker thread.

use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use twenty2nd_notify::{
    Context, Event, KeepAwake, Notification, Notifier, NotifyConfig, Policy, PowerBackend,
};
use twenty2nd_proto::{AgentState, AgentStatus, SessionId};

use super::{dir_name, is_provisional, tag_of, WorkspaceView};
use crate::status_line::{NotifyChip, StatusAction};

/// Never posts and never holds anything: the default until `main` installs the real glue.
struct NullNotifier;

impl Notifier for NullNotifier {
    fn notify(&self, _: &Notification) -> io::Result<()> {
        Ok(())
    }
}

struct NullPower;

impl PowerBackend for NullPower {
    fn acquire(&mut self) -> bool {
        true
    }
    fn release(&mut self) {}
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

/// Most notifications waiting for the worker; more are dropped.
const QUEUE_CAP: usize = 8;
/// A notification older than this when the worker reaches it is dropped (stale).
const STALE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Queue {
    items: VecDeque<(Instant, Notification)>,
    /// The latest settings to write; older unsaved values are overwritten.
    save: Option<(PathBuf, NotifyConfig)>,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// One long-lived worker for everything that may block: `osascript` and settings writes.
/// The queue is bounded and never blocks the producer.
pub struct Delivery {
    shared: Arc<Shared>,
}

impl Delivery {
    fn start(notifier: Box<dyn Notifier + Send>) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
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
            let (save, item) = {
                let mut q = Self::lock(shared);
                while q.items.is_empty() && q.save.is_none() && !q.closed {
                    q = shared.wake.wait(q).unwrap_or_else(|e| e.into_inner());
                }
                let save = q.save.take();
                // On close, a pending save is still written; queued notifications are not.
                let item = if q.closed { None } else { q.items.pop_front() };
                if save.is_none() && item.is_none() {
                    return;
                }
                (save, item)
            };
            if let Some((root, cfg)) = save {
                if let Err(e) = cfg.save(&root) {
                    eprintln!("22nd: saving notify settings failed: {e}");
                }
            }
            if let Some((at, n)) = item {
                if Instant::now().saturating_duration_since(at) > STALE {
                    continue;
                }
                if let Err(e) = notifier.notify(&n) {
                    eprintln!("22nd: notification failed: {e}");
                }
            }
        }
    }

    /// Queue `n` (enqueued at `at`). A queued notification of the same session is replaced;
    /// when the queue is full, `n` is dropped.
    pub fn push(&self, at: Instant, n: Notification) {
        let mut q = Self::lock(&self.shared);
        if let Some(slot) = q.items.iter_mut().find(|(_, o)| o.session == n.session) {
            *slot = (at, n);
        } else if q.items.len() < QUEUE_CAP {
            q.items.push_back((at, n));
        } else {
            return;
        }
        drop(q);
        self.shared.wake.notify_one();
    }

    /// Write `cfg` to `root` on the worker; a newer call before the write replaces it.
    fn save(&self, root: PathBuf, cfg: NotifyConfig) {
        Self::lock(&self.shared).save = Some((root, cfg));
        self.shared.wake.notify_one();
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        Self::lock(&self.shared).closed = true;
        self.shared.wake.notify_all();
    }
}

pub struct NotifyGlue {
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
    /// The real thing: osascript delivery and an IOKit assertion, config from `root`.
    pub fn start(root: &Path) -> Self {
        Self::new(
            NotifyConfig::load(root),
            Some(root.to_owned()),
            Box::new(twenty2nd_notify::OsascriptNotifier),
            Box::new(twenty2nd_notify::keepawake::IoKitBackend::default()),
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
        let delivery = Delivery::start(notifier);
        let keep = KeepAwake::new(DynPower(power), config.keep_awake);
        NotifyGlue {
            policy: Policy::new(config),
            keep,
            delivery,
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
        if let Some(root) = &self.root {
            // Written by the worker, off the UI thread; rapid toggles keep the latest.
            self.delivery.save(root.clone(), self.policy.config.clone());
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
            self.delivery.push(now, n);
        }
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
    /// how a focused session is found).
    fn focused_session_now(&self) -> Option<SessionId> {
        // A terminal hidden behind CHANGES or the Accounts screen is not being watched.
        if self.changes.is_some() || self.accounts.screen_open() {
            return None;
        }
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.tabs.get(w.active))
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
        let end = Instant::now() + Duration::from_secs(2);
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
        assert_eq!(wait_sent(&r.notifier, 1), 0);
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
        let d = Delivery::start(Box::new(Gate {
            open: Arc::clone(&open),
            sent: Arc::clone(&sent),
        }));
        let now = Instant::now();
        let t = Instant::now();
        // The worker takes session 0 and blocks inside the notifier.
        d.push(now, note(0, "first"));
        std::thread::sleep(Duration::from_millis(50));
        for s in 1..=30 {
            d.push(now, note(s, "x"));
        }
        // Same session replaces the queued one.
        d.push(now, note(1, "newer"));
        assert!(t.elapsed() < Duration::from_secs(1), "producer blocked");
        assert_eq!(Delivery::lock(&d.shared).items.len(), QUEUE_CAP);
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
        let end = Instant::now() + Duration::from_secs(2);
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
        let d = Delivery::start(Box::new(Gate {
            open: Arc::clone(&open),
            sent: Arc::clone(&sent),
        }));
        let old = Instant::now()
            .checked_sub(STALE + Duration::from_secs(5))
            .expect("monotonic clock far enough from its origin");
        d.push(Instant::now(), note(0, "blocker"));
        std::thread::sleep(Duration::from_millis(50));
        d.push(old, note(1, "stale"));
        d.push(Instant::now(), note(2, "fresh"));
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
        let end = Instant::now() + Duration::from_secs(2);
        while sent.lock().unwrap().len() < 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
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
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let mut r = rig();
        r.glue.root = Some(dir.path().to_owned());
        r.glue.update_config(|c| c.notify_codex = false);
        r.glue.update_config(|c| c.notify_claude = false);
        drop(r.glue); // flushes the pending save
        let end = Instant::now() + Duration::from_secs(2);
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
}
