//! The dialog band through the Harness (twins of egui's `fix_tests.rs`, `workspace_view.rs`
//! and `group_tests.rs` band tests): it holds the shortcuts and the typing, ⌘Q still quits,
//! a destructive band starts on Cancel, its outcomes reach the core, and the close band keeps
//! its target and asks again.

mod support;

use std::path::{Path, PathBuf};

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::workspace::dialogs_flow::Dialog;
use twenty2nd_core::workspace::snapshot::tag_of;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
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

fn kills(h: &Harness) -> Vec<SessionId> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Kill(id) => Some(id),
            _ => None,
        })
        .collect()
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

fn writes(h: &Harness) -> usize {
    h.backend()
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Write(..)))
        .count()
}

#[test]
fn dialog_blocks_shortcuts_and_typing() {
    let mut h = Harness::new();
    h.open_rig();
    let before = writes(&h);
    h.command(Command::AddRepoByPath);
    assert!(h.core(|c| matches!(c.dialog, Some(Dialog::AddRepo { .. }))));
    h.command(Command::OpenLauncher);
    h.keys("cmd-shift-p cmd-k cmd-t");
    h.type_text("z");
    assert!(h.core(|c| c.launcher.is_none()), "the launcher stays shut");
    assert_eq!(h.groups()[0].1, 1, "no tab opened");
    assert_eq!(writes(&h), before, "nothing reached a terminal");
    assert!(
        h.core(|c| matches!(&c.dialog, Some(Dialog::AddRepo { input, .. }) if input == "z")),
        "the band's field took the typing"
    );
}

#[test]
fn cmd_q_closes_even_with_dialog_open() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::AddRepoByPath);
    assert!(h.core(|c| c.dialog.is_some()));
    h.keys("cmd-q");
    assert!(h.quit_requested());
}

fn open_delete(h: &mut Harness) {
    h.core_mut(|c| c.select(Path::new("/r/app-x")));
    h.settle();
    h.core_mut(|c| c.open_delete(Path::new("/r/app"), Path::new("/r/app-x")));
    h.wait_core(
        "the preview",
        |c| matches!(&c.dialog, Some(d @ Dialog::Delete { preview: Some(_), .. }) if !d.busy()),
    );
    h.settle();
}

/// A destructive band starts with the keyboard on Cancel; Enter there cancels, so does Esc.
#[test]
fn delete_band_focuses_cancel() {
    let mut h = Harness::new();
    h.open_rig();
    open_delete(&mut h);
    let shell = h.shell();
    let on_cancel = h.with_window(|w, cx| shell.read(cx).band().cancel.is_focused(w));
    assert!(on_cancel, "Cancel has the keyboard");
    h.keys("escape");
    assert!(h.core(|c| c.dialog.is_none()), "Esc cancels");
    open_delete(&mut h);
    h.keys("enter");
    assert!(h.core(|c| c.dialog.is_none()), "Enter on Cancel cancels");
    let still = h.core(|c| c.snapshot.find(Path::new("/r/app-x")).is_some());
    assert!(still, "nothing was deleted");
}

#[test]
fn created_worktree_is_selected_with_a_shell() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::NewWorktree);
    assert!(h.core(|c| matches!(c.dialog, Some(Dialog::NewWorktree { .. }))));
    h.type_text("feat/y");
    h.keys("enter");
    h.wait_core("the new worktree is selected", |c| {
        c.dialog.is_none()
            && c.layout.selected.as_ref().is_some_and(|s| {
                c.snapshot
                    .find(s)
                    .and_then(|(_, w)| w.worktree.branch.clone())
                    .as_deref()
                    == Some("feat/y")
            })
    });
    let wt: PathBuf = h.core(|c| c.layout.selected.clone().unwrap());
    h.wait_core("its shell", |c| c.pending_spawns.is_empty());
    h.settle();
    assert!(h.backend().calls().contains(&Call::Spawn(tag_of(&wt))));
    assert_eq!(h.groups(), vec![(h.groups()[0].0, 1)], "one tab");
}

fn three_agent_tabs(h: &mut Harness) -> Vec<SessionId> {
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(h, 2);
    h.command(Command::NewTab);
    wait_sessions(h, 3);
    let ids = h.core(tab_sessions);
    assert_eq!(ids.len(), 3);
    for id in &ids {
        make_agent(h, *id);
    }
    ids
}

#[test]
fn close_band_keeps_its_target_when_tabs_shift() {
    let mut h = Harness::new();
    let ids = three_agent_tabs(&mut h);
    // The band opens for the middle tab...
    h.core_mut(|c| c.request_close_tab(Some(1)));
    assert!(h.core(|c| matches!(c.dialog, Some(Dialog::Close { tab: true, .. }))));
    // ...and the first tab goes meanwhile (a kill finished): indexes shift.
    lock(&h.backend().infos).remove(&ids[0]);
    h.core_mut(|c| c.forget_pane(ids[0]));
    assert_eq!(h.core(tab_sessions), vec![ids[1], ids[2]]);
    h.keys("enter");
    h.wait_core("the close", |c| c.closing.is_empty() && !c.undo.busy());
    assert_eq!(
        stopped(&h),
        vec![ids[1]],
        "only the tab the band was opened for"
    );
    // Undo Close is on in gpui: parked, not killed.
    let parks: Vec<SessionId> = h
        .backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Park(id, _) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(parks, vec![ids[1]]);
    assert!(kills(&h).is_empty());
}

