//! S8: program reports → pane status, attention, `pane_cwd` (FakeBackend `set_report`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use twenty2nd_proto::{AgentState, BlockKind, ProgramState, ProgramView, SessionId, SessionReport};

use super::rig::Rig;
use crate::commands::Command;
use crate::features::Features;
use crate::workspace::pane_status::PaneStatus;

fn view(state: ProgramState) -> ProgramView {
    ProgramView {
        state,
        kind: None,
        progress: None,
        app: None,
        title: None,
        msg: None,
    }
}

fn program(v: ProgramView) -> SessionReport {
    SessionReport {
        program: Some(v),
        cwd: None,
    }
}

fn on(r: &mut Rig) {
    r.core.set_features(Features {
        program_status: true,
        ..Features::NONE
    });
}

/// `/r/app` with two panes side by side (the right one focused), program status on.
fn two_panes() -> (Rig, SessionId, SessionId) {
    let mut r = Rig::new();
    on(&mut r);
    r.command(Command::SplitRight);
    let s = r.tab_sessions();
    assert_eq!(s.len(), 2);
    (r, s[0], s[1])
}

/// Tick with the window unfocused (no pane is watched).
fn tick_away(r: &mut Rig) {
    r.core.tick(Instant::now(), false);
}

fn status(r: &Rig, id: SessionId) -> PaneStatus {
    r.core.pane_statuses[&id]
}

fn pane_of(r: &Rig, id: SessionId) -> u64 {
    r.tab()
        .leaves()
        .into_iter()
        .find(|(_, s)| *s == id)
        .unwrap()
        .0
         .0
}

#[test]
fn report_overrides_detector_when_on() {
    let (mut r, a, b) = two_panes();
    r.agent(a, AgentState::Running);
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Running);
    r.backend
        .set_report(a, program(view(ProgramState::Blocked)));
    // A plain shell (no agent for the detector) that reports is shown from its report too.
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Waiting);
    assert_eq!(status(&r, b), PaneStatus::Running);
    r.backend.set_report(a, program(view(ProgramState::Idle)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Idle);
}

#[test]
fn detector_used_when_off_or_no_report() {
    let (mut r, a, b) = two_panes();
    r.agent(a, AgentState::Running);
    // On, but no report for `a`, and `b`'s report has no program view: the detector's.
    r.backend.set_report(
        b,
        SessionReport {
            program: None,
            cwd: None,
        },
    );
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Running);
    assert_eq!(status(&r, b), PaneStatus::None);
    // Off (egui): a report changes nothing, and attention carries nothing from it.
    r.core.set_features(Features::NONE);
    let mut v = view(ProgramState::Blocked);
    v.msg = Some("allow?".into());
    r.backend.set_report(a, program(v));
    r.backend.set_report(b, program(view(ProgramState::Error)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Running);
    assert_eq!(status(&r, b), PaneStatus::None);
    assert_eq!(r.core.phase_counts(), [0, 0, 0, 1]);
    let at = r.core.attention(a).unwrap();
    assert_eq!((at.status, at.msg), (PaneStatus::Running, None));
    assert_eq!(r.core.attention(b), None);
    // The report's directory is not saved either.
    assert!(r.core.layout.pane_cwd.is_empty());
}

#[test]
fn blocked_carries_kind_and_msg() {
    let (mut r, a, _) = two_panes();
    let mut v = view(ProgramState::Blocked);
    v.kind = Some(BlockKind::Permission);
    v.msg = Some("Allow Bash(rm -rf build)?".into());
    v.title = Some("claude".into());
    r.backend.set_report(a, program(v));
    tick_away(&mut r);
    let at = r.core.attention(a).unwrap();
    assert_eq!(at.status, PaneStatus::Waiting);
    assert_eq!(at.kind, Some(BlockKind::Permission));
    assert_eq!(at.msg.as_deref(), Some("Allow Bash(rm -rf build)?"));
    assert_eq!(at.title.as_deref(), Some("claude"));
    let since = at.since.expect("since stamped");
    // `since` stays while the status does.
    tick_away(&mut r);
    assert_eq!(r.core.attention(a).unwrap().since, Some(since));
    // Not blocked any more: no kind.
    let mut w = view(ProgramState::Working);
    w.kind = Some(BlockKind::Auth);
    r.backend.set_report(a, program(w));
    tick_away(&mut r);
    let at = r.core.attention(a).unwrap();
    assert_eq!((at.status, at.kind), (PaneStatus::Running, None));
    assert!(at.since.unwrap() >= since);
}

#[test]
fn error_status_and_urgency() {
    let (mut r, a, b) = two_panes();
    let wt = Path::new("/r/app");
    r.backend.set_report(a, program(view(ProgramState::Error)));
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Error);
    assert_eq!(r.core.attention(a).unwrap().status, PaneStatus::Error);
    // Error outranks Running in the worktree mark, and Waiting outranks Error.
    assert_eq!(r.core.status_of(wt), PaneStatus::Error);
    r.backend
        .set_report(b, program(view(ProgramState::Blocked)));
    tick_away(&mut r);
    assert_eq!(r.core.status_of(wt), PaneStatus::Waiting);
    // The status line's counts leave Error out (egui's `StatusCounts` is unchanged).
    let c = r.core.status_counts();
    assert_eq!((c.running, c.waiting, c.done), (0, 1, 0));
}

#[test]
fn done_latches_until_focused() {
    let (mut r, a, b) = two_panes();
    // `b` is the focused pane.
    assert_eq!(r.core.focused_session_now(), Some(b));
    // Seen working first: a Done that is the first view seen counts as seen (below).
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    r.backend
        .set_report(a, program(view(ProgramState::Working)));
    tick_away(&mut r);
    r.backend.set_report(b, program(view(ProgramState::Done)));
    r.backend.set_report(a, program(view(ProgramState::Done)));
    tick_away(&mut r);
    assert_eq!(status(&r, b), PaneStatus::Done);
    tick_away(&mut r);
    assert_eq!(status(&r, b), PaneStatus::Done);
    // Seen (focused in a focused window): Idle, and it stays Idle once unwatched.
    r.tick();
    assert_eq!(status(&r, b), PaneStatus::Idle);
    tick_away(&mut r);
    assert_eq!(status(&r, b), PaneStatus::Idle);
    // The unfocused pane keeps its latch.
    assert_eq!(status(&r, a), PaneStatus::Done);
    // A new run, then Done again while away: latched again.
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    tick_away(&mut r);
    assert_eq!(status(&r, b), PaneStatus::Running);
    r.backend.set_report(b, program(view(ProgramState::Done)));
    tick_away(&mut r);
    assert_eq!(status(&r, b), PaneStatus::Done);
    // Done reported while watched is Idle at once.
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    r.tick();
    r.backend.set_report(b, program(view(ProgramState::Done)));
    r.tick();
    assert_eq!(status(&r, b), PaneStatus::Idle);
}

