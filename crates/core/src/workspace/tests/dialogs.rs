//! The dialogs through `WorkspaceCore`: add repo / new worktree submit and select, the delete
//! flow's re-checks and waits, and the close band with agents running (`fix_tests`,
//! `workspace_view` tests).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_client::{
    DeletePreview, MemoryWorkspace, Repo, RepoKind, Workspace, WorkspaceError, WorktreeStatus,
};
use twenty2nd_proto::{AgentState, SessionId, SessionInfo};

use super::rig::{memory_ws, worktree, Rig};
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::workspace::core::{SPAWN_SIZE, STARTING_NOTE};
use crate::workspace::dialogs;
use crate::workspace::dialogs_flow::{Dialog, DialogOutcome};
use crate::workspace::spawn::{is_provisional, PendingSpawn, SpawnJob};

impl Rig {
    /// One frame of a frontend that draws the dialog and leaves it be: tick, then what its
    /// jobs finished.
    fn frame(&mut self) {
        self.tick();
        if let Some(out) = self.core.poll_dialog() {
            self.core.apply_dialog_outcome(out);
        }
    }

    /// Frame until `done` (≤ 15 s).
    fn frames_until(&mut self, mut done: impl FnMut(&Rig) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(self) && Instant::now() < deadline {
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(done(self), "condition not reached within 15 s");
    }

    fn delete_dialog(&self) -> Option<(Option<&DeletePreview>, Option<&str>, bool)> {
        match &self.core.dialog {
            Some(Dialog::Delete {
                preview,
                note,
                verifying,
                loading,
                stopping,
                busy,
                ..
            }) => Some((
                preview.as_ref().and_then(|p| p.as_ref().ok()),
                note.as_deref(),
                verifying.is_none() && loading.is_none() && stopping.is_none() && busy.is_none(),
            )),
            _ => None,
        }
    }

    fn open_delete_x(&mut self) {
        self.core
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        self.frames_until(|r| {
            r.delete_dialog()
                .is_some_and(|(p, _, idle)| p.is_some() && idle)
        });
    }
}

fn dirty(n: u32) -> WorktreeStatus {
    WorktreeStatus {
        branch: Some("x".into()),
        dirty_files: n,
        ..WorktreeStatus::default()
    }
}

fn shell_of_another_client(id: SessionId) -> SessionInfo {
    SessionInfo {
        id,
        tag: "/r/app-x".into(),
        title: None,
        size: SPAWN_SIZE,
        exit: None,
        status: Default::default(),
    }
}

#[test]
fn delete_rechecks_preview_before_stopping_terminals() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    // An agent switches the worktree to another branch while the dialog is open.
    ws.checkout(Path::new("/r/app-x"), Some("precious"), "1");
    r.core.confirm_delete();
    r.frames_until(|r| r.delete_dialog().is_some_and(|(_, _, idle)| idle));
    let (preview, note, _) = r.delete_dialog().expect("dialog stays open");
    assert_eq!(preview.unwrap().branch.as_deref(), Some("precious"));
    assert_eq!(note, Some(dialogs::CHANGED_NOTE));
    assert!(r.kills().is_empty());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    // Confirming the new preview deletes.
    r.core.confirm_delete();
    r.frames_until(|r| r.core.dialog.is_none());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
}

#[test]
fn delete_refused_when_more_files_would_be_lost() {
    let ws = memory_ws();
    ws.set_status(Path::new("/r/app-x"), dirty(2));
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    // An agent writes a third file while the dialog is open.
    ws.set_status(Path::new("/r/app-x"), dirty(3));
    r.core.confirm_delete();
    r.frames_until(|r| r.delete_dialog().is_some_and(|(_, _, idle)| idle));
    let (preview, note, _) = r.delete_dialog().expect("dialog stays open");
    assert_eq!(preview.unwrap().dirty_files, 3);
    assert_eq!(note, Some(dialogs::CHANGED_NOTE));
    assert!(r.kills().is_empty());
    // Confirming the new count deletes (no livelock on an unchanged count).
    r.core.confirm_delete();
    r.frames_until(|r| r.core.dialog.is_none());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
}

