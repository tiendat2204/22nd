//! Back / forward and prompt-jump dispatch (R7) on a started core.

use std::path::PathBuf;

use super::rig::Rig;
use crate::commands::Command;
use crate::fake_backend::Call;
use crate::features::Features;
use crate::workspace::panes::PaneId;

fn on(f: Features) -> Rig {
    let mut r = Rig::new();
    r.core.set_features(f);
    r.tick();
    r
}

fn history() -> Features {
    Features {
        focus_history: true,
        ..Features::NONE
    }
}

fn spot(r: &Rig) -> (PathBuf, PaneId) {
    (
        r.core.layout.selected.clone().expect("a selection"),
        r.tab().focused,
    )
}

/// Whether the spot's pane is closed.
fn gone(c: &crate::workspace::core::WorkspaceCore, s: &(PathBuf, PaneId)) -> bool {
    c.layout.worktrees[&s.0].locate_pane(s.1).is_none()
}

fn jumps(r: &Rig) -> Vec<Call> {
    r.backend
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::JumpPrompt(..)))
        .collect()
}

#[test]
fn navigate_back_returns_to_previous_pane_across_worktrees() {
    let mut r = on(history());
    let first = spot(&r);
    r.select("/r/app-x");
    r.tick();
    let second = spot(&r);
    assert_ne!(first.0, second.0);

    r.core.navigate(-1);
    assert_eq!(spot(&r), first);
    // The landing was visited at once: a tick does not truncate the forward history.
    r.tick();
    assert_eq!(spot(&r), first);
    r.core.navigate(1);
    assert_eq!(spot(&r), second);
    // Nothing further: no change.
    r.core.navigate(1);
    assert_eq!(spot(&r), second);
    r.core.navigate(-1);
    r.core.navigate(-1);
    assert_eq!(spot(&r), first);
}

#[test]
fn navigate_switches_tab_to_the_pane() {
    let mut r = on(history());
    let first = spot(&r);
    r.command(Command::NewTab);
    r.tick();
    assert_ne!(spot(&r), first);
    r.core.navigate(-1);
    assert_eq!(spot(&r), first);
    assert_eq!(r.wt().focused_group().active, 0);
}

#[test]
fn navigate_skips_closed_panes() {
    let mut r = on(history());
    let p1 = spot(&r);
    r.command(Command::SplitRight);
    r.tick();
    let p2 = spot(&r);
    r.command(Command::SplitRight);
    r.tick();
    let p3 = spot(&r);
    assert!(p1.1 != p2.1 && p2.1 != p3.1);
    // Close p2 (focus it first), then focus p3 again.
    let g = r.wt().focused;
    r.core.focus_pane(g, p2.1);
    r.core.close_pane();
    r.until(|c| gone(c, &p2));
    r.core.focus_pane(g, p3.1);
    r.tick();

    r.core.navigate(-1);
    assert_ne!(spot(&r).1, p2.1);
    let mut seen = vec![spot(&r).1];
    for _ in 0..4 {
        r.core.navigate(-1);
        seen.push(spot(&r).1);
    }
    assert!(!seen.contains(&p2.1), "{seen:?}");
    assert_eq!(*seen.last().unwrap(), p1.1);
}

#[test]
fn prune_runs_on_a_slow_tick() {
    let mut r = on(history());
    r.command(Command::SplitRight);
    r.tick();
    let p2 = spot(&r);
    r.core.close_pane();
    r.until(|c| gone(c, &p2));
    r.tick();
    assert!(r.core.focus_track.history.len() >= 3);
    for _ in 0..70 {
        r.core.track_focus();
    }
    // [p1, p2, p1] loses p2 and the equal neighbours merge.
    assert_eq!(r.core.focus_track.history.len(), 1);
}

#[test]
fn prompt_jump_sends_to_focused_session() {
    let mut r = on(Features {
        prompt_jumps: true,
        ..Features::NONE
    });
    let id = r.core.focused_session_now().expect("a focused session");
    r.core.prompt_jump(-1);
    r.core.prompt_jump(1);
    assert_eq!(
        jumps(&r),
        vec![Call::JumpPrompt(id, -1), Call::JumpPrompt(id, 1)]
    );
}

#[test]
fn nothing_without_features() {
    let mut r = on(Features::NONE);
    r.select("/r/app-x");
    r.tick();
    let second = spot(&r);
    r.core.navigate(-1);
    assert_eq!(spot(&r), second);
    assert!(r.core.focus_track.history.is_empty());
    r.core.prompt_jump(-1);
    assert!(jumps(&r).is_empty());
    // Each flag only enables its own command.
    let mut r = on(history());
    r.core.prompt_jump(-1);
    assert!(jumps(&r).is_empty());
}

fn jumps_on() -> Rig {
    on(Features {
        prompt_jumps: true,
        ..Features::NONE
    })
}

#[test]
fn prompt_jump_through_run_leaves_changes_open_and_sends_nothing() {
    for c in [Command::PrevPrompt, Command::NextPrompt] {
        let mut r = jumps_on();
        r.core.open_changes();
        assert!(r.core.changes.is_some());
        r.run(c);
        assert!(r.core.changes.is_some(), "{c:?} closed CHANGES");
        assert!(jumps(&r).is_empty(), "{c:?} sent a jump");
    }
}

#[test]
fn prompt_jump_is_a_noop_without_a_focused_session_or_while_epoch_pending() {
    let mut r = jumps_on();
    r.core.epoch_pending = true;
    r.core.prompt_jump(-1);
    assert!(jumps(&r).is_empty());
    r.core.epoch_pending = false;
    r.core.layout.selected = None;
    assert!(r.core.focused_session_now().is_none());
    r.core.prompt_jump(1);
    assert!(jumps(&r).is_empty());
}
