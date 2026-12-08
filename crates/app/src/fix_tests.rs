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
    // Through the poll, so a list asked for before the change cannot undo it.
    h.until(|v| {
        v.core.infos
            .get(&id)
            .is_some_and(|i| i.status.agent.is_some())
    });
}

/// The first session of each tab of the selected worktree's focused group.
fn tab_sessions(h: &Harness) -> Vec<SessionId> {
    let sel = h.view.core.layout.selected.clone().unwrap();
    h.view.core.layout.worktrees[&sel]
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
    assert!(matches!(h.view.core.dialog, Some(Dialog::Close { tab: true, .. })));
    // ...and the first tab goes meanwhile (a kill finished): indexes shift.
    // A refresh asked before the removal must not bring the session back.
    h.no_refresh_in_flight();
    lock(&h.backend.infos).remove(&ids[0]);
    h.view.forget_pane(ids[0]);
    assert_eq!(tab_sessions(&h), vec![ids[1], ids[2]]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.core.closing.is_empty());
    assert_eq!(kills(&h), vec![ids[1]], "only the tab the band was opened for");
}

#[test]
fn close_band_does_nothing_when_its_target_is_gone() {
    let (mut h, ids) = three_agent_tabs();
    h.view.request_close_tab(Some(2));
    // A refresh asked before the removal must not bring the session back.
    h.no_refresh_in_flight();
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
    assert!(matches!(h.view.core.dialog, Some(Dialog::Close { tab: false, .. })));
    h.view.run(Command::SelectTab(0));
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.core.closing.is_empty());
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
    assert!(matches!(h.view.core.dialog, Some(Dialog::Close { agents: 1, .. })));
    // A second agent starts in the other pane while the band is open.
    make_agent(&mut h, sessions[1]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.settle();
    assert!(kills(&h).is_empty(), "nothing stopped without a fresh confirmation");
    assert!(matches!(h.view.core.dialog, Some(Dialog::Close { agents: 2, .. })));
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.core.closing.is_empty());
    assert_eq!(kills(&h).len(), 2);
}

#[test]
fn close_band_from_another_epoch_does_nothing() {
    let (mut h, ids) = three_agent_tabs();
    h.view.request_close_tab(Some(1));
    let Some(Dialog::Close { panes, tab, agents, .. }) = h.view.core.dialog.take() else {
        panic!("band")
    };
    // Same ids, another lineage.
    h.view.close_confirmed(panes, tab, Some(99), agents);
    h.settle();
    assert!(kills(&h).is_empty());
    assert_eq!(tab_sessions(&h), ids);
}

fn key_event(
    key: egui::Key,
    physical: Option<egui::Key>,
    modifiers: egui::Modifiers,
    repeat: bool,
) -> Event {
    Event::Key {
        key,
        physical_key: physical,
        pressed: true,
        repeat,
        modifiers,
    }
}

/// Release `key`, so the next press of it is a fresh one to egui.
fn release(h: &mut Harness, key: egui::Key, modifiers: egui::Modifiers) {
    h.frame(vec![Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    }]);
}

fn cmd_alt() -> egui::Modifiers {
    egui::Modifiers {
        mac_cmd: true,
        command: true,
        alt: true,
        ..Default::default()
    }
}

fn cmd_only() -> egui::Modifiers {
    egui::Modifiers {
        mac_cmd: true,
        command: true,
        ..Default::default()
    }
}

#[test]
fn option_changed_logical_key_still_runs_the_shortcut_by_its_physical_key() {
    let mut h = Harness::new();
    // Claude is not installed here, so the shortcut's effect is its message.
    h.frame(vec![key_event(
        egui::Key::Z,
        Some(egui::Key::T),
        cmd_alt(),
        false,
    )]);
    h.frame(vec![]);
    assert_eq!(h.view.core.message.as_deref(), Some("claude is not installed"));
    h.view.core.message = None;
    release(&mut h, egui::Key::Z, cmd_alt());
    h.frame(vec![key_event(
        egui::Key::Z,
        Some(egui::Key::C),
        cmd_alt(),
        false,
    )]);
    assert_eq!(h.view.core.message.as_deref(), Some("codex is not installed"));
    // Without Option the logical key rules (other layouts keep their letters).
    h.view.core.message = None;
    h.frame(vec![key_event(
        egui::Key::K,
        Some(egui::Key::T),
        cmd_only(),
        false,
    )]);
    assert!(h.view.core.launcher.is_some());
}