#[test]
fn delete_rechecks_losses_after_stopping_terminals() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    // The first re-check passed; the terminal writes a file and commits as it is stopped.
    ws.set_status(Path::new("/r/app-x"), dirty(1));
    ws.set_unpushed(Path::new("/r/app-x"), 1);
    r.core.delete_verified();
    r.frames_until(|r| {
        r.delete_dialog()
            .is_some_and(|(p, n, idle)| p.is_some() && n.is_some() && idle)
    });
    let (preview, note, _) = r.delete_dialog().expect("dialog stays open");
    let preview = preview.unwrap();
    assert_eq!((preview.dirty_files, preview.unpushed_commits), (1, 1));
    assert_eq!(note, Some(dialogs::CHANGED_NOTE));
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
}

#[test]
fn delete_aborts_when_the_daemon_changes_while_stopping_terminals() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    // A terminal of another client runs in the worktree; no pane of ours shows it.
    r.backend.add_session(shell_of_another_client(99));
    r.open_delete_x();
    *lock(&r.backend.delay) = Duration::from_millis(300);
    r.core.delete_verified();
    // Another daemon lineage answers while the terminals are being looked up.
    std::thread::sleep(Duration::from_millis(50));
    r.backend.set_epoch(Some(2));
    r.frames_until(|r| r.delete_dialog().is_some_and(|(_, _, idle)| idle));
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete { error: Some(e), .. }) if e.contains("nothing was deleted")
    ));
    assert!(r.kills().is_empty());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
}

#[test]
fn failed_delete_keeps_the_worktree_in_the_layout() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    ws.checkout(Path::new("/r/app-x"), Some("moved"), "3");
    r.core.delete_verified();
    r.frames_until(|r| {
        r.delete_dialog()
            .is_some_and(|(p, n, idle)| p.is_some() && n.is_some() && idle)
    });
    assert_eq!(
        r.core.layout.selected.as_deref(),
        Some(Path::new("/r/app-x"))
    );
    // Deleting for real drops it.
    r.core.confirm_delete();
    r.frames_until(|r| r.core.dialog.is_none());
    r.until(|c| c.layout.selected.as_deref() != Some(Path::new("/r/app-x")));
    assert!(!r.core.layout.worktrees.contains_key(Path::new("/r/app-x")));
}

#[test]
fn branch_checked_out_elsewhere_refuses_before_any_terminal_stops() {
    let ws = Arc::new(MemoryWorkspace::new(vec![(
        Repo {
            name: "app".into(),
            root: "/r/app".into(),
            kind: RepoKind::Git,
        },
        vec![
            worktree("/r/app", "main", true),
            worktree("/r/app-x", "x", false),
            worktree("/r/app-y", "y", false),
        ],
    )]));
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    // Another worktree checks out the same branch while the dialog is open.
    ws.checkout(Path::new("/r/app-y"), Some("x"), "0");
    r.core.confirm_delete();
    r.frames_until(|r| {
        matches!(
            &r.core.dialog,
            Some(Dialog::Delete {
                preview: Some(Err(_)),
                verifying: None,
                ..
            })
        )
    });
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete {
            preview: Some(Err(WorkspaceError::BranchCheckedOutElsewhere { .. })),
            ..
        })
    ));
    for _ in 0..3 {
        r.frame();
    }
    assert!(r.kills().is_empty());
    assert!(r.core.layout.worktrees.contains_key(Path::new("/r/app-x")));
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 3);
    // Opening it again refuses up front too.
    r.core.dialog = None;
    r.core
        .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
    r.frames_until(|r| {
        matches!(
            &r.core.dialog,
            Some(Dialog::Delete {
                preview: Some(Err(_)),
                loading: None,
                ..
            })
        )
    });
}

