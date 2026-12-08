//! G3: native notifications and sounds through the whole app. A click is the platform's
//! response (the test platform's `simulate_system_notification_response`: the delegate's
//! input), routed by the pump; nothing here posts a real notification or plays a real sound.

mod support;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::SystemNotificationResponse;
use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::notify::fakes::{self, SharedNotifier};
use twenty2nd_core::notify::NotifyGlue;
use twenty2nd_core::prefs::update_check::NoSource;
use twenty2nd_gpui::notify_mac::{self, UnNotifier};
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_gpui::sound::{Player, SoundOut, Sounds};
use twenty2nd_notify::{FakeNotifier, Notification, Notifier, NotifyConfig, NullPower, Reason};
use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

fn focused(h: &mut Harness) -> Option<SessionId> {
    h.core(|c| c.focused_session_now())
}

fn selected(h: &mut Harness) -> Option<String> {
    h.core(|c| {
        c.layout
            .selected
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
    })
}

/// `/r/app` with two panes (`[a, b]`, `a` focused), then `/r/app-x` selected (its own shell)
/// and the window in the background.
fn two_panes_then_away(h: &mut Harness) -> (SessionId, SessionId) {
    h.open_rig();
    let a = focused(h).expect("the first shell");
    h.command(Command::SplitRight);
    wait_sessions(h, 2);
    let b = focused(h).expect("the split's shell");
    assert_ne!(a, b);
    h.command(Command::FocusPrevPane);
    h.settle();
    assert_eq!(focused(h), Some(a));
    h.command(Command::NextWorktree);
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP_X)) && c.pending_spawns.is_empty()
    });
    h.settle();
    h.set_window_active(false);
    assert_eq!(h.active_window(), None);
    (a, b)
}

/// The user clicks a notification posted with `tag`.
fn click(h: &mut Harness, tag: String) {
    h.test_cx()
        .simulate_system_notification_response(SystemNotificationResponse {
            tag: tag.into(),
            action_id: None,
        });
    h.settle();
}

/// Review Focus 3: a click in the current epoch opens exactly its pane (worktree, group,
/// tab, pane) and brings the window to the front; nothing is typed into a PTY.
#[test]
fn click_focuses_pane_and_brings_window_front() {
    let mut h = Harness::new();
    let (_a, b) = two_panes_then_away(&mut h);
    let main = h.main_handle().unwrap();
    let writes = h.backend().calls().len();
    click(&mut h, notify_mac::tag(1, b, APP));
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    assert_eq!(focused(&mut h), Some(b));
    assert_eq!(h.active_window(), Some(main), "the window came forward");
    let typed = h.backend().calls()[writes..]
        .iter()
        .any(|c| matches!(c, twenty2nd_core::fake_backend::Call::Write(..)));
    assert!(!typed, "a click never types into a PTY");
}

/// A click on a notification from another daemon epoch: the id may name another session
/// now, so only its worktree is selected.
#[test]
fn click_from_other_epoch_only_selects_worktree() {
    let mut h = Harness::new();
    let (a, b) = two_panes_then_away(&mut h);
    click(&mut h, notify_mac::tag(2, b, APP));
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    assert_eq!(
        focused(&mut h),
        Some(a),
        "the pane focus is the worktree's own"
    );
}

/// A click for a pane closed since: its worktree is selected, nothing else.
#[test]
fn click_for_closed_pane_selects_worktree() {
    let mut h = Harness::new();
    let (a, b) = two_panes_then_away(&mut h);
    // Close `b`, back in `/r/app`, then go away again.
    h.command(Command::PrevWorktree);
    h.settle();
    h.core_mut(|c| c.focus_session(b));
    h.command(Command::ClosePane);
    h.wait_core("b closed", |c| {
        !c.layout
            .worktrees
            .values()
            .flat_map(|w| w.groups())
            .flat_map(|g| g.tabs.iter().flat_map(|t| t.leaves()))
            .any(|(_, s)| s == b)
    });
    h.command(Command::NextWorktree);
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP_X))
    });
    h.settle();
    click(&mut h, notify_mac::tag(1, b, APP));
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    assert_eq!(focused(&mut h), Some(a));
}