/// The commands `take_commands` takes from one frame holding `events`.
fn taken(events: Vec<Event>) -> Vec<Command> {
    let ctx = egui::Context::default();
    let mut out = Vec::new();
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    let mut full = ctx.run_ui(input, |ui| out = take_commands(ui, Platform::Mac));
    full.textures_delta.clear();
    out
}

/// `take_commands` on `p` over one frame: the commands, and the events left for the views.
fn taken_on(p: Platform, events: Vec<Event>) -> (Vec<Command>, Vec<Event>) {
    let ctx = egui::Context::default();
    let mut out = Vec::new();
    let mut rest = Vec::new();
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    let mut full = ctx.run_ui(input, |ui| {
        out = take_commands(ui, p);
        rest = ui.input(|i| i.events.clone());
    });
    full.textures_delta.clear();
    (out, rest)
}

fn alt_shift() -> egui::Modifiers {
    egui::Modifiers {
        alt: true,
        shift: true,
        ..egui::Modifiers::NONE
    }
}

/// Windows (M2a): winit types the character of a left-Alt chord, so an Alt chord taken as a
/// command also takes the `Text` that follows it in the frame: Alt+Shift+= splits and no `+`
/// reaches the shell.
#[test]
fn windows_alt_command_drops_its_text() {
    let w = Platform::Windows;
    for (key, text, command) in [
        (egui::Key::Equals, "+", Command::SplitRight),
        (egui::Key::Plus, "+", Command::SplitRight),
        (egui::Key::Minus, "_", Command::SplitDown),
    ] {
        let (got, rest) = taken_on(
            w,
            vec![
                key_event(key, None, alt_shift(), false),
                Event::Text(text.into()),
                key_event(egui::Key::A, None, egui::Modifiers::NONE, false),
                Event::Text("a".into()),
            ],
        );
        assert_eq!(got, vec![command], "{key:?}");
        assert_eq!(
            rest,
            vec![
                key_event(egui::Key::A, None, egui::Modifiers::NONE, false),
                Event::Text("a".into()),
            ],
            "{key:?}: only the chord's own text is dropped"
        );
    }
    // An Alt chord that is no command keeps its text (the terminal sends it as meta).
    let alt = egui::Modifiers::ALT;
    let (got, rest) = taken_on(
        w,
        vec![
            key_event(egui::Key::B, None, alt, false),
            Event::Text("b".into()),
        ],
    );
    assert!(got.is_empty());
    assert_eq!(rest.len(), 2);
    // A Ctrl command never had text to drop: a later Text is someone else's.
    let ctrl_shift = egui::Modifiers {
        ctrl: true,
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    let (got, rest) = taken_on(
        w,
        vec![
            key_event(egui::Key::W, None, ctrl_shift, false),
            Event::Text("x".into()),
        ],
    );
    assert_eq!(got, vec![Command::ClosePane]);
    assert_eq!(rest, vec![Event::Text("x".into())]);
}

/// macOS keeps its Option handling: a command never removes a `Text`.
#[test]
fn mac_commands_leave_text_alone() {
    let cmd_alt_shift = egui::Modifiers {
        alt: true,
        shift: true,
        ..cmd_only()
    };
    let (got, rest) = taken_on(
        Platform::Mac,
        vec![
            key_event(egui::Key::C, None, cmd_alt(), false),
            Event::Text("ç".into()),
            key_event(egui::Key::D, None, cmd_alt_shift, false),
            Event::Text("Î".into()),
        ],
    );
    assert_eq!(got.first(), Some(&Command::NewCodexTab));
    assert_eq!(
        rest.iter()
            .filter(|e| matches!(e, Event::Text(_)))
            .count(),
        2
    );
}

#[test]
fn held_launcher_and_agent_keys_fire_once() {
    // A press, then the key repeating: only the press counts.
    for (key, modifiers, command) in [
        (egui::Key::T, cmd_only(), Command::OpenLauncher),
        (egui::Key::K, cmd_only(), Command::OpenLauncher),
        (egui::Key::T, cmd_alt(), Command::NewClaudeTab),
        (egui::Key::C, cmd_alt(), Command::NewCodexTab),
        (egui::Key::W, cmd_only(), Command::ClosePane),
    ] {
        let got = taken(vec![
            key_event(key, None, modifiers, false),
            key_event(key, None, modifiers, true),
            key_event(key, None, modifiers, true),
        ]);
        assert_eq!(got, vec![command], "{key:?}");
    }
    // Keys that should repeat still do.
    let got = taken(vec![
        key_event(egui::Key::CloseBracket, None, cmd_only(), false),
        key_event(egui::Key::CloseBracket, None, cmd_only(), true),
    ]);
    assert_eq!(got.len(), 2);
}

#[test]
fn another_groups_plus_moves_the_launcher() {
    let mut h = Harness::new();
    h.view.run(Command::SplitGroupRight);
    h.settle();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let groups: Vec<GroupId> = h.view.core.layout.worktrees[&sel]
        .groups()
        .iter()
        .map(|g| g.id)
        .collect();
    let plate = |h: &Harness, g: GroupId| {
        tabs::new_plate(&h.ctx, &tabs::TabBarOptions::new(("22nd-group-bar", g.0))).unwrap()
    };
    h.click(plate(&h, groups[0]).center());
    assert_eq!(h.view.core.launcher_group, Some(groups[0]));
    assert!(h.view.core.launcher.is_some());
    h.click(plate(&h, groups[1]).center());
    assert!(h.view.core.launcher.is_some(), "moved, not just closed");
    assert_eq!(h.view.core.launcher_group, Some(groups[1]));
    h.click(plate(&h, groups[1]).center());
    assert!(h.view.core.launcher.is_none(), "its own plus toggles it off");
}

#[cfg(unix)]
#[test]
fn account_ids_are_quoted_in_the_launch_line() {
    let (_dir, mut h) = super::launcher_tests::tools_harness_for_fix();
    h.view
        .launch_agent(Tool::Claude, Some(Selection::Account(account("work"))));
    let w = wait_writes(&mut h, 1);
    assert_eq!(w[0].1, super::launcher_tests::line_for(&h, Tool::Claude, "work"));
}

#[cfg(unix)]
#[test]
fn a_picker_change_after_launch_changes_neither_the_line_nor_the_record() {
    let (_dir, mut h) = super::launcher_tests::tools_harness_for_fix();
    // The picker is on `side`; launch with the current account.
    h.view.launch_agent(Tool::Claude, None);
    let w = wait_writes(&mut h, 1);
    let line = w[0].1.clone();
    assert_eq!(line, super::launcher_tests::line_for(&h, Tool::Claude, "side"));
    let id = w[0].0;
    // The owner moves the picker before the agent shows up.
    h.view
        .core
        .accounts
        .act(AccountAction::Select(Tool::Claude, Selection::System));
    h.until(|v| v.core.accounts.selection_of(Tool::Claude) == Some(Selection::System));
    make_agent(&mut h, id);
    h.until(|v| v.core.agent_accounts.get(id).is_some());
    assert_eq!(
        h.view.core.agent_accounts.get(id),
        Some(&crate::session_accounts::Launched::Account(account("side")))
    );
    assert_eq!(wait_writes(&mut h, 1).len(), 1, "nothing was typed again");
}

#[test]
fn enter_in_the_same_frame_as_typing_acts_on_the_new_rows() {
    let mut h = Harness::new();
    h.cmd(egui::Key::K, false);
    h.frame(vec![Event::Text("close pane".into())]);
    h.frame(vec![]);
    assert_eq!(
        h.view.core.launcher.as_ref().unwrap().query(),
        "close pane"
    );
    // `z` and Enter arrive together: "close panez" matches nothing, so Enter runs nothing.
    let sel = h.view.core.layout.selected.clone().unwrap();
    let before = h.view.core.layout.worktrees[&sel].tabs().count();
    h.frame(vec![
        Event::Text("z".into()),
        Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    h.frame(vec![]);
    assert!(h.view.core.launcher.is_some(), "nothing was picked");
    assert_eq!(h.view.core.layout.worktrees[&sel].tabs().count(), before);
    assert!(kills(&h).is_empty());
    assert_eq!(h.view.core.launcher.as_ref().unwrap().query(), "close panez");
}

#[test]
fn a_new_daemon_epoch_forgets_every_launch_record() {
    let mut h = Harness::new();
    h.view.core.agent_accounts.adopt([(5, None)]);
    h.view
        .core
        .agent_accounts
        .expect(6, Tool::Claude, crate::session_accounts::Launched::Account(account("old")));
    assert!(h.view.core.agent_accounts.get(5).is_some());
    h.backend.restart_daemon();
    h.backend.set_epoch(Some(2));
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert_eq!(h.view.core.epoch, Some(2));
    assert!(h.view.core.agent_accounts.get(5).is_none());
    // A new session reusing id 6 with the same tool starts from the picker, not the old record.
    h.view
        .core
        .agent_accounts
        .observe([(6, Some(Tool::Claude))], |_| Some(Selection::System), Instant::now());
    assert_eq!(
        h.view.core.agent_accounts.get(6),
        Some(&crate::session_accounts::Launched::System)
    );
}

#[test]
fn stepping_worktrees_under_changes_reads_git_once_after_the_selection_rests() {
    let mut h = Harness::new();
    h.view.run(Command::ToggleChanges);
    assert_eq!(h.view.core.changes_opens, 1);
    let first = h.view.core.layout.selected.clone().unwrap();
    // Hold ⌘⌥↓: five steps, a frame each, far inside the debounce.
    for _ in 0..5 {
        h.view.run(Command::NextWorktree);
        h.frame(vec![]);
    }
    let last = h.view.core.layout.selected.clone().unwrap();
    assert_ne!(first, last);
    assert_eq!(h.view.core.changes_opens, 1, "no view (thread, git run) per step");
    assert_eq!(h.view.changes.as_ref().unwrap().worktree(), first.as_path());
    // The selection rests: one retarget.
    std::thread::sleep(CHANGES_DEBOUNCE + Duration::from_millis(60));
    h.frame(vec![]);
    assert_eq!(h.view.core.changes_opens, 2);
    assert_eq!(h.view.changes.as_ref().unwrap().worktree(), last.as_path());
    // The worker is the one made for the first view.
    assert!(h.view.core.changes_jobs.is_some());
}

#[test]
fn clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane() {
    let mut h = Harness::new();
    h.view.run(Command::SplitGroupRight);
    h.settle();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let right = h.view.core.layout.worktrees[&sel].focused;
    // ⌘F in the right group, then the focus moves to the left one.
    h.cmd(egui::Key::F, false);
    h.frame(vec![]);
    super::launcher_tests::cmd_alt_key(&mut h, egui::Key::ArrowLeft);
    let left = h.view.core.layout.worktrees[&sel].focused;
    assert_ne!(left, right);
    h.frame(vec![]);
    // The right group's find field is clicked.
    let body = h
        .view
        .group_bodies()
        .iter()
        .find(|(g, _)| *g == right)
        .map(|(_, r)| *r)
        .unwrap();
    let at = egui::pos2(body.max.x - 400.0 - 8.0 + 40.0, body.min.y + PANE_HEAD_H + 8.0 + 21.0);
    h.click(at);
    assert_eq!(
        h.view.core.layout.worktrees[&sel].focused,
        right,
        "the pane of the clicked bar took the focus"
    );
    // Its field has the keys: typing lands in the query, not in a PTY.
    let mark = h.backend.calls().len();
    h.frame(vec![Event::Text("zq".into())]);
    h.frame(vec![]);
    assert!(!h.backend.calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..))));
}

