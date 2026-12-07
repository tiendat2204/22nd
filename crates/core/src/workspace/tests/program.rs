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