#[test]
fn progress_passed_through() {
    let (mut r, a, _) = two_panes();
    let mut v = view(ProgramState::Working);
    v.progress = Some(42);
    r.backend.set_report(a, program(v));
    tick_away(&mut r);
    let at = r.core.attention(a).unwrap();
    assert_eq!((at.status, at.progress), (PaneStatus::Running, Some(42)));
    let mut v = view(ProgramState::Blocked);
    v.progress = Some(70);
    r.backend.set_report(a, program(v));
    tick_away(&mut r);
    assert_eq!(r.core.attention(a).unwrap().progress, Some(70));
    // Without a progress: none.
    r.backend
        .set_report(a, program(view(ProgramState::Working)));
    tick_away(&mut r);
    assert_eq!(r.core.attention(a).unwrap().progress, None);
}

#[test]
fn cwd_saved_per_pane_only_on_change() {
    let (mut r, a, b) = two_panes();
    let (pa, pb) = (pane_of(&r, a), pane_of(&r, b));
    r.core.changed_at = None;
    r.backend.set_report(
        a,
        SessionReport {
            program: None,
            cwd: Some("/r/app/src".into()),
        },
    );
    r.backend.set_report(
        b,
        SessionReport {
            program: Some(view(ProgramState::Working)),
            cwd: Some("/r/app/docs".into()),
        },
    );
    tick_away(&mut r);
    assert_eq!(
        r.core.layout.pane_cwd.get(&pa),
        Some(&PathBuf::from("/r/app/src"))
    );
    assert_eq!(
        r.core.layout.pane_cwd.get(&pb),
        Some(&PathBuf::from("/r/app/docs"))
    );
    assert!(r.core.changed_at.is_some());
    // Same directories: nothing to save.
    r.core.changed_at = None;
    tick_away(&mut r);
    tick_away(&mut r);
    assert!(r.core.changed_at.is_none());
    // One pane moves.
    r.backend.set_report(
        a,
        SessionReport {
            program: None,
            cwd: Some("/r/app/lib".into()),
        },
    );
    tick_away(&mut r);
    assert!(r.core.changed_at.is_some());
    assert_eq!(
        r.core.layout.pane_cwd.get(&pa),
        Some(&PathBuf::from("/r/app/lib"))
    );
    assert_eq!(r.core.layout.pane_cwd.len(), 2);
}

#[test]
fn pane_cwd_pruned_to_live_leaves() {
    let (mut r, a, b) = two_panes();
    let (pa, pb) = (pane_of(&r, a), pane_of(&r, b));
    for (id, dir) in [(a, "/r/app/a"), (b, "/r/app/b")] {
        r.backend.set_report(
            id,
            SessionReport {
                program: None,
                cwd: Some(dir.into()),
            },
        );
    }
    tick_away(&mut r);
    assert_eq!(r.core.layout.pane_cwd.len(), 2);
    // An entry for a pane that is not in the layout goes, and that is a change to save.
    r.core.layout.pane_cwd.insert(999, "/gone".into());
    r.core.changed_at = None;
    tick_away(&mut r);
    assert_eq!(
        r.core.layout.pane_cwd.keys().copied().collect::<Vec<_>>(),
        vec![pa.min(pb), pa.max(pb)]
    );
    assert!(r.core.changed_at.is_some());
    // Nothing more to prune: no change.
    r.core.changed_at = None;
    tick_away(&mut r);
    assert!(r.core.changed_at.is_none());
    // Close the focused pane (`b`): its entry goes.
    assert_eq!(r.core.focused_session_now(), Some(b));
    r.command(Command::ClosePane);
    r.until(|c| c.focused_session_now() == Some(a));
    tick_away(&mut r);
    assert_eq!(
        r.core.layout.pane_cwd.keys().copied().collect::<Vec<_>>(),
        vec![pa]
    );
}

#[test]
fn phase_counts_match_panes() {
    let (mut r, _, _) = two_panes();
    r.command(Command::SplitDown);
    r.command(Command::NewTab);
    r.select("/r/app-x");
    r.command(Command::SplitRight);
    let all: Vec<SessionId> = r.core.infos.keys().copied().collect();
    assert_eq!(all.len(), 6, "{all:?}");
    assert_eq!(r.core.phase_counts(), [0; 4]);
    let states = [
        ProgramState::Blocked,
        ProgramState::Error,
        ProgramState::Done,
        ProgramState::Working,
        ProgramState::Idle,
        ProgramState::Blocked,
    ];
    for id in &all {
        r.backend
            .set_report(*id, program(view(ProgramState::Working)));
    }
    tick_away(&mut r);
    for (id, s) in all.iter().zip(states) {
        r.backend.set_report(*id, program(view(s)));
    }
    tick_away(&mut r);
    // Blocked panes in both worktrees count (the selected one's and `/r/app`'s).
    assert_eq!(r.core.phase_counts(), [2, 1, 1, 1]);
    let by_status =
        |s: PaneStatus| r.core.pane_statuses.values().filter(|x| **x == s).count() as u32;
    assert_eq!(
        r.core.phase_counts(),
        [
            by_status(PaneStatus::Waiting),
            by_status(PaneStatus::Error),
            by_status(PaneStatus::Done),
            by_status(PaneStatus::Running),
        ]
    );
}

/// Controller ruling: a Done that is the first view seen for a session (attach, app start,
/// reconnect, a new daemon epoch) counts as seen, so a restart does not flood the badge.
#[test]
fn done_first_seen_at_attach_or_new_epoch_counts_as_seen() {
    let (mut r, a, b) = two_panes();
    r.backend.set_report(a, program(view(ProgramState::Done)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Idle);
    assert_eq!(r.core.phase_counts(), [0; 4]);
    // A run seen after that is announced as usual.
    r.backend
        .set_report(a, program(view(ProgramState::Working)));
    tick_away(&mut r);
    r.backend.set_report(a, program(view(ProgramState::Done)));
    tick_away(&mut r);
    assert_eq!(status(&r, a), PaneStatus::Done);
    assert_eq!(r.core.phase_counts(), [0, 0, 1, 0]);
    // A new daemon epoch: its ids name other sessions, and a Done seen first there is seen,
    // even under an id whose old session was a latched Done.
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    tick_away(&mut r);
    r.backend.restart_daemon();
    r.tick();
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2) && !c.infos.is_empty());
    r.settle();
    let ids: Vec<SessionId> = r.core.infos.keys().copied().collect();
    assert!(
        ids.contains(&a) || ids.contains(&b),
        "ids start over: {ids:?}"
    );
    for id in &ids {
        r.backend.set_report(*id, program(view(ProgramState::Done)));
    }
    tick_away(&mut r);
    for id in &ids {
        assert_eq!(status(&r, *id), PaneStatus::Idle, "{id}");
    }
    assert_eq!(r.core.phase_counts()[2], 0);
}