#[test]
fn close_tab_confirm_covers_a_pane_that_was_still_starting() {
    let mut h = Harness::new();
    let first = h.tab().leaves()[0].1;
    make_agent(&mut h, first);
    // A split whose shell takes a while.
    *lock(&h.backend.delay) = Duration::from_millis(300);
    h.view.run(Command::SplitRight);
    h.frame(vec![]);
    let leaves = h.tab().leaves();
    assert_eq!(leaves.len(), 2);
    assert!(is_provisional(leaves[1].1), "the new pane shows `starting…`");
    h.view.request_close_tab(None);
    assert!(matches!(
        h.view.core.dialog,
        Some(Dialog::Close { agents: 1, tab: true, .. })
    ));
    // The shell appears while the band is open: the pane's session id changes.
    h.until(|v| v.core.pending_spawns.is_empty());
    let leaves = h.tab().leaves();
    assert!(!is_provisional(leaves[1].1));
    *lock(&h.backend.delay) = Duration::ZERO;
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| v.core.closing.is_empty());
    let killed = kills(&h);
    assert!(killed.contains(&first), "the agent pane");
    assert!(killed.contains(&leaves[1].1), "and the pane that was starting");
    let sel = h.view.core.layout.selected.clone().unwrap();
    assert!(
        h.view.core.layout.worktrees.get(&sel).is_none_or(|w| w
            .tabs()
            .all(|t| t.leaves().iter().all(|(_, s)| *s != first && *s != leaves[1].1))),
        "the tab is gone"
    );
}