#[test]
fn delete_refused_by_workspace_reloads_preview() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.open_delete_x();
    // Changed after the re-check passed: the workspace itself must refuse.
    ws.checkout(Path::new("/r/app-x"), None, "2");
    r.core.delete_verified();
    r.frames_until(|r| {
        r.delete_dialog()
            .is_some_and(|(p, n, idle)| p.is_some() && n.is_some() && idle)
    });
    let (preview, note, _) = r.delete_dialog().expect("dialog stays open");
    assert_eq!(preview.unwrap().branch, None);
    assert_eq!(note, Some(dialogs::CHANGED_NOTE));
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
}

#[test]
fn delete_waits_for_pending_closes_in_the_worktree() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.command(Command::SplitRight);
    let closing = r.tab().focused_session().unwrap();
    lock(&r.backend.kill_delay).insert(closing, Duration::from_millis(600));
    r.run(Command::ClosePane);
    r.frame();
    r.open_delete_x();
    r.core.delete_verified();
    let deadline = Instant::now() + Duration::from_secs(5);
    while ws.worktrees(Path::new("/r/app")).unwrap().len() == 2 && Instant::now() < deadline {
        r.frame();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    assert!(
        r.backend.calls().contains(&Call::Kill(closing)),
        "worktree deleted before the closing pane's kill finished"
    );
}

#[test]
fn delete_waits_for_a_spawn_in_flight_in_the_worktree() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/app-x");
    r.open_delete_x();
    *lock(&r.backend.delay) = Duration::from_millis(500);
    r.core.new_tab();
    assert!(
        matches!(
            r.core.pending_spawns.as_slice(),
            [PendingSpawn {
                job: SpawnJob::Running(_),
                ..
            }]
        ),
        "the spawn is in flight"
    );
    r.core.delete_verified();
    let (_, note, idle) = r.delete_dialog().expect("dialog stays open");
    assert!(
        idle,
        "terminals were stopped while a shell was still starting"
    );
    assert_eq!(note, Some(STARTING_NOTE));
    r.until(|c| c.pending_spawns.is_empty());
    *lock(&r.backend.delay) = Duration::ZERO;
    let spawned = r.tab().focused_session().expect("the new shell");
    assert!(!is_provisional(spawned));
    r.core.delete_verified();
    r.frames_until(|r| r.core.dialog.is_none());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    assert!(r.backend.calls().contains(&Call::Kill(spawned)));
}

#[test]
fn pending_delete_notes_and_reenables_when_epoch_returns() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.open_delete_x();
    r.backend.set_epoch(None);
    r.frame();
    r.core.delete_verified();
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete {
            error: None,
            note: Some(_),
            ..
        })
    ));
    r.backend.set_epoch(Some(1));
    r.core.confirm_delete();
    r.frames_until(|r| r.core.dialog.is_none());
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
}

#[test]
fn refused_delete_recounts_terminals() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.open_delete_x();
    // A terminal opens in the worktree while the dialog is up (another client).
    r.backend.add_session(shell_of_another_client(99));
    r.core.infos_at = None;
    r.until(|c| c.infos.contains_key(&99));
    ws.checkout(Path::new("/r/app-x"), None, "2");
    r.core.confirm_delete();
    r.frames_until(|r| {
        r.delete_dialog()
            .is_some_and(|(_, n, idle)| n.is_some() && idle)
    });
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete { terminals: 1, .. })
    ));
}

#[test]
fn created_worktree_is_selected_with_a_shell() {
    let mut r = Rig::new();
    let wt = r
        .core
        .ws
        .create_worktree(
            Path::new("/r/app"),
            &twenty2nd_client::BranchSource::New {
                name: "feat/y".into(),
                base: None,
            },
        )
        .unwrap();
    r.core
        .apply_dialog_outcome(DialogOutcome::Created(wt.path.clone()));
    r.until(|c| c.layout.selected.as_ref() == Some(&wt.path));
    r.settle();
    assert!(r
        .backend
        .calls()
        .contains(&Call::Spawn(crate::workspace::snapshot::tag_of(&wt.path))));
    assert_eq!(r.tab().leaves().len(), 1);
}