/// `tick`'s program steps alone, on run clock `t` (window unfocused): the reports read, then
/// the pane statuses. No epoch check and no sessions poll in between.
fn program_step(r: &mut Rig, t: f64) {
    r.core.poll_program(Instant::now(), false);
    r.core.update_pane_statuses(None, t);
}

/// G04: the epoch reset itself. A full tick into a new epoch drops `infos` first, so a step
/// with no views goes by and hides a missing reset (the test above). Here the new epoch's
/// sessions come back under the old ids with no step between: nothing the old epoch's
/// program records said (a seen view, a status start) may show on the new sessions.
#[test]
fn new_epoch_with_reused_ids_and_no_gap_forgets_old_records() {
    let (mut r, a, b) = two_panes();
    r.backend
        .set_report(a, program(view(ProgramState::Working)));
    r.backend
        .set_report(b, program(view(ProgramState::Working)));
    program_step(&mut r, 1.0);
    r.backend.set_report(a, program(view(ProgramState::Done)));
    program_step(&mut r, 2.0);
    // Epoch 1: `a` a latched Done (it ran while we looked), `b` running since 1.0.
    assert_eq!(status(&r, a), PaneStatus::Done);
    assert_eq!(r.core.attention(b).and_then(|x| x.since), Some(1.0));
    // Epoch 2, scoped at once, its sessions listed under the same ids, `a` reporting Done.
    r.backend.set_epoch(Some(2));
    r.core.set_epoch(Some(2));
    assert!(r.core.infos.contains_key(&a) && r.core.infos.contains_key(&b));
    r.backend.set_report(a, program(view(ProgramState::Done)));
    program_step(&mut r, 5.0);
    // The new `a`'s Done is the first view of it: seen, not a latched Done of the old one.
    assert_eq!(status(&r, a), PaneStatus::Idle);
    assert_eq!(r.core.phase_counts(), [0, 0, 0, 1]);
    // The new `b` started running in epoch 2, not when the old `b` did.
    assert_eq!(status(&r, b), PaneStatus::Running);
    assert_eq!(r.core.attention(b).and_then(|x| x.since), Some(5.0));
}

/// Item 21: a program's 7501 `title` names its tab and pane header while its view carries it
/// and is live (idle, working, blocked).
#[test]
fn program_title_names_the_tab_and_header() {
    let (mut r, a, b) = two_panes();
    r.agent(b, AgentState::Running);
    r.core.infos.get_mut(&b).unwrap().title = Some("⠋ osc title".into());
    tick_away(&mut r);
    let osc = r.core.pane_title(b);
    assert_eq!(osc, "osc title");
    let mut v = view(ProgramState::Working);
    v.title = Some("Fix the login bug".into());
    r.backend.set_report(b, program(v.clone()));
    tick_away(&mut r);
    assert_eq!(r.core.pane_title(b), "Fix the login bug");
    // `b` is the tab's focused pane: the capsule says it too.
    assert_eq!(r.core.tab_info(&r.tab()).title, "Fix the login bug");
    // The other pane keeps its own.
    assert_eq!(r.core.pane_title(a), r.core.name_of(a));
    // A blank title is no title.
    v.title = Some("  ".into());
    r.backend.set_report(b, program(v.clone()));
    tick_away(&mut r);
    assert_eq!(r.core.pane_title(b), osc);
    // The view goes (its live root dropped at a prompt or exit): the title goes with it.
    v.title = Some("Fix the login bug".into());
    r.backend.set_report(b, program(v.clone()));
    tick_away(&mut r);
    r.backend.set_report(
        b,
        SessionReport {
            program: None,
            cwd: None,
        },
    );
    tick_away(&mut r);
    assert_eq!(r.core.pane_title(b), osc);
}

/// Item 21, M1: a Done or Error view keeps its mark but its title no longer names the tab.
#[test]
fn program_title_ends_with_done_or_error() {
    let (mut r, _, b) = two_panes();
    r.agent(b, AgentState::Running);
    r.core.infos.get_mut(&b).unwrap().title = Some("osc title".into());
    let titled = |state| {
        let mut v = view(state);
        v.title = Some("Deploy staging".into());
        program(v)
    };
    for state in [
        ProgramState::Idle,
        ProgramState::Working,
        ProgramState::Blocked,
    ] {
        r.backend.set_report(b, titled(state));
        tick_away(&mut r);
        assert_eq!(r.core.pane_title(b), "Deploy staging", "{state:?}");
    }
    for (state, mark) in [
        (ProgramState::Done, PaneStatus::Done),
        (ProgramState::Error, PaneStatus::Error),
    ] {
        r.backend.set_report(b, titled(ProgramState::Working));
        tick_away(&mut r);
        r.backend.set_report(b, titled(state));
        tick_away(&mut r);
        assert_eq!(status(&r, b), mark, "{state:?}");
        assert_eq!(r.core.pane_title(b), "osc title", "{state:?}");
        assert_eq!(r.core.tab_info(&r.tab()).title, "osc title", "{state:?}");
    }
}

/// Item 21, M3: with the flag off a stored titled view is never used (egui).
#[test]
fn program_title_unused_with_the_flag_off() {
    let (mut r, _, b) = two_panes();
    r.agent(b, AgentState::Running);
    r.core.infos.get_mut(&b).unwrap().title = Some("osc title".into());
    let mut v = view(ProgramState::Working);
    v.title = Some("Fix the login bug".into());
    r.backend.set_report(b, program(v));
    tick_away(&mut r);
    assert_eq!(r.core.pane_title(b), "Fix the login bug");
    // The view stays stored (`poll_program` stops reading, nothing clears it).
    r.core.set_features(Features::NONE);
    tick_away(&mut r);
    assert_eq!(r.core.program_title(b), None);
    assert_eq!(r.core.pane_title(b), "osc title");
    assert_eq!(r.core.tab_info(&r.tab()).title, "osc title");
}

// N3: terminal notices (OSC 9 / 777) into notifications, end to end through the glue.

mod notices {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use twenty2nd_notify::config::OscNotify;
    use twenty2nd_notify::{FakeNotifier, Reason};
    use twenty2nd_proto::{AgentState, SessionId, TermNotice};

    use super::super::rig::Rig;
    use crate::commands::Command;
    use crate::features::Features;
    use crate::notify::fakes::{rig as glue_rig, wait_sent};

