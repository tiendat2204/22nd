//! Cross-flow tests (G11, decision 6): several views in one app, end to end through the
//! Harness. Each flow crosses the seams the single-view tests do not: the launcher, the find
//! bar, the Settings window and the terminals sharing the keyboard; a tab drag feeding the
//! close band; Telex in every input; and the whole app idling after all of it.
//!
//! Rex adopt (X1g): a program report reaching the tab, the Dock badge and one notification;
//! Undo Close round trip; the layout rebuilt after a daemon restart; the palette, Activity
//! and back; the new chords never typed into a PTY; idling with a Working record and a pie.

mod support;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use support::Harness;
use twenty2nd_core::commands::{Command, GPUI_ONLY};
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::keybindings::Keymap;
use twenty2nd_core::launcher::Target;
use twenty2nd_core::notify::fakes::{self, SharedNotifier};
use twenty2nd_core::notify::NotifyGlue;
use twenty2nd_core::prefs::actions::{BoolKey, SettingAction};
use twenty2nd_core::prefs::update_check::NoSource;
use twenty2nd_core::workspace::commands::SCROLL_ALL;
use twenty2nd_core::workspace::dialogs_flow::Dialog;
use twenty2nd_core::workspace::pane_status::PaneStatus;
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_core::workspace::spawn::is_provisional;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::status::MarkKind;
use twenty2nd_gpui::app_icon::BadgeSink;
use twenty2nd_gpui::glass::Desktop;
use twenty2nd_gpui::settings_store::SettingsStore;
use twenty2nd_gpui::settings_window::{self as sw, SettingsView};
use twenty2nd_gpui::shell::tab_bar::TabCell;
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_notify::{FakeNotifier, NotifyConfig, NullPower, Reason};
use twenty2nd_proto::{
    AgentKind, AgentState, AgentStatus, ProgramState, ProgramView, SessionId, SessionReport,
};

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// The rig with three shells side by side (one tab, three panes).
fn three_shells(h: &mut Harness) -> Vec<SessionId> {
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(h, 2);
    h.command(Command::SplitRight);
    wait_sessions(h, 3);
    let ids: Vec<SessionId> = h.frame().panes.iter().map(|p| p.session).collect();
    assert_eq!(ids.len(), 3);
    ids
}

/// Every write to a PTY since call `mark`, as (session, bytes).
fn writes_since(h: &Harness, mark: usize) -> Vec<(SessionId, Vec<u8>)> {
    h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(id, b) => Some((*id, b.clone())),
            _ => None,
        })
        .collect()
}

fn focused_session(h: &mut Harness) -> SessionId {
    h.core(|c| c.focused_session_now()).expect("a focused pane")
}

fn launcher_open(h: &mut Harness) -> bool {
    h.core(|c| c.launcher.is_some())
}

fn launcher_query(h: &mut Harness) -> String {
    h.core(|c| c.launcher.as_ref().expect("open").query().to_owned())
}

fn find_query(h: &mut Harness, id: SessionId) -> Option<String> {
    h.core(|c| {
        c.terminal(id)
            .and_then(|s| s.find.as_ref())
            .map(|f| f.query().to_owned())
    })
}

fn settings_view(h: &mut Harness) -> Option<gpui::Entity<SettingsView>> {
    let handle = h.app(|cx| sw::handle(cx))?;
    h.app(|cx| handle.entity(cx).ok())
}

/// ⇧⌘P, type, Esc; ⌘F, type, Esc; ⌘,, type, ⌘W: each overlay keeps its own text, and no byte
/// reaches any PTY until the terminal has the keyboard again.
#[test]
fn launcher_then_find_then_settings_keep_keys_apart() {
    let mut h = Harness::with_bars();
    let ids = three_shells(&mut h);
    let main = h.main_handle().unwrap();
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();

    h.keys("cmd-shift-p");
    assert!(launcher_open(&mut h), "⇧⌘P opens the launcher");
    h.type_text("spl");
    assert_eq!(launcher_query(&mut h), "spl");
    h.keys("escape");
    assert!(!launcher_open(&mut h), "Esc closes it");

    h.keys("cmd-f");
    assert_eq!(
        find_query(&mut h, pane).as_deref(),
        Some(""),
        "⌘F opens the bar"
    );
    h.type_text("needle");
    h.advance(Duration::from_millis(300));
    assert_eq!(find_query(&mut h, pane).as_deref(), Some("needle"));
    h.keys("escape");
    assert_eq!(find_query(&mut h, pane), None, "Esc closes the bar");

    h.keys("cmd-,");
    let v = settings_view(&mut h).expect("⌘, opens Settings");
    let settings: gpui::AnyWindowHandle = h.app(|cx| sw::handle(cx)).unwrap().into();
    assert_eq!(
        h.active_window(),
        Some(settings),
        "Settings has the keyboard"
    );
    h.use_window(settings);
    h.type_text("cursor");
    assert_eq!(h.read_entity(&v, |v| v.query()), "cursor");
    h.keys("cmd-w");
    assert!(settings_view(&mut h).is_none(), "⌘W closes Settings only");
    assert!(h.has_main_window() && !h.quit_requested());

    // Nothing reached a PTY, no pane closed and the overlays kept their own text.
    assert_eq!(writes_since(&h, mark), vec![], "no bytes in any PTY");
    assert_eq!(h.frame().panes.len(), 3, "⌘W in Settings closed no pane");
    assert!(!launcher_open(&mut h));
    for id in &ids {
        assert_eq!(find_query(&mut h, *id), None);
    }

    // Back in main, the focused terminal types again (and only it).
    h.use_window(main);
    h.type_text("x");
    assert_eq!(writes_since(&h, mark), vec![(pane, b"x".to_vec())]);
}

