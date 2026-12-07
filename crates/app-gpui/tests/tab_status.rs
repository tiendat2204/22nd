//! G1: program status on the tab capsules, the pane headers and the sidebar row tooltips
//! (Harness, fake backend reports): the blocked message as a Waiting tab's title, the Error
//! mark, the progress pie, and no spinner frames for the pane being watched.

mod support;

use std::time::{Duration, Instant};

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::kit::spinner::Spinner;
use twenty2nd_gpui::kit::status_mark::{shapes, Shape, ERROR_RING};
use twenty2nd_gpui::shell::tab_bar::TabCell;
use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// Session `id` reports `state` (with a message and progress), then the core takes it in.
fn report(h: &mut Harness, id: SessionId, state: ProgramState, msg: Option<&str>, pct: Option<u8>) {
    h.backend().set_report(
        id,
        SessionReport {
            program: Some(ProgramView {
                state,
                kind: None,
                progress: pct,
                app: None,
                title: None,
                msg: msg.map(str::to_owned),
            }),
            cwd: None,
        },
    );
    tick(h);
}

fn tick(h: &mut Harness) {
    h.core_mut(|c| {
        c.tick(Instant::now(), true);
    });
}

/// The selected worktree's first group's tab sessions (each tab's focused one).
fn tab_sessions(h: &mut Harness) -> Vec<SessionId> {
    h.core(|c| {
        let wt = c
            .layout
            .selected
            .as_ref()
            .and_then(|s| c.layout.worktrees.get(s))
            .unwrap();
        wt.groups()[0]
            .tabs
            .iter()
            .map(|t| t.focused_session().unwrap())
            .collect()
    })
}

fn cells(h: &mut Harness) -> Vec<TabCell> {
    h.layout().groups[0].bar.clone().expect("a bar").tabs
}

/// Two tabs (the second active); returns their sessions.
fn two_tabs(h: &mut Harness) -> Vec<SessionId> {
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(h, 2);
    let s = tab_sessions(h);
    assert_eq!(s.len(), 2);
    s
}

#[test]
fn blocked_tab_shows_message_as_title() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    let before = cells(&mut h);
    let title = before[0].full.clone();
    let msg = "Allow edit to main.rs?";
    report(&mut h, s[0], ProgramState::Blocked, Some(msg), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Waiting));
    assert!(c[0].blocked, "the title is the message");
    assert_eq!(c[0].full, msg);
    assert_eq!(c[0].title, msg, "it fits uncut");
    assert_eq!(
        c[0].label, title,
        "a drag still carries the tab's own title"
    );
    assert_eq!(c[0].text, t().dim, "the message is the subtitle colour");
    assert!(!c[1].blocked);
    assert_eq!(c[1].full, before[1].full, "the other tab keeps its title");

    // A long message is ellipsised; the whole one is the tooltip.
    let long = "Allow the agent to run `cargo test` in a very long directory name ".repeat(6);
    report(&mut h, s[0], ProgramState::Blocked, Some(&long), None);
    let c = cells(&mut h);
    assert_eq!(c[0].full, long);
    assert!(c[0].title.ends_with('…'), "{:?}", c[0].title);
    assert!(c[0].title.chars().count() < long.chars().count());

    // The active tab shows its message too, in the subtitle colour.
    report(&mut h, s[1], ProgramState::Blocked, Some("Pick one"), None);
    let c = cells(&mut h);
    assert!(c[1].active && c[1].blocked);
    assert_eq!(c[1].full, "Pick one");
    assert_eq!(c[1].text, t().dim);

    // Blocked without a message keeps the title.
    report(&mut h, s[1], ProgramState::Blocked, None, None);
    let c = cells(&mut h);
    assert_eq!(c[1].mark, Some(MarkKind::Waiting));
    assert!(!c[1].blocked);
    assert_eq!(c[1].full, before[1].full);
    assert_eq!(c[1].text, t().fg);
}

#[test]
fn message_cleared_when_state_changes() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    let title = cells(&mut h)[0].full.clone();
    report(&mut h, s[0], ProgramState::Blocked, Some("Allow?"), None);
    assert!(cells(&mut h)[0].blocked);
    // The program goes back to work: the tab's own title returns.
    report(&mut h, s[0], ProgramState::Working, Some("Allow?"), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Running));
    assert!(!c[0].blocked);
    assert_eq!(c[0].full, title);
    assert_eq!(c[0].text, t().dim, "an inactive tab's own colour");
    // And the sidebar row's tooltip forgets it.
    let tips = h.core(twenty2nd_gpui::tab_status::blocked_messages);
    assert!(tips.values().all(|v| v.is_empty()), "{tips:?}");
}

