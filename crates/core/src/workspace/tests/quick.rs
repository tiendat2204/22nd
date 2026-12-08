//! F5: the Quick Terminal's session (`workspace::quick`). It lives in the session registry like
//! any other, under its own tag, but in no worktree layout: no tab, sidebar row, `layout.json`
//! entry, rebuild, Activity row, mark, badge count, notification or undo-close item. Hidden
//! means kept alive; a new daemon lineage or an exited shell means a fresh one on the next
//! toggle.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_proto::{AgentState, SessionId, SessionInfo, TermNotice};
use twenty2nd_term::Exit;

use super::rig::{memory_ws, rig_featured, Rig};
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::features::Features;
use crate::models::sidebar::StatusCounts;
use crate::notify::fakes::{rig as glue_rig, wait_sent};
use crate::quick_terminal::QUICK_TAG;
use crate::workspace::core::SPAWN_SIZE;
use crate::workspace::layout;
use crate::workspace::quick::QuickToggle;

/// The gpui feature set, started, `$HOME` in the temp dir.
fn quick_rig() -> Rig {
    let mut r = Rig::started(rig_featured(memory_ws(), None, Features::GPUI, |_, _| {}));
    r.core.home = Some(r.dir.path().join("home"));
    r
}

fn quick_info(id: SessionId) -> SessionInfo {
    SessionInfo {
        id,
        tag: QUICK_TAG.into(),
        title: None,
        size: SPAWN_SIZE,
        exit: None,
        status: Default::default(),
    }
}

/// Toggle it on and tick until its shell is started and listed.
fn show(r: &mut Rig) -> SessionId {
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    r.until(|c| c.quick_session().is_some() && c.quick.info.is_some());
    r.core.quick_session().unwrap()
}

fn quick_spawns(r: &Rig) -> usize {
    r.backend
        .calls()
        .iter()
        .filter(|c| **c == Call::Spawn(QUICK_TAG.to_owned()))
        .count()
}

fn ticks(r: &mut Rig, n: usize) {
    for _ in 0..n {
        r.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn in_layout(r: &Rig, id: SessionId) -> bool {
    r.core
        .layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs())
        .any(|t| t.leaves().iter().any(|(_, s)| *s == id))
}

#[test]
fn the_toggle_shows_a_shell_in_home_and_hides_it_alive() {
    let mut r = quick_rig();
    let id = show(&mut r);
    let spec = lock(&r.backend.specs).last().cloned().unwrap();
    assert_eq!(spec.tag, QUICK_TAG);
    assert_eq!(spec.command.cwd, Some(r.dir.path().join("home")));
    assert!(r.core.quick_shown());
    assert!(
        r.backend.calls().contains(&Call::Attach(id)),
        "it mirrors output"
    );
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Hide));
    assert!(!r.core.quick_shown());
    ticks(&mut r, 20);
    // Hidden is alive: nothing killed, and showing it again starts nothing new.
    assert!(!r.kills().contains(&id));
    assert_eq!(r.core.quick_session(), Some(id));
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    ticks(&mut r, 20);
    assert_eq!(r.core.quick_session(), Some(id));
    assert_eq!(quick_spawns(&r), 1);
}

#[test]
fn focus_loss_hides_and_the_next_toggle_shows() {
    let mut r = quick_rig();
    let id = show(&mut r);
    r.core.quick_hidden();
    assert!(!r.core.quick_shown());
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    assert_eq!(r.core.quick_session(), Some(id));
}

#[test]
fn it_is_in_no_layout_sidebar_or_layout_file() {
    let mut r = quick_rig();
    let id = show(&mut r);
    ticks(&mut r, 20);
    assert!(!r.core.infos.contains_key(&id));
    assert!(!in_layout(&r, id));
    assert!(!r.core.layout.worktrees.contains_key(Path::new(QUICK_TAG)));
    assert!(r.core.other_keys().is_empty());
    assert!(!r
        .core
        .worktree_order()
        .iter()
        .any(|p| p == Path::new(QUICK_TAG)));
    let sidebar = format!("{:?}", r.core.sidebar_model());
    assert!(!sidebar.contains(QUICK_TAG), "{sidebar}");
    // Its terminal state stays while it lives (the window draws it).
    r.core
        .terminal_or_insert(id, crate::commands::Platform::Mac);
    ticks(&mut r, 20);
    assert!(r.core.terminal(id).is_some());
    r.core.save_now();
    let text = std::fs::read_to_string(&r.core.layout_path).unwrap();
    assert!(!text.contains(QUICK_TAG), "{text}");
    let saved = layout::load_for_launch(&r.core.layout_path, true);
    assert!(saved
        .worktrees
        .values()
        .flat_map(|w| w.tabs())
        .all(|t| t.leaves().iter().all(|(_, s)| *s != id)));
}

