//! The workspace shell over `WorkspaceCore` through the Harness: startup and lifecycle (twins
//! of egui's `workspace_view.rs`), the pump (Review Focus 2), the saved layout across frontends
//! (Review Focus 3), a new daemon epoch (Review Focus 4), and idle.

mod support;

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::geom::{vec2, Pos2, Rect};
use twenty2nd_core::notify::{fakes, NotifyGlue};
use twenty2nd_core::prefs::update_check::NoSource;
use twenty2nd_core::workspace::core::SPAWN_SIZE;
use twenty2nd_core::workspace::frame_cache::MIN_GROUP;
use twenty2nd_core::workspace::groups::{GroupNode, Side, WorktreeTabs};
use twenty2nd_core::workspace::layout::{self, LayoutFile};
use twenty2nd_core::workspace::panes::Tab;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId, SessionInfo};

fn shell_info(id: SessionId, tag: &str) -> SessionInfo {
    SessionInfo {
        id,
        tag: tag.into(),
        title: None,
        size: SPAWN_SIZE,
        exit: None,
        status: Default::default(),
    }
}

fn panes_of(c: &WorkspaceCore, wt: &str) -> Vec<SessionId> {
    c.layout
        .worktrees
        .get(Path::new(wt))
        .map(|w| {
            w.tabs()
                .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                .collect()
        })
        .unwrap_or_default()
}

/// The focused tab's sessions in the selected worktree.
fn tab_sessions(h: &mut Harness) -> Vec<SessionId> {
    h.core(|c| {
        c.layout
            .selected
            .as_ref()
            .and_then(|s| c.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())
            .map(|t| t.leaves().into_iter().map(|(_, s)| s).collect())
            .unwrap_or_default()
    })
}

fn writes(h: &Harness) -> Vec<(SessionId, Vec<u8>)> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(id, b) => Some((id, b)),
            _ => None,
        })
        .collect()
}

#[test]
fn start_opens_one_shell_in_first_worktree() {
    let mut h = Harness::new();
    h.open_rig();
    let selected = h.core(|c| c.layout.selected.clone());
    assert_eq!(selected.as_deref(), Some(Path::new("/r/app")));
    let spawns: Vec<String> = h
        .backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Spawn(tag) => Some(tag),
            _ => None,
        })
        .collect();
    assert_eq!(
        spawns,
        vec!["/r/app".to_owned()],
        "one shell, in the first worktree"
    );
    let sessions = tab_sessions(&mut h);
    assert_eq!(sessions.len(), 1);
    // Its pane is drawn with a view whose state is the core's.
    let frame = h.frame();
    assert_eq!(frame.panes.len(), 1);
    assert_eq!(frame.panes[0].session, sessions[0]);
    let shell = h.shell();
    let views = h.read_entity(&shell, |s| s.views.keys().copied().collect::<Vec<_>>());
    assert_eq!(views, sessions);
    assert!(h.core(|c| c.terminal(sessions[0]).is_some()));
    assert_eq!(
        h.read_entity(&shell, |s| s.keyboard_session()),
        Some(sessions[0])
    );
}

#[test]
fn split_then_typing_reaches_only_focused_pane() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    h.wait_core("the split's shell", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    let sessions = tab_sessions(&mut h);
    assert_eq!(sessions.len(), 2);
    let focused = h.core(|c| c.focused_session_now()).expect("a focused pane");
    assert_eq!(focused, sessions[1], "the new pane has the focus");
    let before = writes(&h).len();
    h.type_text("x");
    let typed: Vec<_> = writes(&h).into_iter().skip(before).collect();
    assert_eq!(typed, vec![(focused, b"x".to_vec())]);
    // Focus the other pane: typing follows.
    h.command(Command::FocusPrevPane);
    h.type_text("y");
    let typed: Vec<_> = writes(&h).into_iter().skip(before + 1).collect();
    assert_eq!(typed, vec![(sessions[0], b"y".to_vec())]);
}

#[test]
fn new_tab_and_worktree_switch() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::NewTab);
    h.wait_core("the second tab's shell", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    let tabs = h.core(|c| c.layout.worktrees[Path::new("/r/app")].tabs().count());
    assert_eq!(tabs, 2);
    h.command(Command::NextWorktree);
    h.wait_core("app-x's shell", |c| {
        c.layout.selected.as_deref() == Some(Path::new("/r/app-x"))
            && !panes_of(c, "/r/app-x").is_empty()
            && c.pending_spawns.is_empty()
    });
    h.settle();
    let x = h.core(|c| panes_of(c, "/r/app-x"));
    assert_eq!(x.len(), 1);
    assert_eq!(h.frame().panes.len(), 1);
    assert_eq!(
        h.frame().panes[0].session,
        x[0],
        "the shell draws app-x's pane"
    );
    // The tabs of app stay (their views are not drawn, their states stay).
    assert_eq!(h.core(|c| panes_of(c, "/r/app")).len(), 2);
}

