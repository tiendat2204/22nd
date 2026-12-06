//! Sessions across daemon lineages, slow and refused daemons, and session details, through
//! `WorkspaceCore::tick` (the `workspace_view`, `group_tests` and `fix_tests` twins).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::{AccountId, Selection, Tool};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionDetail, SessionId, SessionInfo};

use twenty2nd_client::Workspace;

use super::rig::{memory_ws, rig_seeded, Rig};
use crate::accounts::session_accounts::Launched;
use crate::accounts::view::AccountsView;
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::geom::{vec2, Pos2, Rect};
use crate::workspace::core::SPAWN_SIZE;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::frame_cache::MIN_GROUP;
use crate::workspace::groups::{GroupNode, Side, WorktreeTabs};
use crate::workspace::layout::{self, LayoutFile};
use crate::workspace::panes::Tab;
use crate::workspace::spawn::{is_provisional, PendingTyping};

fn shell(id: SessionId, tag: &str) -> SessionInfo {
    SessionInfo {
        id,
        tag: tag.into(),
        title: None,
        size: SPAWN_SIZE,
        exit: None,
        status: Default::default(),
    }
}

/// A saved layout (epoch `saved`) whose tab in `/r/app-x` shows session 1, and a daemon
/// (epoch 1) whose session 1 is a shell in `/r/app`.
fn restart_with_saved_epoch(saved: Option<u64>) -> Rig {
    Rig::started(rig_seeded(memory_ws(), None, move |path, backend| {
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
        layout::save(path, &layout).unwrap();
        *lock(&backend.next) = 1;
        backend.add_session(shell(1, "/r/app"));
    }))
}

