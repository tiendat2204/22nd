//! Cross-flow tests (G11, decision 6): several views in one app, end to end through the
//! Harness. Each flow crosses the seams the single-view tests do not: the launcher, the find
//! bar, the Settings window and the terminals sharing the keyboard; a tab drag feeding the
//! close band; Telex in every input; and the whole app idling after all of it.

mod support;

use std::time::Duration;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::workspace::dialogs_flow::Dialog;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_gpui::settings_window::{self as sw, SettingsView};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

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

/// ⌘T, type, Esc; ⌘F, type, Esc; ⌘,, type, ⌘W: each overlay keeps its own text, and no byte
/// reaches any PTY until the terminal has the keyboard again.
#[test]
fn launcher_then_find_then_settings_keep_keys_apart() {
    let mut h = Harness::new();
    let ids = three_shells(&mut h);
    let main = h.main_handle().unwrap();
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();

    h.keys("cmd-t");
    assert!(launcher_open(&mut h), "⌘T opens the launcher");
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
    let mut h = Harness::new();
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
    let mut h = Harness::new();
    let ids = three_shells(&mut h);
    let pane = focused_session(&mut h);
    let mark = h.backend().calls().len();

    // tieengs → tiếng in the launcher.
    h.keys("cmd-t");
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

/// After the launcher, the find bar and Settings were opened and closed, three shells idle
/// (the window inactive, so the minute clock stays out): nothing renders over 10 s of Harness
/// time (root, shell or any terminal).
#[test]
fn idle_renders_stay_flat() {
    let mut h = Harness::new();
    three_shells(&mut h);
    let main = h.main_handle().unwrap();
    h.keys("cmd-t");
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
    let mut h = Harness::new();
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
    let mut h = Harness::new();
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
