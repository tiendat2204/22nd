// Final-review fix wave, through the view. Included from `workspace_view::tests`.

use super::*;

fn agent_status() -> twenty2nd_proto::AgentStatus {
    twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state: AgentState::Running,
        attention: false,
    }
}

fn make_agent(h: &mut Harness, id: SessionId) {
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.status = agent_status();
    }
    if let Some(i) = h.view.infos.get_mut(&id) {
        i.status = agent_status();
    }
}

/// The first session of each tab of the selected worktree's focused group.
fn tab_sessions(h: &Harness) -> Vec<SessionId> {
    let sel = h.view.layout.selected.clone().unwrap();
    h.view.layout.worktrees[&sel]
        .focused_group()
        .tabs
        .iter()
        .map(|t| t.leaves()[0].1)
        .collect()
}

fn kills(h: &Harness) -> Vec<SessionId> {
    h.backend
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Kill(id) => Some(id),
            _ => None,
        })
        .collect()
}

fn three_agent_tabs() -> (Harness, Vec<SessionId>) {
    let mut h = Harness::new();
    h.view.run(Command::NewTab);
    h.settle();
    h.view.run(Command::NewTab);
    h.settle();
    let ids = tab_sessions(&h);
    assert_eq!(ids.len(), 3);
    for id in &ids {
        make_agent(&mut h, *id);
    }
    (h, ids)
}

#[test]
fn close_band_keeps_its_target_when_tabs_shift() {
    let (mut h, ids) = three_agent_tabs();
    // The band opens for the middle tab...
    h.view.request_close_tab(Some(1));
    assert!(matches!(h.view.dialog, Some(Dialog::Close { tab: true, .. })));
    // ...and the first tab goes meanwhile (a kill finished): indexes shift.
    lock(&h.backend.infos).remove(&ids[0]);
    h.view.forget_pane(ids[0]);
    assert_eq!(tab_sessions(&h), vec![ids[1], ids[2]]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.closing.is_empty());
    assert_eq!(kills(&h), vec![ids[1]], "only the tab the band was opened for");
}

#[test]
fn close_band_does_nothing_when_its_target_is_gone() {
    let (mut h, ids) = three_agent_tabs();
    h.view.request_close_tab(Some(2));
    lock(&h.backend.infos).remove(&ids[2]);
    h.view.forget_pane(ids[2]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.settle();
    assert!(kills(&h).is_empty());
    assert_eq!(tab_sessions(&h).len(), 2);
}

#[test]
fn close_band_pane_target_is_the_pane_not_the_focus() {
    let (mut h, ids) = three_agent_tabs();
    // Band for the active (last) tab's pane; focus then moves to the first tab.
    h.view.request_close_pane();
    assert!(matches!(h.view.dialog, Some(Dialog::Close { tab: false, .. })));
    h.view.run(Command::SelectTab(0));
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.closing.is_empty());
    assert_eq!(kills(&h), vec![ids[2]]);
}

#[test]
fn close_band_asks_again_when_more_agents_appeared() {
    let mut h = Harness::new();
    h.view.run(Command::SplitRight);
    h.settle();
    let tab = h.tab();
    let sessions: Vec<SessionId> = tab.leaves().iter().map(|(_, s)| *s).collect();
    assert_eq!(sessions.len(), 2);
    make_agent(&mut h, sessions[0]);
    h.view.request_close_tab(None);
    assert!(matches!(h.view.dialog, Some(Dialog::Close { agents: 1, .. })));
    // A second agent starts in the other pane while the band is open.
    make_agent(&mut h, sessions[1]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.settle();
    assert!(kills(&h).is_empty(), "nothing stopped without a fresh confirmation");
    assert!(matches!(h.view.dialog, Some(Dialog::Close { agents: 2, .. })));
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.closing.is_empty());
    assert_eq!(kills(&h).len(), 2);
}

#[test]
fn close_band_from_another_epoch_does_nothing() {
    let (mut h, ids) = three_agent_tabs();
    h.view.request_close_tab(Some(1));
    let Some(Dialog::Close { sessions, tab, agents, .. }) = h.view.dialog.take() else {
        panic!("band")
    };
    // Same ids, another lineage.
    h.view.close_confirmed(sessions, tab, Some(99), agents);
    h.settle();
    assert!(kills(&h).is_empty());
    assert_eq!(tab_sessions(&h), ids);
}