/// `id` runs Claude on the daemon; wait until the core's poll has it.
fn make_agent(h: &mut Harness, id: SessionId) {
    if let Some(i) = lock(&h.backend().infos).get_mut(&id) {
        i.status = AgentStatus {
            agent: Some(AgentKind::Claude),
            state: AgentState::Running,
            attention: false,
        };
    }
    h.wait_core("the agent shows", |c| {
        c.infos.get(&id).is_some_and(|i| i.status.agent.is_some())
    });
}

/// The first session of each tab of the selected worktree's focused group.
fn tab_sessions(c: &WorkspaceCore) -> Vec<SessionId> {
    let sel = c.layout.selected.as_ref().unwrap();
    c.layout.worktrees[sel]
        .focused_group()
        .tabs
        .iter()
        .map(|t| t.leaves()[0].1)
        .collect()
}

/// Sessions closed: killed, or parked for Undo Close (on in gpui, R5).
fn stopped(h: &Harness) -> Vec<SessionId> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Kill(id) | Call::Park(id, _) => Some(id),
            _ => None,
        })
        .collect()
}

/// Three agent tabs; the first is dragged to the end of the bar, then closed with ⌘⇧W. The
/// band asks about the moved tab, and confirming stops that tab's session and no other.
#[test]
fn drag_tab_then_close_confirm_targets_the_moved_tab() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    h.command(Command::NewTab);
    wait_sessions(&mut h, 3);
    let before = h.core(tab_sessions);
    assert_eq!(before.len(), 3);
    for id in &before {
        make_agent(&mut h, *id);
    }
    // Drag the first tab past the third tab's centre: it goes to the end.
    let gid = h.groups()[0].0;
    let bar = h
        .layout()
        .groups
        .iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.bar.clone())
        .expect("the bar is drawn");
    let from = bar.visible[0].1.center();
    let to = twenty2nd_core::geom::pos2(bar.visible[2].1.center().x + 1.0, from.y);
    h.drag_pos(from, to);
    let moved = before[0];
    assert_eq!(
        h.core(tab_sessions),
        vec![before[1], before[2], moved],
        "the tab moved to the end"
    );
    // The moved tab is the one in front: ⌘⇧W asks about it.
    let active = h.core(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel].focused_group().active
    });
    assert_eq!(active, 2, "the dropped tab is active");
    h.keys("cmd-shift-w");
    assert!(
        h.core(|c| matches!(
            c.dialog,
            Some(Dialog::Close {
                tab: true,
                agents: 1,
                ..
            })
        )),
        "the close band asks first"
    );
    assert!(stopped(&h).is_empty(), "nothing stopped before the answer");
    h.keys("enter");
    h.wait_core("the close", |c| {
        c.closing.is_empty() && !c.undo.busy() && c.dialog.is_none()
    });
    h.settle();
    assert_eq!(stopped(&h), vec![moved], "only the moved tab's session");
    assert_eq!(h.core(tab_sessions), vec![before[1], before[2]]);
}

/// Telex in each input in turn: the launcher's field, the find field and a terminal. Each gets
/// its exact word; nothing composed in one shows up in another or in any other PTY.
#[test]
fn telex_in_launcher_find_and_terminal() {
    let mut h = Harness::with_bars();
    let ids = three_shells(&mut h);
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();

    // tieengs → tiếng in the launcher.
    h.keys("cmd-shift-p");
    h.ime(&["t", "ti", "tie", "tiê", "tiên", "tiêng"], "tiếng");
    assert_eq!(launcher_query(&mut h), "tiếng");
    h.keys("escape");
    assert!(!launcher_open(&mut h));

    // Vieetj → Việt in the find field.
    h.keys("cmd-f");
    h.ime(&["V", "Vi", "Vie", "Viê", "Viêt"], "Việt");
    h.advance(Duration::from_millis(300));
    assert_eq!(find_query(&mut h, pane).as_deref(), Some("Việt"));
    h.keys("escape");
    assert_eq!(find_query(&mut h, pane), None);
    assert_eq!(
        writes_since(&h, mark),
        vec![],
        "no PTY saw the fields' words"
    );

    // vieetj → việt in the terminal: the commit, once, to the focused pane only.
    h.ime(&["v", "vi", "vie", "viê", "viêt"], "việt");
    assert_eq!(
        writes_since(&h, mark),
        vec![(pane, "việt".as_bytes().to_vec())]
    );
    for id in ids.iter().filter(|id| **id != pane) {
        assert!(writes_since(&h, mark).iter().all(|(s, _)| s != id));
    }
    assert!(!launcher_open(&mut h), "the terminal's word opened nothing");
}

/// After the launcher, the find bar and Settings were opened and closed, the shells idle
/// (the window inactive, so the minute clock stays out) with a Working record on the watched
/// pane (a still mark) and a progress pie on the other tab (X1g): nothing renders over 10 s of
/// Harness time (root, shell or any terminal).
#[test]
fn idle_renders_stay_flat() {
    let mut h = Harness::with_bars();
    let ids = three_shells(&mut h);
    // A second tab, in front: its shell works; the first tab's first pane shows 40 %.
    h.command(Command::NewTab);
    wait_sessions(&mut h, 4);
    let watched = focused_session(&mut h);
    assert!(!ids.contains(&watched));
    h.backend()
        .set_report(watched, report(ProgramState::Working, None, None, None));
    h.backend()
        .set_report(ids[0], report(ProgramState::Working, None, Some(40), None));
    h.core_mut(|c| c.waker.wake());
    h.wait_core("the reports land", |c| {
        c.attention(watched)
            .is_some_and(|a| a.status == PaneStatus::Running)
            && c.attention(ids[0]).is_some_and(|a| a.progress == Some(40))
    });
    h.settle();
    let tabs = cells(&mut h);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].mark, Some(MarkKind::Running));
    assert_eq!(
        tabs[0].progress,
        Some(40),
        "the first tab's mark is the pie"
    );
    assert_eq!(tabs[1].mark, Some(MarkKind::Running));
    assert_eq!(tabs[1].progress, None);
    assert!(tabs[1].still, "the watched tab's mark stands still");
    let main = h.main_handle().unwrap();
    h.keys("cmd-shift-p");
    h.keys("escape");
    h.keys("cmd-f");
    h.type_text("x");
    h.keys("escape");
    h.keys("cmd-,");
    let settings: gpui::AnyWindowHandle = h.app(|cx| sw::handle(cx)).unwrap().into();
    h.use_window(settings);
    h.keys("cmd-w");
    h.use_window(main);
    // Inactive: the status line's minute clock (it moves only while the window is active)
    // cannot draw a frame in the middle of the measurement.
    h.deactivate_window();
    h.settle();
    h.settle();
    let root = h.render_count();
    let shell = h.shell_renders();
    let all = twenty2nd_gpui::probe::renders();
    for _ in 0..100 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(h.render_count(), root, "no repaint while idle");
    assert_eq!(h.shell_renders(), shell);
    assert_eq!(
        twenty2nd_gpui::probe::renders(),
        all,
        "no view of any window rendered"
    );
}