#[test]
fn agents_running_at_startup_count_in_the_warnings_before_the_first_poll() {
    // Two Claude agents and a Codex one were running before this app started.
    let h = Harness::unstarted(
        memory_ws(),
        None,
        crate::accounts_panel::Startup::default(),
        |_, backend| {
            for (id, agent) in [
                (11, AgentKind::Claude),
                (12, AgentKind::Claude),
                (13, AgentKind::Codex),
            ] {
                backend.add_session(twenty2nd_proto::SessionInfo {
                    id,
                    tag: "/r/app".into(),
                    title: None,
                    size: SPAWN_SIZE,
                    exit: None,
                    status: twenty2nd_proto::AgentStatus {
                        agent: Some(agent),
                        state: AgentState::Running,
                        attention: false,
                    },
                });
            }
        },
    );
    // No frame has run, so no poll has: the first snapshot alone says which tool each is.
    let unknown = h.view.core.agent_accounts.unknown_counts();
    assert_eq!(unknown.get(&Tool::Claude), Some(&2));
    assert_eq!(unknown.get(&Tool::Codex), Some(&1));
    let mut v = crate::accounts_view::AccountsView::new();
    v.set_agents(
        h.view.core.agent_accounts.counts(),
        h.view.core.agent_accounts.unknown_counts(),
    );
    let work = twenty2nd_accounts::Account {
        id: account("work"),
        tool: Tool::Claude,
        label: "Work".into(),
        created_unix: 0,
    };
    assert_eq!(v.agents_at_risk(&work), 2);
}

