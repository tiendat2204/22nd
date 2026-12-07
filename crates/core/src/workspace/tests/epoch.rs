//! Sessions across daemon lineages, slow and refused daemons, and session details, through
//! `WorkspaceCore::tick` (the `workspace_view`, `group_tests` and `fix_tests` twins).

use std::path::Path;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::{AccountId, Selection, Tool};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionDetail, SessionId, SessionInfo};

use twenty2nd_client::Workspace;

use super::rig::{memory_ws, rig_featured, rig_seeded, worktree, Rig};
use crate::accounts::session_accounts::Launched;
use crate::accounts::view::AccountsView;
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::features::Features;
use crate::geom::{vec2, Pos2, Rect};
use crate::workspace::core::SPAWN_SIZE;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::frame_cache::MIN_GROUP;
use crate::workspace::groups::{GroupNode, Side, WorktreeTabs};
use crate::workspace::layout::{self, LayoutFile};
use crate::workspace::panes::{PaneId, Tab};
use crate::workspace::rebuild::REBUILD_CAP;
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

// ---- R6: rebuild the layout on a new daemon epoch (`Features::rebuild_layout`) ----

/// Worktrees that exist on disk (the rebuild checks directories): `app` (main) and `app-x`.
struct RealTree {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    app: std::path::PathBuf,
    app_x: std::path::PathBuf,
}

impl RealTree {
    fn new() -> RealTree {
        let dir = crate::test_env::tempdir();
        let root = dir.path().to_path_buf();
        let (app, app_x) = (root.join("app"), root.join("app-x"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&app_x).unwrap();
        RealTree {
            _dir: dir,
            root,
            app,
            app_x,
        }
    }

    fn ws(&self) -> Arc<twenty2nd_client::MemoryWorkspace> {
        let s = |p: &Path| p.to_str().unwrap().to_owned();
        Arc::new(twenty2nd_client::MemoryWorkspace::new(vec![(
            twenty2nd_client::Repo {
                name: "app".into(),
                root: self.app.clone(),
                kind: twenty2nd_client::RepoKind::Git,
            },
            vec![
                worktree(&s(&self.app), "main", true),
                worktree(&s(&self.app_x), "x", false),
            ],
        )]))
    }
}

fn rebuild_on() -> Features {
    Features {
        rebuild_layout: true,
        ..Features::NONE
    }
}

/// Every pane's session in the layout, by pane.
fn sessions_by_pane(r: &Rig) -> std::collections::BTreeMap<PaneId, SessionId> {
    r.core
        .layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs().flat_map(|t| t.leaves()).collect::<Vec<_>>())
        .collect()
}

fn spawns_since(r: &Rig, mark: usize) -> Vec<String> {
    r.backend.calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Spawn(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

/// `app-x` with two tabs, the second split, and a second group: built with commands on a rig
/// with `features`.
fn built(t: &RealTree, features: Features) -> Rig {
    let mut r = Rig::started(rig_featured(t.ws(), None, features, |_, _| {}));
    r.select(t.app_x.to_str().unwrap());
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    r.command(Command::SplitGroupRight);
    assert_eq!(r.wt().group_count(), 2);
    r
}

/// The daemon restarts (ids start over at `next`) and its new epoch 2 is seen.
fn restart(r: &mut Rig, next: SessionId, foreign: &[SessionId]) -> usize {
    r.backend.restart_daemon();
    for &id in foreign {
        r.backend.add_session(shell(id, "/elsewhere"));
    }
    *lock(&r.backend.next) = next;
    let mark = r.backend.calls().len();
    r.backend.set_epoch(Some(2));
    r.tick();
    mark
}

#[test]
fn new_epoch_rebuilds_groups_tabs_and_splits() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    let before = r.core.layout.worktrees.clone();
    let leaves = sessions_by_pane(&r).len();
    assert!(leaves >= 4, "{leaves}");
    let mark = restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    r.settle();
    // Same worktrees, groups, tabs, splits, ratios and focus: only the sessions changed.
    let now = sessions_by_pane(&r);
    let mut expected = before.clone();
    for w in expected.values_mut() {
        for tab in w.tabs_mut() {
            for (pane, _) in tab.leaves() {
                assert!(tab.set_session(pane, now[&pane]));
            }
        }
    }
    assert_eq!(r.core.layout.worktrees, expected);
    // Each pane got a fresh shell of the new daemon, in its own worktree.
    let spawns = spawns_since(&r, mark);
    assert_eq!(spawns.len(), leaves);
    for (wt, tabs) in &r.core.layout.worktrees {
        for (_, s) in tabs.tabs().flat_map(|t| t.leaves()) {
            assert!(!is_provisional(s) && s > 100, "{s}");
            assert_eq!(lock(&r.backend.infos)[&s].tag, wt.to_str().unwrap());
        }
    }
    let calls = r.backend.calls()[mark..].to_vec();
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
        "{calls:?}"
    );
    assert_eq!(r.core.layout.epoch, Some(2));
    assert_eq!(
        r.core.message.as_deref(),
        Some(
            format!("The daemon restarted: rebuilt {leaves} terminals (agents need restarting)")
                .as_str()
        )
    );
}