/// Settings open on its Accounts page (where each pump turn refreshes it, G9b) over an idle
/// workspace: no window renders over 10 s of Harness time.
#[test]
fn idle_with_settings_on_accounts_stays_flat() {
    let mut h = Harness::with_bars();
    three_shells(&mut h);
    // A fixed wall clock: the page draws again when its minute moves on, and a real minute
    // boundary must not land in the measurement.
    let fixed = std::time::SystemTime::now();
    h.app(move |cx| {
        cx.set_global(twenty2nd_gpui::wall_clock::WallClock(std::rc::Rc::new(
            move || fixed,
        )))
    });
    h.app(|cx| sw::open(cx, Some(twenty2nd_gpui::settings_window::Page::Accounts)));
    let settings: gpui::AnyWindowHandle = h.app(|cx| sw::handle(cx)).unwrap().into();
    h.use_window(settings);
    h.settle();
    h.settle();
    let all = twenty2nd_gpui::probe::renders();
    for _ in 0..100 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(twenty2nd_gpui::probe::renders(), all, "nothing renders");
}

/// Undo Close (on in gpui): ⌘W parks the pane's session and the pane goes; ⇧⌘T brings it
/// back beside its neighbour with the same session, which nothing killed.
#[test]
fn close_pane_then_cmd_shift_t_brings_it_back() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitRight);
    h.wait_core("two panes", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    let panes = |c: &WorkspaceCore| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel]
            .active_tab()
            .unwrap()
            .leaves()
            .into_iter()
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
    };
    let before = h.core(panes);
    assert_eq!(before.len(), 2);
    h.core_mut(|c| c.close_pane());
    h.wait_core("parked", |c| !c.undo.busy() && c.undo.len() == 1);
    h.settle();
    assert_eq!(h.core(panes), before[..1]);
    h.keys("cmd-shift-t");
    h.wait_core("reopened", |c| !c.undo.busy() && c.undo.is_empty());
    h.settle();
    assert_eq!(h.core(panes), before);
    assert_eq!(stopped(&h), vec![before[1]], "parked once, never killed");
    assert!(!h.backend().calls().contains(&Call::Kill(before[1])));
}

// Rex adopt (X1g).

/// A program report as the daemon sends it.
fn report(
    state: ProgramState,
    msg: Option<&str>,
    progress: Option<u8>,
    app: Option<&str>,
) -> SessionReport {
    SessionReport {
        program: Some(ProgramView {
            state,
            kind: None,
            progress,
            app: app.map(str::to_owned),
            title: None,
            msg: msg.map(str::to_owned),
        }),
        cwd: None,
    }
}

/// The selected worktree's first group's tab capsules, as last drawn.
fn cells(h: &mut Harness) -> Vec<TabCell> {
    h.layout().groups[0].bar.clone().expect("a bar").tabs
}

fn selected(h: &mut Harness) -> Option<PathBuf> {
    h.core(|c| c.layout.selected.clone())
}

/// Wait for the selected worktree to be `path` with its shells started.
fn wait_selected(h: &mut Harness, path: &str) {
    h.wait_core("the worktree is selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new(path)) && c.pending_spawns.is_empty()
    });
    h.settle();
}

/// Every Dock badge count the shell set.
#[derive(Default)]
struct Badges(Vec<u32>);

impl BadgeSink for Badges {
    fn set(&mut self, count: u32) {
        self.0.push(count);
    }
}

/// `/r/app`'s first tab's agent reports blocked (`msg`) while the user is in `/r/app-x` and the
/// window is in the background; the fake notifier and a recording badge sink stand in for the
/// system's. Returns them and the blocked session.
fn blocked_away(msg: &str) -> (Harness, Arc<FakeNotifier>, Rc<RefCell<Badges>>, SessionId) {
    let mut h = Harness::with_bars();
    let notifier = Arc::new(FakeNotifier::default());
    let glue = Rc::new(RefCell::new(Some(NotifyGlue::new(
        NotifyConfig::default(),
        None,
        Box::new(SharedNotifier(Arc::clone(&notifier))),
        Box::new(NullPower),
    ))));
    let badges: Rc<RefCell<Badges>> = Rc::default();
    let sink = Rc::clone(&badges);
    h.app(move |cx| {
        cx.set_global(ShellServices {
            accounts: false,
            updates: Arc::new(NoSource),
            notify: Rc::new(move |_| glue.borrow_mut().take().unwrap_or_else(NotifyGlue::inert)),
            ..ShellServices::offline()
        });
        cx.set_global(Desktop {
            badge: sink,
            ..Desktop::inert()
        });
    });
    // `/r/app`: two tabs, the second in front; the first tab's shell runs an agent.
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    let tabs = h.core(tab_sessions);
    assert_eq!(tabs.len(), 2);
    let id = tabs[0];
    h.backend().set_report(
        id,
        report(ProgramState::Working, None, None, Some("claude")),
    );
    h.settle();
    // The user moves to `/r/app-x` and the window goes to the background.
    h.command(Command::NextWorktree);
    wait_selected(&mut h, "/r/app-x");
    h.set_window_active(false);
    h.settle();
    h.backend().set_report(
        id,
        report(ProgramState::Blocked, Some(msg), None, Some("claude")),
    );
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance_synced(Duration::from_millis(500));
    }
    (h, notifier, badges, id)
}