fn panes_of(r: &Rig, wt: &str) -> Vec<SessionId> {
    r.core
        .layout
        .worktrees
        .get(Path::new(wt))
        .map(|w| {
            w.tabs()
                .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn saved_ids_of_another_epoch_are_not_bound() {
    for saved in [Some(7), None] {
        let r = restart_with_saved_epoch(saved);
        assert!(
            !panes_of(&r, "/r/app-x").contains(&1),
            "saved epoch {saved:?}: another daemon's session 1 shown as ours"
        );
        // Rebuilt from the live session's tag instead.
        assert_eq!(panes_of(&r, "/r/app"), vec![1]);
        assert_eq!(r.core.layout.epoch, Some(1));
    }
}

#[test]
fn saved_ids_of_the_same_epoch_are_bound() {
    let r = restart_with_saved_epoch(Some(1));
    assert_eq!(panes_of(&r, "/r/app-x"), vec![1]);
    assert!(panes_of(&r, "/r/app").is_empty());
}

#[test]
fn groups_survive_a_restart_and_their_sessions_reattach() {
    let r = Rig::started(rig_seeded(memory_ws(), None, |path, backend| {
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
        layout::save(path, &layout).unwrap();
        *lock(&backend.next) = 2;
        for id in [1, 2] {
            backend.add_session(shell(id, "/r/app-x"));
        }
    }));
    assert_eq!(r.group_sessions(), vec![vec![1], vec![2]]);
    assert!(matches!(r.wt().groups, GroupNode::Split { ratio, .. } if ratio == 0.3));
    let calls = r.backend.calls();
    assert!(calls.contains(&Call::Attach(1)) && calls.contains(&Call::Attach(2)));
    assert!(!calls.iter().any(|c| matches!(c, Call::Spawn(_))));
}

#[test]
fn new_daemon_epoch_drops_old_sessions_and_respawns() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    assert_eq!(r.tab().leaves().len(), 2);
    let old: Vec<SessionId> = r.tab().leaves().iter().map(|(_, s)| *s).collect();
    // The daemon died and a new one started: its ids start over, and it already runs an
    // unrelated session whose id equals one of ours.
    r.backend.restart_daemon();
    r.backend.add_session(shell(old[0], "/elsewhere"));
    *lock(&r.backend.next) = old[0];
    let mark = r.backend.calls().len();
    // Epoch not known yet: nothing may reach the daemon under the old ids.
    r.tick();
    r.core.run_shortcut(Command::ClosePane);
    r.core.run_shortcut(Command::OpenLauncher);
    for _ in 0..5 {
        r.tick();
    }
    assert_eq!(
        r.backend.calls()[mark..],
        [],
        "calls while the epoch was unknown"
    );
    // The new epoch arrives: old handles are dropped and a fresh shell opens.
    r.backend.set_epoch(Some(2));
    r.tick();
    r.until(|c| c.layout.worktrees.contains_key(Path::new("/elsewhere")));
    let calls = r.backend.calls()[mark..].to_vec();
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
        "{calls:?}"
    );
    let spawns = calls
        .iter()
        .filter(|c| matches!(c, Call::Spawn(t) if t == "/r/app"))
        .count();
    assert_eq!(spawns, 1);
    let tab = r.tab();
    assert_eq!(tab.leaves().len(), 1);
    let fresh = tab.leaves()[0].1;
    assert_ne!(
        fresh, old[0],
        "the other app's session must not be shown as ours"
    );
    // Typing reaches the fresh session through the new epoch's scoped backend.
    r.core.scoped.write(fresh, b"y").unwrap();
    assert_eq!(
        r.backend.calls().last(),
        Some(&Call::Write(fresh, b"y".to_vec()))
    );
}

#[test]
fn session_commands_go_through_the_views_epoch() {
    let mut r = Rig::new();
    let id = r.tab().leaves()[0].1;
    assert!(r.backend.calls().contains(&Call::Attach(id)));
    // The client already reached another daemon lineage (whose id `id` names another
    // session); the core has not noticed yet.
    r.backend.set_epoch(Some(2));
    let mark = r.backend.calls().len();
    r.core.attached.clear();
    r.core.attach(id);
    r.core.typing.push(PendingTyping {
        id,
        bytes: b"x".to_vec(),
        deadline: Instant::now(),
    });
    r.core.poll_typing();
    r.core.kill(id);
    assert_eq!(r.backend.calls()[mark..], [], "a command reached epoch 2");
    assert!(r
        .core
        .message
        .as_deref()
        .is_some_and(|m| m.contains("epoch")));
}

/// Runs `f` and checks it took less than `bound`.
fn prompt_within<T>(bound: Duration, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    assert!(
        t.elapsed() < bound,
        "UI frame blocked for {:?}",
        t.elapsed()
    );
    out
}

/// Runs `f` and checks it came back well before the backend's 1 s delay.
fn prompt<T>(f: impl FnOnce() -> T) -> T {
    prompt_within(Duration::from_millis(300), f)
}

/// The backend's delay in the spawn test: long enough that half of it still leaves a loaded
/// machine room, while a tick that waited for the daemon would take all of it.
const SLOW_SPAWN: Duration = Duration::from_secs(4);

#[test]
fn slow_daemon_never_blocks_a_frame_on_spawn() {
    let mut r = Rig::new();
    *lock(&r.backend.delay) = SLOW_SPAWN;
    prompt_within(SLOW_SPAWN / 2, || r.core.new_tab());
    let tab = r.tab();
    let (_, placeholder) = tab.leaves()[0];
    assert!(
        is_provisional(placeholder),
        "pane shows a placeholder while starting"
    );
    prompt_within(SLOW_SPAWN / 2, || {
        r.tick();
    });
    assert!(!r
        .backend
        .calls()
        .iter()
        .any(|c| matches!(c, Call::Write(..))));
    r.until(|c| c.pending_spawns.is_empty());
    let real = r.tab().leaves()[0].1;
    assert!(!is_provisional(real));
    assert!(r.backend.calls().contains(&Call::Attach(real)));
}

#[test]
fn a_just_spawned_terminal_counts_before_the_refresh_lists_it() {
    let mut r = Rig::new();
    r.run(Command::NewTab);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !r.core.pending_spawns.is_empty() {
        assert!(Instant::now() < deadline, "spawn never finished");
        r.core.poll_spawns();
        std::thread::sleep(Duration::from_millis(2));
    }
    let id = r.tab().focused_session().expect("the new shell");
    // No refresh has run since the spawn result: the list does not know the shell yet.
    r.core.infos.clear();
    assert!(r.core.fresh_spawns.contains(&id));
    assert!(
        r.core.terminal_count() >= 1,
        "quit would skip the confirmation"
    );
    // The next refresh is authoritative.
    r.core.apply_sessions(vec![]);
    assert_eq!(r.core.terminal_count(), 0);
}

#[test]
fn slow_daemon_never_blocks_a_frame_on_delete() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.core
        .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
    let idle = |r: &Rig| {
        matches!(
            &r.core.dialog,
            Some(Dialog::Delete {
                preview: Some(_),
                loading: None,
                ..
            })
        )
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    while !idle(&r) && Instant::now() < deadline {
        r.tick();
        if let Some(o) = r.core.poll_dialog() {
            r.core.apply_dialog_outcome(o);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    *lock(&r.backend.delay) = Duration::from_secs(1);
    prompt(|| r.core.delete_verified());
    let frame = |r: &mut Rig| {
        r.tick();
        if let Some(o) = r.core.poll_dialog() {
            r.core.apply_dialog_outcome(o);
        }
    };
    prompt(|| frame(&mut r));
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete {
            stopping: Some(_),
            ..
        })
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    while r.core.dialog.is_some() && Instant::now() < deadline {
        prompt(|| frame(&mut r));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(r.core.dialog.is_none(), "delete did not finish");
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
}

#[test]
fn slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    assert_eq!(r.tab().leaves().len(), 2);
    let focused = r.tab().focused_session().unwrap();
    *lock(&r.backend.delay) = Duration::from_secs(1);
    prompt(|| r.run(Command::ClosePane));
    prompt(|| r.tick());
    let deadline = Instant::now() + Duration::from_secs(3);
    while r.tab().leaves().len() == 2 && Instant::now() < deadline {
        prompt(|| r.tick());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(r.tab().leaves().len(), 1);
    assert!(r.backend.calls().contains(&Call::Kill(focused)));
}

#[test]
fn refused_kill_keeps_the_pane_and_says_so() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let focused = r.tab().focused_session().unwrap();
    *lock(&r.backend.fail_kill) = true;
    r.run(Command::ClosePane);
    r.until(|c| c.message.is_some());
    for _ in 0..3 {
        r.tick();
    }
    assert!(r.backend.calls().contains(&Call::Kill(focused)));
    assert_eq!(
        r.tab().leaves().len(),
        2,
        "pane of a live session was dropped"
    );
    assert!(r
        .core
        .message
        .as_deref()
        .is_some_and(|m| m.contains("may still be running")));
}

#[test]
fn closing_a_pane_waits_while_epoch_is_unknown() {
    let mut r = Rig::new();
    let before = r.core.layout.clone();
    r.backend.set_epoch(None);
    r.tick();
    r.core.close_pane();
    r.core.close_tab(None);
    assert_eq!(r.core.layout, before, "pane must not be forgotten");
    assert_eq!(r.core.message.as_deref(), Some("waiting for the daemon"));
    assert!(!r.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
}

fn detail(pid: i32, name: &str) -> SessionDetail {
    SessionDetail {
        fg_pid: pid,
        fg_name: name.into(),
        fg_started_unix: 1_000,
    }
}

#[test]
fn session_detail_is_fetched_off_the_ui_thread_and_follows_changes() {
    let mut r = Rig::new();
    r.core.detail_every = Duration::from_millis(20);
    r.until(|c| !c.infos.is_empty());
    let id = *r.core.infos.keys().next().expect("a shell session");
    lock(&r.backend.details).insert(id, detail(10, "zsh"));
    r.until(|c| c.session_detail(id).is_some());
    assert_eq!(r.core.session_detail(id).unwrap().fg_name, "zsh");
    lock(&r.backend.details).insert(id, detail(20, "claude"));
    r.until(|c| c.session_detail(id).is_some_and(|d| d.fg_pid == 20));
    let here = std::thread::current().id();
    let threads = lock(&r.backend.detail_threads).clone();
    assert!(!threads.is_empty() && threads.iter().all(|t| *t != here));
    // The program exits: no stale pid or uptime stays.
    lock(&r.backend.details).remove(&id);
    r.until(|c| c.session_detail(id).is_none());
}

#[test]
fn session_detail_is_dropped_when_the_epoch_changes() {
    let mut r = Rig::new();
    r.until(|c| !c.infos.is_empty());
    let id = *r.core.infos.keys().next().expect("a shell session");
    lock(&r.backend.details).insert(id, detail(10, "zsh"));
    r.until(|c| c.session_detail(id).is_some());
    r.backend.restart_daemon();
    r.tick();
    assert!(r.core.session_detail(id).is_none());
}

#[test]
fn run_age_comes_from_the_process_start() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let right = r.tab().leaves()[1].1;
    r.agent(right, AgentState::Running);
    let now_unix = crate::models::clock::now_unix();
    // The agent process started two hours ago (before this core existed).
    let d = SessionDetail {
        fg_pid: 42,
        fg_name: "claude".into(),
        fg_started_unix: now_unix - 2 * 3600 - 5,
    };
    lock(&r.backend.details).insert(right, d.clone());
    r.core.details.insert(right, d);
    let now = r.core.clock(Instant::now());
    let age = r.core.run_age(right, now, now_unix).unwrap();
    assert_eq!(crate::workspace::models::short_age(age), "2h 0m");
    // Without a detail: the first-seen time, else nothing.
    r.core.details.clear();
    lock(&r.backend.details).clear();
    r.core.run_since.insert(right, now - 240.0);
    let age = r.core.run_age(right, now, 0).unwrap();
    assert_eq!(crate::workspace::models::short_age(age), "4m");
    r.core.run_since.clear();
    assert_eq!(r.core.run_age(right, now, 0), None);
}

fn account(id: &str) -> AccountId {
    AccountId::parse(id).unwrap()
}

#[test]
fn a_new_daemon_epoch_forgets_every_launch_record() {
    let mut r = Rig::new();
    r.core.agent_accounts.adopt([(5, None)]);
    r.core
        .agent_accounts
        .expect(6, Tool::Claude, Launched::Account(account("old")));
    assert!(r.core.agent_accounts.get(5).is_some());
    r.backend.restart_daemon();
    r.backend.set_epoch(Some(2));
    for _ in 0..5 {
        r.tick();
    }
    assert_eq!(r.core.epoch, Some(2));
    assert!(r.core.agent_accounts.get(5).is_none());
    // A new session reusing id 6 with the same tool starts from the picker, not the old record.
    r.core.agent_accounts.observe(
        [(6, Some(Tool::Claude))],
        |_| Some(Selection::System),
        Instant::now(),
    );
    assert_eq!(r.core.agent_accounts.get(6), Some(&Launched::System));
}

#[test]
fn agents_running_at_startup_count_in_the_warnings_before_the_first_poll() {
    // Two Claude agents and a Codex one were running before this core started.
    let r = rig_seeded(memory_ws(), None, |_, backend| {
        for (id, agent) in [
            (11, AgentKind::Claude),
            (12, AgentKind::Claude),
            (13, AgentKind::Codex),
        ] {
            let mut info = shell(id, "/r/app");
            info.status = AgentStatus {
                agent: Some(agent),
                state: AgentState::Running,
                attention: false,
            };
            backend.add_session(info);
        }
    });
    // No tick has run, so no poll has: the first snapshot alone says which tool each is.
    let unknown = r.core.agent_accounts.unknown_counts();
    assert_eq!(unknown.get(&Tool::Claude), Some(&2));
    assert_eq!(unknown.get(&Tool::Codex), Some(&1));
    let mut v = AccountsView::new();
    v.set_agents(
        r.core.agent_accounts.counts(),
        r.core.agent_accounts.unknown_counts(),
    );
    let work = twenty2nd_accounts::Account {
        id: account("work"),
        tool: Tool::Claude,
        label: "Work".into(),
        created_unix: 0,
    };
    assert_eq!(v.agents_at_risk(&work), 2);
}