#[test]
fn rebuild_uses_saved_cwd_or_worktree() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    let sub = t.app_x.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let panes: Vec<PaneId> = r.tab().leaves().into_iter().map(|(p, _)| p).collect();
    assert_eq!(panes.len(), 1);
    // The first tab of app-x is split: one pane's directory exists, the other's is gone.
    let first = r
        .wt()
        .tabs()
        .find(|t| t.leaves().len() == 2)
        .unwrap()
        .clone();
    let (a, b) = (first.leaves()[0].0, first.leaves()[1].0);
    r.core.layout.pane_cwd.insert(a.0, sub.clone());
    r.core.layout.pane_cwd.insert(b.0, t.root.join("gone"));
    r.core
        .layout
        .pane_cwd
        .insert(panes[0].0, "relative/dir".into());
    let n_specs = lock(&r.backend.specs).len();
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    let specs = lock(&r.backend.specs)[n_specs..].to_vec();
    // One spawn per pane, each in the pane's saved directory when it still exists, else in
    // its worktree (a gone or relative directory is not used).
    let mut want: Vec<std::path::PathBuf> = Vec::new();
    for (wt, tabs) in &r.core.layout.worktrees {
        for (pane, _) in tabs.tabs().flat_map(|t| t.leaves()) {
            want.push(if pane == a { sub.clone() } else { wt.clone() });
        }
    }
    let mut got: Vec<std::path::PathBuf> = specs
        .iter()
        .map(|s| s.command.cwd.clone().unwrap())
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
    assert!(got.contains(&sub) && !got.contains(&t.root.join("gone")));
    // Tagged by worktree, as `new_tab`'s shells.
    assert!(specs
        .iter()
        .all(|s| s.tag == t.app_x.to_str().unwrap() || s.tag == t.app.to_str().unwrap()));
}

/// G6: a rebuild keeps the saved tree, so the tab's and the panes' labels stay on them.
#[test]
fn rebuild_keeps_labels() {
    let t = RealTree::new();
    let mut r = built(
        &t,
        Features {
            rebuild_layout: true,
            ..super::labels::FULL
        },
    );
    r.rename(Command::RenameTab, "auth");
    r.rename(Command::RenamePane, "server");
    let tab = r.tab();
    let pane = tab.focused;
    let before = sessions_by_pane(&r);
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    r.settle();
    let after = sessions_by_pane(&r);
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    assert!(after.values().all(|&s| s >= 100), "{after:?}");
    let wt = &r.core.layout.worktrees[&t.app_x];
    let (gid, i) = wt.locate_pane(pane).unwrap();
    let tab = &wt.group(gid).unwrap().tabs[i];
    assert_eq!(tab.label.as_deref(), Some("auth"));
    assert_eq!(tab.pane_label(pane), Some("server"));
    assert_eq!(r.core.tab_info(tab).title, "auth");
    assert_eq!(r.core.pane_title(after[&pane]), "server");
}