/// A blocked report in a background worktree, with the window in the background: its tab
/// shows the message as its title, the Dock badge reads 1 and exactly one notification goes
/// out (the fake notifier and a recording badge sink stand in for the system's).
#[test]
fn blocked_report_reaches_tab_badge_and_notification() {
    let msg = "Allow Bash?";
    let (mut h, notifier, badges, id) = blocked_away(msg);
    assert_eq!(fakes::wait_sent(&notifier, 1), 1, "one notification");
    {
        let sent = notifier.sent.lock().unwrap();
        assert_eq!(sent[0].session, id);
        assert_eq!(sent[0].reason, Reason::Blocked, "the program's own state");
        assert_eq!(sent[0].body, msg);
    }
    assert_eq!(h.core(twenty2nd_gpui::app_icon::badge_count), 1);
    assert_eq!(badges.borrow().0, [1], "the Dock badge was set to 1, once");
    // Back in `/r/app`: the blocked tab's title is the message.
    h.command(Command::PrevWorktree);
    wait_selected(&mut h, "/r/app");
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Waiting));
    assert!(c[0].blocked, "the title is the message");
    assert_eq!(c[0].full, msg);
    assert!(!c[1].blocked);
    // Nothing more went out, and the badge stayed.
    assert_eq!(notifier.sent.lock().unwrap().len(), 1);
    assert_eq!(badges.borrow().0, [1]);
}

/// G35: turning Blocked × Dock off (Settings → Notifications) takes the badge off at once,
/// and on again puts it back: the hook wakes the pump, no 10 s refresh is waited for.
#[test]
fn dock_badge_follows_a_matrix_change_at_once() {
    let (mut h, notifier, badges, _id) = blocked_away("Allow Bash?");
    assert_eq!(fakes::wait_sent(&notifier, 1), 1);
    assert_eq!(badges.borrow().0, [1]);
    let set_dock = |h: &mut Harness, on: bool| {
        h.app(move |cx| {
            let notify = cx.global::<sw::SettingsHooks>().notify.clone();
            notify(
                Box::new(move |c: &mut NotifyConfig| c.matrix.blocked.badge = on),
                cx,
            );
        });
    };
    // The hook's wake crosses a thread to reach the pump, so let it land: `settle` advances the
    // clock 30 ms in all, far short of the 10 s refresh the badge must not wait for. Under load
    // another pump turn may repeat the current count, so compare the changes, not every push.
    let changes = |b: &[u32]| {
        let mut v = b.to_vec();
        v.dedup();
        v
    };
    set_dock(&mut h, false);
    h.settle();
    assert_eq!(
        changes(&badges.borrow().0),
        [1, 0],
        "the badge went at once"
    );
    set_dock(&mut h, true);
    h.settle();
    assert_eq!(
        changes(&badges.borrow().0),
        [1, 0, 1],
        "and came back at once"
    );
}

/// The active tab's panes, in reading order.
fn tab_leaves(c: &WorkspaceCore) -> Vec<(PaneId, SessionId)> {
    let sel = c.layout.selected.as_ref().unwrap();
    c.layout.worktrees[sel].active_tab().unwrap().leaves()
}

/// Writes to `id`'s PTY since call `mark`, joined.
fn written_to(h: &Harness, mark: usize, id: SessionId) -> Vec<u8> {
    writes_since(h, mark)
        .into_iter()
        .filter(|(s, _)| *s == id)
        .flat_map(|(_, b)| b)
        .collect()
}

/// Wait (real time, ≤ 15 s) until `id`'s PTY has `want` since `mark`.
fn wait_written(h: &mut Harness, mark: usize, id: SessionId, want: &[u8]) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while written_to(h, mark, id) != want && std::time::Instant::now() < deadline {
        h.advance_synced(Duration::from_millis(5));
    }
    assert_eq!(written_to(h, mark, id), want, "typed into session {id}");
}

/// ⌘W on the focused pane parks it; ⇧⌘T brings back the same pane (its id and place) with
/// the same session, focused, and typing reaches that session: nothing was killed or spawned.
#[test]
fn undo_close_round_trip_keeps_session() {
    let mut h = Harness::with_bars();
    three_shells(&mut h);
    let closed = focused_session(&mut h);
    let before = h.core(tab_leaves);
    assert_eq!(before.len(), 3);
    let mark = h.backend().calls().len();

    h.keys("cmd-w");
    h.wait_core("parked", |c| !c.undo.busy() && c.undo.len() == 1);
    h.settle();
    let left: Vec<(PaneId, SessionId)> = before
        .iter()
        .copied()
        .filter(|(_, s)| *s != closed)
        .collect();
    assert_eq!(h.core(tab_leaves), left, "the pane went");

    h.keys("cmd-shift-t");
    h.wait_core("reopened", |c| !c.undo.busy() && c.undo.is_empty());
    h.settle();
    assert_eq!(
        h.core(tab_leaves),
        before,
        "the same pane, in its place, with its session"
    );
    assert_eq!(
        focused_session(&mut h),
        closed,
        "the restored pane is focused"
    );
    let calls = h.backend().calls()[mark..].to_vec();
    assert_eq!(
        calls
            .iter()
            .filter(|c| matches!(c, Call::Park(id, _) if *id == closed))
            .count(),
        1,
        "parked once"
    );
    assert!(calls.contains(&Call::Unpark(closed)));
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Spawn(_) | Call::Write(..))),
        "nothing killed, spawned or typed: {calls:?}"
    );

    // It is the same terminal: the keyboard is on it.
    let mark = h.backend().calls().len();
    h.type_text("x");
    wait_written(&mut h, mark, closed, b"x");
    assert_eq!(writes_since(&h, mark), vec![(closed, b"x".to_vec())]);
}