/// Owner decision C3 (2026-12-07): a stale click acts like a sidebar click on its worktree.
/// With every tab there closed, it selects the worktree and opens exactly one new shell.
#[test]
fn stale_click_for_a_worktree_with_no_tabs_opens_one_shell() {
    let mut h = Harness::new();
    let (a, b) = two_panes_then_away(&mut h);
    let x = focused(&mut h).expect("app-x's shell");
    // Back in `/r/app`, close its only tab (both panes), then go away again.
    h.command(Command::PrevWorktree);
    h.settle();
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    h.command(Command::CloseTab);
    h.wait_core("app's tabs closed", |c| {
        !c.layout.worktrees.contains_key(Path::new(APP)) && c.closing.is_empty() && !c.undo.busy()
    });
    h.settle();
    // Rex tabs (G18): closing app's last tab already went back to app-x, viewed before.
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP_X)) && c.pending_spawns.is_empty()
    });
    h.settle();
    assert!(
        h.core(|c| !c.layout.worktrees.contains_key(Path::new(APP))),
        "app has no tabs"
    );
    assert!(
        h.core(|c| c.snapshot.find(Path::new(APP)).is_some()),
        "the workspace still knows app"
    );
    let spawns = |h: &Harness| {
        h.backend()
            .calls()
            .iter()
            .filter(|c| matches!(c, twenty2nd_core::fake_backend::Call::Spawn(_)))
            .count()
    };
    let before = spawns(&h);
    // Tagged with the current epoch and a session no pane shows any more.
    let epoch = h.core(notify_mac::current_epoch);
    assert_ne!(epoch, 0, "the epoch is known");
    click(&mut h, notify_mac::tag(epoch, b, APP));
    h.wait_core("app's new shell", |c| {
        c.pending_spawns.is_empty()
            && c.layout
                .worktrees
                .get(Path::new(APP))
                .is_some_and(|w| !w.is_empty())
    });
    h.settle();
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    let tabs: Vec<Vec<SessionId>> = h.core(|c| {
        c.layout.worktrees[Path::new(APP)]
            .tabs()
            .map(|t| t.leaves().into_iter().map(|(_, s)| s).collect())
            .collect()
    });
    assert_eq!(tabs.len(), 1, "exactly one tab: {tabs:?}");
    assert_eq!(tabs[0].len(), 1, "with one pane: {tabs:?}");
    let shell = tabs[0][0];
    assert!(
        ![a, b, x].contains(&shell),
        "a new session: {shell} (a {a}, b {b}, app-x {x})"
    );
    assert_eq!(focused(&mut h), Some(shell), "the new shell is focused");
    assert_eq!(spawns(&h) - before, 1, "exactly one shell started");
}

/// A click whose tag is not ours (or a worktree no longer known) changes nothing.
#[test]
fn click_with_a_foreign_tag_changes_nothing() {
    let mut h = Harness::new();
    let (_a, b) = two_panes_then_away(&mut h);
    click(&mut h, "something-else".into());
    // A session no pane shows, in a worktree the workspace does not know.
    click(&mut h, notify_mac::tag(1, b + 1000, "/r/gone"));
    assert_eq!(selected(&mut h).as_deref(), Some(APP_X));
}