#[test]
fn rebuild_caps_and_reports() {
    let t = RealTree::new();
    let (app_x, gone) = (t.app_x.clone(), t.root.join("gone"));
    let r = Rig::started(rig_featured(t.ws(), None, rebuild_on(), |path, _| {
        let mut layout = LayoutFile {
            epoch: Some(7),
            selected: Some(app_x.clone()),
            ..LayoutFile::default()
        };
        let tabs: Vec<Tab> = (0..REBUILD_CAP as u64 + 1)
            .map(|i| Tab::new(layout.alloc_pane(), 1000 + i))
            .collect();
        layout
            .worktrees
            .insert(app_x.clone(), WorktreeTabs::single(tabs, 0));
        let pane = layout.alloc_pane();
        layout.pane_cwd.insert(pane.0, gone.clone());
        layout.worktrees.insert(
            gone.clone(),
            WorktreeTabs::single(vec![Tab::new(pane, 5)], 0),
        );
        layout::save(path, &layout).unwrap();
    }));
    let wt = &r.core.layout.worktrees[&t.app_x];
    let panes: Vec<u64> = wt.tabs().map(|t| t.leaves()[0].0 .0).collect();
    assert_eq!(panes, (1..=REBUILD_CAP as u64).collect::<Vec<_>>());
    assert!(!r.core.layout.worktrees.contains_key(&t.root.join("gone")));
    assert!(r.core.layout.pane_cwd.is_empty());
    assert_eq!(spawns_since(&r, 0).len(), REBUILD_CAP);
    assert_eq!(
        r.core.message.as_deref(),
        Some(
            "The daemon restarted: rebuilt 32 terminals, closed 1 over the limit of 32, \
             closed 1 whose worktree is gone (agents need restarting)"
        )
    );
}

/// A saved layout (epoch `saved`) whose `app-x` tab is split over sessions 1 | 2, and a daemon
/// at epoch 1 whose session 1 is another shell, in `app`.
fn launch_after_reboot(t: &RealTree, saved: Option<u64>, features: Features) -> Rig {
    let (app, app_x) = (t.app.clone(), t.app_x.clone());
    Rig::started(rig_featured(
        t.ws(),
        None,
        features,
        move |path, backend| {
            let mut layout = LayoutFile {
                epoch: saved,
                selected: Some(app_x.clone()),
                ..LayoutFile::default()
            };
            let mut tab = Tab::new(layout.alloc_pane(), 1);
            let p2 = layout.alloc_pane();
            let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
            assert!(tab.split(
                crate::workspace::panes::Dir::Right,
                p2,
                2,
                area,
                vec2(10.0, 10.0)
            ));
            layout
                .worktrees
                .insert(app_x.clone(), WorktreeTabs::single(vec![tab], 0));
            layout::save(path, &layout).unwrap();
            *lock(&backend.next) = 10;
            backend.add_session(shell(1, app.to_str().unwrap()));
        },
    ))
}

#[test]
fn launch_with_foreign_epoch_rebuilds() {
    let t = RealTree::new();
    for saved in [Some(7), None] {
        let r = launch_after_reboot(&t, saved, rebuild_on());
        let tab = r.core.layout.worktrees[&t.app_x]
            .tabs()
            .next()
            .unwrap()
            .clone();
        let leaves = tab.leaves();
        assert_eq!(
            leaves.iter().map(|(p, _)| p.0).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(
            leaves.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
            vec![11, 12],
            "saved {saved:?}"
        );
        assert_eq!(spawns_since(&r, 0), vec![t.app_x.to_str().unwrap(); 2]);
        // The new lineage's own session is adopted as a tab of its worktree, as today.
        assert_eq!(panes_of(&r, t.app.to_str().unwrap()), vec![1]);
        assert_eq!(r.core.layout.epoch, Some(1));
        assert!(r
            .core
            .message
            .as_deref()
            .is_some_and(|m| m.contains("rebuilt 2 terminals")));
    }
    // The same epoch binds the saved ids as today: nothing is rebuilt.
    let r = launch_after_reboot(&t, Some(1), rebuild_on());
    assert_eq!(panes_of(&r, t.app_x.to_str().unwrap()), vec![1]);
    assert!(spawns_since(&r, 0).is_empty());
}

#[test]
fn rebuild_off_keeps_todays_behaviour() {
    let t = RealTree::new();
    // A restart while running: the old panes go, the selected worktree gets one fresh shell.
    let mut r = built(&t, Features::NONE);
    let mark = restart(&mut r, 100, &[]);
    r.settle();
    assert_eq!(spawns_since(&r, mark), vec![t.app_x.to_str().unwrap()]);
    assert_eq!(sessions_by_pane(&r).len(), 1);
    assert_eq!(
        r.core.message.as_deref(),
        Some("the daemon restarted: earlier terminals are gone")
    );
    // A launch after a reboot: the saved panes are dropped, the live session adopted.
    let r = launch_after_reboot(&t, Some(7), Features::NONE);
    // (`started` then opens one plain shell in the selected, now empty, worktree.)
    let shown = panes_of(&r, t.app_x.to_str().unwrap());
    assert_eq!(shown.len(), 1);
    assert!(shown[0] > 10 && !is_provisional(shown[0]), "{shown:?}");
    assert_eq!(panes_of(&r, t.app.to_str().unwrap()), vec![1]);
    assert_eq!(spawns_since(&r, 0), vec![t.app_x.to_str().unwrap()]);
    assert_eq!(r.core.message, None);
}

#[test]
fn old_epoch_ids_never_bound() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    let old: Vec<SessionId> = sessions_by_pane(&r).into_values().collect();
    // The new daemon already runs other sessions under every id the old panes showed.
    let mark = restart(&mut r, 100, &old);
    r.until(|c| c.pending_spawns.is_empty());
    r.settle();
    r.until(|c| c.layout.worktrees.contains_key(Path::new("/elsewhere")));
    let shown = sessions_by_pane(&r);
    let elsewhere = panes_of(&r, "/elsewhere");
    for (pane, s) in &shown {
        if elsewhere.contains(s) {
            continue;
        }
        assert!(!old.contains(s), "pane {pane:?} shows old id {s}");
    }
    let mut adopted = elsewhere.clone();
    adopted.sort();
    let mut want = old.clone();
    want.sort();
    assert_eq!(adopted, want);
    // Nothing reached the new daemon under an old id but the adoption's own attach.
    let calls = r.backend.calls()[mark..].to_vec();
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
        "{calls:?}"
    );
}