#[test]
fn an_agent_in_it_counts_nowhere() {
    let mut r = quick_rig();
    let fake = glue_rig();
    let notifier = Arc::clone(&fake.notifier);
    r.core.set_notify(fake.glue);
    r.core.set_features(Features::GPUI);
    let pane = r.tab_sessions()[0];
    let id = show(&mut r);
    r.agent(id, AgentState::Waiting);
    r.agent(pane, AgentState::Running);
    let t0 = Instant::now();
    r.core.tick(t0, false);
    r.until(|c| {
        c.quick
            .info
            .as_ref()
            .is_some_and(|i| i.status.agent.is_some())
    });
    let notice = |body: &str| TermNotice {
        title: None,
        body: body.to_owned(),
    };
    r.backend.push_notice(id, notice("from quick"));
    r.backend.push_notice(pane, notice("from pane"));
    r.core.tick(t0 + Duration::from_millis(100), false);
    // The pane's notice is the control: notifications work, the quick one's never comes.
    assert_eq!(wait_sent(&notifier, 1), 1);
    assert!(notifier
        .sent
        .lock()
        .unwrap()
        .iter()
        .all(|n| n.session != id));
    for _ in 0..10 {
        r.core.tick(Instant::now(), false);
    }
    assert!(!r.core.pane_statuses.contains_key(&id));
    assert_eq!(
        r.core.status_counts(),
        StatusCounts {
            running: 1,
            ..StatusCounts::default()
        }
    );
    assert_eq!(
        r.core.phase_counts(),
        [0, 0, 0, 1],
        "the badge counts the pane only"
    );
    assert!(r.core.activity_items().iter().all(|i| i.session != id));
    assert!(r.core.phase_facts().iter().all(|f| f.id != id));
    assert!(!r.core.notify.has_unread(QUICK_TAG));
}

#[test]
fn a_new_daemon_lineage_drops_it_and_the_next_toggle_starts_another() {
    let mut r = quick_rig();
    let id = show(&mut r);
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Hide));
    r.backend.restart_daemon();
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2) && !c.epoch_pending);
    ticks(&mut r, 20);
    assert_eq!(r.core.quick_session(), None);
    assert_eq!(
        quick_spawns(&r),
        1,
        "hidden: nothing starts until the toggle"
    );
    let fresh = show(&mut r);
    assert_eq!(quick_spawns(&r), 2);
    assert!(!in_layout(&r, fresh));
    // The old id names another lineage's session: never killed.
    assert!(!r.kills().contains(&id));
}

#[test]
fn a_lineage_change_while_shown_starts_a_fresh_one() {
    let mut r = quick_rig();
    show(&mut r);
    r.backend.restart_daemon();
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2) && !c.epoch_pending);
    r.until(|c| c.quick_session().is_some());
    assert_eq!(quick_spawns(&r), 2);
}

#[test]
fn an_exited_shell_is_replaced_on_the_next_toggle_and_never_parked() {
    let mut r = quick_rig();
    let id = show(&mut r);
    lock(&r.backend.infos).get_mut(&id).unwrap().exit = Some(Exit { code: Some(0) });
    r.until(|c| c.quick.info.as_ref().is_some_and(|i| i.exit.is_some()));
    // Still shown (its exit line on screen): the toggle starts a fresh one in place.
    assert!(r.core.quick_shown());
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    r.until(|c| c.quick_session().is_some_and(|s| s != id));
    r.until(|c| c.closing.is_empty());
    let calls = r.backend.calls();
    assert!(r.kills().contains(&id), "{calls:?}");
    assert!(!calls
        .iter()
        .any(|c| matches!(c, Call::Park(p, _) if *p == id)));
    assert!(r.core.undo.is_empty());
    assert_eq!(quick_spawns(&r), 2);
    // Hidden and exited: the toggle shows a fresh one too.
    let second = r.core.quick_session().unwrap();
    r.until(|c| c.quick.info.as_ref().is_some_and(|i| i.id == second));
    r.core.quick_hidden();
    lock(&r.backend.infos).get_mut(&second).unwrap().exit = Some(Exit { code: Some(1) });
    r.until(|c| c.quick.info.as_ref().is_some_and(|i| i.exit.is_some()));
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    r.until(|c| c.quick_session().is_some_and(|s| s != second));
    assert_eq!(quick_spawns(&r), 3);
}

