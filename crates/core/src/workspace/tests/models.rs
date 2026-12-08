//! The view-models `WorkspaceCore` builds: the pane header's fit and texts, a tab's cell, the
//! sidebar and status-line models, the launcher's input and the daemon row.

use std::path::Path;

use twenty2nd_design::theme::t;
use twenty2nd_proto::{AgentKind, AgentState as ProtoState};

use super::rig::Rig;
use crate::commands::{hint, Command, Platform};
use crate::launcher::{self, Target};
use crate::models::status::Notice;
use crate::models::tabs::Program;
use crate::prefs::settings::PaneStyle;
use crate::settings_nav::DaemonState;
use crate::workspace::commands::lock_settings;
use crate::workspace::models::{
    header_fit, pane_header_right, pane_metrics, reserved_status, short_age, HeaderButton,
    PaneMetrics,
};
use crate::workspace::pane_status::PaneStatus;
use twenty2nd_design::status::{AgentState, MarkKind};

#[test]
fn narrow_pane_drops_buttons_in_order() {
    use HeaderButton as B;
    let all = vec![B::SplitRight, B::SplitDown, B::Zoom, B::Close];
    // A 60 px title, no status text, a mark.
    let fit = |w: f32| header_fit(w, 60.0, 0.0, true, true);
    assert_eq!(fit(600.0).buttons, all);
    let mut seen = Vec::new();
    let mut w = 600.0;
    while w >= 60.0 {
        let b = fit(w).buttons;
        if seen.last() != Some(&b) {
            seen.push(b);
        }
        w -= 1.0;
    }
    assert_eq!(
        seen,
        vec![
            all.clone(),
            vec![B::SplitDown, B::Zoom, B::Close],
            vec![B::Zoom, B::Close],
            vec![B::Close],
            vec![],
        ]
    );
    // Close stays down to 120 px, then goes.
    assert_eq!(fit(120.0).buttons, vec![B::Close]);
    assert_eq!(fit(119.0).buttons, vec![]);
    // A long title never pushes the buttons out of a wide pane (it is cut instead).
    assert_eq!(header_fit(600.0, 5000.0, 80.0, true, true).buttons, all);
    // With status text, the buttons go first, then the status text, before the title is cut.
    let f = header_fit(260.0, 200.0, 80.0, true, true);
    assert!(f.buttons.len() < 4);
    let narrow = header_fit(130.0, 200.0, 80.0, true, true);
    assert_eq!(narrow.buttons, vec![B::Close]);
    assert!(!narrow.status);
}

#[test]
fn one_pane_tab_has_no_maximize() {
    use HeaderButton as B;
    assert_eq!(
        header_fit(600.0, 60.0, 0.0, true, false).buttons,
        vec![B::SplitRight, B::SplitDown, B::Close]
    );
    // Narrow: the splits go, close stays.
    assert_eq!(
        header_fit(150.0, 60.0, 0.0, true, false).buttons,
        vec![B::Close]
    );
}

#[test]
fn header_button_tooltips_carry_their_shortcut() {
    use HeaderButton as B;
    let tip = |b: B, zoomed| b.spec(zoomed, Platform::Mac).1;
    assert_eq!(tip(B::SplitRight, false), "Split right ⌘D");
    assert_eq!(tip(B::SplitDown, false), "Split down ⌘⇧D");
    assert_eq!(tip(B::Zoom, false), "Maximize ⌘⇧↩");
    assert_eq!(tip(B::Zoom, true), "Restore ⌘⇧↩");
    assert_eq!(tip(B::Close, false), "Close pane ⌘W");
    let win = B::SplitRight.spec(false, Platform::Windows).1;
    assert_eq!(
        win,
        format!(
            "Split right {}",
            hint(Platform::Windows, Command::SplitRight)
        )
    );
    // Each button runs its command.
    assert_eq!(B::Close.spec(false, Platform::Mac).2, Command::ClosePane);
    assert_eq!(B::Zoom.spec(true, Platform::Mac).2, Command::ZoomPane);
}

#[test]
fn header_fit_holds_while_the_age_ticks() {
    use PaneStatus as P;
    // Monospace: the width follows the character count.
    let w = |s: &str| s.chars().count() as f32 * 6.6;
    for width in (100..700).step_by(3) {
        let fits: Vec<_> = [0.0, 9.0, 59.0, 61.0, 600.0, 3599.0]
            .iter()
            .map(|a| {
                let (text, _) = pane_header_right(P::Running, Some(*a)).unwrap();
                header_fit(width as f32, 200.0, w(reserved_status(&text)), true, true)
            })
            .collect();
        assert!(fits.windows(2).all(|p| p[0] == p[1]), "{width}: {fits:?}");
    }
    assert_eq!(reserved_status("running · 4s"), "running · 59m");
    assert_eq!(reserved_status("running"), "running · 59m");
    assert_eq!(reserved_status("running · 1h 2m"), "running · 1h 2m");
    assert_eq!(reserved_status("needs you"), "needs you");
}