#[test]
fn add_repo_submit_adds_and_selects_it() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.core.open_add_repo();
    let Some(Dialog::AddRepo { input, .. }) = &mut r.core.dialog else {
        panic!("add repo dialog")
    };
    "/r/lib".clone_into(input);
    r.core.apply_dialog_outcome(DialogOutcome::Submit);
    assert!(r.core.dialog.as_ref().is_some_and(Dialog::busy));
    r.frames_until(|r| r.core.dialog.is_none());
    r.until(|c| c.layout.selected.as_deref() == Some(Path::new("/r/lib")));
    assert!(ws
        .repos()
        .iter()
        .any(|repo| repo.root == Path::new("/r/lib")));
}

#[test]
fn new_worktree_submit_creates_the_branch_and_selects_it() {
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    r.run(Command::NewWorktree);
    let Some(Dialog::NewWorktree { name, repo, .. }) = &mut r.core.dialog else {
        panic!("new worktree dialog")
    };
    assert_eq!(repo, Path::new("/r/app"));
    "feat/z".clone_into(name);
    r.core.apply_dialog_outcome(DialogOutcome::Submit);
    r.frames_until(|r| r.core.dialog.is_none());
    let made = ws.worktrees(Path::new("/r/app")).unwrap();
    let path = made
        .iter()
        .find(|w| w.branch.as_deref() == Some("feat/z"))
        .map(|w| w.path.clone())
        .expect("the new worktree");
    r.until(|c| c.layout.selected.as_ref() == Some(&path));
}

#[test]
fn cancel_closes_the_dialog() {
    let mut r = Rig::new();
    r.core.open_add_repo();
    r.core.apply_dialog_outcome(DialogOutcome::Keep);
    assert!(r.core.dialog.is_some());
    r.core.apply_dialog_outcome(DialogOutcome::Cancel);
    assert!(r.core.dialog.is_none());
}

fn three_agent_tabs() -> (Rig, Vec<SessionId>) {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    let ids: Vec<SessionId> = r.group_sessions().concat();
    assert_eq!(ids.len(), 3);
    for id in &ids {
        r.agent(*id, AgentState::Running);
    }
    (r, ids)
}

fn confirm_close(r: &mut Rig) {
    r.core.apply_dialog_outcome(DialogOutcome::CloseConfirmed);
}

#[test]
fn close_band_keeps_its_target_when_tabs_shift() {
    let (mut r, ids) = three_agent_tabs();
    // The band opens for the middle tab...
    r.core.request_close_tab(Some(1));
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close { tab: true, .. })
    ));
    // ...and the first tab goes meanwhile (a kill finished): indexes shift.
    lock(&r.backend.infos).remove(&ids[0]);
    r.core.forget_pane(ids[0]);
    assert_eq!(r.group_sessions().concat(), vec![ids[1], ids[2]]);
    confirm_close(&mut r);
    r.until(|c| c.closing.is_empty());
    assert_eq!(
        r.kills(),
        vec![ids[1]],
        "only the tab the band was opened for"
    );
}

#[test]
fn close_band_does_nothing_when_its_target_is_gone() {
    let (mut r, ids) = three_agent_tabs();
    r.core.request_close_tab(Some(2));
    lock(&r.backend.infos).remove(&ids[2]);
    r.core.forget_pane(ids[2]);
    confirm_close(&mut r);
    r.settle();
    assert!(r.kills().is_empty());
    assert_eq!(r.group_sessions().concat().len(), 2);
}

#[test]
fn close_band_pane_target_is_the_pane_not_the_focus() {
    let (mut r, ids) = three_agent_tabs();
    // Band for the active (last) tab's pane; focus then moves to the first tab.
    r.core.request_close_pane();
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close { tab: false, .. })
    ));
    r.run(Command::SelectTab(0));
    confirm_close(&mut r);
    r.until(|c| c.closing.is_empty());
    assert_eq!(r.kills(), vec![ids[2]]);
}