/// What the bundled notifier posts reaches the platform from the pump (the main thread),
/// tagged with its session, the current epoch and its worktree; a click on it opens the pane.
#[test]
fn bundled_notifier_posts_through_the_pump() {
    let mut h = Harness::new();
    let bridge = Arc::new(notify_mac::Bridge::default());
    let mine = Arc::clone(&bridge);
    h.app(move |cx| cx.set_global(notify_mac::AppBridge(mine)));
    let (_a, b) = two_panes_then_away(&mut h);
    h.test_cx()
        .update(|cx| cx.set_app_identity("app.22nd.test", "22nd"));
    let n = Notification {
        session: b,
        worktree: APP.into(),
        title: "app \u{202E}blocked".into(),
        body: "Allow Bash?".into(),
        reason: Reason::Waiting,
        banner: true,
    };
    // The delivery worker's call (any thread).
    std::thread::spawn(move || UnNotifier::on(bridge).notify(&n).unwrap())
        .join()
        .unwrap();
    h.settle();
    let posted = h.test_cx().delivered_system_notifications();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].tag.as_ref(), notify_mac::tag(1, b, APP));
    assert_eq!(posted[0].title.as_ref(), "app blocked", "sanitized");
    assert_eq!(posted[0].body.as_ref(), "Allow Bash?");
    click(&mut h, posted[0].tag.to_string());
    assert_eq!(focused(&mut h), Some(b));
}

/// Sounds the speaker was asked for.
#[derive(Default)]
struct Heard(RefCell<Vec<&'static str>>);

impl SoundOut for Heard {
    fn play(&self, name: &'static str) {
        self.0.borrow_mut().push(name);
    }
}

fn report(state: ProgramState, msg: Option<&str>) -> SessionReport {
    SessionReport {
        program: Some(ProgramView {
            state,
            kind: None,
            progress: None,
            app: Some("claude".into()),
            title: None,
            msg: msg.map(str::to_owned),
        }),
        cwd: None,
    }
}

/// The app with `config`'s notifications (a fake notifier) and a recording speaker; the
/// shell in `/r/app` reports Working, then Blocked while `/r/app-x` is selected.
fn blocked_in_background(config: NotifyConfig) -> (Harness, Arc<FakeNotifier>, Rc<Heard>) {
    let mut h = Harness::new();
    let notifier = Arc::new(FakeNotifier::default());
    let heard = Rc::new(Heard::default());
    let glue = Rc::new(RefCell::new(Some(NotifyGlue::new(
        config,
        None,
        Box::new(SharedNotifier(Arc::clone(&notifier))),
        Box::new(NullPower),
    ))));
    let out: Rc<dyn SoundOut> = heard.clone();
    h.app(move |cx| {
        cx.set_global(ShellServices {
            accounts: false,
            updates: Arc::new(NoSource),
            notify: Rc::new(move |_| glue.borrow_mut().take().unwrap_or_else(NotifyGlue::inert)),
            ..ShellServices::offline()
        });
        cx.set_global(Sounds(out));
    });
    h.open_rig();
    let id = focused(&mut h).unwrap();
    h.backend()
        .set_report(id, report(ProgramState::Working, None));
    h.settle();
    h.command(Command::NextWorktree);
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP_X)) && c.pending_spawns.is_empty()
    });
    h.set_window_active(false);
    h.settle();
    h.backend()
        .set_report(id, report(ProgramState::Blocked, Some("Allow Bash?")));
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance_synced(Duration::from_millis(500));
    }
    (h, notifier, heard)
}

/// The default matrix plays nothing (the banner still goes out).
#[test]
fn no_sound_when_matrix_off() {
    let (_h, notifier, heard) = blocked_in_background(NotifyConfig::default());
    assert_eq!(fakes::wait_sent(&notifier, 1), 1, "the banner went out");
    assert!(heard.0.borrow().is_empty(), "{:?}", heard.0.borrow());
}

/// With Blocked's sound on, the block plays "Ping" once.
#[test]
fn blocked_plays_ping_once_when_matrix_on() {
    let mut config = NotifyConfig::default();
    config.matrix.blocked.sound = true;
    let (mut h, notifier, heard) = blocked_in_background(config);
    assert_eq!(fakes::wait_sent(&notifier, 1), 1);
    h.settle();
    assert_eq!(*heard.0.borrow(), ["Ping"]);
}

/// FU1: the shell's player, with no test speaker set, never reaches the system's sounds
/// (the tests turn on `test-support`).
#[test]
fn shell_player_is_silent_without_a_test_speaker() {
    let mut h = Harness::new();
    let speaker = h.test_cx().update(|cx| Player::for_app(cx).speaker());
    assert_eq!(speaker, "silent");
}