#[test]
fn header_status_texts_follow_pane_status() {
    use PaneStatus as P;
    // The texts: running (with the run's age when known), needs you, done; nothing quiet.
    let text = pane_header_right;
    assert_eq!(
        text(P::Running, None),
        Some(("running".into(), t().running))
    );
    assert_eq!(
        text(P::Running, Some(42.0)),
        Some(("running · 42s".into(), t().running))
    );
    assert_eq!(
        text(P::Running, Some(4.0 * 60.0 + 59.0)),
        Some(("running · 4m".into(), t().running))
    );
    assert_eq!(
        text(P::Running, Some(3725.0)),
        Some(("running · 1h 2m".into(), t().running))
    );
    assert_eq!(
        text(P::Waiting, Some(9.0)),
        Some(("needs you".into(), t().waiting))
    );
    assert_eq!(text(P::Done, None), Some(("done".into(), t().running)));
    assert_eq!(text(P::Idle, None), None);
    assert_eq!(text(P::None, None), None);
    assert_eq!(short_age(-3.0), "0s");
}

#[test]
fn pane_metrics_values() {
    assert_eq!(
        pane_metrics(PaneStyle::Comfortable),
        PaneMetrics {
            header_h: 36.0,
            pad: 16.0
        }
    );
    assert_eq!(
        pane_metrics(PaneStyle::Compact),
        PaneMetrics {
            header_h: 26.0,
            pad: 8.0
        }
    );
}

#[test]
fn tab_info_carries_title_program_and_status() {
    let mut r = Rig::new();
    let id = r.tab_sessions()[0];
    {
        let info = r.core.infos.get_mut(&id).unwrap();
        info.title = Some("fix the bug".into());
        info.status.agent = Some(AgentKind::Claude);
        info.status.state = ProtoState::Running;
    }
    r.core.update_pane_statuses(None, 0.0);
    let tab = r.tab();
    let info = r.core.tab_info(&tab);
    assert_eq!(info.key, tab.leaves()[0].0 .0);
    assert_eq!(info.title, "fix the bug");
    assert_eq!(info.program, Program::Claude);
    assert_eq!(info.status, PaneStatus::Running);
    assert!(info.agent_running);
    assert_eq!(r.core.pane_badge(id), Some(AgentState::Run));
    assert_eq!(r.core.pane_header_status(id), PaneStatus::Running);
}

#[test]
fn an_unwatched_run_marks_its_worktree_done_and_is_counted() {
    let mut r = Rig::two_groups();
    // The left group's active session is not focused (the right group is).
    let left = &r.wt().groups()[0];
    let unfocused = left.tabs[left.active].focused_session().unwrap();
    let set = |r: &mut Rig, state: ProtoState| {
        r.agent(unfocused, state);
        r.tick();
    };
    let mark = |r: &Rig| {
        let model = r.core.sidebar_model();
        let wt = model.repos[0]
            .worktrees
            .iter()
            .find(|w| w.path == Path::new("/r/app-x"))
            .unwrap()
            .clone();
        (wt.mark, model.counts)
    };
    set(&mut r, ProtoState::Running);
    let (m, c) = mark(&r);
    assert_eq!(m, Some(MarkKind::Running));
    assert_eq!((c.running, c.done), (1, 0));
    set(&mut r, ProtoState::Waiting);
    let (m, c) = mark(&r);
    assert_eq!(m, Some(MarkKind::Done));
    assert_eq!((c.running, c.waiting, c.done), (0, 0, 1));
    // Focusing that pane acknowledges it: Idle, no longer counted.
    r.run(Command::FocusPrevGroup);
    r.tick();
    let (m, c) = mark(&r);
    assert_eq!(m, Some(MarkKind::Idle));
    assert_eq!(c.done, 0);
}

#[test]
fn gear_badge_lights_when_an_account_needs_attention() {
    let mut r = Rig::new();
    assert!(!r.core.sidebar_model().gear_badge);
    r.core.accounts.login_failed("no terminal".into());
    assert!(r.core.sidebar_model().gear_badge);
}

#[test]
fn sidebar_model_lists_repos_selection_and_deletable_worktrees() {
    let mut r = Rig::new();
    r.core.layout.collapsed.push("/r/app".into());
    let m = r.core.sidebar_model();
    assert_eq!(m.repos.len(), 1);
    let repo = &m.repos[0];
    assert_eq!(repo.name, "app");
    assert!(repo.collapsed && repo.can_branch);
    let labels: Vec<_> = repo.worktrees.iter().map(|w| w.label.as_str()).collect();
    assert_eq!(labels, ["main", "x"]);
    assert!(repo.worktrees[0].selected && !repo.worktrees[1].selected);
    assert!(!repo.worktrees[0].deletable, "the main worktree stays");
    assert!(repo.worktrees[1].deletable);
    assert!(m.other.is_empty());
    assert!(!m.reveal_selected);
    // Stepping (in an expanded repo) scrolls the sidebar to the new selection.
    r.core.layout.collapsed.clear();
    r.run(Command::NextWorktree);
    assert!(r.core.sidebar_model().reveal_selected);
}