#[test]
fn sidebar_tooltip_lists_blocked_messages() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    report(
        &mut h,
        s[0],
        ProgramState::Blocked,
        Some("Allow edit?"),
        None,
    );
    report(
        &mut h,
        s[1],
        ProgramState::Blocked,
        Some("Run tests?"),
        None,
    );
    let tips = h.core(twenty2nd_gpui::tab_status::blocked_messages);
    let selected = h.core(|c| c.layout.selected.clone().unwrap());
    assert_eq!(
        tips.get(&selected).cloned().unwrap_or_default(),
        vec!["Allow edit?".to_owned(), "Run tests?".to_owned()]
    );
    assert_eq!(
        twenty2nd_gpui::tab_status::tooltip_text(&tips[&selected]),
        "Allow edit?\nRun tests?"
    );
}

#[test]
fn error_mark_uses_error_colour() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    report(&mut h, s[0], ProgramState::Error, Some("boom"), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Error));
    assert!(!c[0].blocked, "only a blocked program's message is a title");
    // The mark: a dot in `error` inside a 1.5 pt ring of `error`.
    let error = twenty2nd_gpui::color::hsla(t().error);
    let shapes = shapes(MarkKind::Error, t(), None);
    assert!(
        shapes
            .iter()
            .any(|s| matches!(s, Shape::Dot { color, .. } if *color == error)),
        "{shapes:?}"
    );
    assert!(
        shapes.iter().any(
            |s| matches!(s, Shape::Ring { width, color, .. } if *width == ERROR_RING && *color == error)
        ),
        "{shapes:?}"
    );
    assert_eq!(ERROR_RING, 1.5);
}

#[test]
fn progress_draws_pie_not_spinner() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    // The sidebar's Running count would spin on its own.
    h.command(Command::ToggleSidebar);
    report(&mut h, s[0], ProgramState::Working, None, Some(40));
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Running));
    assert_eq!(c[0].progress, Some(40));
    let running = twenty2nd_gpui::color::hsla(t().running);
    let shapes = shapes(MarkKind::Running, t(), Some(40));
    assert!(
        shapes.iter().any(
            |s| matches!(s, Shape::Pie { fraction, color } if (*fraction - 0.4).abs() < 1e-6 && *color == running)
        ),
        "{shapes:?}"
    );
    assert!(
        !shapes.iter().any(|s| matches!(s, Shape::Arc { .. })),
        "no spinner arc"
    );
    // A static pie asks for no frames.
    h.settle();
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    let n = h.shell_renders();
    h.advance(Duration::from_secs(1));
    assert!(h.shell_renders() - n <= 1, "a pie is still");
    // Without progress: the spinner again.
    report(&mut h, s[0], ProgramState::Working, None, None);
    assert_eq!(cells(&mut h)[0].progress, None);
    let n = h.shell_renders();
    h.advance(Duration::from_millis(500));
    assert!(h.shell_renders() - n >= 5, "the spinner turns");
}

#[test]
fn focused_tab_requests_no_spinner_frames() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    h.command(Command::ToggleSidebar);
    // The focused pane (the active tab's) works: its tab and header marks stand still.
    report(&mut h, s[1], ProgramState::Working, None, None);
    let c = cells(&mut h);
    assert_eq!(c[1].mark, Some(MarkKind::Running));
    assert!(c[1].still, "the watched tab's mark is static");
    h.settle();
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    // A spinner would ask for a frame every 50 ms (40 in 2 s); allow the odd unrelated
    // redraw (a periodic session refresh can land in the window).
    let n = h.render_count();
    h.advance(Duration::from_secs(2));
    let quiet = h.render_count() - n;
    assert!(quiet <= 2, "no spinner frames for 2 s: {quiet} renders");
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    // An unfocused tab that works spins.
    report(&mut h, s[0], ProgramState::Working, None, None);
    let c = cells(&mut h);
    assert!(!c[0].still);
    let n = h.render_count();
    h.advance(Duration::from_millis(500));
    assert!(
        h.render_count() - n >= 5,
        "the unfocused tab's spinner turns: {}",
        h.render_count() - n
    );
}