#[test]
fn close_band_asks_again_when_more_agents_appeared() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let sessions = r.tab_sessions();
    assert_eq!(sessions.len(), 2);
    r.agent(sessions[0], AgentState::Running);
    r.core.request_close_tab(None);
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close { agents: 1, .. })
    ));
    // A second agent starts in the other pane while the band is open.
    r.agent(sessions[1], AgentState::Running);
    confirm_close(&mut r);
    r.settle();
    assert!(
        r.kills().is_empty(),
        "nothing stopped without a fresh confirmation"
    );
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close { agents: 2, .. })
    ));
    confirm_close(&mut r);
    r.until(|c| c.closing.is_empty());
    assert_eq!(r.kills().len(), 2);
}

#[test]
fn close_band_from_another_epoch_does_nothing() {
    let (mut r, ids) = three_agent_tabs();
    r.core.request_close_tab(Some(1));
    let Some(Dialog::Close {
        panes, tab, agents, ..
    }) = r.core.dialog.take()
    else {
        panic!("band")
    };
    // Same ids, another lineage.
    r.core.close_confirmed(panes, tab, Some(99), agents);
    r.settle();
    r.until(|c| c.closing.is_empty());
    assert!(r.kills().is_empty());
    assert_eq!(
        r.core.message.as_deref(),
        Some("the daemon restarted: nothing was closed")
    );
    assert_eq!(r.group_sessions().concat(), ids);
}

#[test]
fn close_tab_confirm_covers_a_pane_that_was_still_starting() {
    let mut r = Rig::new();
    let first = r.tab().leaves()[0].1;
    r.agent(first, AgentState::Running);
    // A split whose shell takes a while.
    *lock(&r.backend.delay) = Duration::from_millis(300);
    r.run(Command::SplitRight);
    r.tick();
    let leaves = r.tab().leaves();
    assert_eq!(leaves.len(), 2);
    assert!(
        is_provisional(leaves[1].1),
        "the new pane shows `starting…`"
    );
    r.core.request_close_tab(None);
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close {
            agents: 1,
            tab: true,
            ..
        })
    ));
    // The shell appears while the band is open: the pane's session id changes.
    r.until(|c| c.pending_spawns.is_empty());
    let leaves = r.tab().leaves();
    assert!(!is_provisional(leaves[1].1));
    *lock(&r.backend.delay) = Duration::ZERO;
    confirm_close(&mut r);
    r.until(|c| c.closing.is_empty());
    let killed = r.kills();
    assert!(killed.contains(&first), "the agent pane");
    assert!(
        killed.contains(&leaves[1].1),
        "and the pane that was starting"
    );
    let sel = r.core.layout.selected.clone().unwrap();
    assert!(
        r.core
            .layout
            .worktrees
            .get(&sel)
            .is_none_or(|w| w.tabs().all(|t| t
                .leaves()
                .iter()
                .all(|(_, s)| *s != first && *s != leaves[1].1))),
        "the tab is gone"
    );
}

#[test]
fn a_group_with_an_agent_asks_before_its_tab_closes() {
    let mut r = Rig::two_groups();
    let right = r.group_sessions()[1][0];
    r.agent(right, AgentState::Running);
    r.run(Command::CloseTab);
    assert!(matches!(
        r.core.dialog,
        Some(Dialog::Close {
            tab: true,
            agents: 1,
            ..
        })
    ));
    assert!(r.kills().is_empty());
}