/// The rig's two worktrees as real directories under `root` (a rebuild starts shells only in
/// directories that exist).
fn real_ws(root: &Path) -> (Arc<twenty2nd_client::MemoryWorkspace>, PathBuf) {
    use twenty2nd_client::{MemoryWorkspace, Repo, RepoKind, Worktree};
    let (app, app_x) = (root.join("app"), root.join("app-x"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&app_x).unwrap();
    let wt = |path: &Path, branch: &str, is_main: bool| Worktree {
        path: path.to_path_buf(),
        branch: Some(branch.into()),
        head: "0".into(),
        is_main,
        locked: false,
        prunable: false,
    };
    let ws = Arc::new(MemoryWorkspace::new(vec![(
        Repo {
            name: "app".into(),
            root: app.clone(),
            kind: RepoKind::Git,
        },
        vec![wt(&app, "main", true), wt(&app_x, "x", false)],
    )]));
    (ws, app)
}

/// Every pane's session in the layout, by pane.
fn sessions_by_pane(c: &WorkspaceCore) -> BTreeMap<PaneId, SessionId> {
    c.layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs().flat_map(|t| t.leaves()).collect::<Vec<_>>())
        .collect()
}

/// R6: the daemon restarts (a new epoch). The layout stays as it was (a tab split right then
/// down, a second tab, the same focus); each pane gets a fresh shell of the new daemon, and
/// nothing is killed or typed.
#[test]
fn rebuild_after_epoch_change_keeps_splits() {
    let mut h = Harness::with_bars();
    let tree = twenty2nd_core::test_env::tempdir();
    let (ws, app) = real_ws(tree.path());
    h.open_workspace(ws);
    h.wait_core("the first shell", |c| {
        c.pending_spawns.is_empty() && !c.infos.is_empty()
    });
    h.settle();
    assert_eq!(selected(&mut h).as_deref(), Some(app.as_path()));
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    h.command(Command::SplitDown);
    wait_sessions(&mut h, 3);
    h.command(Command::NewTab);
    wait_sessions(&mut h, 4);
    h.command(Command::SelectTab(0));
    h.settle();
    assert_eq!(h.frame().panes.len(), 3, "the split tab in front");
    let layout = h.core(|c| c.layout.worktrees.clone());
    let old = h.core(sessions_by_pane);
    assert_eq!(old.len(), 4);

    let backend = h.backend();
    backend.restart_daemon();
    *lock(&backend.next) = 100;
    let mark = backend.calls().len();
    backend.set_epoch(Some(2));
    h.wait_core("the rebuilt shells", |c| {
        c.epoch == Some(2)
            && !c.epoch_pending
            && c.pending_spawns.is_empty()
            && sessions_by_pane(c)
                .values()
                .all(|s| !is_provisional(*s) && *s > 100)
    });
    h.settle();

    // Same worktrees, tabs, splits, ratios and focus: only the sessions changed.
    let now = h.core(sessions_by_pane);
    assert_eq!(
        now.keys().collect::<Vec<_>>(),
        old.keys().collect::<Vec<_>>(),
        "the same panes"
    );
    let mut expected = layout;
    for w in expected.values_mut() {
        for tab in w.tabs_mut() {
            for (pane, _) in tab.leaves() {
                assert!(tab.set_session(pane, now[&pane]));
            }
        }
    }
    assert_eq!(h.core(|c| c.layout.worktrees.clone()), expected);
    assert_eq!(h.frame().panes.len(), 3, "the split tab is drawn whole");
    let calls = backend.calls()[mark..].to_vec();
    assert_eq!(
        calls.iter().filter(|c| matches!(c, Call::Spawn(_))).count(),
        4,
        "one fresh shell per pane"
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
        "{calls:?}"
    );
    assert_eq!(
        h.core(|c| c.message.clone()).as_deref(),
        Some("The daemon restarted: rebuilt 4 terminals (agents need restarting)")
    );
}

/// The launcher's highlighted row's target.
fn selected_target(h: &mut Harness) -> Target {
    let rows = h.core(|c| c.launcher_rows());
    let sel = h.core(|c| c.launcher.as_ref().expect("launcher open").selected());
    rows[sel].entry.target.clone()
}

/// The settings as the Settings window's store holds them.
fn settings(h: &mut Harness) -> twenty2nd_core::prefs::settings::Settings {
    h.app(|cx| {
        let shared = SettingsStore::global(cx).read(cx).shared();
        let s = shared.lock().unwrap().clone();
        s
    })
}