#[test]
fn status_model_names_the_place_the_tabs_and_the_notices() {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    let model = r.core.sidebar_model();
    let m = r.core.status_model(&model);
    assert_eq!(m.location.as_deref(), Some("app:main"));
    assert_eq!(m.tabs.len(), 2);
    assert_eq!(m.ptys, r.core.infos.len());
    assert!(m.notices.is_empty());
    r.core.message = Some("boom".into());
    r.core.set_banner(Some("daemon down".into()));
    r.core.epoch_pending = true;
    let m = r.core.status_model(&model);
    assert_eq!(
        m.notices,
        vec![
            Notice::Reconnecting,
            Notice::Warning("boom".into()),
            Notice::Warning("daemon down".into()),
        ]
    );
    let full = r.core.status_line_model(&model, 0, (9, 44));
    assert_eq!(full.clock, "09:44");
    assert!(full.notify.is_some());
}

#[test]
fn focus_facts_follow_the_selected_worktree() {
    let mut r = Rig::new();
    let f = r.core.focus_facts(0);
    assert_eq!(f.agent, None);
    let id = r.tab_sessions()[0];
    r.core.infos.get_mut(&id).unwrap().status.agent = Some(AgentKind::Codex);
    assert_eq!(r.core.focus_facts(0).agent, Some("codex"));
    // Not recorded (no accounts): no account fact.
    assert_eq!(r.core.focus_facts(0).account, None);
    assert_eq!(
        r.core.launched_account(twenty2nd_accounts::Tool::Codex, id),
        (None, None)
    );
}

#[test]
fn typing_filters_tabs_worktrees_and_commands_across_worktrees() {
    let mut r = Rig::new();
    r.select("/r/app-x");
    let input = r.core.launcher_input();
    // The selected worktree's tabs first, then the rest; every worktree once.
    assert_eq!(input.tabs.len(), 2);
    assert!(
        matches!(&input.tabs[0].target, Target::Tab { worktree, .. } if worktree == Path::new("/r/app-x"))
    );
    assert_eq!(input.tabs[0].detail, "app:x");
    let worktrees: Vec<_> = input.worktrees.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(worktrees, ["x", "main"]);
    // A query narrows the rows to what matches.
    let rows = launcher::rows("main", &input);
    assert!(rows
        .iter()
        .any(|row| matches!(&row.entry.target, Target::Worktree(p) if p == Path::new("/r/app"))));
    assert!(!rows
        .iter()
        .any(|row| matches!(&row.entry.target, Target::Worktree(p) if p == Path::new("/r/app-x"))));
}

#[test]
fn daemon_row_follows_the_view() {
    let mut r = Rig::new();
    let row = r.core.daemon_row();
    assert_eq!(row.state, DaemonState::Running);
    assert_eq!(row.terminals, r.core.terminal_count());
    r.core.set_in_process(true);
    assert_eq!(r.core.daemon_row().state, DaemonState::InProcess);
    // The epoch goes unknown: reconnecting, and ⌘, still opens Settings.
    r.backend.set_epoch(None);
    r.tick();
    assert_eq!(r.core.daemon_row().state, DaemonState::Reconnecting);
    assert_eq!(
        r.core.run_shortcut(Command::OpenSettings).open_settings,
        Some(None)
    );
}

#[test]
fn notify_tick_tracks_the_sessions_and_the_focus() {
    let mut r = Rig::new();
    let now = std::time::Instant::now();
    // Inert glue: no deadline, nothing unread.
    assert_eq!(r.core.notify_tick(now, true), None);
    assert!(!r.core.sidebar_model().repos[0].worktrees[0].unread);
    assert_eq!(r.core.worktree_label("/r/app-x"), "x");
    assert_eq!(r.core.worktree_label("/elsewhere/thing"), "thing");
}

/// `/r/app-x` mark in the sidebar.
fn selected_mark(r: &Rig) -> Option<MarkKind> {
    let model = r.core.sidebar_model();
    model.repos[0]
        .worktrees
        .iter()
        .find(|w| w.path == Path::new("/r/app-x"))
        .and_then(|w| w.mark)
}

/// One tick with the OS window focused or not (the watched pane counts only when focused).
fn tick_window(r: &mut Rig, focused: bool) {
    r.core.tick(std::time::Instant::now(), focused);
}

/// The selected worktree's focused pane, with a run in it.
fn running_selected_pane() -> (Rig, twenty2nd_proto::SessionId) {
    let mut r = Rig::two_groups();
    let id = r.core.focused_pane_session().unwrap();
    r.agent(id, ProtoState::Running);
    r.tick();
    assert_eq!(selected_mark(&r), Some(MarkKind::Running));
    (r, id)
}

#[test]
fn a_run_ending_in_the_background_is_done() {
    let (mut r, id) = running_selected_pane();
    // 22nd is in the background: the focused pane is not being watched.
    tick_window(&mut r, false);
    r.agent(id, ProtoState::Waiting);
    tick_window(&mut r, false);
    assert_eq!(selected_mark(&r), Some(MarkKind::Done));
    assert_eq!(r.core.sidebar_model().counts.done, 1);
    // Back to the window: seen, Idle.
    tick_window(&mut r, true);
    assert_eq!(selected_mark(&r), Some(MarkKind::Idle));
}