#[test]
fn stopped_terminals_of_another_lineage_never_reach_git() {
    // The kills succeed (an unscoped backend: nothing refuses an old id), but the epoch moved
    // while they ran: what was stopped is unknown, so the delete must not go on.
    let ws = memory_ws();
    let mut r = Rig::on(Arc::clone(&ws));
    let epoch_of = Arc::clone(&r.backend);
    let plain: Arc<dyn twenty2nd_client::Backend> = r.backend.clone();
    r.core.set_epoch_source(
        Arc::new(move || *lock(&epoch_of.epoch)),
        crate::daemon::scope::identity_scope(plain),
    );
    r.backend.add_session(shell_of_another_client(99));
    r.core.infos_at = None;
    r.until(|c| c.infos.contains_key(&99));
    r.open_delete_x();
    lock(&r.backend.kill_delay).insert(99, Duration::from_millis(300));
    r.core.delete_verified();
    // Another daemon lineage answers while the kill runs.
    std::thread::sleep(Duration::from_millis(50));
    r.backend.set_epoch(Some(2));
    r.frames_until(|r| r.delete_dialog().is_some_and(|(_, _, idle)| idle));
    assert!(
        r.backend.calls().contains(&Call::Kill(99)),
        "the stop itself succeeded"
    );
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::Delete { error: Some(e), busy: None, .. }) if e == dialogs::DAEMON_CHANGED
    ));
    assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
}

/// G3: ⌘-click on a `file://` or `mailto:` link with `links_open_apps` at Ask opens the band;
/// confirming hands the URL to the frontend once, Esc drops it.
#[test]
fn open_link_band_hands_the_url_over_once_when_confirmed() {
    let mut r = Rig::new();
    assert_eq!(r.core.take_link_to_open(), None);
    r.core.ask_open_link("file:///tmp/a.txt".to_owned());
    assert!(matches!(
        &r.core.dialog,
        Some(Dialog::OpenLink { url }) if url == "file:///tmp/a.txt"
    ));
    assert!(!r.core.dialog.as_ref().unwrap().busy(), "Esc cancels it");
    r.frame();
    assert!(r.core.dialog.is_some(), "it waits for the owner");
    assert_eq!(r.core.take_link_to_open(), None);
    r.core
        .apply_dialog_outcome(DialogOutcome::OpenLinkConfirmed);
    assert!(r.core.dialog.is_none());
    assert_eq!(
        r.core.take_link_to_open().as_deref(),
        Some("file:///tmp/a.txt")
    );
    assert_eq!(r.core.take_link_to_open(), None, "handed over once");

    r.core.ask_open_link("mailto:a@b.c".to_owned());
    r.core.apply_dialog_outcome(DialogOutcome::Cancel);
    assert!(r.core.dialog.is_none());
    assert_eq!(r.core.take_link_to_open(), None, "cancelled: nothing opens");
}

/// An open dialog is never replaced by a link's question (its scrim takes the clicks anyway).
#[test]
fn open_link_band_never_replaces_another_dialog() {
    let mut r = Rig::new();
    r.core.open_add_repo();
    r.core.ask_open_link("file:///tmp/a.txt".to_owned());
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
    // A confirm with no link band open hands nothing over.
    r.core
        .apply_dialog_outcome(DialogOutcome::OpenLinkConfirmed);
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
    assert_eq!(r.core.take_link_to_open(), None);
}

/// Codex: with a plain folder selected, New Worktree falls back to the first git repo instead
/// of doing nothing.
#[test]
fn new_worktree_from_a_plain_folder_uses_the_first_git_repo() {
    let ws = Arc::new(MemoryWorkspace::new(vec![
        (
            Repo {
                name: "notes".into(),
                root: "/r/notes".into(),
                kind: RepoKind::Folder,
            },
            vec![worktree("/r/notes", "", true)],
        ),
        (
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![worktree("/r/app", "main", true)],
        ),
    ]));
    let mut r = Rig::on(Arc::clone(&ws));
    r.select("/r/notes");
    r.run(Command::NewWorktree);
    let Some(Dialog::NewWorktree { repo, .. }) = &r.core.dialog else {
        panic!("new worktree dialog")
    };
    assert_eq!(repo, Path::new("/r/app"));
}