/// The palette flips a setting (⇧⌘P "toggle status on tabs" Enter); ⌘. lists the blocked pane
/// of the other worktree and Enter goes there; ⌥⌘[ comes back to where the user was. No key
/// reaches a PTY on the way.
#[test]
fn palette_toggle_setting_then_activity_then_back() {
    let mut h = Harness::with_bars();
    h.open_rig();
    let a = focused_session(&mut h);
    h.command(Command::NextWorktree);
    wait_selected(&mut h, "/r/app-x");
    let b = focused_session(&mut h);
    assert_ne!(a, b);
    h.backend().set_report(
        a,
        report(ProgramState::Blocked, Some("Allow Bash?"), None, None),
    );
    h.core_mut(|c| c.waker.wake());
    h.wait_core("a is blocked", |c| {
        c.pane_statuses.get(&a) == Some(&PaneStatus::Waiting)
    });
    h.settle();
    let mark = h.backend().calls().len();

    // ⇧⌘P, the setting's row, Enter: it flips and the launcher closes.
    let before = settings(&mut h).status_on_tabs;
    h.keys("cmd-shift-p");
    assert!(launcher_open(&mut h));
    h.type_text("toggle status on tabs");
    assert_eq!(
        selected_target(&mut h),
        Target::Setting(SettingAction::Toggle(BoolKey::StatusOnTabs))
    );
    h.keys("enter");
    assert!(!launcher_open(&mut h), "a pick closes it");
    assert_eq!(settings(&mut h).status_on_tabs, !before);

    // ⌘.: the blocked pane is the top row; Enter focuses it in its worktree.
    h.keys("cmd-.");
    assert!(h.core(|c| c.activity_mode()));
    assert_eq!(h.core(|c| c.activity_highlight()), Some(a));
    h.keys("enter");
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new("/r/app")));
    assert_eq!(focused_session(&mut h), a);
    // A pump turn: the focus history records where focus is now (it follows once per tick).
    h.core_mut(|c| c.waker.wake());
    h.settle();

    // ⌥⌘[ goes back to `/r/app-x`'s pane.
    h.keys("cmd-alt-[");
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new("/r/app-x")));
    assert_eq!(focused_session(&mut h), b);
    assert_eq!(writes_since(&h, mark), vec![], "no key reached a PTY");
}

/// E3: Balance Splits and Split Best Fit, run from the palette (they have no chord) with a
/// terminal holding the keyboard: no key reaches a PTY; Balance keeps the panes and the focus,
/// Best Fit adds a pane that takes the focus and the typing.
#[test]
fn palette_only_pane_commands_type_nothing() {
    let mut h = Harness::with_bars();
    let ids = three_shells(&mut h);
    let focused = focused_session(&mut h);
    let mark = h.backend().calls().len();
    let tab = |h: &mut Harness| {
        h.core_mut(|c| {
            let body = c.focused_body();
            c.active_tab_mut().map(|t| t.rects(body))
        })
        .expect("a tab")
    };

    // ⇧⌘P, "balance splits", Enter: the three columns even out.
    h.keys("cmd-shift-p");
    assert!(launcher_open(&mut h));
    h.type_text("balance splits");
    assert_eq!(
        selected_target(&mut h),
        Target::Command(Command::BalanceSplits)
    );
    h.keys("enter");
    assert!(!launcher_open(&mut h), "a pick closes it");
    h.settle();
    assert_eq!(writes_since(&h, mark), vec![], "no key reached a PTY");
    assert_eq!(h.frame().panes.len(), 3);
    assert_eq!(focused_session(&mut h), focused);
    let widths: Vec<f32> = tab(&mut h).iter().map(|(_, r)| r.width()).collect();
    for w in &widths {
        assert!((w - widths[0]).abs() <= 16.0, "{widths:?}");
    }

    // ⇧⌘P, "split pane best fit", Enter: a fourth pane, focused.
    h.keys("cmd-shift-p");
    h.type_text("split pane best fit");
    assert_eq!(
        selected_target(&mut h),
        Target::Command(Command::SplitBestFit)
    );
    h.keys("enter");
    assert!(!launcher_open(&mut h));
    wait_sessions(&mut h, 4);
    assert_eq!(writes_since(&h, mark), vec![], "no key reached a PTY");
    assert_eq!(h.frame().panes.len(), 4);
    let new = focused_session(&mut h);
    assert!(!ids.contains(&new), "the new pane has the focus");
    let mark = h.backend().calls().len();
    h.type_text("x");
    wait_written(&mut h, mark, new, b"x");
    assert_eq!(writes_since(&h, mark), vec![(new, b"x".to_vec())]);
}

