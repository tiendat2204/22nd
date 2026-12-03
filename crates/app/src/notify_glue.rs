//! Wires `twenty2nd-notify` into the workspace view: session status in, notifications out.
//!
//! This is a child of `workspace_view` so it can read the view's state. Sessions are
//! diffed once per frame ([`WorkspaceView::notify_tick`]); the policy's deadline is
//! scheduled with `request_repaint_after`, never a continuous repaint. Delivery
//! (`osascript`, which can block for seconds) runs on one long-lived worker thread.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::time::Instant;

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
pub struct SessionFacts {
    pub id: SessionId,
    pub worktree: String,
    pub label: String,
    pub status: AgentStatus,
}

pub struct NotifyGlue {
    policy: Policy,
    keep: KeepAwake<DynPower>,
    tx: Sender<Notification>,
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
        let (tx, rx) = channel::<Notification>();
        let worker = std::thread::Builder::new()
            .name("22nd-notify".into())
            .spawn(move || {
                // Ends when the glue (the only sender) is dropped.
                for n in rx {
                    if let Err(e) = notifier.notify(&n) {
                        eprintln!("22nd: notification failed: {e}");
                    }
                }
            });
        if let Err(e) = worker {
            eprintln!("22nd: notification worker did not start: {e}");
        }
        let keep = KeepAwake::new(DynPower(power), config.keep_awake);
        NotifyGlue {
            policy: Policy::new(config),
            keep,
            tx,
            root,
            seen: HashMap::new(),
            last_ctx: None,
        }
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
            if let Err(e) = self.policy.config.save(root) {
                eprintln!("22nd: saving notify settings failed: {e}");
            }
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
            // The worker only goes away with `self`; a failed send loses nothing else.
            let _ = self.tx.send(n);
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
        // Unknown focus counts as focused: no notification for a window we cannot judge.
        let window = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let sessions: Vec<SessionFacts> = self
            .infos
            .values()
            .map(|i| SessionFacts {
                id: i.id,
                worktree: i.tag.clone(),
                label: self.worktree_label(&i.tag),
                status: i.status,
            })
            .collect();
        let selected = self.layout.selected.clone();
        let focused = selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.tabs.get(w.active))
            .and_then(|t| t.focused_session())
            .filter(|s| !is_provisional(*s));
        let selected = selected.as_deref().map(tag_of);
        self.notify
            .tick(ctx, now, &sessions, focused, selected.as_deref(), window);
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
}