#[test]
fn a_killed_session_is_forgotten_and_restarted_while_shown() {
    let mut r = quick_rig();
    let id = show(&mut r);
    lock(&r.backend.infos).remove(&id);
    r.until(|c| c.quick_session().is_some_and(|s| s != id));
    assert_eq!(quick_spawns(&r), 2);
}

#[test]
fn a_live_one_from_an_earlier_run_is_taken_back_not_shown_as_a_tab() {
    let mut r = Rig::started(rig_featured(
        memory_ws(),
        None,
        Features::GPUI,
        |_, backend| {
            *lock(&backend.next) = 5;
            backend.add_session(quick_info(5));
        },
    ));
    r.until(|c| c.quick_session() == Some(5));
    ticks(&mut r, 20);
    assert!(!in_layout(&r, 5));
    assert!(!r.core.infos.contains_key(&5));
    assert!(r.core.other_keys().is_empty());
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    ticks(&mut r, 20);
    assert_eq!(r.core.quick_session(), Some(5));
    assert_eq!(quick_spawns(&r), 0);
}

#[test]
fn an_exited_one_is_stopped_and_a_second_live_one_is_kept_for_later() {
    let mut r = Rig::started(rig_featured(
        memory_ws(),
        None,
        Features::GPUI,
        |_, backend| {
            *lock(&backend.next) = 6;
            let mut gone = quick_info(5);
            gone.exit = Some(Exit { code: Some(0) });
            backend.add_session(gone);
            backend.add_session(quick_info(6));
            backend.add_session(quick_info(4));
        },
    ));
    // The oldest live one is taken back; the exited one is stopped; the other live one is
    // never killed, and is no tab either.
    r.until(|c| c.quick_session() == Some(4));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !r.kills().contains(&5) && Instant::now() < deadline {
        ticks(&mut r, 1);
    }
    ticks(&mut r, 20);
    assert_eq!(r.kills(), vec![5]);
    assert!(!in_layout(&r, 6));
    assert!(!r.core.infos.contains_key(&6));
    // Once the first one exits, the next toggle shows the kept one, not a new shell.
    lock(&r.backend.infos).get_mut(&4).unwrap().exit = Some(Exit { code: Some(0) });
    r.until(|c| c.quick.info.as_ref().is_some_and(|i| i.exit.is_some()));
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    assert_eq!(r.core.quick_session(), Some(6));
    ticks(&mut r, 20);
    assert_eq!(r.core.quick_session(), Some(6));
    assert!(!r.kills().contains(&6));
    assert_eq!(quick_spawns(&r), 0);
}

/// Review I1: a toggle right after launch, before the first sessions list, must neither
/// start a second shell nor stop the earlier run's (its `vim`, its job).
#[test]
fn a_toggle_before_the_first_list_takes_back_the_earlier_one_and_starts_none() {
    let mut r = rig_featured(memory_ws(), None, Features::GPUI, |_, backend| {
        *lock(&backend.next) = 5;
        backend.add_session(quick_info(5));
    });
    r.core.home = Some(r.dir.path().join("home"));
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    assert_eq!(quick_spawns(&r), 0, "no shell before the list");
    r.until(|c| c.started);
    r.until(|c| c.quick_session().is_some());
    ticks(&mut r, 30);
    assert_eq!(r.core.quick_session(), Some(5));
    assert!(r.core.quick_shown());
    assert!(!r.kills().contains(&5), "{:?}", r.kills());
    assert_eq!(quick_spawns(&r), 0);
}