#[test]
fn close_band_asks_again_when_more_agents_appeared() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let sessions: Vec<SessionId> = h.frame().panes.iter().map(|p| p.session).collect();
    assert_eq!(sessions.len(), 2);
    make_agent(&mut h, sessions[0]);
    h.core_mut(|c| c.request_close_tab(None));
    assert!(h.core(|c| matches!(c.dialog, Some(Dialog::Close { agents: 1, .. }))));
    // A second agent starts in the other pane while the band is open.
    make_agent(&mut h, sessions[1]);
    h.keys("enter");
    h.settle();
    assert!(
        stopped(&h).is_empty(),
        "nothing stopped without a fresh confirmation"
    );
    assert!(h.core(|c| matches!(c.dialog, Some(Dialog::Close { agents: 2, .. }))));
    h.keys("enter");
    h.wait_core("the close", |c| {
        c.closing.is_empty() && !c.undo.busy() && c.dialog.is_none()
    });
    h.settle();
    assert_eq!(stopped(&h).len(), 2);
}

#[test]
fn close_button_confirms_running_agent() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let panes = h.frame().panes;
    let (left, right) = (panes[0].clone(), panes[1].clone());
    make_agent(&mut h, left.session);
    h.click_on(support::sel(format!("hdr-{}-close", left.pane.0)));
    assert!(
        h.core(|c| matches!(&c.dialog,
            Some(Dialog::Close { panes, tab: false, agents: 1, .. }) if panes == &vec![left.pane])),
        "the left pane's close asks first"
    );
    assert!(kills(&h).is_empty());
    // Cancel; the right pane (a plain shell) closes at once from its own button.
    h.keys("escape");
    assert!(h.core(|c| c.dialog.is_none()));
    h.click_on(support::sel(format!("hdr-{}-close", right.pane.0)));
    assert!(h.core(|c| c.dialog.is_none()));
    h.wait_core("the right pane closes", |c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel].active_tab().unwrap().leaves().len() == 1
    });
    let left_stays = h.core(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel].active_tab().unwrap().leaves()[0].0
    });
    assert_eq!(left_stays, left.pane);
}

#[test]
fn a_group_with_an_agent_asks_before_its_tab_closes() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitGroupRight);
    wait_sessions(&mut h, 2);
    let right = h.core(|c| c.focused_session_now()).unwrap();
    make_agent(&mut h, right);
    h.command(Command::CloseTab);
    assert!(h.core(|c| matches!(
        c.dialog,
        Some(Dialog::Close {
            tab: true,
            agents: 1,
            ..
        })
    )));
    assert!(kills(&h).is_empty());
}

#[test]
fn add_repo_band_accepts_tilde_path() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::AddRepoByPath);
    h.type_text("~/proj");
    h.keys("enter");
    let home = h.core(|c| c.home.clone()).expect("a home directory");
    let want = home.join("proj");
    h.wait_core("the repo is added and selected", |c| {
        c.dialog.is_none() && c.layout.selected.as_deref() == Some(want.as_path())
    });
}

/// Fix round 1: Tab walks the band's focus ring (name → base → Cancel → action), Shift-Tab
/// back; the base typed after a Tab is the dialog's base.
#[test]
fn tab_walks_the_new_worktree_fields() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::NewWorktree);
    h.type_text("feat/z");
    h.keys("tab");
    h.type_text("main");
    let (name, base) = h.core(|c| match &c.dialog {
        Some(Dialog::NewWorktree { name, base, .. }) => (name.clone(), base.clone()),
        _ => panic!("the band"),
    });
    assert_eq!((name.as_str(), base.as_str()), ("feat/z", "main"));
    let shell = h.shell();
    let focused = |h: &mut Harness, which: &str| {
        let which = which.to_owned();
        let shell = shell.clone();
        h.with_window(move |w, cx| {
            let b = shell.read(cx).band();
            let handle = match which.as_str() {
                "name" => b.name.as_ref().unwrap().read(cx).focus_handle(),
                "base" => b.base.as_ref().unwrap().read(cx).focus_handle(),
                "cancel" => b.cancel.clone(),
                _ => b.action.clone(),
            };
            handle.is_focused(w)
        })
    };
    assert!(focused(&mut h, "base"));
    h.keys("tab");
    assert!(focused(&mut h, "cancel"));
    h.keys("tab");
    assert!(focused(&mut h, "action"));
    h.keys("tab");
    assert!(focused(&mut h, "name"), "the ring wraps");
    h.keys("shift-tab");
    assert!(focused(&mut h, "action"), "Shift-Tab goes back");
    h.keys("shift-tab shift-tab");
    assert!(focused(&mut h, "base"));
    h.keys("enter");
    h.wait_core("the worktree is created", |c| {
        c.dialog.is_none()
            && c.layout.selected.as_ref().is_some_and(|s| {
                c.snapshot
                    .find(s)
                    .and_then(|(_, w)| w.worktree.branch.clone())
                    .as_deref()
                    == Some("feat/z")
            })
    });
}