#[test]
fn a_run_ending_behind_changes_is_done() {
    let (mut r, id) = running_selected_pane();
    r.core.open_changes();
    r.tick();
    r.agent(id, ProtoState::Waiting);
    r.tick();
    assert!(r.core.changes.is_some());
    assert_eq!(selected_mark(&r), Some(MarkKind::Done));
}

#[test]
fn quiet_agents_after_unwatched_runs_are_done_everywhere() {
    let mut r = Rig::two_groups();
    let ids = r.group_sessions().concat();
    assert_eq!(ids.len(), 3);
    // 22nd is in the background: no pane is watched while the agents run and go quiet.
    for &id in &ids {
        r.agent(id, ProtoState::Running);
    }
    tick_window(&mut r, false);
    for &id in &ids {
        r.agent(id, ProtoState::Waiting);
    }
    tick_window(&mut r, false);
    let model = r.core.sidebar_model();
    let m = r.core.status_model(&model);
    assert_eq!((m.running, m.waiting, m.done), (0, 0, 3));
    for &id in &ids {
        assert_eq!(r.core.pane_badge(id), Some(AgentState::Done), "{id}");
    }
    assert_eq!(
        r.core.focus_facts(0).state,
        Some(AgentState::Done),
        "status-line agent fact"
    );
}

#[test]
fn an_attention_agent_is_wait_everywhere() {
    let mut r = Rig::two_groups();
    let id = r.core.focused_pane_session().unwrap();
    let status = twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state: ProtoState::Running,
        attention: true,
    };
    r.core.infos.get_mut(&id).unwrap().status = status;
    if let Some(i) = crate::fake_backend::lock(&r.backend.infos).get_mut(&id) {
        i.status = status;
    }
    tick_window(&mut r, true);
    let model = r.core.sidebar_model();
    let m = r.core.status_model(&model);
    assert_eq!((m.running, m.waiting, m.done), (0, 1, 0));
    assert_eq!(r.core.pane_badge(id), Some(AgentState::Wait));
    assert_eq!(r.core.focus_facts(0).state, Some(AgentState::Wait));
    // The other panes run no agent: no badge, no status-line fact for them.
    for other in r.group_sessions().concat().into_iter().filter(|s| *s != id) {
        assert_eq!(r.core.pane_badge(other), None);
    }
}

#[test]
fn agent_badge_per_state() {
    use crate::workspace::models::agent_badge;
    assert_eq!(agent_badge(PaneStatus::Running), Some(AgentState::Run));
    assert_eq!(agent_badge(PaneStatus::Waiting), Some(AgentState::Wait));
    assert_eq!(agent_badge(PaneStatus::Done), Some(AgentState::Done));
    assert_eq!(agent_badge(PaneStatus::Idle), Some(AgentState::Idle));
    assert_eq!(agent_badge(PaneStatus::None), None);
}

#[test]
fn the_sidebar_reveal_is_taken_once() {
    let mut r = Rig::new();
    r.run(Command::NextWorktree);
    assert!(r.core.sidebar_model().reveal_selected);
    assert!(
        r.core.take_reveal(),
        "the frame that draws the model scrolls"
    );
    assert!(!r.core.take_reveal(), "and only that one");
    assert!(!r.core.sidebar_model().reveal_selected);
}

#[test]
fn settings_shown_owns_the_sheet_and_cancels_a_band_off_the_accounts_page() {
    use crate::settings_nav::Page;
    use twenty2nd_accounts::Tool;
    let mut r = Rig::new();
    r.core.settings_shown(true, Some(Page::Accounts));
    assert!(r.core.settings_sheet);
    r.core.accounts.view_mut().start_add(Tool::Claude);
    assert!(
        r.core.accounts_band_here(),
        "a sheet's band takes this window's keys"
    );
    r.core.settings_shown(true, Some(Page::Accounts));
    assert!(r.core.accounts.has_dialog(), "the band stays on its page");
    r.core.settings_shown(false, Some(Page::Accounts));
    assert!(!r.core.settings_sheet && !r.core.accounts_band_here());
    assert!(r.core.accounts.has_dialog());
    r.core.settings_shown(false, Some(Page::General));
    assert!(!r.core.accounts.has_dialog(), "leaving the page cancels it");
    r.core.accounts.view_mut().start_add(Tool::Codex);
    r.core.settings_shown(false, None);
    assert!(!r.core.accounts.has_dialog(), "closing Settings cancels it");
}

fn program_report(
    state: twenty2nd_proto::ProgramState,
    msg: Option<&str>,
) -> twenty2nd_proto::SessionReport {
    twenty2nd_proto::SessionReport {
        program: Some(twenty2nd_proto::ProgramView {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: msg.map(str::to_owned),
        }),
        cwd: None,
    }
}

fn program_status() -> crate::features::Features {
    crate::features::Features {
        program_status: true,
        ..crate::features::Features::NONE
    }
}