/// Codex review: an attach that failed (the link dropped between the list and the attach)
/// is tried again on the next settled list, so the panel does not stay "connecting…".
#[test]
fn a_failed_attach_is_retried_on_the_next_list() {
    let mut r = quick_rig();
    let id = show(&mut r);
    // As if the attach had failed: core never recorded it.
    r.core.attached.remove(&id);
    let before = r
        .backend
        .calls()
        .iter()
        .filter(|c| **c == Call::Attach(id))
        .count();
    r.until(|c| c.attached.contains(&id));
    let after = r
        .backend
        .calls()
        .iter()
        .filter(|c| **c == Call::Attach(id))
        .count();
    assert_eq!(after, before + 1);
    assert_eq!(r.core.quick_session(), Some(id));
}

/// Review minor 4: a shell that cannot start is not retried on every tick; the panel shows
/// why, a press hides it, and the next show tries again.
#[test]
fn a_failed_start_waits_for_the_next_show() {
    let mut r = quick_rig();
    let home = r.dir.path().join("home");
    lock(&r.backend.fail_spawn_in).push(home.clone());
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    r.until(|c| c.quick.placeholder.is_none());
    let message = r.core.message.clone().unwrap_or_default();
    assert!(message.contains("could not start"), "{message}");
    let error = r.core.quick_error().unwrap_or_default();
    assert!(error.contains("could not start"), "{error}");
    for _ in 0..30 {
        ticks(&mut r, 1);
        assert!(r.core.quick.placeholder.is_none(), "retried on a tick");
    }
    assert_eq!(r.core.quick_session(), None);
    // A press hides it (no retry); the next shows it and tries again.
    lock(&r.backend.fail_spawn_in).clear();
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Hide));
    ticks(&mut r, 10);
    assert!(r.core.quick.placeholder.is_none());
    assert_eq!(r.core.toggle_quick(), Some(QuickToggle::Show));
    assert_eq!(r.core.quick_error(), None);
    r.until(|c| c.quick_session().is_some());
    assert_eq!(quick_spawns(&r), 1);
}

/// Review re-check M6: a new lineage forgets that a list was seen, so while the window shows,
/// no shell starts before the new lineage's first list (it may hold a quick shell to take
/// back).
#[test]
fn a_lineage_change_starts_nothing_before_its_first_list() {
    let mut r = quick_rig();
    show(&mut r);
    r.backend.restart_daemon();
    r.backend.set_epoch(None);
    r.until(|c| c.epoch_pending);
    ticks(&mut r, 5);
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2) && !c.epoch_pending);
    // The tick that settled the epoch only asked for the list.
    assert!(!r.core.quick.listed);
    assert!(r.core.quick.placeholder.is_none());
    assert_eq!(quick_spawns(&r), 1);
    r.until(|c| c.quick.listed);
    r.until(|c| c.quick_session().is_some());
    assert_eq!(quick_spawns(&r), 2);
}

/// The egui app (`Features::NONE`) is unchanged: such a session is a tab like any other there,
/// and nothing toggles.
#[test]
fn egui_is_unchanged() {
    let mut r = Rig::started(rig_featured(
        memory_ws(),
        None,
        Features::NONE,
        |_, backend| {
            *lock(&backend.next) = 5;
            backend.add_session(quick_info(5));
        },
    ));
    r.until(|c| in_layout_of(c, 5));
    assert!(r.core.infos.contains_key(&5));
    assert_eq!(r.core.toggle_quick(), None);
    assert_eq!(r.run(Command::ToggleQuickTerminal).quick, None);
    ticks(&mut r, 20);
    assert_eq!(quick_spawns(&r), 0);
    assert_eq!(r.core.quick_session(), None);
}

fn in_layout_of(c: &crate::workspace::WorkspaceCore, id: SessionId) -> bool {
    c.layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs())
        .any(|t| t.leaves().iter().any(|(_, s)| *s == id))
}

#[test]
fn the_palette_command_toggles_it() {
    let mut r = quick_rig();
    assert_eq!(
        r.run(Command::ToggleQuickTerminal).quick,
        Some(QuickToggle::Show)
    );
    r.until(|c| c.quick_session().is_some());
    assert_eq!(
        r.run(Command::ToggleQuickTerminal).quick,
        Some(QuickToggle::Hide)
    );
}

#[test]
fn quitting_counts_it() {
    let mut r = quick_rig();
    let before = r.core.terminal_count();
    show(&mut r);
    assert_eq!(r.core.terminal_count(), before + 1);
}