#[test]
fn groups_survive_a_restart_and_their_sessions_reattach() {
    // Above keeps groups; Left flattens them (Rex tabs G20, `tests/rex_tabs.rs`).
    let mut h = Harness::with_bars();
    let path = h.paths().layout();
    let backend = h.backend();
    let mut layout = LayoutFile {
        epoch: Some(1),
        selected: Some("/r/app-x".into()),
        ..LayoutFile::default()
    };
    let (p1, p2) = (layout.alloc_pane(), layout.alloc_pane());
    let mut wt = WorktreeTabs::single(vec![Tab::new(p1, 1), Tab::new(p2, 2)], 0);
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
    wt.move_tab_to_new_group(wt.focused, 1, wt.focused, Side::Bottom, area, MIN_GROUP)
        .unwrap();
    wt.set_ratio(&[], 0.3);
    layout.worktrees.insert("/r/app-x".into(), wt);
    layout::save(&path, &layout).unwrap();
    *lock(&backend.next) = 2;
    for id in [1, 2] {
        backend.add_session(shell_info(id, "/r/app-x"));
    }
    h.open_workspace(Harness::memory_ws());
    h.settle();
    let groups = h.core(|c| {
        let w = &c.layout.worktrees[Path::new("/r/app-x")];
        (
            w.groups()
                .iter()
                .map(|g| {
                    g.tabs
                        .iter()
                        .flat_map(|t| t.leaves())
                        .map(|(_, s)| s)
                        .collect()
                })
                .collect::<Vec<Vec<SessionId>>>(),
            matches!(w.groups, GroupNode::Split { ratio, .. } if ratio == 0.3),
        )
    });
    assert_eq!(groups.0, vec![vec![1], vec![2]]);
    assert!(groups.1, "the split's ratio came back");
    let calls = backend.calls();
    assert!(calls.contains(&Call::Attach(1)) && calls.contains(&Call::Attach(2)));
    assert!(!calls.iter().any(|c| matches!(c, Call::Spawn(_))));
    // Both groups are drawn, each with its terminal.
    let frame = h.frame();
    let mut drawn: Vec<_> = frame.panes.iter().map(|p| p.session).collect();
    drawn.sort_unstable();
    assert_eq!(drawn, vec![1, 2]);
}

#[test]
fn saved_ids_of_another_epoch_are_not_bound() {
    for saved in [Some(7), None] {
        let mut h = Harness::new();
        let path = h.paths().layout();
        let backend = h.backend();
        let mut layout = LayoutFile {
            epoch: saved,
            selected: Some("/r/app-x".into()),
            ..LayoutFile::default()
        };
        let pane = layout.alloc_pane();
        layout.worktrees.insert(
            "/r/app-x".into(),
            WorktreeTabs::single(vec![Tab::new(pane, 1)], 0),
        );
        layout::save(&path, &layout).unwrap();
        *lock(&backend.next) = 1;
        backend.add_session(shell_info(1, "/r/app"));
        h.open_workspace(Harness::memory_ws());
        h.settle();
        let (x, app, epoch) = h.core(|c| {
            (
                panes_of(c, "/r/app-x"),
                panes_of(c, "/r/app"),
                c.layout.epoch,
            )
        });
        assert!(
            !x.contains(&1),
            "saved epoch {saved:?}: another daemon's session 1 shown as ours"
        );
        assert_eq!(app, vec![1], "rebuilt from the live session's tag");
        assert_eq!(epoch, Some(1));
    }
}