/// Each new chord (⇧⌘T, ⌘., ⌘↑, ⌘↓, ⌥⌘[, ⌥⌘], ⇧⌘X, and G5's ⌘PgUp, ⌘PgDn, ⌘Home, ⌘End,
/// ⌘0, ⌃⌘F) pressed with a terminal holding the keyboard: each is a command, never PTY
/// bytes. The prompt jumps ask the daemon; copy mode (F3) takes the keys until Esc; the
/// scroll chords scroll the focused pane; ⌘0 resets the text size; ⌃⌘F enters and leaves
/// full screen; the terminal still types afterwards.
#[test]
fn no_keys_reach_ptys_from_new_chords() {
    let mut h = Harness::with_bars();
    three_shells(&mut h);
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();
    let keymap = Keymap::default();
    for c in GPUI_ONLY {
        // The palette-only commands have no chord (`palette_only_pane_commands_type_nothing`
        // runs E3's two; F4's Reload Keybindings only re-reads `keybindings.json`; E6's Copy
        // Debug Info has `copy_debug_info_fills_the_clipboard`); no other
        // gpui-only command may lose its chord (the gpui table's: Rex batch 2's ⌘K, ⇧⌘S,
        // ⌥⌘U included).
        let Some(chord) = keymap.chord(*c) else {
            assert!(
                matches!(
                    c,
                    Command::BalanceSplits
                        | Command::SplitBestFit
                        | Command::ReloadKeybindings
                        | Command::CopyDebugInfo
                        | Command::MuteTab
                        | Command::ToggleSidebarTabs
                        | Command::ToggleQuickTerminal
                        | Command::SelectAllInPane
                        | Command::RenameTab
                        | Command::RenamePane
                        | Command::AddRepoByPath
                ),
                "{c:?} lost its Mac chord"
            );
            continue;
        };
        let ks = twenty2nd_gpui::keymap::keystroke(chord);
        if *c == Command::ResetFontSize {
            h.command(Command::TermFontBigger);
            assert_eq!(h.core(|c| c.prefs.font_size), 15.0);
        }
        let before = h.backend().calls().len();
        h.keys(&ks);
        match c {
            Command::UndoClose => assert_eq!(
                h.core(|c| c.message.clone()).as_deref(),
                Some("Nothing to undo"),
                "{ks}"
            ),
            Command::ToggleActivity => {
                assert!(h.core(|c| c.activity_mode()), "{ks}");
                // Esc leaves the mode (and gives the keyboard back to the pane).
                h.keys("escape");
                assert!(!h.core(|c| c.activity_mode()));
            }
            Command::CopyMode => {
                let id = focused_session(&mut h);
                let copying =
                    |h: &mut Harness| h.core(|c| c.terminal(id).is_some_and(|t| t.copy.is_some()));
                assert!(copying(&mut h), "{ks}");
                // Its keys type nothing; Esc leaves it.
                h.keys("j k v y");
                h.keys(&ks);
                h.keys("escape");
                assert!(!copying(&mut h), "{ks}");
            }
            Command::ScrollPageUp
            | Command::ScrollPageDown
            | Command::ScrollToTop
            | Command::ScrollToBottom => {
                let id = focused_session(&mut h);
                let rows = h
                    .core(|c| c.terminal(id).and_then(|t| t.last_size))
                    .map(|s| i32::from(s.rows))
                    .expect("a drawn pane");
                let want = match c {
                    Command::ScrollPageUp => rows,
                    Command::ScrollPageDown => -rows,
                    Command::ScrollToTop => SCROLL_ALL,
                    _ => -SCROLL_ALL,
                };
                let scrolls: Vec<(SessionId, i32)> = h.backend().calls()[before..]
                    .iter()
                    .filter_map(|c| match c {
                        Call::Scroll(id, n) => Some((*id, *n)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(scrolls, vec![(id, want)], "{ks}");
            }
            Command::ResetFontSize => assert_eq!(h.core(|c| c.prefs.font_size), 14.0, "{ks}"),
            Command::ToggleFullScreen => {
                assert!(h.with_window(|w, _| w.is_fullscreen()), "{ks}");
                h.keys(&ks);
                assert!(!h.with_window(|w, _| w.is_fullscreen()), "{ks} again");
            }
            // Rex batch 2: ⌘K opens the worktree picker (Esc closes it); ⇧⌘S swaps the
            // layout and back.
            Command::ChangeWorktree => {
                assert!(
                    h.core(|c| c.launcher.as_ref().is_some_and(|l| l.is_picker())),
                    "{ks}"
                );
                h.keys("escape");
                assert!(h.core(|c| c.launcher.is_none()), "{ks}");
            }
            Command::ToggleToolbarLayout => {
                let flipped = h.core(|c| c.prefs.tab_bar_position);
                h.keys(&ks);
                assert_ne!(h.core(|c| c.prefs.tab_bar_position), flipped, "{ks} again");
            }
            _ => {}
        }
        assert_eq!(writes_since(&h, mark), vec![], "{ks} typed nothing");
    }
    h.settle();
    assert_eq!(writes_since(&h, mark), vec![], "no bytes in any PTY");
    assert_eq!(h.frame().panes.len(), 3, "no pane closed or opened");
    let jumps: Vec<(SessionId, i8)> = h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::JumpPrompt(id, dir) => Some((*id, *dir)),
            _ => None,
        })
        .collect();
    assert_eq!(jumps, vec![(pane, -1), (pane, 1)], "⌘↑ / ⌘↓ ask the daemon");
    // Back / forward may have moved the focus between the panes; the terminal that has it
    // types, and only it.
    let now = focused_session(&mut h);
    let mark = h.backend().calls().len();
    h.type_text("x");
    wait_written(&mut h, mark, now, b"x");
    assert_eq!(writes_since(&h, mark), vec![(now, b"x".to_vec())]);
}

/// Rex keys (batch 2, spec §5 / G15-G17) pressed with a terminal holding the keyboard: each
/// runs its command and no byte reaches a PTY. ⌘T a new tab at the end of the worktree in the
/// focused pane's directory; ⌘K the worktree picker; ⇧⌘P the palette; ⌘/ (and ⌘B) the
/// sidebar; ⇧⌘S the toolbar layout; ⌥⌘W (and ⇧⌘W) Close Tab; ⌥⌘U Mark as Unread.
#[test]
fn rex_chords_run_their_commands_and_type_nothing() {
    let mut h = Harness::with_bars();
    three_shells(&mut h);
    let mark = h.backend().calls().len();
    let tabs = |h: &mut Harness| {
        h.core(|c| {
            let sel = c.layout.selected.clone().unwrap();
            c.layout.worktrees[&sel].tabs().count()
        })
    };
    let launcher = |h: &mut Harness| h.core(|c| c.launcher.as_ref().map(|l| l.is_picker()));
    // ⌘T: a new tab, the last one, focused.
    let before = tabs(&mut h);
    h.keys("cmd-t");
    wait_sessions(&mut h, 4);
    assert_eq!(tabs(&mut h), before + 1, "⌘T");
    assert_eq!(launcher(&mut h), None, "⌘T opens no launcher");
    let last = h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let wt = &c.layout.worktrees[&sel];
        let g = wt.group(wt.focused).unwrap();
        g.active + 1 == g.tabs.len()
    });
    assert!(last, "the new tab is the last one and active");
    // ⌘K: the picker; ⇧⌘P: the palette.
    h.keys("cmd-k");
    assert_eq!(launcher(&mut h), Some(true), "⌘K");
    h.keys("escape");
    h.keys("cmd-shift-p");
    assert_eq!(launcher(&mut h), Some(false), "⇧⌘P");
    h.keys("escape");
    // ⌘/ and ⌘B: the sidebar.
    let hidden = |h: &mut Harness| h.core(|c| c.sidebar_hidden());
    let was = hidden(&mut h);
    h.keys("cmd-/");
    assert_ne!(hidden(&mut h), was, "⌘/");
    h.keys("cmd-b");
    assert_eq!(hidden(&mut h), was, "⌘B");
    // ⇧⌘S: the layout, twice.
    let layout = h.core(|c| c.prefs.tab_bar_position);
    h.keys("cmd-shift-s");
    assert_ne!(h.core(|c| c.prefs.tab_bar_position), layout, "⇧⌘S");
    h.keys("cmd-shift-s");
    assert_eq!(h.core(|c| c.prefs.tab_bar_position), layout, "⇧⌘S again");
    // ⌥⌘U: Mark as Unread on the focused tab (nothing to mark: no change, no bytes).
    h.keys("cmd-alt-u");
    // ⌥⌘W: Close Tab (a shell: no confirmation).
    let before = tabs(&mut h);
    h.keys("cmd-alt-w");
    h.settle();
    assert_eq!(tabs(&mut h), before - 1, "⌥⌘W");
    h.settle();
    assert_eq!(writes_since(&h, mark), vec![], "no bytes in any PTY");
}