#[test]
fn phase_facts_come_from_every_sessions_report() {
    use crate::notify::PhaseFact;
    use twenty2nd_notify::Phase;
    use twenty2nd_proto::ProgramState as P;
    let mut r = Rig::new();
    let id = r.core.focused_pane_session().unwrap();
    r.agent(id, ProtoState::Running);
    r.backend
        .set_report(id, program_report(P::Blocked, Some("why")));
    // Off: nothing (the egui app).
    assert!(r.core.phase_facts().is_empty());
    r.core.set_features(program_status());
    let tag = r.core.infos[&id].tag.clone();
    let label = r.core.worktree_label(&tag);
    assert_eq!(
        r.core.phase_facts(),
        vec![PhaseFact {
            id,
            worktree: tag,
            label,
            kind: Some(AgentKind::Claude),
            phase: Some(Phase::Blocked),
            msg: Some("why".into()),
        }]
    );
    r.backend.set_report(id, program_report(P::Idle, None));
    assert_eq!(r.core.phase_facts()[0].phase, None);
    // No program record: no fact.
    r.backend
        .set_report(id, twenty2nd_proto::SessionReport::default());
    assert!(r.core.phase_facts().is_empty());
    // A detached session (another worktree selected) still has its fact: reports reach
    // every subscriber.
    r.backend.set_report(id, program_report(P::Working, None));
    r.select("/r/app-x");
    assert!(!r.core.attached.contains(&id));
    assert_eq!(
        r.core
            .phase_facts()
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.phase),
        Some(Some(Phase::Working))
    );
}

/// End to end through `notify_tick`: a program that blocks in an unwatched window notifies
/// with its message.
#[test]
fn reported_block_notifies_through_notify_tick() {
    use twenty2nd_proto::ProgramState as P;
    let mut r = Rig::new();
    let id = r.core.focused_pane_session().unwrap();
    r.agent(id, ProtoState::Running);
    let fake = crate::notify::fakes::rig();
    let notifier = std::sync::Arc::clone(&fake.notifier);
    r.core.set_notify(fake.glue);
    r.core.set_features(program_status());
    let now = std::time::Instant::now();
    r.backend.set_report(id, program_report(P::Working, None));
    r.core.notify_tick(now, false);
    r.backend
        .set_report(id, program_report(P::Blocked, Some("Allow Bash?")));
    r.core
        .notify_tick(now + std::time::Duration::from_secs(1), false);
    assert_eq!(crate::notify::fakes::wait_sent(&notifier, 1), 1);
    let n = notifier.sent.lock().unwrap()[0].clone();
    assert_eq!((n.session, n.body.as_str()), (id, "Allow Bash?"));
}

/// G10 fix round 2: `notify_tick` settles report changes before the glue polls, so a phase
/// the debounce held is not released on the tick whose report already went Idle.
#[test]
fn held_phase_is_not_released_on_the_tick_the_report_goes_idle() {
    use std::time::{Duration, Instant};
    use twenty2nd_proto::ProgramState as P;
    let mut r = Rig::new();
    let id = r.core.focused_pane_session().unwrap();
    r.agent(id, ProtoState::Running);
    let fake = crate::notify::fakes::rig();
    let notifier = std::sync::Arc::clone(&fake.notifier);
    r.core.set_notify(fake.glue);
    r.core.set_features(program_status());
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let step = |r: &mut Rig, s: u64, p: P| {
        r.backend.set_report(id, program_report(p, Some("why")));
        r.core.notify_tick(at(s), false)
    };
    step(&mut r, 0, P::Working);
    step(&mut r, 1, P::Blocked);
    assert_eq!(crate::notify::fakes::wait_sent(&notifier, 1), 1);
    step(&mut r, 2, P::Working);
    assert_eq!(step(&mut r, 3, P::Blocked), Some(at(11)));
    // Due at 11 s, but the report is Idle by then: nothing.
    step(&mut r, 11, P::Idle);
    step(&mut r, 12, P::Idle);
    assert_eq!(crate::notify::fakes::wait_sent(&notifier, 1), 1);
}

/// F2's switch on (the gpui app's `Features::sidebar_tabs`).
fn sidebar_tabs() -> crate::features::Features {
    crate::features::Features {
        sidebar_tabs: true,
        ..crate::features::Features::NONE
    }
}