/// FU1: a click that only selects its worktree closes CHANGES, as `focus_session` does.
#[test]
fn worktree_fallback_closes_changes() {
    let mut h = Harness::new();
    let (_a, b) = two_panes_then_away(&mut h);
    h.command(Command::ToggleChanges);
    h.settle();
    assert!(h.core(|c| c.changes.is_some()));
    click(&mut h, notify_mac::tag(2, b, APP));
    assert_eq!(selected(&mut h).as_deref(), Some(APP));
    assert!(h.core(|c| c.changes.is_none()), "CHANGES closed");
}

/// Blocks its first notification until opened, then drops it (a delivery in flight); later
/// ones go to the bundled notifier.
struct Gated {
    open: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    entered: Arc<std::sync::atomic::AtomicBool>,
    inner: UnNotifier,
}

impl Notifier for Gated {
    fn notify(&self, n: &Notification) -> std::io::Result<()> {
        use std::sync::atomic::Ordering;
        if !self.entered.swap(true, Ordering::SeqCst) {
            let (lock, cv) = &*self.open;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cv.wait(open).unwrap();
            }
            return Ok(());
        }
        self.inner.notify(n)
    }
}

/// FU1 (G3 follow-up 2): a notification the core raised before a daemon restart, still
/// waiting for the delivery worker, is never posted with the new epoch (its session id may
/// name another pane now): the epoch change drops it.
#[test]
fn epoch_change_drops_what_waits_for_delivery() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use twenty2nd_core::features::Features;
    use twenty2nd_core::notify::NoticeFact;
    let mut h = Harness::new();
    let open = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let entered = Arc::new(AtomicBool::new(false));
    // This test's own bridge (parallel tests never share epochs or queues).
    let bridge = Arc::new(notify_mac::Bridge::default());
    let gated = Gated {
        open: Arc::clone(&open),
        entered: Arc::clone(&entered),
        inner: UnNotifier::on(Arc::clone(&bridge)),
    };
    let glue = Rc::new(RefCell::new(Some(NotifyGlue::new(
        NotifyConfig::default(),
        None,
        Box::new(gated),
        Box::new(NullPower),
    ))));
    h.app(move |cx| {
        cx.set_global(ShellServices {
            accounts: false,
            updates: Arc::new(NoSource),
            notify: Rc::new(move |_| glue.borrow_mut().take().unwrap_or_else(NotifyGlue::inert)),
            ..ShellServices::offline()
        });
        cx.set_app_identity("app.22nd.test", "22nd");
        cx.set_global(notify_mac::AppBridge(bridge));
    });
    let (a, b) = two_panes_then_away(&mut h);
    let fact = |id: SessionId| NoticeFact {
        id,
        worktree: APP.into(),
        label: "claude · app".into(),
        kind: Some(twenty2nd_proto::AgentKind::Claude),
        text: "Approval requested".into(),
    };
    let now = std::time::Instant::now();
    h.core_mut(|c| {
        c.notify.set_features(&Features {
            osc_notices: true,
            ..Features::NONE
        });
        c.notify.notices(now, vec![fact(a)], None, false);
    });
    // The worker holds `a`'s; `b`'s waits behind it.
    while !entered.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    h.core_mut(|c| c.notify.notices(now, vec![fact(b)], None, false));
    // The daemon restarts: a new epoch.
    let old = h.core(|c| c.epoch);
    assert_eq!(old, Some(1));
    h.backend().restart_daemon();
    h.backend().set_epoch(Some(2));
    h.wait_core("the new epoch", |c| c.epoch == Some(2) && !c.epoch_pending);
    h.settle();
    let (lock, cv) = &*open;
    *lock.lock().unwrap() = true;
    cv.notify_all();
    std::thread::sleep(Duration::from_millis(200));
    h.settle();
    let posted = h.test_cx().delivered_system_notifications();
    assert!(
        posted.is_empty(),
        "nothing raised in epoch 1 is posted: {:?}",
        posted.iter().map(|p| p.tag.to_string()).collect::<Vec<_>>()
    );
}