#[cfg(unix)]
#[test]
fn an_explicit_account_runs_the_shim_by_its_absolute_path() {
    let (_dir, mut h) = super::launcher_tests::tools_harness_for_fix();
    h.view
        .launch_agent(Tool::Claude, Some(Selection::Account(account("work"))));
    let w = wait_writes(&mut h, 1);
    let line = String::from_utf8(w[0].1.clone()).unwrap();
    let shim = h
        .view
        .core
        .accounts
        .source()
        .installed_home()
        .unwrap()
        .layout()
        .shim(Tool::Claude);
    assert!(shim.is_absolute() && shim.is_file());
    assert_eq!(
        line,
        format!(
            "/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='work' '{}'\r",
            shim.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn a_missing_shim_cancels_the_launch_and_records_nothing() {
    let (_dir, mut h) = super::launcher_tests::tools_harness_for_fix();
    let shim = h
        .view
        .core
        .accounts
        .source()
        .installed_home()
        .unwrap()
        .layout()
        .shim(Tool::Claude);
    std::fs::remove_file(&shim).unwrap();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let (tabs, spawns) = (
        h.view.core.layout.worktrees[&sel].tabs().count(),
        lock(&h.backend.specs).len(),
    );
    h.view
        .launch_agent(Tool::Claude, Some(Selection::Account(account("work"))));
    h.settle();
    let message = h.view.core.message.clone().unwrap_or_default();
    assert!(message.contains("shim is missing"), "{message}");
    assert_eq!(h.view.core.layout.worktrees[&sel].tabs().count(), tabs, "no tab");
    assert_eq!(lock(&h.backend.specs).len(), spawns, "no shell");
    assert!(h.view.core.agent_accounts.counts().is_empty(), "nothing recorded");
    assert!(h
        .backend
        .calls()
        .iter()
        .all(|c| !matches!(c, Call::Write(..))));
}

#[test]
fn dividers_keep_every_group_a_usable_size() {
    // 1000 pt wide: a drag to the far left stops at 140 pt, the far right at 860.
    assert_eq!(min_extent_ratio(0.0, 1000.0, 140.0), 0.14);
    assert_eq!(min_extent_ratio(1.0, 1000.0, 140.0), 0.86);
    assert_eq!(min_extent_ratio(0.5, 1000.0, 140.0), 0.5);
    // Too small to hold two: no extra limit.
    assert_eq!(min_extent_ratio(0.05, 200.0, 140.0), 0.05);
    const { assert!(MIN_GROUP_W >= 140.0) };
}

/// Windows before W3: install answers `Unsupported`. That is expected, so the status line stays
/// quiet; the Accounts screen says why; Claude still starts from the launcher with the system
/// login: the exact file discovery found, called with `&` (a bare name could pick a sibling
/// `.ps1` that PowerShell's execution policy blocks). The fake `claude` sits on the panel's
/// login `PATH`, as discovery needs it on every platform.
#[test]
fn deferred_accounts_are_quiet_and_agents_run_with_the_system_login() {
    let (dir, home) = temp_accounts();
    let bin = dir.path().join("login-bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Windows finds a tool by its `PATHEXT` suffix; Unix by its executable bit.
    let exe_name = if cfg!(windows) { "claude.cmd" } else { "claude" };
    let fake = bin.join(exe_name);
    std::fs::write(&fake, "#!/bin/sh\n").unwrap();
    twenty2nd_os::perms::set_mode(&fake, 0o755).unwrap();
    let startup = crate::accounts_panel::Startup {
        install: |_| Err(twenty2nd_accounts::AccountError::Unsupported("accounts on Windows arrive in W3")),
        sync: |_| panic!("nothing to sync while accounts are deferred"),
    };
    let mut h = Harness::with_startup_on_path(two_worktrees(), Some(home), startup, bin);
    h.until(|v| {
        v.core.accounts
            .states()
            .iter()
            .any(|s| s.tool == Tool::Claude && s.installed)
    });
    assert!(h.view.core.accounts.deferred());
    assert_eq!(h.view.core.accounts.banner(), None, "no banner on every start");
    assert_eq!(
        h.view.core.accounts.screen_notice(),
        Some("accounts on Windows arrive in W3")
    );
    assert!(h.view.core.accounts.take_messages().is_empty());
    let exe = h
        .view
        .core
        .accounts
        .tool_exe(Tool::Claude)
        .expect("claude found on the login PATH")
        .to_owned();
    // Windows builds the name from the `PATHEXT` entry, whose case varies (`claude.CMD`).
    let found = exe.file_name().unwrap().to_string_lossy().into_owned();
    if cfg!(windows) {
        assert!(found.eq_ignore_ascii_case(exe_name), "{found}");
    } else {
        assert_eq!(found, exe_name);
    }
    let before = wait_writes(&mut h, 0).len();
    h.view.launch_agent(Tool::Claude, None);
    let w = wait_writes(&mut h, before + 1);
    assert_eq!(w.len(), before + 1, "nothing typed");
    let (id, line) = w[before].clone();
    let want = format!("& '{}'\r", exe.to_string_lossy().replace('\'', "''"));
    assert_eq!(String::from_utf8(line).unwrap(), want);
    assert_eq!(h.view.core.message, None);
    make_agent(&mut h, id);
    h.until(|v| v.core.agent_accounts.get(id).is_some());
    assert_eq!(
        h.view.core.agent_accounts.get(id),
        Some(&crate::session_accounts::Launched::System)
    );
}