/// Review Focus 2: with nothing drawn (a hidden window), the pump still ticks the core from
/// wakes and timers: a Running → Waiting agent in an inactive window notifies once, after the
/// hold, and no frame is rendered for it.
#[test]
fn pump_ticks_and_notifies_without_render() {
    let r = fakes::rig();
    let notifier = Arc::clone(&r.notifier);
    let glue = Rc::new(std::cell::RefCell::new(Some(r.glue)));
    let mut h = Harness::new();
    h.app(|cx| {
        let glue = Rc::clone(&glue);
        cx.set_global(ShellServices {
            accounts: false,
            updates: Arc::new(NoSource),
            notify: Rc::new(move |_| glue.borrow_mut().take().unwrap_or_else(NotifyGlue::inert)),
            ..ShellServices::offline()
        })
    });
    h.open_rig();
    let id = tab_sessions(&mut h)[0];
    // Another worktree is selected, so the agent's pane is not the watched one either.
    h.command(Command::NextWorktree);
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new("/r/app-x")) && c.pending_spawns.is_empty()
    });
    h.settle();
    h.set_window_active(false);
    h.stop_drawing();
    let renders = h.render_count();
    let shell_renders = h.shell_renders();
    let backend = h.backend();
    let set = |state: AgentState| {
        let mut infos = lock(&backend.infos);
        let info = infos.get_mut(&id).unwrap();
        info.status = AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention: false,
        };
    };
    set(AgentState::Running);
    h.wait_core("the core sees it run", |c| {
        c.infos
            .get(&id)
            .is_some_and(|i| i.status.state == AgentState::Running)
    });
    // Run longer than the hold, so its end counts.
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    set(AgentState::Waiting);
    h.wait_core("the core sees it wait", |c| {
        c.infos
            .get(&id)
            .is_some_and(|i| i.status.state == AgentState::Waiting)
    });
    assert_eq!(
        notifier.sent.lock().unwrap().len(),
        0,
        "still inside the hold"
    );
    // Past the hold: only the pump's timer can deliver it (nothing is drawn).
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    assert_eq!(fakes::wait_sent(&notifier, 1), 1, "one delivery");
    assert_eq!(h.render_count(), renders, "no frame was drawn");
    assert_eq!(h.shell_renders(), shell_renders);
    let shell = h.shell();
    assert!(h.read_entity(&shell, |s| s.pump_turns()) > 0);
}

/// Review Focus 3: a layout saved by egui loads in the gpui shell and saves back byte for
/// byte (two groups, a split, a hidden sidebar).
#[test]
fn gpui_saved_layout_round_trips_through_core() {
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/tests/fixtures/layout-v2.json"
    ))
    .unwrap();
    // Above keeps groups (Left would flatten them: Rex tabs G20).
    let mut h = Harness::with_bars();
    let path = h.paths().layout();
    std::fs::write(&path, &fixture).unwrap();
    let backend = h.backend();
    backend.set_epoch(Some(65261));
    *lock(&backend.next) = 14;
    for (id, tag) in [(11, "/a"), (12, "/a"), (13, "/a"), (14, "/b")] {
        backend.add_session(shell_info(id, tag));
    }
    use twenty2nd_client::{MemoryWorkspace, Repo, RepoKind, Worktree};
    let wt = |path: &str, is_main: bool| Worktree {
        path: path.into(),
        branch: Some(path.trim_start_matches('/').into()),
        head: "0".into(),
        is_main,
        locked: false,
        prunable: false,
    };
    let ws = Arc::new(MemoryWorkspace::new(vec![(
        Repo {
            name: "r".into(),
            root: "/r".into(),
            kind: RepoKind::Git,
        },
        vec![wt("/a", true), wt("/b", false)],
    )]));
    h.open_workspace(ws);
    h.settle();
    assert!(
        h.core(|c| c.sidebar_hidden()),
        "the hidden sidebar came back"
    );
    assert_eq!(h.frame().panes.len(), 3, "two groups, one of them split");
    // Toggle the sidebar there and back: the layout is saved through the core.
    h.command(Command::ToggleSidebar);
    h.command(Command::ToggleSidebar);
    h.core_mut(|c| c.save_now());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        fixture,
        "saved byte for byte"
    );
    // And what the gpui shell saved loads back the same through core.
    let back = layout::load_for_launch(&path, true);
    let mut same = back.clone();
    same.epoch = Some(65261);
    assert_eq!(back, same);
}

/// Review Focus 4: a new daemon epoch drops the old sessions' views without a panic.
#[test]
fn removed_sessions_drop_their_views() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    h.wait_core("two shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    let old = tab_sessions(&mut h);
    let shell = h.shell();
    assert_eq!(h.read_entity(&shell, |s| s.views.len()), 2);
    let backend = h.backend();
    backend.restart_daemon();
    backend.set_epoch(Some(2));
    h.wait_core("the new epoch's shell", |c| {
        c.epoch == Some(2) && c.pending_spawns.is_empty() && !c.infos.is_empty()
    });
    h.settle();
    let shell = h.shell();
    let views: Vec<SessionId> = h.read_entity(&shell, |s| s.views.keys().copied().collect());
    let now = tab_sessions(&mut h);
    assert_eq!(views, now, "only the new lineage's views");
    assert!(h.core(|c| old
        .iter()
        .all(|s| c.terminal(*s).is_none() || now.contains(s))));
}