/// G5: ⌃Tab and ⌃⇧Tab step through the tabs as ⌘⇧] and ⌘⇧[ do, and never type a Tab.
#[test]
fn ctrl_tab_steps_tabs_and_types_nothing() {
    let mut h = Harness::with_bars();
    h.open_rig();
    wait_sessions(&mut h, 1);
    h.command(Command::NewTab);
    wait_sessions(&mut h, 2);
    h.command(Command::NewTab);
    wait_sessions(&mut h, 3);
    let active = |h: &mut Harness| {
        h.core(|c| {
            let sel = c.layout.selected.clone().unwrap();
            let wt = &c.layout.worktrees[&sel];
            wt.group(wt.focused).map(|g| g.active).unwrap()
        })
    };
    assert_eq!(active(&mut h), 2, "the newest tab");
    let mark = h.backend().calls().len();
    h.keys("ctrl-tab");
    assert_eq!(active(&mut h), 0, "⌃Tab wraps to the first tab");
    h.keys("ctrl-shift-tab");
    assert_eq!(active(&mut h), 2, "⌃⇧Tab back to the last");
    h.keys("ctrl-shift-tab");
    assert_eq!(active(&mut h), 1);
    h.settle();
    assert_eq!(writes_since(&h, mark), vec![], "no Tab reached a PTY");
}

/// G1: ⌘← ⌘→ ⌘⌫ ⌥← ⌥→ type macOS's text-editing bytes (^A ^E ^U ESC b ESC f) into the
/// focused pane only; ⌥⌫ keeps ESC DEL. These are not commands, so
/// `no_keys_reach_ptys_from_new_chords` (which presses command chords) does not cover them.
/// A chord bound to a command in keybindings.json runs the command and types nothing.
#[test]
fn text_edit_keys_reach_the_focused_pty() {
    let mut h = Harness::with_bars();
    three_shells(&mut h);
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();
    h.keys("cmd-left cmd-right cmd-backspace alt-left alt-right alt-backspace");
    wait_written(&mut h, mark, pane, b"\x01\x05\x15\x1bb\x1bf\x1b\x7f");
    h.settle();
    assert!(
        writes_since(&h, mark).iter().all(|(s, _)| *s == pane),
        "only the focused pane types"
    );
    assert_eq!(h.frame().panes.len(), 3, "no command ran");
    // Rebound: ⌘← splits instead (down: a 4th column is too narrow); ⌘→ still types.
    std::fs::write(
        h.paths().root.join("keybindings.json"),
        r#"[{ "command": "split_down", "keys": "cmd-left" }]"#,
    )
    .unwrap();
    h.command(Command::ReloadKeybindings);
    h.settle();
    let mark = h.backend().calls().len();
    h.keys("cmd-left");
    wait_sessions(&mut h, 4);
    h.settle();
    assert_eq!(writes_since(&h, mark), vec![], "⌘← ran split_down only");
    let now = focused_session(&mut h);
    h.keys("cmd-right");
    wait_written(&mut h, mark, now, b"\x05");
}

/// F1 (Mac hand check): Reload Keybindings run from its own bound chord, then the chord the
/// reload just bound. The first ⌘← after the reload splits and no byte reaches a PTY. (On the
/// Mac a covered window draws only when the next input arrives, so its screenshots lag one
/// input. That lag made the first press look swallowed.)
#[test]
fn a_chord_bound_by_a_chord_run_reload_works_at_once() {
    let mut h = Harness::with_bars();
    h.open_rig();
    let file = h.paths().root.join("keybindings.json");
    std::fs::write(
        &file,
        r#"[{ "command": "reload_keybindings", "keys": "cmd-shift-u" }]"#,
    )
    .unwrap();
    h.command(Command::ReloadKeybindings);
    h.settle();
    std::fs::write(
        &file,
        r#"[{ "command": "reload_keybindings", "keys": "cmd-shift-u" },
            { "command": "split_right", "keys": "cmd-left" }]"#,
    )
    .unwrap();
    let mark = h.backend().calls().len();
    // Both chords in one go: no settle between the reload and the press.
    h.keys("cmd-shift-u cmd-left");
    wait_sessions(&mut h, 2);
    h.settle();
    assert_eq!(h.frame().panes.len(), 2, "the first ⌘← split");
    assert_eq!(writes_since(&h, mark), vec![], "⌘← ran split_right only");
}

/// E6: Copy Debug Info (palette only) puts the report on the clipboard and says so in an Info
/// notice; no PTY sees a byte.
#[test]
fn copy_debug_info_fills_the_clipboard() {
    let mut h = Harness::with_bars();
    h.open_rig();
    h.set_clipboard("before");
    let mark = h.backend().calls().len();
    h.command(Command::CopyDebugInfo);
    let text = h.clipboard_text().expect("clipboard text");
    assert!(text.starts_with("22nd debug info"), "{text}");
    assert!(text.contains("protocol: "), "{text}");
    assert!(!text.contains("/r/app"), "{text}");
    h.core(|c| {
        assert_eq!(c.message.as_deref(), Some("Debug info copied"));
        assert_eq!(c.info_message.as_deref(), Some("Debug info copied"));
    });
    assert_eq!(writes_since(&h, mark), vec![]);
}