/// Opens an install gate when dropped (also when the test panics, so the install thread
/// never spins on).
#[cfg(unix)]
struct Release(&'static AtomicBool);

#[cfg(unix)]
impl Drop for Release {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[cfg(unix)]
fn wait_for(go: &AtomicBool) {
    while !go.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Accounts whose install runs `install` (one that waits on a gate), and the temp home.
#[cfg(unix)]
fn gated_accounts(
    install: fn(&twenty2nd_accounts::AccountsHome) -> Result<(), twenty2nd_accounts::AccountError>,
) -> (tempfile::TempDir, super::rig::RigAccounts) {
    let (home_dir, home) = super::rig::temp_accounts();
    let accounts = super::rig::RigAccounts {
        home,
        startup: crate::accounts::panel::Startup {
            install,
            ..Default::default()
        },
        login_path: None,
    };
    (home_dir, accounts)
}

#[cfg(unix)]
static INSTALL_GO: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
#[test]
fn launch_waits_for_the_account_shims() {
    let go = Release(&INSTALL_GO);
    let t = RealTree::new();
    let (_home_dir, accounts) = gated_accounts(|h| {
        wait_for(&INSTALL_GO);
        twenty2nd_accounts::AccountsHome::install(h)
    });
    let (app_x, layout_path) = (t.app_x.clone(), std::cell::RefCell::new(None));
    let mut r = rig_featured(t.ws(), Some(accounts), rebuild_on(), |path, _| {
        let mut layout = LayoutFile {
            epoch: Some(7),
            selected: Some(app_x.clone()),
            ..LayoutFile::default()
        };
        let pane = layout.alloc_pane();
        layout.worktrees.insert(
            app_x.clone(),
            WorktreeTabs::single(vec![Tab::new(pane, 1)], 0),
        );
        layout::save(path, &layout).unwrap();
        *layout_path.borrow_mut() = Some(path.to_owned());
    });
    let saved = std::fs::read(layout_path.borrow().as_ref().unwrap()).unwrap();
    // Snapshot and epoch are in, the shims are not: nothing spawns, nothing is saved.
    r.until(|c| c.snapshot.loaded);
    for _ in 0..20 {
        r.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(spawns_since(&r, 0).is_empty());
    assert!(r.core.rebuild.is_due());
    r.core.save_now();
    assert_eq!(
        std::fs::read(layout_path.borrow().as_ref().unwrap()).unwrap(),
        saved
    );
    drop(go);
    let r = Rig::started(r);
    // One shell: the rebuilt pane (the plain start opened none beside it), with the shims.
    assert_eq!(spawns_since(&r, 0), vec![t.app_x.to_str().unwrap()]);
    let specs = lock(&r.backend.specs).clone();
    assert!(specs[0]
        .command
        .env
        .iter()
        .any(|(k, _)| k == "ZDOTDIR" || k == "TWENTY2ND_SHIM_DIR"));
    assert_eq!(panes_of(&r, t.app_x.to_str().unwrap()).len(), 1);
}

#[cfg(unix)]
static EPOCH_GO: AtomicBool = AtomicBool::new(false);

/// The daemon goes away while a launch rebuild waits for the shims, and a new one is up by
/// the time they settle: the saved tree is rebuilt once, no interim shell is started and
/// thrown away.
#[cfg(unix)]
#[test]
fn new_epoch_while_a_launch_rebuild_is_due_rebuilds_the_saved_tree() {
    let go = Release(&EPOCH_GO);
    let t = RealTree::new();
    let (_home_dir, accounts) = gated_accounts(|h| {
        wait_for(&EPOCH_GO);
        twenty2nd_accounts::AccountsHome::install(h)
    });
    let app_x = t.app_x.clone();
    let mut r = rig_featured(t.ws(), Some(accounts), rebuild_on(), |path, _| {
        let mut layout = LayoutFile {
            epoch: Some(7),
            selected: Some(app_x.clone()),
            ..LayoutFile::default()
        };
        let mut tab = Tab::new(layout.alloc_pane(), 1);
        let p2 = layout.alloc_pane();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        assert!(tab.split(
            crate::workspace::panes::Dir::Right,
            p2,
            2,
            area,
            vec2(10.0, 10.0)
        ));
        layout
            .worktrees
            .insert(app_x.clone(), WorktreeTabs::single(vec![tab], 0));
        layout::save(path, &layout).unwrap();
    });
    r.until(|c| c.snapshot.loaded);
    assert!(r.core.rebuild.is_due());
    // The daemon goes away; the shims settle while the epoch is unknown.
    r.backend.restart_daemon();
    r.until(|c| c.epoch_pending);
    drop(go);
    r.until(|c| c.accounts.settled());
    assert!(r.core.rebuild.is_due());
    r.backend.set_epoch(Some(2));
    let r = Rig::started(r);
    let app_x = t.app_x.to_str().unwrap();
    assert_eq!(spawns_since(&r, 0), vec![app_x; 2]);
    assert!(r.kills().is_empty(), "a shell was started and thrown away");
    let tab = r.core.layout.worktrees[&t.app_x]
        .tabs()
        .next()
        .unwrap()
        .clone();
    let panes: Vec<u64> = tab.leaves().iter().map(|(p, _)| p.0).collect();
    assert_eq!(panes, vec![1, 2]);
    assert!(tab.leaves().iter().all(|(_, s)| !is_provisional(*s)));
}

#[cfg(unix)]
static GONE_GO: AtomicBool = AtomicBool::new(false);

/// A restart defers its rebuild (shims not settled yet) and the worktree's directory is gone
/// by the time they settle: today's restart fallback, a message and one fresh tab.
#[cfg(unix)]
#[test]
fn deferred_rebuild_with_nothing_left_falls_back_to_a_fresh_tab() {
    let go = Release(&GONE_GO);
    let t = RealTree::new();
    let (_home_dir, accounts) = gated_accounts(|h| {
        wait_for(&GONE_GO);
        twenty2nd_accounts::AccountsHome::install(h)
    });
    let app_x = t.app_x.clone();
    let mut r = rig_featured(t.ws(), Some(accounts), rebuild_on(), |path, backend| {
        // Saved under the running daemon (epoch 1): bound as is, nothing due at launch.
        let mut layout = LayoutFile {
            epoch: Some(1),
            selected: Some(app_x.clone()),
            ..LayoutFile::default()
        };
        let pane = layout.alloc_pane();
        layout.worktrees.insert(
            app_x.clone(),
            WorktreeTabs::single(vec![Tab::new(pane, 1)], 0),
        );
        layout::save(path, &layout).unwrap();
        *lock(&backend.next) = 1;
        backend.add_session(shell(1, app_x.to_str().unwrap()));
    });
    r.until(|c| c.snapshot.loaded);
    assert!(!r.core.rebuild.is_due());
    let mark = restart(&mut r, 100, &[]);
    assert!(r.core.rebuild.is_due());
    std::fs::remove_dir_all(&t.app_x).unwrap();
    drop(go);
    let r = Rig::started(r);
    let app_x = t.app_x.to_str().unwrap();
    assert_eq!(spawns_since(&r, mark), vec![app_x]);
    assert_eq!(panes_of(&r, app_x).len(), 1);
    assert_eq!(
        r.core.message.as_deref(),
        Some("the daemon restarted: earlier terminals are gone")
    );
}

#[test]
fn layout_is_not_saved_while_rebuilt_shells_start() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    r.core.save_now();
    let path = r.dir.path().join("layout.json");
    let saved = std::fs::read(&path).unwrap();
    *lock(&r.backend.delay) = Duration::from_millis(300);
    restart(&mut r, 100, &[]);
    assert!(!r.core.pending_spawns.is_empty());
    r.core.save_now();
    assert_eq!(std::fs::read(&path).unwrap(), saved, "saved while starting");
    r.until(|c| c.pending_spawns.is_empty());
    r.tick();
    *lock(&r.backend.delay) = Duration::ZERO;
    r.core.save_now();
    let on_disk = layout::load(&path);
    assert_eq!(on_disk.epoch, Some(2));
    let ids: Vec<SessionId> = on_disk
        .worktrees
        .values()
        .flat_map(|w| w.tabs().flat_map(|t| t.leaves()).collect::<Vec<_>>())
        .map(|(_, s)| s)
        .collect();
    assert!(
        !ids.is_empty() && ids.iter().all(|s| !is_provisional(*s)),
        "{ids:?}"
    );
}

/// F1: the split tab's two panes, both with a saved conversation: `a` recorded in `sub`, its
/// saved directory; `b` recorded in `sub` too, but with no saved directory its shell starts in
/// the worktree, so it must not resume.
fn with_resume_records(t: &RealTree, r: &mut Rig) -> (PaneId, PaneId) {
    use crate::workspace::resume::PaneResume;
    use twenty2nd_proto::ResumeId;
    let sub = t.app_x.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let first = r
        .wt()
        .tabs()
        .find(|t| t.leaves().len() == 2)
        .unwrap()
        .clone();
    let (a, b) = (first.leaves()[0].0, first.leaves()[1].0);
    r.core.layout.pane_cwd.insert(a.0, sub.clone());
    for (pane, agent, id) in [
        (a, AgentKind::Claude, RESUME_A),
        (b, AgentKind::Codex, RESUME_B),
    ] {
        r.core.layout.pane_resume.insert(
            pane.0,
            PaneResume {
                agent,
                id: ResumeId::parse(id).unwrap(),
                cwd: sub.clone(),
                account: None,
            },
        );
    }
    (a, b)
}

const RESUME_A: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
const RESUME_B: &str = "0190a8b2-1c3d-7e4f-8a9b-0c1d2e3f4a5b";

/// Resume lines queued behind their prompt gate; nothing goes through the plain typing path.
fn typed(r: &Rig) -> Vec<(SessionId, String)> {
    assert!(
        r.core.typing.is_empty(),
        "a resume line never takes the plain path"
    );
    r.core
        .resume_typing
        .iter()
        .map(|t| (t.id, String::from_utf8(t.bytes.clone()).unwrap()))
        .collect()
}

fn writes_since(r: &Rig, mark: usize) -> Vec<(SessionId, String)> {
    r.backend.calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(id, b) => Some((*id, String::from_utf8(b.clone()).unwrap())),
            _ => None,
        })
        .collect()
}

/// The shell of session `id` reports (OSC 7, at its prompt) that it sits in `dir`.
fn prompt_in(r: &Rig, id: SessionId, dir: &Path) {
    r.backend.set_report(
        id,
        twenty2nd_proto::SessionReport {
            program: None,
            cwd: Some(dir.to_str().unwrap().to_owned()),
        },
    );
}

/// F1: the rebuild queues `/usr/bin/env 'claude' --resume <id>` for the pane recorded in its own
/// directory, nothing for the one whose shell starts elsewhere, and types it only once that
/// shell reports its prompt in exactly the recorded directory. The records are consumed, so a
/// second restart resumes nothing (one attempt).
#[test]
fn rebuild_resumes_a_recorded_agent_once_in_its_directory() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    let (a, b) = with_resume_records(&t, &mut r);
    let sub = t.app_x.join("sub");
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    let now = sessions_by_pane(&r);
    // No alias, function or abbreviation named `claude` can rewrite the line: it is an
    // argument of `env`.
    let line = format!("/usr/bin/env 'claude' --resume {RESUME_A}\r");
    assert_eq!(typed(&r), vec![(now[&a], line.clone())]);
    assert!(!typed(&r).iter().any(|(id, _)| *id == now[&b]));
    assert!(r.core.layout.pane_resume.is_empty(), "consumed");
    let leaves = now.len();
    assert_eq!(
        r.core.message.as_deref(),
        Some(
            format!("The daemon restarted: rebuilt {leaves} terminals (resuming 1 agent)").as_str()
        )
    );
    // Output alone (tmux, an rc prompt) types nothing; nor does a prompt in another directory.
    let mark = r.backend.calls().len();
    r.backend.show_text(now[&a], "[tmux] main");
    prompt_in(&r, now[&a], &t.app_x);
    for _ in 0..3 {
        r.tick();
    }
    assert!(writes_since(&r, mark).is_empty());
    assert_eq!(typed(&r).len(), 1, "still waiting");
    // Its prompt in the recorded directory: typed once.
    prompt_in(&r, now[&a], &sub);
    r.tick();
    r.tick();
    assert_eq!(writes_since(&r, mark), vec![(now[&a], line)]);
    assert!(typed(&r).is_empty());
    // Again: nothing left to resume, whatever came of the first attempt.
    r.backend.restart_daemon();
    *lock(&r.backend.next) = 200;
    r.backend.set_epoch(Some(3));
    r.tick();
    r.until(|c| c.pending_spawns.is_empty() && c.layout.epoch == Some(3));
    assert!(typed(&r).is_empty(), "{:?}", typed(&r));
    let msg = r.core.message.clone().unwrap_or_default();
    assert!(msg.ends_with("(agents need restarting)"), "{msg}");
}