#[test]
fn sidebar_tabs_list_the_selected_worktrees_tabs_like_the_capsules() {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    // egui (no feature): no tab rows, whatever the setting says.
    assert!(crate::prefs::settings::Settings::default().sidebar_tabs);
    assert!(r.core.sidebar_model().tabs.is_empty());
    r.core.set_features(sidebar_tabs());
    let tabs: Vec<_> = r.wt().tabs().cloned().collect();
    assert_eq!(tabs.len(), 2);
    // The first tab runs Claude with a title of its own.
    let id = tabs[0].focused_session().unwrap();
    {
        let info = r.core.infos.get_mut(&id).unwrap();
        info.title = Some("fix the bug".into());
        info.status.agent = Some(AgentKind::Claude);
        info.status.state = ProtoState::Running;
    }
    r.core.update_pane_statuses(None, 0.0);
    let model = r.core.sidebar_model();
    assert_eq!(model.tabs.len(), 2);
    for (row, tab) in model.tabs.iter().zip(&tabs) {
        let info = r.core.tab_info(tab);
        assert_eq!(row.pane, tab.leaves()[0].0);
        assert_eq!(row.label, info.title, "the capsule's title");
        assert_eq!(row.icon, crate::models::tabs::tab_icon(&info));
        assert_eq!(
            row.mark,
            crate::models::tabs::capsule_mark(info.status, true)
        );
    }
    assert_eq!(model.tabs[0].label, "fix the bug");
    assert_eq!(model.tabs[0].mark, Some(MarkKind::Running));
    assert_eq!(model.tabs[1].mark, None);
    // ⌘T made the second tab the active one.
    let selected: Vec<bool> = model.tabs.iter().map(|t| t.selected).collect();
    assert_eq!(selected, [false, true]);
    // "Status on tabs" off: no mark here either, as on the capsule.
    lock_settings(&r.core.settings).status_on_tabs = false;
    r.core.refresh_prefs();
    assert!(r.core.sidebar_model().tabs.iter().all(|t| t.mark.is_none()));
    // The setting off: today's sidebar.
    lock_settings(&r.core.settings).sidebar_tabs = false;
    r.core.refresh_prefs();
    assert!(r.core.sidebar_model().tabs.is_empty());
    lock_settings(&r.core.settings).sidebar_tabs = true;
    r.core.refresh_prefs();
    // Another worktree selected: its own (one) tab.
    r.select("/r/app-x");
    let model = r.core.sidebar_model();
    assert_eq!(model.tabs.len(), 1);
    assert!(model.tabs[0].selected);
}

#[test]
fn toggle_sidebar_tabs_flips_the_setting_only_with_the_feature() {
    let mut r = Rig::new();
    // egui: the command does nothing.
    let fx = r.run(Command::ToggleSidebarTabs);
    assert!(!fx.settings_touched);
    assert!(lock_settings(&r.core.settings).sidebar_tabs);
    r.core.set_features(sidebar_tabs());
    assert_eq!(r.core.sidebar_model().tabs.len(), 1);
    let fx = r.run(Command::ToggleSidebarTabs);
    assert!(fx.settings_touched && fx.repaint);
    assert!(!lock_settings(&r.core.settings).sidebar_tabs);
    assert!(!r.core.prefs.sidebar_tabs);
    assert!(r.core.sidebar_model().tabs.is_empty());
    r.run(Command::ToggleSidebarTabs);
    assert!(lock_settings(&r.core.settings).sidebar_tabs);
    assert_eq!(r.core.sidebar_model().tabs.len(), 1);
}

#[test]
fn clicking_a_tab_row_focuses_that_tab() {
    use crate::models::sidebar::SidebarAction;
    let mut r = Rig::new();
    r.core.set_features(sidebar_tabs());
    let first = r.tab().leaves()[0].0;
    let main = r.core.layout.selected.clone().unwrap();
    r.command(Command::NewTab);
    r.select("/r/app-x");
    r.core.open_changes();
    assert!(r.core.changes.is_some());
    let fx = r.core.sidebar_action(SidebarAction::SelectTab {
        worktree: main.clone(),
        pane: first,
    });
    assert_eq!(r.core.layout.selected.as_ref(), Some(&main));
    assert_eq!(r.wt().focused_group().active, 0);
    // CHANGES gives way to the tab, as from the launcher.
    assert!(r.core.changes.is_none());
    assert!(fx.toggle_changes);
    let model = r.core.sidebar_model();
    let selected: Vec<bool> = model.tabs.iter().map(|t| t.selected).collect();
    assert_eq!(selected, [true, false]);
}

/// A click that lands after its tab closed (the row was drawn the frame before): the
/// worktree is selected and nothing else happens, no panic, the active tab stays.
#[test]
fn clicking_a_closed_tabs_row_is_a_no_op() {
    use crate::models::sidebar::SidebarAction;
    let mut r = Rig::new();
    r.core.set_features(sidebar_tabs());
    r.command(Command::NewTab);
    let main = r.core.layout.selected.clone().unwrap();
    let rows = r.core.sidebar_model().tabs;
    assert_eq!(rows.len(), 2);
    let stale = rows[1].pane;
    // ⌘⇧W closes the active (second) tab; wait for it to go.
    r.run(Command::CloseTab);
    r.until(|c| c.sidebar_model().tabs.len() == 1);
    let active = r.wt().focused_group().active;
    r.core.sidebar_action(SidebarAction::SelectTab {
        worktree: main.clone(),
        pane: stale,
    });
    assert_eq!(r.core.layout.selected.as_ref(), Some(&main));
    assert_eq!(r.wt().focused_group().active, active);
    assert_eq!(r.core.sidebar_model().tabs.len(), 1);
    assert!(r.core.sidebar_model().tabs[0].selected);
}