#[test]
fn esc_closing_a_band_gives_the_terminal_back() {
    let mut h = Harness::new();
    h.open_rig();
    let shell = h.shell();
    let before = h.read_entity(&shell, |s| s.keyboard_session());
    assert!(before.is_some());
    h.command(Command::AddRepoByPath);
    assert_eq!(h.read_entity(&shell, |s| s.keyboard_session()), None);
    h.keys("escape");
    assert!(h.core(|c| c.dialog.is_none()));
    assert_eq!(h.read_entity(&shell, |s| s.keyboard_session()), before);
}

#[test]
fn tab_to_delete_then_enter_deletes() {
    let mut h = Harness::new();
    h.open_rig();
    open_delete(&mut h);
    h.keys("tab");
    let shell = h.shell();
    let on_action = h.with_window(|w, cx| shell.read(cx).band().action.is_focused(w));
    assert!(on_action, "Tab moved to Delete");
    h.keys("enter");
    h.wait_core("the worktree is deleted", |c| {
        c.dialog.is_none() && c.snapshot.find(Path::new("/r/app-x")).is_none()
    });
}

#[test]
fn esc_is_ignored_while_a_delete_stops_terminals() {
    let mut h = Harness::new();
    h.open_rig();
    h.core_mut(|c| c.select(Path::new("/r/app-x")));
    h.wait_core("a shell in app-x", |c| {
        c.pending_spawns.is_empty() && c.focused_session_now().is_some()
    });
    h.settle();
    let id = h.core(|c| c.focused_session_now()).unwrap();
    lock(&h.backend().kill_delay).insert(id, std::time::Duration::from_millis(800));
    h.core_mut(|c| c.open_delete(Path::new("/r/app"), Path::new("/r/app-x")));
    h.wait_core(
        "the preview",
        |c| matches!(&c.dialog, Some(d @ Dialog::Delete { preview: Some(_), .. }) if !d.busy()),
    );
    h.keys("tab enter");
    h.wait_core("the terminals stop", |c| {
        c.dialog.as_ref().is_some_and(Dialog::busy)
    });
    h.keys("escape");
    assert!(
        h.core(|c| c.dialog.as_ref().is_some_and(Dialog::busy)),
        "Esc does not cancel a running delete"
    );
    h.wait_core("the worktree is deleted", |c| {
        c.dialog.is_none() && c.snapshot.find(Path::new("/r/app-x")).is_none()
    });
}

#[test]
fn a_band_over_changes_gives_the_keyboard_back_to_changes() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::ToggleChanges);
    h.command(Command::AddRepoByPath);
    assert!(h.core(|c| c.dialog.is_some() && c.changes.is_some()));
    h.keys("escape");
    assert!(h.core(|c| c.dialog.is_none() && c.changes.is_some()));
    let shell = h.shell();
    let on_changes = h.with_window(|w, cx| {
        let v = shell.read(cx).changes_view().cloned().unwrap();
        v.read(cx).focus().is_focused(w)
    });
    assert!(on_changes, "CHANGES has the keyboard again");
    h.keys("escape");
    assert!(h.core(|c| c.changes.is_none()), "its Esc closes it");
}

/// G3: the Open link band (a `file://` / `mailto:` link ⌘-clicked with Links that open apps at
/// Ask): Esc opens nothing; Enter opens the link once and closes the band.
#[test]
fn open_link_band_opens_on_enter_and_not_on_esc() {
    let mut h = Harness::new();
    h.open_rig();
    h.core_mut(|c| c.ask_open_link("mailto:me@x.io".to_owned()));
    h.settle();
    assert!(h.has_element("band"));
    h.keys("escape");
    h.settle();
    assert!(h.core(|c| c.dialog.is_none()));
    assert_eq!(h.opened_url(), None);
    h.core_mut(|c| c.ask_open_link("file:///tmp/a.txt".to_owned()));
    h.settle();
    assert!(h.core(
        |c| matches!(&c.dialog, Some(Dialog::OpenLink { url }) if url == "file:///tmp/a.txt")
    ));
    h.keys("enter");
    h.settle();
    assert!(h.core(|c| c.dialog.is_none()));
    assert_eq!(h.opened_url().as_deref(), Some("file:///tmp/a.txt"));
    assert!(
        h.core_mut(|c| c.take_link_to_open()).is_none(),
        "handed over once"
    );
}