/// F1: a shell that never reports its prompt in the recorded directory before the deadline
/// gets nothing typed; the line is dropped for good.
#[test]
fn resume_is_dropped_when_the_prompt_never_shows_in_its_directory() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    let (a, _) = with_resume_records(&t, &mut r);
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    let id = sessions_by_pane(&r)[&a];
    assert_eq!(typed(&r).len(), 1);
    let mark = r.backend.calls().len();
    r.core.resume_typing[0].deadline = Instant::now();
    r.tick();
    assert!(typed(&r).is_empty(), "dropped");
    // Even a prompt in the right place afterwards types nothing.
    prompt_in(&r, id, &t.app_x.join("sub"));
    r.tick();
    assert!(writes_since(&r, mark).is_empty());
}

/// F1: with Resume agents off the rebuild starts plain shells (and drops the records).
#[test]
fn rebuild_does_not_resume_with_the_setting_off() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    with_resume_records(&t, &mut r);
    crate::workspace::commands::lock_settings(&r.core.settings).resume_agents = false;
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    assert!(typed(&r).is_empty(), "{:?}", typed(&r));
    assert!(r.core.layout.pane_resume.is_empty());
}

/// F1: a recorded directory that is gone resumes nothing (its pane starts in the worktree).
#[test]
fn rebuild_does_not_resume_when_the_directory_is_gone() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    with_resume_records(&t, &mut r);
    std::fs::remove_dir(t.app_x.join("sub")).unwrap();
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    assert!(typed(&r).is_empty(), "{:?}", typed(&r));
}

/// F1: the recorded directory passes the plan, but the shell cannot start there and falls
/// back to the worktree root: nothing is queued for it.
#[test]
fn rebuild_does_not_resume_when_the_shell_falls_back_at_spawn() {
    let t = RealTree::new();
    let mut r = built(&t, rebuild_on());
    with_resume_records(&t, &mut r);
    lock(&r.backend.fail_spawn_in).push(t.app_x.join("sub"));
    let n_specs = lock(&r.backend.specs).len();
    restart(&mut r, 100, &[]);
    r.until(|c| c.pending_spawns.is_empty());
    assert!(typed(&r).is_empty(), "{:?}", typed(&r));
    // Every shell came up, the refused one in the worktree root.
    let specs = lock(&r.backend.specs)[n_specs..].to_vec();
    assert!(specs
        .iter()
        .all(|s| s.command.cwd.as_deref() != Some(t.app_x.join("sub").as_path())));
}