/// Several groups: the rows list every group's tabs in reading order, and only the focused
/// group's active tab is selected; a click on the other group's tab focuses that group.
#[test]
fn sidebar_tabs_span_every_group() {
    use crate::models::sidebar::SidebarAction;
    let mut r = Rig::two_groups();
    r.core.set_features(sidebar_tabs());
    let groups = r.group_sessions();
    let model = r.core.sidebar_model();
    let panes: Vec<_> = r.wt().tabs().map(|t| t.leaves()[0].0).collect::<Vec<_>>();
    assert_eq!(model.tabs.len(), groups.iter().map(Vec::len).sum::<usize>());
    assert_eq!(
        model.tabs.iter().map(|t| t.pane).collect::<Vec<_>>(),
        panes,
        "group by group"
    );
    // The right group (focused) holds the third tab; the left group's active tab is not
    // selected.
    let selected: Vec<bool> = model.tabs.iter().map(|t| t.selected).collect();
    assert_eq!(selected, [false, false, true]);
    let ids = r.group_ids();
    let worktree = r.core.layout.selected.clone().unwrap();
    r.core.sidebar_action(SidebarAction::SelectTab {
        worktree,
        pane: model.tabs[0].pane,
    });
    assert_eq!(r.wt().focused, ids[0]);
    assert_eq!(r.wt().focused_group().active, 0);
    let selected: Vec<bool> = r
        .core
        .sidebar_model()
        .tabs
        .iter()
        .map(|t| t.selected)
        .collect();
    assert_eq!(selected, [true, false, false]);
}

/// F6: the ports chip reads the first (lowest) port and how many more; it opens localhost.
#[test]
fn ports_chip_text_and_url() {
    use crate::workspace::models::{port_url, ports_chip_text};
    assert_eq!(ports_chip_text(&[]), None);
    assert_eq!(ports_chip_text(&[5173]).as_deref(), Some(":5173"));
    assert_eq!(ports_chip_text(&[3000, 5173]).as_deref(), Some(":3000 +1"));
    assert_eq!(ports_chip_text(&[80, 443, 3000]).as_deref(), Some(":80 +2"));
    assert_eq!(port_url(5173), "http://localhost:5173");
}

/// F6: the chip is shown only while the title keeps its minimum width (it goes before any
/// button would).
#[test]
fn ports_chip_fits_only_beside_a_whole_title() {
    use crate::workspace::models::{ports_chip_fits, HEADER_CHIP_GAP, HEADER_TITLE_MIN};
    let chip = 50.0;
    // A short title: room for the title, the gap and the chip.
    assert!(ports_chip_fits(60.0 + HEADER_CHIP_GAP + chip, chip, 60.0));
    assert!(!ports_chip_fits(
        60.0 + HEADER_CHIP_GAP + chip - 1.0,
        chip,
        60.0
    ));
    // A long title is held to HEADER_TITLE_MIN, as the buttons' fit does.
    assert!(ports_chip_fits(
        HEADER_TITLE_MIN + HEADER_CHIP_GAP + chip,
        chip,
        5000.0
    ));
    assert!(!ports_chip_fits(HEADER_TITLE_MIN, chip, 5000.0));
}

/// F6: a pane's ports come from the backend (the daemon's `Ports`) only with
/// `Features::ports_chip`; off (the egui app) there are none.
#[test]
fn pane_ports_need_the_feature() {
    use crate::features::Features;
    let mut r = Rig::new();
    let id = r.tab_sessions()[0];
    r.backend.set_ports(id, vec![3000, 5173]);
    assert!(r.core.pane_ports(id).is_empty(), "off by default");
    r.core.set_features(Features {
        ports_chip: true,
        ..Features::NONE
    });
    assert_eq!(r.core.pane_ports(id), vec![3000, 5173]);
    assert!(r.core.pane_ports(id + 100).is_empty());
    r.backend.set_ports(id, Vec::new());
    assert!(r.core.pane_ports(id).is_empty());
}