    fn notice(title: Option<&str>, body: &str) -> TermNotice {
        TermNotice {
            title: title.map(str::to_owned),
            body: body.to_owned(),
        }
    }

    fn osc_on() -> Features {
        Features {
            osc_notices: true,
            ..Features::NONE
        }
    }

    /// `/r/app` with `n` panes side by side, the fake notifier installed, `f` in force.
    fn panes(n: usize, f: Features) -> (Rig, Vec<SessionId>, Arc<FakeNotifier>) {
        let mut r = Rig::new();
        for _ in 1..n {
            r.command(Command::SplitRight);
        }
        let ids = r.tab_sessions();
        assert_eq!(ids.len(), n);
        let fake = glue_rig();
        let notifier = Arc::clone(&fake.notifier);
        r.core.set_notify(fake.glue);
        r.core.set_features(f);
        (r, ids, notifier)
    }

    #[test]
    fn notice_from_agent_session_notifies() {
        let (mut r, ids, notifier) = panes(2, osc_on());
        let (a, b) = (ids[0], ids[1]);
        r.agent(a, AgentState::Running);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        r.backend
            .push_notice(a, notice(Some("Build"), "tests passed"));
        r.core.tick(t0 + Duration::from_millis(100), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        let n = notifier.sent.lock().unwrap()[0].clone();
        let wt = r.core.infos[&a].tag.clone();
        let label = r.core.worktree_label(&wt);
        assert_eq!(n.session, a);
        assert_eq!(n.reason, Reason::Notice);
        assert_eq!(n.worktree, wt);
        assert_eq!(n.title, format!("claude · {label}"));
        assert_eq!(n.body, "Build: tests passed");
        // An OSC 9 notice (no title) is its body; the focused, watched pane is never told.
        r.backend.push_notice(a, notice(None, "again"));
        r.core.tick(t0 + Duration::from_secs(20), true);
        assert_ne!(r.core.focused_session_now(), Some(a), "b is focused");
        assert_eq!(r.core.focused_session_now(), Some(b));
        assert_eq!(wait_sent(&notifier, 2), 2);
        assert_eq!(notifier.sent.lock().unwrap()[1].body, "again");
        r.agent(b, AgentState::Running);
        r.backend.push_notice(b, notice(None, "watched"));
        r.core.tick(t0 + Duration::from_secs(40), true);
        assert_eq!(
            wait_sent(&notifier, 2),
            2,
            "the watched pane's notice is dropped"
        );
    }

    /// G43 fix round 1 (review M5): a new daemon epoch forgets the agent each session was last
    /// known to run, even when the new lineage's sessions are back under the same ids before
    /// the next notify tick: a shell there is not muted by the old session's Claude switch.
    #[test]
    fn a_new_epoch_forgets_the_last_known_agent() {
        let (mut r, ids, notifier) = panes(1, osc_on());
        let a = ids[0];
        r.core.notify.update_config(|c| c.notify_claude = false);
        r.agent(a, AgentState::Running);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        // Epoch 2 reuses the id for a plain shell, listed before any notify tick.
        let mut shell = r.core.infos[&a].clone();
        shell.status.agent = None;
        shell.status.state = AgentState::NoAgent;
        r.core.on_new_epoch();
        r.core.infos.insert(a, shell.clone());
        if let Some(i) = crate::fake_backend::lock(&r.backend.infos).get_mut(&a) {
            i.status = shell.status;
        }
        r.backend.push_notice(a, notice(None, "from the new shell"));
        r.core.tick(t0 + Duration::from_millis(100), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(notifier.sent.lock().unwrap()[0].body, "from the new shell");
    }

    #[test]
    fn notice_from_shell_dropped_under_agents_only() {
        let (mut r, ids, notifier) = panes(2, osc_on());
        let (a, shell) = (ids[0], ids[1]);
        r.agent(a, AgentState::Running);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        // `osc_notify` Agents (not the default, which is All): a plain shell's notice goes
        // nowhere.
        r.core
            .notify
            .update_config(|c| c.osc_notify = OscNotify::Agents);
        r.backend.push_notice(shell, notice(None, "from the shell"));
        r.backend.push_notice(a, notice(None, "from claude"));
        r.core.tick(t0 + Duration::from_millis(100), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(notifier.sent.lock().unwrap()[0].session, a);
        // `All`: the shell's notice comes through too.
        r.core
            .notify
            .update_config(|c| c.osc_notify = OscNotify::All);
        r.backend.push_notice(shell, notice(None, "from the shell"));
        r.core.tick(t0 + Duration::from_millis(200), false);
        assert_eq!(wait_sent(&notifier, 2), 2);
        let n = notifier.sent.lock().unwrap()[1].clone();
        assert_eq!((n.session, n.body.as_str()), (shell, "from the shell"));
    }

    /// Review Focus 5: a flood of notices from 3 sessions gives one each, and at most 6 in a
    /// minute however long it goes on.
    #[test]
    fn notice_flood_is_rate_limited() {
        let (mut r, ids, notifier) = panes(3, osc_on());
        for &id in &ids {
            r.agent(id, AgentState::Running);
        }
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        r.core.tick(at(0), false);
        // 100 notices within a second.
        for i in 0..100u64 {
            let id = ids[(i % 3) as usize];
            r.backend.push_notice(id, notice(None, &format!("n{i}")));
            if i % 10 == 9 {
                r.core.tick(at(i * 10), false);
            }
        }
        assert_eq!(wait_sent(&notifier, 3), 3, "one per session");
        // A minute later, a notice from each session every 10 s for 30 s: the global cap (6
        // a minute) stops it at 6 more.
        let mut expected = 3;
        for (k, s) in [61_000u64, 71_000, 81_000].into_iter().enumerate() {
            for &id in &ids {
                for j in 0..5 {
                    r.backend.push_notice(id, notice(None, &format!("m{k}{j}")));
                }
            }
            r.core.tick(at(s), false);
            expected = (expected + 3).min(9);
            assert_eq!(wait_sent(&notifier, expected), expected, "at {s} ms");
        }
        assert_eq!(notifier.sent.lock().unwrap().len(), 9);
    }

    #[test]
    fn notice_off_without_feature() {
        // egui (Features::NONE) and the gpui app with `osc_notices` off but program status on:
        // notices are taken and dropped, never delivered, never kept for later.
        for f in [
            Features::NONE,
            Features {
                program_status: true,
                ..Features::NONE
            },
        ] {
            let (mut r, ids, notifier) = panes(1, f);
            let a = ids[0];
            r.agent(a, AgentState::Running);
            let t0 = Instant::now();
            r.core.tick(t0, false);
            r.backend.push_notice(a, notice(None, "hello"));
            r.core.tick(t0 + Duration::from_millis(100), false);
            assert_eq!(wait_sent(&notifier, 0), 0, "{f:?}");
            // The glue alone drops them too while its feature is off.
            r.core.notify.notices(
                t0,
                vec![crate::notify::NoticeFact {
                    id: a,
                    worktree: "/r/app".into(),
                    label: "claude · app".into(),
                    kind: Some(twenty2nd_proto::AgentKind::Claude),
                    text: "direct".into(),
                }],
                None,
                false,
            );
            assert_eq!(wait_sent(&notifier, 0), 0, "{f:?}");
            if f.program_status {
                // Taken (not left queued for when the feature comes on).
                assert!(r.backend.notices.lock().unwrap().is_empty());
                r.core.set_features(Features {
                    osc_notices: true,
                    ..f
                });
                r.core.tick(t0 + Duration::from_secs(1), false);
                assert_eq!(wait_sent(&notifier, 0), 0, "an old notice is not replayed");
            }
        }
    }

    fn report(state: twenty2nd_proto::ProgramState) -> twenty2nd_proto::SessionReport {
        twenty2nd_proto::SessionReport {
            program: Some(twenty2nd_proto::ProgramView {
                state,
                kind: None,
                progress: None,
                app: Some("codex".into()),
                title: None,
                msg: Some("Allow Bash?".into()),
            }),
            cwd: None,
        }
    }

    fn reasons(notifier: &FakeNotifier) -> Vec<(SessionId, Reason)> {
        notifier
            .sent
            .lock()
            .unwrap()
            .iter()
            .map(|n| (n.session, n.reason))
            .collect()
    }

    /// FU1 (N3 follow-up 5): a notice whose text is only blanks says nothing.
    #[test]
    fn blank_notice_is_dropped() {
        let (mut r, ids, notifier) = panes(1, osc_on());
        let a = ids[0];
        r.agent(a, AgentState::Running);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        r.backend.push_notice(a, notice(None, "  \t "));
        r.backend.push_notice(a, notice(Some("   "), " "));
        r.core.tick(t0 + Duration::from_millis(100), false);
        assert_eq!(wait_sent(&notifier, 0), 0, "{:?}", reasons(&notifier));
        // A real one still comes through (the blank ones used no rate slot).
        r.backend.push_notice(a, notice(Some("  "), "done"));
        r.core.tick(t0 + Duration::from_millis(200), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(notifier.sent.lock().unwrap()[0].body, "done");
    }

    /// FU1 (N3 follow-up 7): a notice of a session the workspace no longer has (closed, or
    /// never known) is dropped.
    #[test]
    fn notice_of_a_session_not_in_infos_is_dropped() {
        let (mut r, ids, notifier) = panes(2, osc_on());
        let (a, b) = (ids[0], ids[1]);
        r.agent(a, AgentState::Running);
        // `b` is a plain shell (closing it asks nothing); `All` would announce it.
        r.core
            .notify
            .update_config(|c| c.osc_notify = OscNotify::All);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        // Close `b` (the focused pane).
        assert_eq!(r.core.focused_session_now(), Some(b));
        r.command(Command::ClosePane);
        r.until(|c| !c.infos.contains_key(&b));
        r.backend.push_notice(b, notice(None, "from a closed pane"));
        r.backend
            .push_notice(a + 1000, notice(None, "from nowhere"));
        r.core.tick(t0 + Duration::from_millis(100), false);
        assert_eq!(wait_sent(&notifier, 0), 0, "{:?}", reasons(&notifier));
        r.backend.push_notice(a, notice(None, "from a"));
        r.core.tick(t0 + Duration::from_millis(200), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(reasons(&notifier), [(a, Reason::Notice)]);
    }

    /// FU1 (N3 follow-up 6): notices raised while `osc_notices` was off (and program status
    /// off too, so `poll_program` never ran) are not replayed when it comes on.
    #[test]
    fn turning_osc_on_never_replays_old_notices() {
        let (mut r, ids, notifier) = panes(1, Features::NONE);
        let a = ids[0];
        r.agent(a, AgentState::Running);
        let t0 = Instant::now();
        r.core.tick(t0, false);
        r.backend.push_notice(a, notice(None, "old"));
        r.core.tick(t0 + Duration::from_millis(100), false);
        r.core.set_features(osc_on());
        r.core.tick(t0 + Duration::from_millis(200), false);
        assert_eq!(wait_sent(&notifier, 0), 0, "{:?}", reasons(&notifier));
        r.backend.push_notice(a, notice(None, "new"));
        r.core.tick(t0 + Duration::from_millis(300), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(notifier.sent.lock().unwrap()[0].body, "new");
    }

    fn both() -> Features {
        Features {
            program_status: true,
            osc_notices: true,
            ..Features::NONE
        }
    }

    /// FU1 (N3 follow-up 4): Codex sends OSC 9 when it asks for approval, and its report says
    /// Blocked: one approval is one banner, whichever comes first. A notice more than 5 s
    /// later is a new event.
    #[test]
    fn reported_block_and_its_notice_are_one_banner() {
        use twenty2nd_proto::ProgramState as P;
        let (mut r, ids, notifier) = panes(2, both());
        let (a, b) = (ids[0], ids[1]);
        r.agent(a, AgentState::Running);
        r.agent(b, AgentState::Running);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        r.backend.set_report(a, report(P::Working));
        r.backend.set_report(b, report(P::Working));
        r.core.tick(at(0), false);
        // a: the report first, then the notice.
        r.backend.set_report(a, report(P::Blocked));
        r.core.tick(at(1_000), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        r.backend.push_notice(a, notice(None, "Approval requested"));
        r.core.tick(at(3_000), false);
        // b: the notice first, then the report.
        r.backend.push_notice(b, notice(None, "Approval requested"));
        r.core.tick(at(4_000), false);
        assert_eq!(wait_sent(&notifier, 2), 2);
        r.backend.set_report(b, report(P::Blocked));
        r.core.tick(at(5_000), false);
        assert_eq!(
            wait_sent(&notifier, 2),
            2,
            "one banner per approval: {:?}",
            reasons(&notifier)
        );
        assert_eq!(
            reasons(&notifier),
            [(a, Reason::Blocked), (b, Reason::Notice)]
        );
        // 20 s on (past the 5 s window and the notice's 10 s limit): a new notice of a is told.
        r.backend.push_notice(a, notice(None, "Build finished"));
        r.core.tick(at(21_000), false);
        assert_eq!(wait_sent(&notifier, 3), 3);
    }

    /// FU1 (N3 follow-up 4): the detector's WAIT and the agent's own notice for it are one
    /// banner.
    #[test]
    fn detector_wait_and_its_notice_are_one_banner() {
        let (mut r, ids, notifier) = panes(1, osc_on());
        let a = ids[0];
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        r.agent(a, AgentState::Running);
        r.core.tick(at(0), false);
        r.agent(a, AgentState::Waiting);
        r.core.tick(at(3_000), false);
        r.core.tick(at(5_000), false);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(reasons(&notifier), [(a, Reason::Waiting)]);
        r.backend.push_notice(a, notice(None, "Approval requested"));
        r.core.tick(at(6_000), false);
        assert_eq!(
            wait_sent(&notifier, 1),
            1,
            "one banner: {:?}",
            reasons(&notifier)
        );
    }
}

/// F1: the daemon's word on each live pane's conversation is kept in `pane_resume` with the
/// pane's directory; no word yet keeps a saved record; "none" drops it; no directory, no
/// record; the setting off keeps nothing.
#[test]
fn resume_records_follow_the_daemon() {
    use twenty2nd_proto::{AgentKind, ResumeId, ResumeRef};
    const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
    let (mut r, a, b) = two_panes();
    let (pa, pb) = (pane_of(&r, a), pane_of(&r, b));
    let conv = ResumeRef {
        agent: AgentKind::Claude,
        id: ResumeId::parse(ID).unwrap(),
    };
    let dir = if cfg!(windows) { "C:/w/sub" } else { "/w/sub" };
    r.backend.set_report(
        a,
        SessionReport {
            program: None,
            cwd: Some(dir.into()),
        },
    );
    crate::fake_backend::lock(&r.backend.resumes).insert(a, Some(conv.clone()));
    // b has a conversation but no directory: not kept.
    crate::fake_backend::lock(&r.backend.resumes).insert(b, Some(conv.clone()));
    tick_away(&mut r);
    let rec = r
        .core
        .layout
        .pane_resume
        .get(&pa)
        .expect("recorded")
        .clone();
    assert_eq!(rec.id.as_str(), ID);
    assert_eq!(rec.agent, AgentKind::Claude);
    assert_eq!(rec.cwd, PathBuf::from(dir));
    assert!(!r.core.layout.pane_resume.contains_key(&pb));
    // No word (e.g. reconnecting): the record stays.
    crate::fake_backend::lock(&r.backend.resumes).remove(&a);
    tick_away(&mut r);
    assert!(r.core.layout.pane_resume.contains_key(&pa));
    // The daemon says the agent is gone: dropped.
    crate::fake_backend::lock(&r.backend.resumes).insert(a, None);
    tick_away(&mut r);
    assert!(r.core.layout.pane_resume.is_empty());
    // Setting off: nothing kept.
    crate::fake_backend::lock(&r.backend.resumes).insert(a, Some(conv));
    tick_away(&mut r);
    assert!(r.core.layout.pane_resume.contains_key(&pa));
    crate::workspace::commands::lock_settings(&r.core.settings).resume_agents = false;
    tick_away(&mut r);
    assert!(r.core.layout.pane_resume.is_empty());
}

/// F1 (I3): after an app relaunch the running agent is adopted with an unknown account; its
/// record keeps the account it was saved with while the conversation is the same, and loses it
/// for another conversation.
#[test]
fn resume_record_keeps_its_account_across_an_unknown_launch() {
    use crate::workspace::resume::{PaneResume, ResumeAccount};
    use twenty2nd_accounts::AccountId;
    use twenty2nd_proto::{AgentKind, ResumeId, ResumeRef};
    const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
    const OTHER: &str = "0190a8b2-1c3d-7e4f-8a9b-0c1d2e3f4a5b";
    let (mut r, a, _) = two_panes();
    let pa = pane_of(&r, a);
    let dir = if cfg!(windows) { "C:/w/sub" } else { "/w/sub" };
    r.backend.set_report(
        a,
        SessionReport {
            program: None,
            cwd: Some(dir.into()),
        },
    );
    let work = ResumeAccount::Account(AccountId::parse("work").unwrap());
    r.core.layout.pane_resume.insert(
        pa,
        PaneResume {
            agent: AgentKind::Claude,
            id: ResumeId::parse(ID).unwrap(),
            cwd: dir.into(),
            account: Some(work.clone()),
        },
    );
    r.core
        .agent_accounts
        .adopt([(a, Some(twenty2nd_accounts::Tool::Claude))]);
    let said = |id: &str| ResumeRef {
        agent: AgentKind::Claude,
        id: ResumeId::parse(id).unwrap(),
    };
    crate::fake_backend::lock(&r.backend.resumes).insert(a, Some(said(ID)));
    tick_away(&mut r);
    assert_eq!(r.core.layout.pane_resume[&pa].account, Some(work));
    crate::fake_backend::lock(&r.backend.resumes).insert(a, Some(said(OTHER)));
    tick_away(&mut r);
    assert_eq!(r.core.layout.pane_resume[&pa].id.as_str(), OTHER);
    assert_eq!(r.core.layout.pane_resume[&pa].account, None);
}

// E2: Mute Tab and Mark as Unread (palette-only, gpui; `Features::program_status`).

mod mute_unread {
    use std::sync::Arc;
    use std::time::Duration;

    use twenty2nd_notify::{FakeNotifier, Reason};
    use twenty2nd_proto::{ProgramState, SessionId};

    use super::super::rig::Rig;
    use super::{program, status, tick_away, two_panes, view};
    use crate::commands::Command;
    use crate::features::Features;
    use crate::notify::fakes::{rig as glue_rig, wait_sent};
    use crate::workspace::pane_status::PaneStatus;

    fn claude(state: ProgramState) -> twenty2nd_proto::SessionReport {
        let mut v = view(state);
        v.app = Some("claude".into());
        v.msg = Some("why".into());
        program(v)
    }

    /// `/r/app`: tab 1 with panes `a`, `b` (muted), then tab 2 with pane `c` (active), the
    /// fake notifier installed, program status and notices on.
    fn muted_rig() -> (Rig, [SessionId; 3], Arc<FakeNotifier>) {
        let mut r = Rig::new();
        r.command(Command::SplitRight);
        let s = r.tab_sessions();
        let fake = glue_rig();
        let notifier = Arc::clone(&fake.notifier);
        r.core.set_notify(fake.glue);
        r.core.set_features(Features {
            program_status: true,
            osc_notices: true,
            full_palette: true,
            ..Features::NONE
        });
        assert!(!r.core.focused_tab_muted());
        r.command(Command::MuteTab);
        assert!(r.core.focused_tab_muted());
        r.command(Command::NewTab);
        assert!(!r.core.focused_tab_muted());
        let c = r.tab_sessions()[0];
        (r, [s[0], s[1], c], notifier)
    }

    fn all(r: &mut Rig, ids: &[SessionId], state: ProgramState) {
        for &id in ids {
            r.backend.set_report(id, claude(state));
        }
    }

    fn sent(n: &FakeNotifier) -> Vec<(SessionId, Reason)> {
        n.sent
            .lock()
            .unwrap()
            .iter()
            .map(|x| (x.session, x.reason))
            .collect()
    }

    #[test]
    fn muted_tab_is_not_told_and_not_in_the_badge_but_keeps_its_status() {
        let (mut r, [a, b, c], notifier) = muted_rig();
        all(&mut r, &[a, b, c], ProgramState::Working);
        tick_away(&mut r);
        all(&mut r, &[a, b, c], ProgramState::Blocked);
        tick_away(&mut r);
        assert_eq!(wait_sent(&notifier, 1), 1);
        assert_eq!(sent(&notifier), [(c, Reason::Blocked)]);
        // A notice of a muted pane is dropped too.
        r.backend.push_notice(
            a,
            twenty2nd_proto::TermNotice {
                title: None,
                body: "hello".into(),
            },
        );
        tick_away(&mut r);
        assert_eq!(wait_sent(&notifier, 1), 1);
        // The status still shows: the panes, attention and Activity.
        assert_eq!(status(&r, a), PaneStatus::Waiting);
        assert_eq!(status(&r, b), PaneStatus::Waiting);
        assert_eq!(r.core.attention(a).unwrap().msg.as_deref(), Some("why"));
        let listed: Vec<SessionId> = r
            .core
            .activity_items()
            .into_iter()
            .filter(|i| i.status == PaneStatus::Waiting)
            .map(|i| i.session)
            .collect();
        assert!(listed.contains(&a) && listed.contains(&b) && listed.contains(&c));
        // The Dock badge counts the unmuted pane only.
        assert_eq!(r.core.phase_counts(), [1, 0, 0, 0]);
        // Unmute (on tab 1): counted and told again from the next change.
        r.command(Command::SelectTab(0));
        assert!(r.core.focused_tab_muted());
        r.command(Command::MuteTab);
        assert!(!r.core.focused_tab_muted());
        assert_eq!(r.core.phase_counts(), [3, 0, 0, 0]);
        all(&mut r, &[a], ProgramState::Error);
        tick_away(&mut r);
        assert_eq!(wait_sent(&notifier, 2), 2);
        assert_eq!(sent(&notifier)[1], (a, Reason::Error));
    }

    #[test]
    fn mute_follows_the_tab_and_is_forgotten_on_a_new_epoch() {
        let (mut r, [a, b, c], _) = muted_rig();
        r.command(Command::SelectTab(0));
        // A pane split into the muted tab is muted with it; the other tab is not.
        r.command(Command::SplitDown);
        let d = *r
            .tab_sessions()
            .iter()
            .find(|s| ![a, b].contains(s))
            .unwrap();
        tick_away(&mut r);
        let muted = &r.core.program.muted;
        assert!(muted.contains(&a) && muted.contains(&b) && muted.contains(&d));
        assert!(!muted.contains(&c));
        // A new daemon epoch: other sessions, nothing muted.
        r.backend.restart_daemon();
        r.tick();
        r.backend.set_epoch(Some(2));
        r.until(|c| c.epoch == Some(2) && !c.infos.is_empty());
        r.settle();
        tick_away(&mut r);
        assert!(r.core.program.muted.is_empty());
        assert!(!r.core.focused_tab_muted());
    }

    #[test]
    fn palette_label_shows_the_mute_state() {
        let (mut r, _, _) = muted_rig();
        let labels = |r: &mut Rig| {
            r.core.launcher_set_query("mute tab");
            r.core
                .launcher_rows()
                .into_iter()
                .filter(|x| x.entry.target == crate::launcher::Target::Command(Command::MuteTab))
                .map(|x| x.entry.label)
                .collect::<Vec<_>>()
        };
        r.command(Command::OpenLauncher);
        assert_eq!(labels(&mut r), ["Mute tab"]);
        r.core.launcher = None;
        r.command(Command::SelectTab(0));
        r.command(Command::OpenLauncher);
        assert_eq!(labels(&mut r), ["Unmute tab"]);
    }

    #[test]
    fn egui_never_mutes_or_marks() {
        let mut r = Rig::new();
        r.command(Command::SplitRight);
        r.command(Command::MuteTab);
        assert!(r.core.program.muted.is_empty());
        assert!(!r.core.focused_tab_muted());
        let before = r.core.pane_statuses.clone();
        r.command(Command::MarkTabUnread);
        assert_eq!(r.core.pane_statuses, before);
    }

    /// Done seen by focus (Idle), then Mark as Unread: Done again, counted, listed; it stays
    /// Done while the pane is still watched, and the next watch after it was not watched
    /// (another pane, tab, worktree, or the window losing the focus) sees it.
    #[test]
    fn mark_unread_relatches_the_done_until_focus_leaves_and_returns() {
        let (mut r, _, b) = two_panes();
        assert_eq!(r.core.focused_session_now(), Some(b));
        r.backend
            .set_report(b, program(view(ProgramState::Working)));
        tick_away(&mut r);
        r.backend.set_report(b, program(view(ProgramState::Done)));
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle);
        assert_eq!(r.core.phase_counts()[2], 0);
        r.command(Command::MarkTabUnread);
        assert_eq!(status(&r, b), PaneStatus::Done);
        for _ in 0..3 {
            r.tick();
            assert_eq!(status(&r, b), PaneStatus::Done, "watched, still unseen");
        }
        assert_eq!(r.core.phase_counts(), [0, 0, 1, 0]);
        assert!(r
            .core
            .activity_items()
            .iter()
            .any(|i| i.session == b && i.status == PaneStatus::Done));
        // Focus leaves (the other pane), then returns: seen.
        r.command(Command::FocusPrevPane);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Done);
        r.command(Command::FocusNextPane);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle);
        // The window losing the focus counts as leaving too.
        r.command(Command::MarkTabUnread);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Done);
        tick_away(&mut r);
        assert_eq!(status(&r, b), PaneStatus::Done);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle);
    }

    #[test]
    fn mark_unread_takes_the_latest_seen_done_only() {
        // Three panes `a`, `b`, `d`; the two Dones are in panes that are not focused when
        // marking (`d` is), so the focused-pane tie-break cannot pick: only the time can.
        // `b` is seen first and `a` later, against the leaf order.
        let (mut r, a, b) = two_panes();
        r.command(Command::SplitRight);
        let d = *r
            .tab_sessions()
            .iter()
            .find(|s| ![a, b].contains(s))
            .unwrap();
        let g = r.group_ids()[0];
        let focus = |r: &mut Rig, id: SessionId| {
            let p = crate::workspace::panes::PaneId(super::pane_of(r, id));
            r.core.focus_pane(g, p);
        };
        for id in [a, b, d] {
            r.backend
                .set_report(id, program(view(ProgramState::Working)));
        }
        tick_away(&mut r);
        r.backend.set_report(b, program(view(ProgramState::Done)));
        focus(&mut r, b);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle);
        std::thread::sleep(Duration::from_millis(5));
        r.backend.set_report(a, program(view(ProgramState::Done)));
        focus(&mut r, a);
        r.tick();
        assert_eq!(status(&r, a), PaneStatus::Idle);
        focus(&mut r, d);
        r.tick();
        assert_eq!(r.core.focused_session_now(), Some(d));
        r.command(Command::MarkTabUnread);
        r.tick();
        assert_eq!(
            (status(&r, a), status(&r, b), status(&r, d)),
            (PaneStatus::Done, PaneStatus::Idle, PaneStatus::Running)
        );
        // A running pane, or one whose Done was never seen, is not marked.
        let (mut r, a, b) = two_panes();
        r.backend
            .set_report(a, program(view(ProgramState::Working)));
        r.backend
            .set_report(b, program(view(ProgramState::Working)));
        tick_away(&mut r);
        r.command(Command::MarkTabUnread);
        r.tick();
        assert_eq!(r.core.phase_counts(), [0, 0, 0, 2]);
    }

    /// Without a program report the detector's latch is re-set the same way.
    #[test]
    fn mark_unread_relatches_a_detector_done() {
        use twenty2nd_proto::AgentState;
        let (mut r, _, b) = two_panes();
        r.agent(b, AgentState::Running);
        tick_away(&mut r);
        r.agent(b, AgentState::Waiting);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle, "finished while watched");
        r.command(Command::MarkTabUnread);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Done);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Done);
        tick_away(&mut r);
        r.tick();
        assert_eq!(status(&r, b), PaneStatus::Idle);
    }

    /// M1: a tab muted while its shell is still starting keeps the mute when the real
    /// session replaces the placeholder.
    #[test]
    fn mute_moves_from_the_placeholder_to_the_real_session() {
        let (mut r, _, _) = muted_rig();
        r.run(Command::NewTab);
        let p = r.tab_sessions()[0];
        assert!(crate::workspace::spawn::is_provisional(p), "still starting");
        r.run(Command::MuteTab);
        assert!(r.core.program.muted.contains(&p));
        r.settle();
        let id = r.tab_sessions()[0];
        assert!(!crate::workspace::spawn::is_provisional(id));
        tick_away(&mut r);
        assert!(r.core.focused_tab_muted());
        assert!(r.core.program.muted.contains(&id));
        assert!(!r.core.program.muted.contains(&p));
    }

    /// M2 (controller): mute is the tab's. A pane moved into another tab takes that tab's
    /// state and carries none of its own: out of a muted tab into an unmuted one, it is
    /// unmuted and the destination stays unmuted; into a muted one, it is muted.
    #[test]
    fn a_moved_pane_takes_the_destination_tabs_mute() {
        let (mut r, [a, b, c], _) = muted_rig();
        // Move `b` (muted tab 1) into tab 2 beside `c`, as a pane move would.
        let move_to = |r: &mut Rig, s: SessionId, to: usize| {
            let wt = r.core.layout.selected.clone().unwrap();
            let p = r.core.layout.alloc_pane();
            let w = r.core.layout.worktrees.get_mut(&wt).unwrap();
            for t in w.tabs_mut() {
                if let Some((pane, _)) = t.leaves().into_iter().find(|(_, x)| *x == s) {
                    t.close(pane);
                }
            }
            let tab = w.tabs_mut().nth(to).unwrap();
            let area = crate::geom::Rect::from_min_size(
                crate::geom::pos2(0.0, 0.0),
                crate::geom::vec2(2000.0, 1000.0),
            );
            assert!(tab.split(
                crate::workspace::panes::Dir::Right,
                p,
                s,
                area,
                crate::geom::vec2(1.0, 1.0)
            ));
            r.core.mute_takes_tab(&[s]);
            tick_away(r);
        };
        move_to(&mut r, b, 1);
        let muted = r.core.program.muted.clone();
        assert!(!muted.contains(&b) && !muted.contains(&c), "{muted:?}");
        assert!(muted.contains(&a), "the source tab stays muted");
        // And back into the muted tab: muted again.
        move_to(&mut r, b, 0);
        assert!(r.core.program.muted.contains(&b));
        assert!(!r.core.program.muted.contains(&c));
    }

    /// M2 through the one move the app has today: a closed pane reopened (Undo Close) into
    /// its tab takes that tab's state now, not the one it had when it closed.
    #[test]
    fn a_reopened_pane_takes_its_tabs_mute_now() {
        let mut r = Rig::new();
        r.core.set_features(Features {
            program_status: true,
            undo_close: true,
            ..Features::NONE
        });
        r.command(Command::SplitRight);
        let [a, b] = r.tab_sessions()[..] else {
            panic!("two panes")
        };
        let undo = |r: &mut Rig| {
            r.run(Command::UndoClose);
            r.until(|c| !c.undo.busy());
            r.settle();
            tick_away(r);
        };
        // Closed from a muted tab, reopened after the tab was unmuted: unmuted.
        r.command(Command::MuteTab);
        r.core.close_pane();
        r.until(|c| !c.undo.busy() && c.closing.is_empty());
        r.command(Command::MuteTab);
        undo(&mut r);
        assert_eq!(r.tab_sessions(), vec![a, b]);
        assert!(r.core.program.muted.is_empty());
        // Closed from an unmuted tab, reopened after the tab was muted: muted.
        r.core.close_pane();
        r.until(|c| !c.undo.busy() && c.closing.is_empty());
        r.command(Command::MuteTab);
        undo(&mut r);
        assert_eq!(r.tab_sessions(), vec![a, b]);
        assert!(r.core.program.muted.contains(&a) && r.core.program.muted.contains(&b));
    }

    /// M5: closing a muted tab empties the muted set.
    #[test]
    fn closing_a_muted_tab_forgets_its_mute() {
        let (mut r, [a, b, _], _) = muted_rig();
        r.command(Command::SelectTab(0));
        r.core.close_tab(None);
        r.until(|c| c.closing.is_empty() && !c.infos.contains_key(&a));
        tick_away(&mut r);
        assert!(!r.tab_sessions().contains(&a) && !r.tab_sessions().contains(&b));
        assert!(
            r.core.program.muted.is_empty(),
            "{:?}",
            r.core.program.muted
        );
    }
}