/// Idle: three shells, nothing changing: no frame for 5 s.
#[test]
fn idle_shell_renders_stay_flat() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    h.wait_core("two", |c| c.pending_spawns.is_empty() && c.infos.len() == 2);
    h.command(Command::SplitDown);
    h.wait_core("three", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 3
    });
    h.settle();
    h.settle();
    let renders = h.render_count();
    let shell = h.shell_renders();
    for _ in 0..50 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(h.render_count(), renders, "no repaint while idle");
    assert_eq!(h.shell_renders(), shell);
}

/// Fix round 1: a setting changed at the daemon gate (no shell yet) is saved once the shell
/// starts, through the core's debounce.
#[test]
fn a_setting_changed_at_the_gate_is_saved_when_the_shell_starts() {
    use twenty2nd_core::prefs::settings::{Settings, TabBarPosition};
    use twenty2nd_gpui::gate_view::RETRY;
    let mut h = Harness::new();
    let wiring = h.wiring_on(Harness::memory_ws());
    h.open_gate_then(wiring);
    // Left is the gpui default now (Rex UI G1): change to Below.
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Below);
    let file = h.paths().root.join("settings.json");
    assert!(!file.exists());
    h.click_on(RETRY);
    h.wait_until("the shell runs", |root, _| root.is_running());
    h.wait_core("the core saved it", |_| file.exists());
    assert_eq!(
        Settings::load(&h.paths().root).tab_bar_position,
        TabBarPosition::Below
    );
}

/// Fix round 1: quitting from the daemon gate saves a setting changed there.
#[test]
fn quitting_from_the_gate_saves_a_changed_setting() {
    use twenty2nd_core::prefs::settings::{Settings, TabBarPosition};
    let mut h = Harness::new();
    let wiring = h.wiring_on(Harness::memory_ws());
    h.open_gate_then(wiring);
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Right);
    let root = h.paths().root.clone();
    assert!(!root.join("settings.json").exists());
    h.shutdown();
    assert_eq!(
        Settings::load(&root).tab_bar_position,
        TabBarPosition::Right
    );
}

/// Fix round 1 (TODO(G7) / TODO(G8)): an open launcher or dialog draws nothing yet, so Esc
/// closes it rather than leave every shortcut held.
#[test]
fn esc_closes_an_unseen_launcher_or_dialog() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::OpenLauncher);
    assert!(h.core(|c| c.launcher.is_some()));
    h.keys("escape");
    assert!(h.core(|c| c.launcher.is_none()), "Esc closed the launcher");
    h.command(Command::AddRepoByPath);
    assert!(h.core(|c| c.dialog.is_some()));
    h.keys("escape");
    assert!(h.core(|c| c.dialog.is_none()), "Esc cancelled the dialog");
    // With nothing open, Esc goes to the terminal as before.
    let before = writes(&h).len();
    h.keys("escape");
    let session = h.core(|c| c.focused_session_now()).unwrap();
    assert_eq!(writes(&h)[before..], [(session, b"\x1b".to_vec())]);
}

/// Fix round 1: leaving the Accounts page cancels its band at once (the pump is woken).
#[test]
fn leaving_the_accounts_page_cancels_its_band_at_once() {
    use twenty2nd_accounts::Tool;
    use twenty2nd_core::settings_nav::Page;
    let mut h = Harness::new();
    h.open_rig();
    h.app(|cx| twenty2nd_gpui::settings_window::open(cx, Some(Page::Accounts)));
    h.core_mut(|c| c.accounts.view_mut().start_add(Tool::Claude));
    let shell = h.shell();
    let turns = h.read_entity(&shell, |s| s.pump_turns());
    h.app(|cx| twenty2nd_gpui::settings_window::open(cx, Some(Page::General)));
    // No clock moves: only the wake can run the pump.
    assert!(h.read_entity(&shell, |s| s.pump_turns()) > turns);
    assert!(
        !h.core(|c| c.accounts.has_dialog()),
        "cancelled without a timer"
    );
}

/// Rex adopt (A2): the gpui shell turns on every Rex-adopt behaviour in its core.
#[test]
fn shell_sets_gpui_features() {
    use twenty2nd_core::features::Features;
    let mut h = Harness::new();
    h.open_rig();
    assert_eq!(h.core(|c| c.features), Features::GPUI);
}