/// Rex sidebar (G3): a header per worktree with its branch, a row per tab of every worktree
/// (not only the selected one), the selected worktree's active tab selected; a plain shell
/// reads `program cwd`, an agent its own title.
#[test]
fn side_list_has_a_header_per_worktree_and_a_row_per_tab() {
    let mut r = Rig::new();
    r.command(Command::NewTab);
    r.select("/r/app-x");
    r.select("/r/app");
    let list = r.core.side_list();
    let heads: Vec<(&str, Option<&str>)> = list
        .sections
        .iter()
        .map(|s| (s.label.as_str(), s.repo.as_deref()))
        .collect();
    // One repo: the branch alone, no `· repo`.
    assert_eq!(heads, [("main", None), ("x", None)]);
    assert_eq!(list.sections[0].path, Path::new("/r/app"));
    assert_eq!(list.sections[0].rows.len(), 2);
    assert_eq!(
        list.sections[1].rows.len(),
        1,
        "an unselected worktree's tab"
    );
    let selected: Vec<Vec<bool>> = list
        .sections
        .iter()
        .map(|s| s.rows.iter().map(|t| t.selected).collect())
        .collect();
    assert_eq!(selected, [vec![false, true], vec![false]]);
    assert_eq!(list.selected(), Some((0, 1)));
    let tabs: Vec<_> = r.wt().tabs().cloned().collect();
    let row = &list.sections[0].rows[0];
    assert_eq!(row.pane, tabs[0].leaves()[0].0);
    assert_eq!(row.panes, 1);
    assert!(!row.agent);
    let id = tabs[0].focused_session().unwrap();
    assert_eq!(row.title, r.core.name_of(id), "the program");
    assert_eq!(
        row.cwd.as_deref(),
        Some("/r/app"),
        "no OSC 7 yet: the worktree"
    );
    // OSC 7 moved the shell: the row follows.
    r.core
        .layout
        .pane_cwd
        .insert(tabs[0].focused.0, "/r/app/src".into());
    assert_eq!(
        r.core.side_list().sections[0].rows[0].cwd.as_deref(),
        Some("/r/app/src")
    );
    // An agent: its own title, no cwd, the agent tile, and its mark.
    {
        let info = r.core.infos.get_mut(&id).unwrap();
        info.title = Some("fix the bug".into());
        info.status.agent = Some(AgentKind::Claude);
        info.status.state = ProtoState::Running;
    }
    r.core.update_pane_statuses(None, 0.0);
    let row = r.core.side_list().sections[0].rows[0].clone();
    assert_eq!((row.title.as_str(), row.cwd), ("fix the bug", None));
    assert!(row.agent);
    assert_eq!(row.mark, Some(MarkKind::Running));
    // "Status on tabs" off: no marks, as on the capsules.
    lock_settings(&r.core.settings).status_on_tabs = false;
    r.core.refresh_prefs();
    assert_eq!(r.core.side_list().sections[0].rows[0].mark, None);
}

/// Owner answer 2: tab groups are flattened, group by group in reading order.
#[test]
fn side_list_flattens_tab_groups() {
    let r = Rig::two_groups();
    let panes: Vec<_> = r.wt().tabs().map(|t| t.leaves()[0].0).collect();
    let list = r.core.side_list();
    let section = list
        .sections
        .iter()
        .find(|s| Some(&s.path) == r.core.layout.selected.as_ref())
        .unwrap();
    assert_eq!(
        section.rows.iter().map(|t| t.pane).collect::<Vec<_>>(),
        panes
    );
    // Only the focused group's active tab is selected.
    assert_eq!(section.rows.iter().filter(|t| t.selected).count(), 1);
}

/// A split tab stacks a tile per pane (the count is the tab's leaves).
#[test]
fn side_list_counts_a_tabs_panes() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let row = r.core.side_list().sections[0].rows[0].clone();
    assert_eq!(row.panes, 2);
    assert_eq!(crate::models::sidebar::tile_stack(row.panes), 2);
}

/// G3 + owner answer 3: `branch · repo` only with several repos; the dirty flag follows the
/// worktree's uncommitted files.
#[test]
fn side_list_names_the_repo_only_when_several_and_marks_dirty() {
    use twenty2nd_client::{MemoryWorkspace, Repo, RepoKind, WorktreeStatus};
    let ws = std::sync::Arc::new(MemoryWorkspace::new(vec![
        (
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![
                super::rig::worktree("/r/app", "main", true),
                super::rig::worktree("/r/app-x", "x", false),
            ],
        ),
        (
            Repo {
                name: "lib".into(),
                root: "/r/lib".into(),
                kind: RepoKind::Git,
            },
            vec![super::rig::worktree("/r/lib", "main", true)],
        ),
    ]));
    ws.set_status(
        Path::new("/r/app-x"),
        WorktreeStatus {
            branch: Some("x".into()),
            dirty_files: 2,
            ..WorktreeStatus::default()
        },
    );
    let mut r = Rig::on(ws);
    r.until(|c| {
        c.side_list()
            .sections
            .iter()
            .any(|s| s.path == Path::new("/r/app-x") && s.dirty)
    });
    let list = r.core.side_list();
    let heads: Vec<(&str, Option<&str>, bool)> = list
        .sections
        .iter()
        .map(|s| (s.label.as_str(), s.repo.as_deref(), s.dirty))
        .collect();
    assert_eq!(
        heads,
        [
            ("main", Some("app"), false),
            ("x", Some("app"), true),
            ("main", Some("lib"), false),
        ]
    );
}

/// The header menu's facts and the footer's New worktree repo.
#[test]
fn side_list_knows_each_headers_repo_and_the_new_worktree_repo() {
    let r = Rig::new();
    let list = r.core.side_list();
    let facts: Vec<(Option<&Path>, bool, bool)> = list
        .sections
        .iter()
        .map(|s| (s.repo_root.as_deref(), s.can_branch, s.deletable))
        .collect();
    let app = Some(Path::new("/r/app"));
    assert_eq!(facts, [(app, true, false), (app, true, true)]);
    assert_eq!(list.new_worktree.as_deref(), app);
}
